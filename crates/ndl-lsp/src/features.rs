//! Completion, hover, go to definition, document symbols and folding.

use std::path::Path;

use lsp_types::{
    Command, CompletionItem, CompletionItemKind, DocumentSymbol, Documentation, FoldingRange,
    FoldingRangeKind, Hover, HoverContents, InsertTextFormat, Location, MarkupContent, MarkupKind,
    Position, Range, SymbolKind, Uri,
};

use crate::{
    outline::{Block, Ident, Outline, Provider, context, outline},
    syntax::{Kind, LineIndex, Token, lex},
    workspace::{Project, Workspace, path_to_uri},
};

/// A statement keyword: where it goes, what it inserts and what it means.
struct Keyword {
    block: Block,
    name: &'static str,
    snippet: &'static str,
    doc: &'static str,
}

const KEYWORDS: &[Keyword] = &[
    Keyword {
        block: Block::Top,
        name: "import",
        snippet: "import ${1:resources.ndl}",
        doc: "`import PATH` — also load another NDL file, relative to this one. \
              The path may be bare (`import resources.ndl`) or quoted.",
    },
    Keyword {
        block: Block::Top,
        name: "provider",
        snippet: "provider ${1:name}: ${2:fake} {\n\t$0\n}",
        doc: "`provider NAME: KIND { … }` — where resources come from: its regions, \
              an optional domain, and a `limit` for each resource it may hand out.",
    },
    Keyword {
        block: Block::Top,
        name: "platform",
        snippet: "platform ${1:name} {\n\t$0\n}",
        doc: "`platform NAME { … }` — the services a project runs. A project declares one platform.",
    },
    Keyword {
        block: Block::Provider,
        name: "region",
        snippet: "region ${1:name} {\n\tzones [${2:a}]\n}",
        doc: "`region NAME { zones […]  addresses \"…\" }` — a region of this provider, with its \
              zones and, optionally, the address range it hands out.",
    },
    Keyword {
        block: Block::Provider,
        name: "domain",
        snippet: "domain ${1:dev.example.com}",
        doc: "`domain NAME` — services are named `SERVICE.PLATFORM.NAME` and get a Let's Encrypt \
              certificate for it.",
    },
    Keyword {
        block: Block::Provider,
        name: "limit",
        snippet: "limit ${1|machine,address|} ${2:1}",
        doc: "`limit RESOURCE COUNT` — take at most COUNT of RESOURCE (`machine` or `address`) \
              from this provider. A resource without a limit can't be allocated.",
    },
    Keyword {
        block: Block::Region,
        name: "zones",
        snippet: "zones [${1:a, b, c}]",
        doc: "`zones [A, B, …]` — the region's zones. Every region needs them.",
    },
    Keyword {
        block: Block::Region,
        name: "addresses",
        snippet: "addresses \"${1:127.0.1.0/24}\"",
        doc: "`addresses \"RANGE\"` — the IPv4 range this region hands addresses out from.",
    },
    Keyword {
        block: Block::Platform,
        name: "service",
        snippet: "service ${1:name} {\n\tregion $2\n\t$0\n}",
        doc: "`service NAME { … }` — something the platform runs: where (`region`) and what \
              it does (`http`).",
    },
    Keyword {
        block: Block::Service,
        name: "region",
        snippet: "region $1",
        doc: "`region PROVIDER.REGION` — where the service runs. It takes one machine and one \
              address from that region.",
    },
    Keyword {
        block: Block::Service,
        name: "http",
        snippet: "http ${1:handle}(${2:request}) {\n\trespond(${3:200}, \"${4:hello world\\\\n}\")\n}",
        doc: "`http NAME(REQUEST) { … }` — handle HTTP requests (over HTTP/3 and HTTPS).",
    },
    Keyword {
        block: Block::Http,
        name: "respond",
        snippet: "respond(${1:200}, \"$2\")",
        doc: "`respond(STATUS, BODY)` — answer with a status code and a body.",
    },
];

/// Provider kinds Lokasetu knows.
const PROVIDER_KINDS: &[(&str, &str)] = &[(
    "fake",
    "Everything on this machine, with made-up regions and zones.",
)];

