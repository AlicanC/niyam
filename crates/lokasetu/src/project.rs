//! A project: the directory holding `platform.ndl` and what it imports, checked and resolved.

use std::{
    collections::{BTreeMap, HashMap},
    fmt,
    path::{Path, PathBuf},
};

use bytes::Bytes;

pub use lokasetu_provider::{AddressRange, Region};

use crate::{
    ndl::{self, Diagnostic, Expr, Item, Span, Statement},
    server::{Handler, Reply},
};

/// The file a project starts from.
pub const ENTRY: &str = "platform.ndl";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ResourceKind {
    /// Somewhere clients can reach: a host and port.
    Address,
    /// Somewhere services can run.
    Machine,
}

impl ResourceKind {
    const ALL: [Self; 2] = [Self::Address, Self::Machine];

    pub fn name(self) -> &'static str {
        match self {
            Self::Address => "address",
            Self::Machine => "machine",
        }
    }

    /// "1 machine", "2 addresses".
    pub fn count(self, n: u64) -> String {
        match (self, n) {
            (_, 1) => format!("1 {}", self.name()),
            (Self::Address, _) => format!("{n} addresses"),
            (Self::Machine, _) => format!("{n} machines"),
        }
    }

    fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == text)
    }
}

impl fmt::Display for ResourceKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderKind {
    /// Everything on this machine, with made-up regions and zones.
    Fake,
}

impl ProviderKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Fake => "fake",
        }
    }
}

/// Where something was declared, for error messages.
#[derive(Debug, Clone)]
pub struct Origin {
    pub file: PathBuf,
    pub span: Span,
}

impl Origin {
    pub fn error(&self, message: impl Into<String>) -> Diagnostic {
        Diagnostic::at(&self.file, self.span, message)
    }
}

#[derive(Debug, Clone)]
pub struct ProviderSpec {
    pub name: String,
    pub kind: ProviderKind,
    pub regions: Vec<Region>,
    /// How many of each resource the project may allocate from this provider. A resource
    /// without a limit may not be allocated at all.
    pub limits: BTreeMap<ResourceKind, (u64, Origin)>,
    /// Services from this provider are named `SERVICE.PLATFORM.DOMAIN`, with a certificate
    /// for `*.PLATFORM.DOMAIN` from Let's Encrypt.
    pub domain: Option<String>,
    pub origin: Origin,
}

#[derive(Debug, Clone)]
pub struct ServiceSpec {
    pub name: String,
    pub provider: String,
    pub region: String,
    pub handler: HttpHandler,
    pub origin: Origin,
}

#[derive(Debug, Clone)]
pub struct PlatformSpec {
    pub name: String,
    pub services: Vec<ServiceSpec>,
    pub origin: Origin,
}

#[derive(Debug, Clone)]
pub struct Project {
    pub dir: PathBuf,
    pub providers: Vec<ProviderSpec>,
    pub platform: PlatformSpec,
}

impl Project {
    pub fn provider(&self, name: &str) -> Option<&ProviderSpec> {
        self.providers.iter().find(|provider| provider.name == name)
    }
}

/// A compiled HTTP handler: statements run in order until one responds.
#[derive(Debug, Clone)]
pub struct HttpHandler {
    statements: Vec<Op>,
}

#[derive(Debug, Clone)]
enum Op {
    Respond(Reply),
}

impl Handler for HttpHandler {
    fn handle(&self, _request: &http::Request<()>) -> Reply {
        match self.statements.first() {
            Some(Op::Respond(reply)) => reply.clone(),
            // compile_handler rejects handlers that never respond.
            None => Reply {
                status: http::StatusCode::INTERNAL_SERVER_ERROR,
                body: Bytes::new(),
            },
        }
    }
}

/// Load and check the project in `dir`.
pub fn load(dir: &Path) -> Result<Project, Diagnostic> {
    let entry = dir.join(ENTRY);
    if !entry.is_file() {
        return Err(Diagnostic::in_file(
            dir,
            format!("no {ENTRY} here; is this a Lokasetu project?"),
        ));
    }
    resolve(dir, ndl::load(&entry)?)
}

