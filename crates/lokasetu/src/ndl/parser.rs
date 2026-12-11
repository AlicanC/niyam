use std::path::Path;

use super::{
    Diagnostic, Expr, File, HttpHandler, Import, Item, Limit, Name, Platform, Provider,
    QualifiedName, Region, Service, Span, Statement,
    lexer::{Spanned, Token, lex},
};

/// Parse one NDL file. Imports are recorded, not followed; see [`super::load`].
pub fn parse(file: &Path, source: &str) -> Result<File, Diagnostic> {
    let mut parser = Parser {
        file,
        tokens: lex(file, source)?,
        pos: 0,
    };
    let mut items = Vec::new();
    while parser.peek().token != Token::Eof {
        items.push(parser.item()?);
    }
    Ok(File {
        path: file.to_owned(),
        items,
    })
}

struct Parser<'a> {
    file: &'a Path,
    tokens: Vec<Spanned>,
    pos: usize,
}

type Parsed<T> = Result<T, Diagnostic>;

impl Parser<'_> {
    fn peek(&self) -> &Spanned {
        &self.tokens[self.pos]
    }

    /// The next token. Never moves past `Eof`, which the lexer always appends.
    fn next(&mut self) -> Spanned {
        let token = self.tokens[self.pos].clone();
        if token.token != Token::Eof {
            self.pos += 1;
        }
        token
    }

    fn error(&self, span: Span, message: impl Into<String>) -> Diagnostic {
        Diagnostic::at(self.file, span, message)
    }

    fn unexpected(&self, found: &Spanned, expected: &str) -> Diagnostic {
        self.error(
            found.span,
            format!("expected {expected}, found {}", found.token),
        )
    }

    fn expect(&mut self, expected: &Token) -> Parsed<Span> {
        let found = self.next();
        if &found.token == expected {
            Ok(found.span)
        } else {
            Err(self.unexpected(&found, &expected.to_string()))
        }
    }

    /// Consume `token` if it is next.
    fn eat(&mut self, token: &Token) -> bool {
        let matches = &self.peek().token == token;
        if matches {
            self.next();
        }
        matches
    }

    fn name(&mut self, what: &str) -> Parsed<Name> {
        let found = self.next();
        match found.token {
            Token::Ident(text) => Ok(Name {
                text,
                span: found.span,
            }),
            _ => Err(self.unexpected(&found, what)),
        }
    }

    fn keyword(&mut self, expected: &str) -> Parsed<Name> {
        let found = self.next();
        match found.token {
            Token::Ident(text) => Ok(Name {
                text,
                span: found.span,
            }),
            _ => Err(self.unexpected(&found, expected)),
        }
    }

    fn item(&mut self) -> Parsed<Item> {
        let keyword = self.keyword("`import`, `provider` or `platform`")?;
        match keyword.text.as_str() {
            "import" => self.import(keyword.span).map(Item::Import),
            "provider" => self.provider().map(Item::Provider),
            "platform" => self.platform().map(Item::Platform),
            other => Err(self.error(
                keyword.span,
                format!("expected `import`, `provider` or `platform`, found `{other}`"),
            )),
        }
    }

    /// `import "path"` or a bare path on the same line: `import resources.ndl`.
    fn import(&mut self, span: Span) -> Parsed<Import> {
        let first = self.next();
        if let Token::Str(path) = first.token {
            return Ok(Import { path, span });
        }
        let Some(text) = first
            .token
            .path_text()
            .filter(|_| first.span.line == span.line)
        else {
            return Err(self.unexpected(&first, "a file to import"));
        };
        let mut path = text.to_owned();
        while self.peek().span.line == span.line {
            let Some(text) = self.peek().token.path_text().map(str::to_owned) else {
                break;
            };
            path.push_str(&text);
            self.next();
        }
        Ok(Import { path, span })
    }

    fn provider(&mut self) -> Parsed<Provider> {
        let name = self.name("a provider name")?;
        self.expect(&Token::Colon)?;
        let kind = self.name("a provider kind, such as `fake`")?;
        self.expect(&Token::LBrace)?;
        let (mut regions, mut limits, mut domain) = (Vec::new(), Vec::new(), None);
        while !self.eat(&Token::RBrace) {
            let keyword = self.keyword("`region`, `domain`, `limit` or `}`")?;
            match keyword.text.as_str() {
                "region" => regions.push(self.region()?),
                "domain" if domain.is_some() => {
                    return Err(self.error(keyword.span, "this provider already has a domain"));
                }
                "domain" => {
                    domain = Some(self.qualified_name("a domain, such as `dev.example.com`")?)
                }
                "limit" => {
                    let resource = self.name("a resource, such as `machine`")?;
                    let found = self.next();
                    let Token::Int(count) = found.token else {
                        return Err(self.unexpected(&found, "a number"));
                    };
                    limits.push(Limit {
                        resource,
                        count,
                        span: keyword.span,
                    });
                }
                other => {
                    return Err(self.error(
                        keyword.span,
                        format!("expected `region`, `domain`, `limit` or `}}`, found `{other}`"),
                    ));
                }
            }
        }
        Ok(Provider {
            name,
            kind,
            regions,
            limits,
            domain,
        })
    }

    /// `NAME { zones [a, b, c]  addresses "127.0.1.0/24" }`; `addresses` is optional.
    fn region(&mut self) -> Parsed<Region> {
        let name = self.name("a region name")?;
        self.expect(&Token::LBrace)?;
        let (mut zones, mut addresses) = (None, None);
        while !self.eat(&Token::RBrace) {
            let keyword = self.keyword("`zones`, `addresses` or `}`")?;
            match keyword.text.as_str() {
                "zones" if zones.is_some() => {
                    return Err(self.error(keyword.span, "this region already lists its zones"));
                }
                "zones" => zones = Some(self.zones()?),
                "addresses" if addresses.is_some() => {
                    return Err(self.error(keyword.span, "this region already has addresses"));
                }
                "addresses" => {
                    let found = self.next();
                    let Token::Str(range) = found.token else {
                        return Err(
                            self.unexpected(&found, "an address range, such as \"127.0.1.0/24\"")
                        );
                    };
                    addresses = Some((range, found.span));
                }
                other => {
                    return Err(self.error(
                        keyword.span,
                        format!("expected `zones`, `addresses` or `}}`, found `{other}`"),
                    ));
                }
            }
        }
        let Some(zones) = zones else {
            return Err(self.error(
                name.span,
                format!("region `{}` needs `zones [...]`", name.text),
            ));
        };
        Ok(Region {
            name,
            zones,
            addresses,
        })
    }

    /// `[a, b, c]`
    fn zones(&mut self) -> Parsed<Vec<Name>> {
        self.expect(&Token::LBracket)?;
        let mut zones = Vec::new();
        while !self.eat(&Token::RBracket) {
            zones.push(self.name("a zone name")?);
            if !self.eat(&Token::Comma) {
                self.expect(&Token::RBracket)?;
                break;
            }
        }
        Ok(zones)
    }

    fn platform(&mut self) -> Parsed<Platform> {
        let name = self.name("a platform name")?;
        self.expect(&Token::LBrace)?;
        let mut services = Vec::new();
        while !self.eat(&Token::RBrace) {
            let keyword = self.keyword("`service` or `}`")?;
            if keyword.text != "service" {
                return Err(self.error(
                    keyword.span,
                    format!("expected `service` or `}}`, found `{}`", keyword.text),
                ));
            }
            services.push(self.service()?);
        }
        Ok(Platform { name, services })
    }

    fn service(&mut self) -> Parsed<Service> {
        let name = self.name("a service name")?;
        self.expect(&Token::LBrace)?;
        let (mut region, mut http) = (None, None);
        while !self.eat(&Token::RBrace) {
            let keyword = self.keyword("`region`, `http` or `}`")?;
            match keyword.text.as_str() {
                "region" if region.is_some() => {
                    return Err(self.error(keyword.span, "this service already has a region"));
                }
                "region" => {
                    region = Some(self.qualified_name("a region, such as `local.eu-north`")?)
                }
                "http" if http.is_some() => {
                    return Err(
                        self.error(keyword.span, "this service already has an http handler")
                    );
                }
                "http" => http = Some(self.http_handler(keyword.span)?),
                other => {
                    return Err(self.error(
                        keyword.span,
                        format!("expected `region`, `http` or `}}`, found `{other}`"),
                    ));
                }
            }
        }
        Ok(Service { name, region, http })
    }

    fn qualified_name(&mut self, what: &str) -> Parsed<QualifiedName> {
        let first = self.name(what)?;
        let span = first.span;
        let mut parts = vec![first];
        while self.eat(&Token::Dot) {
            parts.push(self.name(what)?);
        }
        Ok(QualifiedName { parts, span })
    }

    /// `NAME(PARAM) { STATEMENT* }`
    fn http_handler(&mut self, span: Span) -> Parsed<HttpHandler> {
        let name = self.name("a handler name")?;
        self.expect(&Token::LParen)?;
        let param = self.name("a parameter name for the request")?;
        self.expect(&Token::RParen)?;
        self.expect(&Token::LBrace)?;
        let mut body = Vec::new();
        while !self.eat(&Token::RBrace) {
            let name = self.name("a statement or `}`")?;
            self.expect(&Token::LParen)?;
            let mut args = Vec::new();
            while !self.eat(&Token::RParen) {
                args.push(self.expr()?);
                if !self.eat(&Token::Comma) {
                    self.expect(&Token::RParen)?;
                    break;
                }
            }
            body.push(Statement::Call { name, args });
        }
        Ok(HttpHandler {
            name,
            param,
            body,
            span,
        })
    }

    fn expr(&mut self) -> Parsed<Expr> {
        let found = self.next();
        match found.token {
            Token::Int(value) => Ok(Expr::Int(value, found.span)),
            Token::Str(text) => Ok(Expr::Str(text, found.span)),
            _ => Err(self.unexpected(&found, "a number or a string")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_ok(source: &str) -> File {
        parse(Path::new("t.ndl"), source).unwrap()
    }

    fn parse_err(source: &str) -> String {
        parse(Path::new("t.ndl"), source).unwrap_err().to_string()
    }

    #[test]
    fn parses_imports_providers_and_platforms() {
        let file = parse_ok(
            r#"
            import resources.ndl
            import "../shared/more.ndl"

            provider local: fake {
                region eu-north { zones [a, b, c] }
                region us-east { zones [a,] }
                limit machine 2
            }

            platform supernova {
                service hello {
                    region local.eu-north
                    http handle(request) { respond(200, "hi\n") }
                }
            }
            "#,
        );
        let [
            Item::Import(first),
            Item::Import(second),
            Item::Provider(provider),
            Item::Platform(platform),
        ] = file.items.as_slice()
        else {
            panic!("unexpected items: {:?}", file.items);
        };
        assert_eq!(first.path, "resources.ndl");
        assert_eq!(second.path, "../shared/more.ndl");
        assert_eq!(provider.kind.text, "fake");
        assert_eq!(provider.regions[0].zones.len(), 3);
        assert_eq!(provider.regions[1].zones.len(), 1);
        assert_eq!(
            (
                provider.limits[0].resource.text.as_str(),
                provider.limits[0].count
            ),
            ("machine", 2)
        );
        let service = &platform.services[0];
        let region: Vec<_> = service
            .region
            .as_ref()
            .unwrap()
            .parts
            .iter()
            .map(|p| p.text.as_str())
            .collect();
        assert_eq!(region, ["local", "eu-north"]);
        let Statement::Call { name, args } = &service.http.as_ref().unwrap().body[0];
        assert_eq!(name.text, "respond");
        assert!(matches!(&args[..], [Expr::Int(200, _), Expr::Str(body, _)] if body == "hi\n"));
    }

    #[test]
    fn parses_address_ranges_and_domains() {
        let file = parse_ok(
            r#"provider local: fake {
                region eu-north {
                    zones [a]
                    addresses "127.0.1.0/24"
                }
                domain dev.example.com
            }"#,
        );
        let Item::Provider(provider) = &file.items[0] else {
            panic!()
        };
        assert_eq!(
            provider.regions[0].addresses.as_ref().unwrap().0,
            "127.0.1.0/24"
        );
        let domain: Vec<_> = provider
            .domain
            .as_ref()
            .unwrap()
            .parts
            .iter()
            .map(|p| p.text.as_str())
            .collect();
        assert_eq!(domain, ["dev", "example", "com"]);
        assert_eq!(
            parse_err("provider p: fake { region r { addresses \"x\" } }"),
            "t.ndl:1:27: region `r` needs `zones [...]`"
        );
    }

    #[test]
    fn bare_import_paths_stop_at_the_end_of_the_line() {
        let file = parse_ok("import a.ndl\nplatform p {}");
        assert!(matches!(&file.items[0], Item::Import(import) if import.path == "a.ndl"));
        assert_eq!(file.items.len(), 2);
    }

    #[test]
    fn reports_where_and_what_was_expected() {
        assert_eq!(
            parse_err("platfrom p {}"),
            "t.ndl:1:1: expected `import`, `provider` or `platform`, found `platfrom`"
        );
        assert_eq!(
            parse_err("provider local fake {}"),
            "t.ndl:1:16: expected `:`, found `fake`"
        );
        assert_eq!(
            parse_err("platform p { service s { region a region b } }"),
            "t.ndl:1:35: this service already has a region"
        );
        assert_eq!(
            parse_err("platform p {"),
            "t.ndl:1:13: expected `service` or `}`, found the end of the file"
        );
    }
}
