//! What a file declares, read from tokens without the real parser, so it works on files that
//! don't parse yet: providers and their regions, platforms and their services, imports, and
//! where each block opens and closes. It also tells completion where the cursor is.
//!
//! Statements are told apart the way people write them: one per line, or after `{` and `}`.

use crate::syntax::{Kind, Token};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Block {
    Top,
    Provider,
    Region,
    Platform,
    Service,
    Http,
    /// A block NDL doesn't have, such as one after a misspelled keyword.
    Unknown,
}

/// A name and its byte range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ident {
    pub text: String,
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Default)]
pub struct Outline {
    pub imports: Vec<Import>,
    pub providers: Vec<Provider>,
    pub platforms: Vec<Platform>,
    /// Every `{ … }`, as the byte offsets of the braces; unclosed blocks run to the end.
    pub blocks: Vec<(usize, usize)>,
    /// Runs of two or more comment lines, as byte ranges.
    pub comment_runs: Vec<(usize, usize)>,
}

#[derive(Debug)]
pub struct Import {
    pub path: String,
    pub start: usize,
    pub end: usize,
}

#[derive(Debug)]
pub struct Provider {
    pub name: Ident,
    pub kind: Option<Ident>,
    pub start: usize,
    pub end: usize,
    pub regions: Vec<Region>,
    pub domain: Option<Ident>,
    pub limits: Vec<(Ident, u64)>,
}

#[derive(Debug)]
pub struct Region {
    pub name: Ident,
    pub start: usize,
    pub end: usize,
    pub zones: Vec<String>,
    pub addresses: Option<String>,
}

#[derive(Debug)]
pub struct Platform {
    pub name: Ident,
    pub start: usize,
    pub end: usize,
    pub services: Vec<Service>,
}

#[derive(Debug)]
pub struct Service {
    pub name: Ident,
    pub start: usize,
    pub end: usize,
    /// `region PROVIDER.REGION`, one name per part.
    pub region: Vec<Ident>,
    pub handler: Option<Ident>,
}

/// Where the cursor is, for completion.
#[derive(Debug)]
pub struct Context {
    pub block: Block,
    /// The statement's tokens before the cursor, without comments or the word being typed.
    pub statement: Vec<Token>,
}

#[derive(Clone, Copy)]
enum Decl {
    None,
    Provider(usize),
    Region(usize, usize),
    Platform(usize),
    Service(usize, usize),
}

struct Frame {
    block: Block,
    decl: Decl,
    open: usize,
}

struct Walker<'a> {
    source: &'a str,
    outline: Outline,
    stack: Vec<Frame>,
    statement: Vec<Token>,
    /// Open `(` and `[` in the current statement.
    nesting: usize,
}

pub fn outline(source: &str, tokens: &[Token]) -> Outline {
    let mut walker = Walker::new(source);
    for &token in tokens {
        walker.token(token);
    }
    walker.finish_statement();
    let end = source.len();
    while let Some(frame) = walker.stack.pop() {
        walker.close(frame, end);
    }
    walker.outline.comment_runs = comment_runs(tokens);
    walker.outline
}

/// The block and statement the cursor at `offset` is in.
pub fn context(source: &str, tokens: &[Token], offset: usize) -> Context {
    let mut walker = Walker::new(source);
    let mut last_end = 0;
    for &token in tokens {
        // A word that reaches the cursor is the one being typed.
        let typing = token.kind == Kind::Ident && token.start < offset && offset <= token.end;
        if token.start >= offset || typing {
            break;
        }
        if token.kind == Kind::Comment && offset <= token.end {
            // Inside a comment: nothing to complete.
            return Context {
                block: Block::Unknown,
                statement: Vec::new(),
            };
        }
        walker.token(token);
        last_end = token.end;
    }
    // A line break after the last token ends its statement.
    if walker.nesting == 0 && source[last_end..offset.min(source.len())].contains('\n') {
        walker.finish_statement();
    }
    Context {
        block: walker.stack.last().map_or(Block::Top, |frame| frame.block),
        statement: walker.statement,
    }
}

impl<'a> Walker<'a> {
    fn new(source: &'a str) -> Self {
        Self {
            source,
            outline: Outline::default(),
            stack: Vec::new(),
            statement: Vec::new(),
            nesting: 0,
        }
    }

    fn block(&self) -> Block {
        self.stack.last().map_or(Block::Top, |frame| frame.block)
    }

    fn token(&mut self, token: Token) {
        if token.is_trivia() {
            return;
        }
        if self.nesting == 0 && token.newlines_before > 0 {
            self.finish_statement();
        }
        match token.kind {
            Kind::LBrace => {
                let (block, decl) = self.open_block(token.start);
                self.stack.push(Frame {
                    block,
                    decl,
                    open: token.start,
                });
                self.statement.clear();
                self.nesting = 0;
            }
            Kind::RBrace => {
                self.finish_statement();
                if let Some(frame) = self.stack.pop() {
                    self.close(frame, token.end);
                }
            }
            kind => {
                match kind {
                    Kind::LParen | Kind::LBracket => self.nesting += 1,
                    Kind::RParen | Kind::RBracket => self.nesting = self.nesting.saturating_sub(1),
                    _ => {}
                }
                self.statement.push(token);
            }
        }
    }