/// Resources a provider can hand out.
const RESOURCES: &[(&str, &str)] = &[
    ("machine", "Somewhere services can run."),
    ("address", "Somewhere clients can reach: a host and port."),
];

fn markdown(value: String) -> MarkupContent {
    MarkupContent {
        kind: MarkupKind::Markdown,
        value,
    }
}

fn project_for(workspace: &Workspace, uri: &Uri, text: &str) -> Project {
    match workspace.path(uri) {
        Some(path) => workspace.project(&path),
        None => Project::single(Default::default(), text.to_owned()),
    }
}

fn providers(project: &Project) -> impl Iterator<Item = (&Path, &str, &Provider)> {
    project.files.iter().flat_map(|file| {
        file.outline
            .providers
            .iter()
            .map(|p| (file.path.as_path(), file.text.as_str(), p))
    })
}

fn describe_region(provider: &Provider, region: &crate::outline::Region) -> String {
    let mut text = format!("**region** `{}.{}`", provider.name.text, region.name.text);
    if let Some(kind) = &provider.kind {
        text.push_str(&format!(" — provider kind `{}`", kind.text));
    }
    text.push_str(&format!("\n\nzones: {}", region.zones.join(", ")));
    if let Some(addresses) = &region.addresses {
        text.push_str(&format!("\n\naddresses: `{addresses}`"));
    }
    text
}

fn describe_provider(provider: &Provider) -> String {
    let mut text = format!("**provider** `{}`", provider.name.text);
    if let Some(kind) = &provider.kind {
        text.push_str(&format!(": `{}`", kind.text));
    }
    let regions: Vec<_> = provider
        .regions
        .iter()
        .map(|r| r.name.text.as_str())
        .collect();
    text.push_str(&format!("\n\nregions: {}", regions.join(", ")));
    if let Some(domain) = &provider.domain {
        text.push_str(&format!("\n\ndomain: `{}`", domain.text));
    }
    for (resource, count) in &provider.limits {
        text.push_str(&format!("\n\nlimit: {count} {}", resource.text));
    }
    text
}