pub fn resolve(dir: &Path, files: Vec<ndl::File>) -> Result<Project, Diagnostic> {
    let mut providers: Vec<ProviderSpec> = Vec::new();
    let mut platforms = Vec::new();
    for file in &files {
        for item in &file.items {
            match item {
                Item::Import(_) => {}
                Item::Provider(provider) => {
                    let spec = provider_spec(&file.path, provider)?;
                    if let Some(existing) = providers.iter().find(|p| p.name == spec.name) {
                        return Err(spec.origin.error(format!(
                            "provider `{}` is already declared at {}",
                            spec.name,
                            location(&existing.origin)
                        )));
                    }
                    providers.push(spec);
                }
                Item::Platform(platform) => platforms.push((&file.path, platform)),
            }
        }
    }

    let entry = dir.join(ENTRY);
    let (file, platform) = match platforms.as_slice() {
        [] => return Err(Diagnostic::in_file(&entry, "no `platform` is declared")),
        [one] => *one,
        [_, (file, second), ..] => {
            return Err(Diagnostic::at(
                file,
                second.name.span,
                "a project has exactly one `platform`",
            ));
        }
    };

    let mut services: Vec<ServiceSpec> = Vec::new();
    for service in &platform.services {
        let spec = service_spec(file, service, &providers)?;
        if services.iter().any(|s| s.name == spec.name) {
            return Err(spec
                .origin
                .error(format!("service `{}` is declared twice", spec.name)));
        }
        services.push(spec);
    }

    Ok(Project {
        dir: dir.to_owned(),
        providers,
        platform: PlatformSpec {
            name: platform.name.text.clone(),
            services,
            origin: Origin {
                file: file.clone(),
                span: platform.name.span,
            },
        },
    })
}

fn location(origin: &Origin) -> String {
    format!(
        "{}:{}:{}",
        origin.file.display(),
        origin.span.line,
        origin.span.column
    )
}

fn provider_spec(file: &Path, provider: &ndl::Provider) -> Result<ProviderSpec, Diagnostic> {
    let origin = Origin {
        file: file.to_owned(),
        span: provider.name.span,
    };
    let kind = match provider.kind.text.as_str() {
        "fake" => ProviderKind::Fake,
        other => {
            return Err(Diagnostic::at(
                file,
                provider.kind.span,
                format!("unknown provider kind `{other}`; the only kind so far is `fake`"),
            ));
        }
    };

    let mut regions: Vec<Region> = Vec::new();
    for region in &provider.regions {
        if regions.iter().any(|r| r.name == region.name.text) {
            return Err(Diagnostic::at(
                file,
                region.name.span,
                format!("region `{}` is declared twice", region.name.text),
            ));
        }
        if region.zones.is_empty() {
            return Err(Diagnostic::at(
                file,
                region.name.span,
                "a region needs at least one zone",
            ));
        }
        let mut zones: Vec<String> = Vec::new();
        for zone in &region.zones {
            if zones.contains(&zone.text) {
                return Err(Diagnostic::at(
                    file,
                    zone.span,
                    format!("zone `{}` is listed twice", zone.text),
                ));
            }
            zones.push(zone.text.clone());
        }
        let addresses = match &region.addresses {
            None => None,
            Some((text, span)) => {
                let range = AddressRange::parse(text).ok_or_else(|| {
                    Diagnostic::at(
                        file,
                        *span,
                        format!("`{text}` isn't an IPv4 range such as \"127.0.1.0/24\""),
                    )
                })?;
                if kind == ProviderKind::Fake && !range.network.is_loopback() {
                    return Err(Diagnostic::at(
                        file,
                        *span,
                        format!(
                            "the fake provider can only use loopback addresses (127.0.0.0/8), not {range}"
                        ),
                    ));
                }
                Some(range)
            }
        };
        regions.push(Region {
            name: region.name.text.clone(),
            zones,
            addresses,
        });
    }
    if regions.is_empty() {
        return Err(origin.error(format!("provider `{}` has no regions", provider.name.text)));
    }

    let mut limits = BTreeMap::new();
    for limit in &provider.limits {
        let Some(kind) = ResourceKind::parse(&limit.resource.text) else {
            let known: Vec<_> = ResourceKind::ALL.iter().map(|k| format!("`{k}`")).collect();
            return Err(Diagnostic::at(
                file,
                limit.resource.span,
                format!(
                    "unknown resource `{}`; expected one of {}",
                    limit.resource.text,
                    known.join(", ")
                ),
            ));
        };
        let at = Origin {
            file: file.to_owned(),
            span: limit.span,
        };
        if limits.insert(kind, (limit.count, at)).is_some() {
            return Err(Diagnostic::at(
                file,
                limit.span,
                format!("`{kind}` already has a limit"),
            ));
        }
    }

    let domain = match &provider.domain {
        None => None,
        Some(domain) if domain.parts.len() < 2 => {
            return Err(Diagnostic::at(
                file,
                domain.span,
                "a domain has at least two parts, such as `example.com`",
            ));
        }
        Some(domain) => Some(
            domain
                .parts
                .iter()
                .map(|p| p.text.to_ascii_lowercase())
                .collect::<Vec<_>>()
                .join("."),
        ),
    };

    Ok(ProviderSpec {
        name: provider.name.text.clone(),
        kind,
        regions,
        limits,
        domain,
        origin,
    })
}