    fn ident(&self, token: Option<&Token>) -> Option<Ident> {
        token.filter(|t| t.kind == Kind::Ident).map(|t| Ident {
            text: t.text(self.source).to_owned(),
            start: t.start,
            end: t.end,
        })
    }

    fn keyword(&self) -> Option<&'a str> {
        self.statement
            .first()
            .filter(|t| t.kind == Kind::Ident)
            .map(|t| t.text(self.source))
    }

    /// A `{` ends the statement before it: work out which block it opens.
    fn open_block(&mut self, start: usize) -> (Block, Decl) {
        let parent = self.stack.last().map(|frame| (frame.block, frame.decl));
        let keyword = self.keyword();
        let name = self.ident(self.statement.get(1));
        let (parent_block, parent_decl) = parent.unwrap_or((Block::Top, Decl::None));
        let Some(name) = name else {
            let block = match (parent_block, keyword) {
                (Block::Service, Some("http")) => Block::Http,
                _ => Block::Unknown,
            };
            return (block, Decl::None);
        };
        let outline = &mut self.outline;
        match (parent_block, keyword, parent_decl) {
            (Block::Top, Some("provider"), _) => {
                let kind = self
                    .statement
                    .iter()
                    .position(|t| t.kind == Kind::Colon)
                    .and_then(|i| self.statement.get(i + 1))
                    .filter(|t| t.kind == Kind::Ident)
                    .map(|t| Ident {
                        text: t.text(self.source).to_owned(),
                        start: t.start,
                        end: t.end,
                    });
                outline.providers.push(Provider {
                    start: self.statement[0].start,
                    end: start,
                    name,
                    kind,
                    regions: Vec::new(),
                    domain: None,
                    limits: Vec::new(),
                });
                (Block::Provider, Decl::Provider(outline.providers.len() - 1))
            }
            (Block::Top, Some("platform"), _) => {
                outline.platforms.push(Platform {
                    start: self.statement[0].start,
                    end: start,
                    name,
                    services: Vec::new(),
                });
                (Block::Platform, Decl::Platform(outline.platforms.len() - 1))
            }
            (Block::Provider, Some("region"), Decl::Provider(p)) => {
                let regions = &mut outline.providers[p].regions;
                regions.push(Region {
                    start: self.statement[0].start,
                    end: start,
                    name,
                    zones: Vec::new(),
                    addresses: None,
                });
                (Block::Region, Decl::Region(p, regions.len() - 1))
            }
            (Block::Platform, Some("service"), Decl::Platform(p)) => {
                let services = &mut outline.platforms[p].services;
                services.push(Service {
                    start: self.statement[0].start,
                    end: start,
                    name,
                    region: Vec::new(),
                    handler: None,
                });
                (Block::Service, Decl::Service(p, services.len() - 1))
            }
            (Block::Service, Some("http"), Decl::Service(p, s)) => {
                outline.platforms[p].services[s].handler = Some(name);
                (Block::Http, Decl::None)
            }
            _ => (Block::Unknown, Decl::None),
        }
    }

    fn close(&mut self, frame: Frame, end: usize) {
        self.outline.blocks.push((frame.open, end));
        let outline = &mut self.outline;
        match frame.decl {
            Decl::None => {}
            Decl::Provider(p) => outline.providers[p].end = end,
            Decl::Region(p, r) => outline.providers[p].regions[r].end = end,
            Decl::Platform(p) => outline.platforms[p].end = end,
            Decl::Service(p, s) => outline.platforms[p].services[s].end = end,
        }
    }

    /// Record what a statement without a block declares.
    fn finish_statement(&mut self) {
        let statement = std::mem::take(&mut self.statement);
        self.nesting = 0;
        let Some(first) = statement.first() else {
            return;
        };
        let keyword = first.text(self.source);
        let rest = &statement[1..];
        let decl = self.stack.last().map_or(Decl::None, |frame| frame.decl);
        match (self.block(), keyword, decl) {
            (Block::Top, "import", _) => {
                let path = match rest {
                    [t] if matches!(t.kind, Kind::Str { .. }) => unquote(t.text(self.source)),
                    _ => rest.iter().map(|t| t.text(self.source)).collect(),
                };
                let end = statement.last().map_or(first.end, |t| t.end);
                self.outline.imports.push(Import {
                    path,
                    start: rest.first().map_or(first.start, |t| t.start),
                    end,
                });
            }
            (Block::Provider, "domain", Decl::Provider(p)) => {
                if let (Some(head), Some(last)) = (rest.first(), rest.last()) {
                    self.outline.providers[p].domain = Some(Ident {
                        text: self.source[head.start..last.end].to_owned(),
                        start: head.start,
                        end: last.end,
                    });
                }
            }
            (Block::Provider, "limit", Decl::Provider(p)) => {
                if let (Some(resource), Some(count)) = (self.ident(rest.first()), rest.get(1))
                    && let Ok(count) = count.text(self.source).parse()
                {
                    self.outline.providers[p].limits.push((resource, count));
                }
            }
            (Block::Region, "zones", Decl::Region(p, r)) => {
                self.outline.providers[p].regions[r].zones = rest
                    .iter()
                    .filter(|t| t.kind == Kind::Ident)
                    .map(|t| t.text(self.source).to_owned())
                    .collect();
            }
            (Block::Region, "addresses", Decl::Region(p, r)) => {
                if let Some(t) = rest.first().filter(|t| matches!(t.kind, Kind::Str { .. })) {
                    self.outline.providers[p].regions[r].addresses =
                        Some(unquote(t.text(self.source)));
                }
            }
            (Block::Service, "region", Decl::Service(p, s)) => {
                self.outline.platforms[p].services[s].region = rest
                    .iter()
                    .filter(|t| t.kind == Kind::Ident)
                    .map(|t| Ident {
                        text: t.text(self.source).to_owned(),
                        start: t.start,
                        end: t.end,
                    })
                    .collect();
            }
            _ => {}
        }
    }
}