pub fn completion(workspace: &Workspace, uri: &Uri, position: Position) -> Vec<CompletionItem> {
    let Some(text) = workspace.document(uri) else {
        return Vec::new();
    };
    let tokens = lex(text);
    let offset = LineIndex::new(text).offset(position);
    let context = context(text, &tokens, offset);
    let words: Vec<&str> = context.statement.iter().map(|t| t.text(text)).collect();
    let simple = |label: &str, kind, detail: &str| CompletionItem {
        label: label.to_owned(),
        kind: Some(kind),
        detail: Some(detail.to_owned()),
        ..CompletionItem::default()
    };
    match (context.block, words.as_slice()) {
        (block, []) => KEYWORDS
            .iter()
            .filter(|k| k.block == block)
            .map(|k| CompletionItem {
                label: k.name.to_owned(),
                kind: Some(if k.block == Block::Http {
                    CompletionItemKind::FUNCTION
                } else {
                    CompletionItemKind::KEYWORD
                }),
                documentation: Some(Documentation::MarkupContent(markdown(k.doc.to_owned()))),
                insert_text: Some(k.snippet.to_owned()),
                insert_text_format: Some(InsertTextFormat::SNIPPET),
                // Choosing `region` in a service goes straight on to the regions.
                command: (k.block == Block::Service && k.name == "region").then(|| Command {
                    title: "Suggest".into(),
                    command: "editor.action.triggerSuggest".into(),
                    arguments: None,
                }),
                ..CompletionItem::default()
            })
            .collect(),
        (Block::Top, ["import"]) => import_candidates(workspace, uri),
        (Block::Top, ["provider", _, ":"]) => PROVIDER_KINDS
            .iter()
            .map(|(name, doc)| simple(name, CompletionItemKind::ENUM_MEMBER, doc))
            .collect(),
        (Block::Provider, ["limit"]) => RESOURCES
            .iter()
            .map(|(name, doc)| simple(name, CompletionItemKind::ENUM_MEMBER, doc))
            .collect(),
        (Block::Service, ["region"]) => {
            let project = project_for(workspace, uri, text);
            providers(&project)
                .flat_map(|(_, _, provider)| {
                    provider.regions.iter().map(move |region| CompletionItem {
                        label: format!("{}.{}", provider.name.text, region.name.text),
                        kind: Some(CompletionItemKind::VALUE),
                        detail: Some(format!("zones {}", region.zones.join(", "))),
                        documentation: Some(Documentation::MarkupContent(markdown(
                            describe_region(provider, region),
                        ))),
                        ..CompletionItem::default()
                    })
                })
                .collect()
        }
        (Block::Service, ["region", provider, "."]) => {
            let project = project_for(workspace, uri, text);
            providers(&project)
                .filter(|(_, _, p)| p.name.text == *provider)
                .flat_map(|(_, _, provider)| {
                    provider.regions.iter().map(move |region| CompletionItem {
                        label: region.name.text.clone(),
                        kind: Some(CompletionItemKind::VALUE),
                        detail: Some(format!("zones {}", region.zones.join(", "))),
                        documentation: Some(Documentation::MarkupContent(markdown(
                            describe_region(provider, region),
                        ))),
                        ..CompletionItem::default()
                    })
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

/// `.ndl` files near this one, relative to it.
fn import_candidates(workspace: &Workspace, uri: &Uri) -> Vec<CompletionItem> {
    let Some(path) = workspace.path(uri) else {
        return Vec::new();
    };
    let Some(dir) = path.parent() else {
        return Vec::new();
    };
    let mut found = Vec::new();
    collect_ndl(dir, dir, 2, &mut found);
    found.sort();
    found
        .into_iter()
        .filter(|candidate| dir.join(candidate) != path)
        .map(|candidate| CompletionItem {
            label: candidate,
            kind: Some(CompletionItemKind::FILE),
            ..CompletionItem::default()
        })
        .collect()
}

fn collect_ndl(base: &Path, dir: &Path, depth: u32, found: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        if path.is_dir() {
            if depth > 0 && name != "node_modules" && name != "target" {
                collect_ndl(base, &path, depth - 1, found);
            }
        } else if path.extension().is_some_and(|e| e == "ndl")
            && let Ok(relative) = path.strip_prefix(base)
        {
            found.push(relative.to_string_lossy().replace('\\', "/"));
        }
    }
}

fn token_at(tokens: &[Token], offset: usize) -> Option<(usize, Token)> {
    // Prefer the token the cursor is in, then the one it just left.
    tokens
        .iter()
        .position(|t| t.start <= offset && offset < t.end)
        .or_else(|| tokens.iter().position(|t| t.end == offset))
        .map(|i| (i, tokens[i]))
}

fn within(ident: &Ident, offset: usize) -> bool {
    ident.start <= offset && offset <= ident.end
}

pub fn hover(workspace: &Workspace, uri: &Uri, position: Position) -> Option<Hover> {
    let text = workspace.document(uri)?;
    let tokens = lex(text);
    let index = LineIndex::new(text);
    let offset = index.offset(position);
    let (_, token) = token_at(&tokens, offset).filter(|(_, t)| t.kind == Kind::Ident)?;
    let range = Some(index.range(token.start, token.end));
    let found = |value: String| Hover {
        contents: HoverContents::Markup(markdown(value)),
        range,
    };

    // A statement keyword.
    let context = context(text, &tokens, token.start);
    if context.statement.is_empty() {
        let word = token.text(text);
        if let Some(keyword) = KEYWORDS
            .iter()
            .find(|k| k.block == context.block && k.name == word)
        {
            return Some(found(keyword.doc.to_owned()));
        }
    }

    let project = project_for(workspace, uri, text);
    let here = outline(text, &tokens);
    let (provider, region) = reference_at(&here, offset)?;
    let (_, _, provider) = providers(&project).find(|(_, _, p)| p.name.text == provider)?;
    match region.and_then(|r| provider.regions.iter().find(|x| x.name.text == r)) {
        Some(region) => Some(found(describe_region(provider, region))),
        None => Some(found(describe_provider(provider))),
    }
}

/// The provider (and region) named at `offset`, by a service's `region` or a declaration.
fn reference_at(outline: &Outline, offset: usize) -> Option<(String, Option<String>)> {
    for service in outline.platforms.iter().flat_map(|p| &p.services) {
        match service.region.as_slice() {
            [provider, ..] if within(provider, offset) => {
                return Some((provider.text.clone(), None));
            }
            [provider, region, ..] if within(region, offset) => {
                return Some((provider.text.clone(), Some(region.text.clone())));
            }
            _ => {}
        }
    }
    for provider in &outline.providers {
        if within(&provider.name, offset) {
            return Some((provider.name.text.clone(), None));
        }
        if let Some(region) = provider.regions.iter().find(|r| within(&r.name, offset)) {
            return Some((provider.name.text.clone(), Some(region.name.text.clone())));
        }
    }
    None
}

pub fn definition(workspace: &Workspace, uri: &Uri, position: Position) -> Option<Location> {
    let text = workspace.document(uri)?;
    let tokens = lex(text);
    let offset = LineIndex::new(text).offset(position);
    let here = outline(text, &tokens);

    if let Some(import) = here
        .imports
        .iter()
        .find(|i| i.start <= offset && offset <= i.end)
    {
        let dir = workspace.path(uri)?.parent()?.to_owned();
        let target = dir.join(&import.path).canonicalize().ok()?;
        return Some(Location::new(path_to_uri(&target), Range::default()));
    }

    let (provider, region) = reference_at(&here, offset)?;
    let project = project_for(workspace, uri, text);
    let (path, source, provider) = providers(&project).find(|(_, _, p)| p.name.text == provider)?;
    let name = match region {
        Some(region) => {
            &provider
                .regions
                .iter()
                .find(|r| r.name.text == region)?
                .name
        }
        None => &provider.name,
    };
    let target = if path.as_os_str().is_empty() {
        uri.clone()
    } else {
        workspace.uri(path)
    };
    Some(Location::new(
        target,
        LineIndex::new(source).range(name.start, name.end),
    ))
}

#[allow(deprecated)] // `DocumentSymbol::deprecated` must still be given.
fn symbol(
    index: &LineIndex<'_>,
    name: &Ident,
    detail: Option<String>,
    kind: SymbolKind,
    (start, end): (usize, usize),
    children: Vec<DocumentSymbol>,
) -> DocumentSymbol {
    DocumentSymbol {
        name: name.text.clone(),
        detail,
        kind,
        tags: None,
        deprecated: None,
        range: index.range(start, end),
        selection_range: index.range(name.start, name.end),
        children: Some(children),
    }
}

pub fn symbols(text: &str) -> Vec<DocumentSymbol> {
    let outline = outline(text, &lex(text));
    let index = LineIndex::new(text);
    let mut symbols = Vec::new();
    for provider in &outline.providers {
        let regions = provider
            .regions
            .iter()
            .map(|r| {
                let detail = Some(format!("zones {}", r.zones.join(", ")));
                symbol(
                    &index,
                    &r.name,
                    detail,
                    SymbolKind::OBJECT,
                    (r.start, r.end),
                    vec![],
                )
            })
            .collect();
        let detail = provider.kind.as_ref().map(|k| k.text.clone());
        let range = (provider.start, provider.end);
        symbols.push(symbol(
            &index,
            &provider.name,
            detail,
            SymbolKind::NAMESPACE,
            range,
            regions,
        ));
    }
    for platform in &outline.platforms {
        let services = platform
            .services
            .iter()
            .map(|s| {
                let detail = (!s.region.is_empty()).then(|| {
                    let parts: Vec<_> = s.region.iter().map(|p| p.text.as_str()).collect();
                    parts.join(".")
                });
                let handler = s
                    .handler
                    .iter()
                    .map(|h| {
                        let range = (h.start, h.end);
                        symbol(
                            &index,
                            h,
                            Some("http".into()),
                            SymbolKind::FUNCTION,
                            range,
                            vec![],
                        )
                    })
                    .collect();
                symbol(
                    &index,
                    &s.name,
                    detail,
                    SymbolKind::CLASS,
                    (s.start, s.end),
                    handler,
                )
            })
            .collect();
        let range = (platform.start, platform.end);
        symbols.push(symbol(
            &index,
            &platform.name,
            None,
            SymbolKind::MODULE,
            range,
            services,
        ));
    }
    symbols
}

pub fn folding(text: &str) -> Vec<FoldingRange> {
    let outline = outline(text, &lex(text));
    let index = LineIndex::new(text);
    let mut ranges = Vec::new();
    for &(open, close) in &outline.blocks {
        let start = index.position(open).line;
        // Keep the line with the closing brace visible.
        let end = index.position(close).line.saturating_sub(1);
        if end > start {
            ranges.push(FoldingRange {
                start_line: start,
                end_line: end,
                ..FoldingRange::default()
            });
        }
    }
    for &(start, end) in &outline.comment_runs {
        ranges.push(FoldingRange {
            start_line: index.position(start).line,
            end_line: index.position(end).line,
            kind: Some(FoldingRangeKind::Comment),
            ..FoldingRange::default()
        });
    }
    ranges.sort_by_key(|r| (r.start_line, r.end_line));
    ranges
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = "provider local: fake {\n    region eu-north {\n        zones [a, b]\n    }\n}\n\nplatform p {\n    service s {\n        region local.eu-north\n    }\n}\n";

    fn workspace(text: &str) -> (Workspace, Uri) {
        let mut workspace = Workspace::default();
        let uri: Uri = "untitled:test.ndl".parse().unwrap();
        workspace.open(uri.clone(), text.to_owned());
        (workspace, uri)
    }

    fn labels(text: &str) -> Vec<String> {
        let offset = text.find('|').unwrap();
        let text = text.replace('|', "");
        let position = LineIndex::new(&text).position(offset);
        let (workspace, uri) = workspace(&text);
        completion(&workspace, &uri, position)
            .into_iter()
            .map(|item| item.label)
            .collect()
    }

    #[test]
    fn completes_keywords_for_the_block() {
        assert_eq!(labels("|"), ["import", "provider", "platform"]);
        assert_eq!(
            labels("provider p: fake {\n    |\n}"),
            ["region", "domain", "limit"]
        );
        assert_eq!(
            labels("platform p {\n    service s {\n        h|"),
            ["region", "http"]
        );
        assert_eq!(
            labels("provider p: fake {\n    limit |"),
            ["machine", "address"]
        );
        assert_eq!(labels("provider p: |"), ["fake"]);
    }

    #[test]
    fn completes_regions() {
        let text = SOURCE.replace("region local.eu-north", "region |");
        assert_eq!(labels(&text), ["local.eu-north"]);
        let text = SOURCE.replace("region local.eu-north", "region local.|");
        assert_eq!(labels(&text), ["eu-north"]);
    }

    #[test]
    fn hovers_and_jumps_to_regions() {
        let (workspace, uri) = workspace(SOURCE);
        let index = LineIndex::new(SOURCE);
        let at = index.position(SOURCE.find("eu-north\n    }").unwrap() + 2);
        let found = hover(&workspace, &uri, at).unwrap();
        let HoverContents::Markup(content) = found.contents else {
            panic!()
        };
        assert!(content.value.contains("zones: a, b"), "{}", content.value);
        let location = definition(&workspace, &uri, at).unwrap();
        assert_eq!(location.range.start, Position::new(1, 11));
        let keyword = hover(&workspace, &uri, Position::new(0, 2)).unwrap();
        let HoverContents::Markup(content) = keyword.contents else {
            panic!()
        };
        assert!(content.value.starts_with("`provider NAME: KIND"));
    }

    #[test]
    fn outlines_and_folds() {
        let symbols = symbols(SOURCE);
        let names: Vec<_> = symbols.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["local", "p"]);
        assert_eq!(symbols[0].children.as_ref().unwrap()[0].name, "eu-north");
        let folds: Vec<_> = folding(SOURCE)
            .iter()
            .map(|r| (r.start_line, r.end_line))
            .collect();
        assert_eq!(folds, [(0, 3), (1, 2), (6, 9), (7, 8)]);
    }
}
