//! `lokasetu deploy`: check the platform against its limits, allocate what it needs from its
//! providers, get certificates, and run its services.

use std::{
    collections::HashMap,
    net::{IpAddr, Ipv4Addr},
    sync::Arc,
};

use crate::{
    Result,
    acme::Acme,
    project::{self, Project, ProviderKind},
    provider::{Address, Machine, Provider, Running, Sockets, Workload},
    server::{Handler, Http3Server, serve_https},
    tls::{DevCa, Identity},
};
use lokasetu_provider_fake::FakeProvider;

/// A workload serving `handler` over HTTP/3 on the UDP socket and HTTPS on the TCP one.
fn http_service(name: String, handler: Arc<dyn Handler>, identity: Identity) -> Workload {
    Box::new(move |sockets: Sockets| {
        Box::pin(async move {
            let started = (|| -> Result<_> {
                let h3 = Http3Server::from_socket(sockets.udp, identity.clone())?;
                let tcp = tokio::net::TcpListener::from_std(sockets.tcp)?;
                Ok((h3, tcp))
            })();
            let (h3, tcp) = match started {
                Ok(servers) => servers,
                Err(error) => return eprintln!("{name}: couldn't start: {error}"),
            };
            let https = serve_https(tcp, identity, handler.clone());
            tokio::select! {
                () = h3.run(handler) => {}
                result = https => if let Err(error) = result {
                    eprintln!("{name}: HTTPS stopped: {error}");
                },
            }
        })
    })
}

/// Where certificates come from: the development root, and Let's Encrypt for providers
/// with a `domain`.
pub struct Certificates<'a> {
    pub dev_ca: &'a DevCa,
    pub acme: Option<&'a Acme>,
}

/// A service running somewhere.
pub struct DeployedService {
    pub name: String,
    /// What clients connect to: `SERVICE.PLATFORM.DOMAIN` when the provider has a domain,
    /// otherwise `localhost` or the address's IP.
    pub host: String,
    pub machine: Machine,
    pub address: Address,
}

impl DeployedService {
    pub fn url(&self) -> String {
        format!("https://{}:{}/", self.host, self.address.port)
    }

    /// Whether `host` is a name that has to resolve to the address (through DNS or
    /// /etc/hosts), rather than `localhost` or an IP.
    pub fn needs_name_resolution(&self) -> bool {
        self.host != "localhost" && self.host.parse::<IpAddr>().is_err()
    }
}

/// A running platform. Dropping it stops every service.
pub struct Deployment {
    pub platform: String,
    pub services: Vec<DeployedService>,
    running: Vec<Running>,
}

impl Deployment {
    pub fn stop(self) {
        self.running.into_iter().for_each(Running::stop);
    }
}

/// A DNS label: lowercase letters, digits and inner hyphens.
fn dns_label(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 63
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !text.starts_with('-')
        && !text.ends_with('-')
}

/// Deploy `project`. Limits are checked before anything is allocated, so a platform that
/// doesn't fit takes nothing.
pub async fn deploy(project: &Project, certificates: &Certificates<'_>) -> Result<Deployment> {
    project::check_limits(project)?;
    let platform = &project.platform;

    let providers: HashMap<&str, FakeProvider> = project
        .providers
        .iter()
        .map(|spec| match spec.kind {
            ProviderKind::Fake => (
                spec.name.as_str(),
                FakeProvider::new(&spec.name, spec.regions.clone()),
            ),
        })
        .collect();

    // Allocate first, so a platform that can't be placed fails before any certificate work.
    let mut services = Vec::new();
    for service in &platform.services {
        let spec = project.provider(&service.provider).ok_or_else(|| {
            service
                .origin
                .error(format!("no provider named `{}`", service.provider))
        })?;
        let provider = &providers[spec.name.as_str()];
        let machine = provider.allocate_machine(&service.region).await?;
        let address = provider.allocate_address(&service.region).await?;
        let host = match &spec.domain {
            Some(domain) => {
                for label in [&service.name, &platform.name] {
                    if !dns_label(label) {
                        return Err(service.origin.error(format!(
                            "`{label}` can't be part of a domain name; use lowercase letters, digits and `-`"
                        ))
                        .into());
                    }
                }
                format!("{}.{}.{domain}", service.name, platform.name)
            }
            None if address.ip == IpAddr::V4(Ipv4Addr::LOCALHOST) => "localhost".to_owned(),
            None => address.ip.to_string(),
        };
        services.push(DeployedService {
            name: service.name.clone(),
            host,
            machine,
            address,
        });
    }

    // One certificate per domain (a wildcard for the platform), and one from the development
    // root covering every address without a domain.
    let mut identities: HashMap<String, Identity> = HashMap::new();
    let local_ips: Vec<IpAddr> = platform
        .services
        .iter()
        .zip(&services)
        .filter(|(spec, _)| {
            project
                .provider(&spec.provider)
                .is_some_and(|p| p.domain.is_none())
        })
        .map(|(_, deployed)| deployed.address.ip)
        .collect();
    let local = if local_ips.is_empty() {
        None
    } else {
        Some(certificates.dev_ca.issue_local(&local_ips)?)
    };

    let mut running = Vec::new();
    for (spec, deployed) in platform.services.iter().zip(&services) {
        let provider_spec = project
            .provider(&spec.provider)
            .ok_or("provider disappeared")?;
        let identity = match &provider_spec.domain {
            None => local.clone().ok_or("no development certificate")?,
            Some(domain) => {
                let name = format!("*.{}.{domain}", platform.name);
                if let Some(identity) = identities.get(&name) {
                    identity.clone()
                } else {
                    let acme = certificates.acme.ok_or_else(|| {
                        provider_spec.origin.error(format!(
                            "provider `{}` has `domain {domain}`, which needs Let's Encrypt settings; \
                             set CF_Token, CF_Zone_ID and LE_EMAIL in .env.local",
                            provider_spec.name
                        ))
                    })?;
                    let identity = acme.certificate(&name).await?;
                    identities.insert(name, identity.clone());
                    identity
                }
            }
        };
        let workload = http_service(spec.name.clone(), Arc::new(spec.handler.clone()), identity);
        let provider = &providers[provider_spec.name.as_str()];
        running.push(
            provider
                .run(&deployed.machine, &deployed.address, workload)
                .await?,
        );
    }

    Ok(Deployment {
        platform: platform.name.clone(),
        services,
        running,
    })
}