fn unquote(text: &str) -> String {
    let inner = text.strip_prefix('"').unwrap_or(text);
    let inner = inner.strip_suffix('"').unwrap_or(inner);
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

fn comment_runs(tokens: &[Token]) -> Vec<(usize, usize)> {
    let mut runs = Vec::new();
    // Start, end and number of lines of the run so far.
    let mut current: Option<(usize, usize, usize)> = None;
    let mut flush = |run: Option<(usize, usize, usize)>| {
        if let Some((start, end, _)) = run.filter(|run| run.2 > 1) {
            runs.push((start, end));
        }
    };
    for (i, token) in tokens.iter().enumerate() {
        let own_line = i == 0 || token.newlines_before > 0;
        if token.kind != Kind::Comment || !own_line {
            flush(current.take());
            continue;
        }
        match &mut current {
            Some((_, end, lines)) if token.newlines_before == 1 => {
                *end = token.end;
                *lines += 1;
            }
            _ => {
                flush(current.take());
                current = Some((token.start, token.end, 1));
            }
        }
    }
    flush(current);
    runs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax::lex;

    const SOURCE: &str = r#"import resources.ndl
import "../x.ndl"

// one
// two
provider local: fake {
    region eu-north {
        zones [a, b]
        addresses "127.0.1.0/24"
    }
    domain dev.example.com
    limit machine 2
}

platform supernova {
    service hello {
        region local.eu-north
        http handle(request) {
            respond(200, "hi")
        }
    }
}
"#;

    #[test]
    fn finds_declarations() {
        let outline = outline(SOURCE, &lex(SOURCE));
        let paths: Vec<_> = outline.imports.iter().map(|i| i.path.as_str()).collect();
        assert_eq!(paths, ["resources.ndl", "../x.ndl"]);
        let provider = &outline.providers[0];
        assert_eq!(provider.name.text, "local");
        assert_eq!(provider.kind.as_ref().unwrap().text, "fake");
        assert_eq!(provider.regions[0].zones, ["a", "b"]);
        assert_eq!(
            provider.regions[0].addresses.as_deref(),
            Some("127.0.1.0/24")
        );
        assert_eq!(provider.domain.as_ref().unwrap().text, "dev.example.com");
        assert_eq!(provider.limits[0].0.text, "machine");
        assert_eq!(&SOURCE[provider.end - 1..provider.end], "}");
        let service = &outline.platforms[0].services[0];
        let region: Vec<_> = service.region.iter().map(|i| i.text.as_str()).collect();
        assert_eq!(region, ["local", "eu-north"]);
        assert_eq!(service.handler.as_ref().unwrap().text, "handle");
        assert_eq!(outline.blocks.len(), 5);
        assert_eq!(outline.comment_runs.len(), 1);
    }

    fn context_at(source: &str) -> (Block, Vec<String>) {
        let offset = source.find('|').unwrap();
        let source = source.replace('|', "");
        let context = context(&source, &lex(&source), offset);
        let words = context
            .statement
            .iter()
            .map(|t| t.text(&source).to_owned())
            .collect();
        (context.block, words)
    }

    #[test]
    fn tells_where_the_cursor_is() {
        assert_eq!(context_at("pro|"), (Block::Top, vec![]));
        assert_eq!(
            context_at("provider p: fake {\n    limit machine 1\n    li|"),
            (Block::Provider, vec![])
        );
        assert_eq!(
            context_at("provider p: fake {\n    limit |"),
            (Block::Provider, vec!["limit".into()])
        );
        assert_eq!(
            context_at("provider p: fake {\n    limit machine 1\n    |\n}"),
            (Block::Provider, vec![])
        );
        assert_eq!(
            context_at("platform x { service s {\n region local.eu|"),
            (
                Block::Service,
                vec!["region".into(), "local".into(), ".".into()]
            )
        );
        assert_eq!(
            context_at("platform x { service s { http h(r) {\n |"),
            (Block::Http, vec![])
        );
        assert_eq!(context_at("// pro|"), (Block::Unknown, vec![]));
    }
}