fn service_spec(
    file: &Path,
    service: &ndl::Service,
    providers: &[ProviderSpec],
) -> Result<ServiceSpec, Diagnostic> {
    let origin = Origin {
        file: file.to_owned(),
        span: service.name.span,
    };
    let name = &service.name.text;
    let Some(region) = &service.region else {
        return Err(origin.error(format!(
            "service `{name}` needs a `region`, such as `region local.eu-north`"
        )));
    };
    let [provider_name, region_name] = region.parts.as_slice() else {
        return Err(Diagnostic::at(
            file,
            region.span,
            "a region is written `provider.region`",
        ));
    };
    let Some(provider) = providers.iter().find(|p| p.name == provider_name.text) else {
        return Err(Diagnostic::at(
            file,
            provider_name.span,
            format!("no provider named `{}`", provider_name.text),
        ));
    };
    if !provider.regions.iter().any(|r| r.name == region_name.text) {
        let known: Vec<_> = provider
            .regions
            .iter()
            .map(|r| format!("`{}`", r.name))
            .collect();
        return Err(Diagnostic::at(
            file,
            region_name.span,
            format!(
                "provider `{}` has no region `{}`; it has {}",
                provider.name,
                region_name.text,
                known.join(", ")
            ),
        ));
    }
    let Some(http) = &service.http else {
        return Err(origin.error(format!("service `{name}` needs an `http` handler")));
    };
    Ok(ServiceSpec {
        name: name.clone(),
        provider: provider.name.clone(),
        region: region_name.text.clone(),
        handler: compile_handler(file, http)?,
        origin,
    })
}

/// The only statement so far is `respond(STATUS, BODY)`, and a handler must respond.
fn compile_handler(file: &Path, handler: &ndl::HttpHandler) -> Result<HttpHandler, Diagnostic> {
    let mut statements = Vec::new();
    for statement in &handler.body {
        let Statement::Call { name, args } = statement;
        if name.text != "respond" {
            return Err(Diagnostic::at(
                file,
                name.span,
                format!("unknown statement `{}`; expected `respond`", name.text),
            ));
        }
        if !statements.is_empty() {
            return Err(Diagnostic::at(
                file,
                name.span,
                "unreachable: the handler has already responded",
            ));
        }
        let [status, body] = args.as_slice() else {
            return Err(Diagnostic::at(
                file,
                name.span,
                "`respond` takes a status and a body: respond(200, \"hello\")",
            ));
        };
        let Expr::Int(code, span) = status else {
            return Err(Diagnostic::at(
                file,
                status.span(),
                "the status must be a number, such as 200",
            ));
        };
        let status = u16::try_from(*code)
            .ok()
            .filter(|code| (100..=599).contains(code))
            .and_then(|code| http::StatusCode::from_u16(code).ok())
            .ok_or_else(|| {
                Diagnostic::at(
                    file,
                    *span,
                    format!("{code} is not an HTTP status (100–599)"),
                )
            })?;
        let Expr::Str(text, _) = body else {
            return Err(Diagnostic::at(
                file,
                body.span(),
                "the body must be a string",
            ));
        };
        statements.push(Op::Respond(Reply {
            status,
            body: Bytes::from(text.clone()),
        }));
    }
    if statements.is_empty() {
        return Err(Diagnostic::at(
            file,
            handler.span,
            format!(
                "handler `{}` never responds; add respond(200, \"…\")",
                handler.name.text
            ),
        ));
    }
    Ok(HttpHandler { statements })
}

/// What a platform needs from each provider: every HTTP service takes one machine and one
/// address in its region.
pub fn needs(project: &Project) -> HashMap<(&str, ResourceKind), u64> {
    let mut needs = HashMap::new();
    for service in &project.platform.services {
        for kind in [ResourceKind::Machine, ResourceKind::Address] {
            *needs.entry((service.provider.as_str(), kind)).or_default() += 1;
        }
    }
    needs
}

/// Fail unless the platform's needs fit every provider's limits.
pub fn check_limits(project: &Project) -> Result<(), Diagnostic> {
    let mut needs: Vec<_> = needs(project).into_iter().collect();
    needs.sort();
    for ((provider_name, kind), needed) in needs {
        let Some(provider) = project.provider(provider_name) else {
            continue;
        };
        let amount = kind.count(needed);
        let platform = &project.platform.name;
        match provider.limits.get(&kind) {
            None => {
                return Err(provider.origin.error(format!(
                    "platform `{platform}` needs {amount} from `{provider_name}`, \
                     but it has no `limit {kind}`; add `limit {kind} {needed}`"
                )));
            }
            Some((limit, at)) if needed > *limit => {
                return Err(at.error(format!(
                    "platform `{platform}` needs {amount} from `{provider_name}`, \
                     but the limit is {limit}"
                )));
            }
            Some(_) => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const RESOURCES: &str = "provider local: fake {
        region eu-north { zones [a, b] }
        limit address 1
        limit machine 1
    }";

    fn project(platform: &str) -> Result<Project, Diagnostic> {
        let files = vec![
            ndl::parse(Path::new("resources.ndl"), RESOURCES)?,
            ndl::parse(Path::new("platform.ndl"), platform)?,
        ];
        resolve(Path::new("."), files)
    }

    fn service(name: &str, region: &str) -> String {
        format!("service {name} {{ region {region} http h(r) {{ respond(200, \"hi\") }} }}")
    }

    #[test]
    fn resolves_a_platform_within_its_limits() {
        let project = project(&format!(
            "platform p {{ {} }}",
            service("hello", "local.eu-north")
        ))
        .unwrap();
        assert_eq!(project.platform.services[0].provider, "local");
        check_limits(&project).unwrap();
        let reply = project.platform.services[0]
            .handler
            .handle(&http::Request::new(()));
        assert_eq!((reply.status.as_u16(), &reply.body[..]), (200, &b"hi"[..]));
    }

    #[test]
    fn rejects_a_platform_over_its_limits() {
        let platform = format!(
            "platform p {{ {} {} }}",
            service("one", "local.eu-north"),
            service("two", "local.eu-north")
        );
        let error = check_limits(&project(&platform).unwrap()).unwrap_err();
        assert_eq!(
            error.to_string(),
            "resources.ndl:3:9: platform `p` needs 2 addresses from `local`, but the limit is 1"
        );
    }

    #[test]
    fn rejects_unknown_regions_and_bad_handlers() {
        let error =
            project(&format!("platform p {{ {} }}", service("s", "local.mars"))).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("provider `local` has no region `mars`; it has `eu-north`"),
            "{error}"
        );

        let error = project(
            "platform p { service s { region local.eu-north http h(r) { respond(999, \"x\") } } }",
        )
        .unwrap_err();
        assert!(
            error
                .to_string()
                .ends_with("999 is not an HTTP status (100–599)"),
            "{error}"
        );

        let error = project("platform p { service s { region local.eu-north http h(r) { } } }")
            .unwrap_err();
        assert!(
            error.to_string().contains("handler `h` never responds"),
            "{error}"
        );
    }
}
