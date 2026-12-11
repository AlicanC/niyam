//! The NDL formatter. Its output doesn't depend on how a file was laid out beyond line breaks:
//!
//! - blocks open with ` {` and put each `}` on its own line; an empty block stays `{}`;
//! - four spaces per level of nesting;
//! - one space between words, none inside `(…)` and `[…]` or before `,` and `:`;
//! - trailing commas in lists are dropped, and lists are joined onto one line;
//! - line breaks between statements are kept, with at most one blank line, and none at the
//!   start or end of a block;
//! - comments stay where they are; one space separates a trailing comment from the code.
//!
//! Files that don't lex (an unterminated string, a stray character) are left alone.

use crate::syntax::{Kind, Token, lex};

const INDENT: &str = "    ";

/// The formatted file, or `None` if it can't be formatted safely.
pub fn format(source: &str) -> Option<String> {
    let tokens = lex(source);
    if tokens
        .iter()
        .any(|t| matches!(t.kind, Kind::Error | Kind::Str { terminated: false }))
    {
        return None;
    }
    let mut out = String::with_capacity(source.len());
    let mut depth = 0usize;
    // Open `(` and `[`.
    let mut nesting = 0usize;
    let mut prev: Option<Token> = None;
    // Nothing has been written on a new line since the last `{`: no blank line goes here.
    let mut block_start = false;
    for (i, &token) in tokens.iter().enumerate() {
        if token.kind == Kind::Comma && closes_list(&tokens[i + 1..]) {
            continue;
        }
        if token.kind == Kind::RBrace {
            depth = depth.saturating_sub(1);
        }
        if let Some(prev) = prev {
            match separator(source, prev, token, nesting) {
                Separator::None => {}
                Separator::Space => out.push(' '),
                Separator::Lines(n) => {
                    let n = if block_start { 1 } else { n };
                    block_start = false;
                    for _ in 0..n {
                        out.push('\n');
                    }
                    let extra = usize::from(nesting > 0);
                    for _ in 0..depth + extra {
                        out.push_str(INDENT);
                    }
                }
            }
        }
        out.push_str(token.text(source));
        match token.kind {
            Kind::LBrace => {
                depth += 1;
                block_start = true;
            }
            Kind::LParen | Kind::LBracket => nesting += 1,
            Kind::RParen | Kind::RBracket => nesting = nesting.saturating_sub(1),
            _ => {}
        }
        prev = Some(token);
    }
    if !out.is_empty() {
        out.push('\n');
    }
    Some(out)
}

enum Separator {
    None,
    Space,
    /// Line breaks (1 or 2), then indentation.
    Lines(u32),
}

fn separator(source: &str, prev: Token, token: Token, nesting: usize) -> Separator {
    let breaks = token.newlines_before;
    if token.kind == Kind::Comment && breaks == 0 {
        return Separator::Space;
    }
    if token.kind == Kind::RBrace {
        return if prev.kind == Kind::LBrace {
            Separator::None
        } else {
            Separator::Lines(1)
        };
    }
    if prev.kind == Kind::Comment {
        return Separator::Lines(breaks.clamp(1, 2));
    }
    // Lists and arguments go on one line.
    if nesting > 0 {
        return spacing(source, prev, token);
    }
    match (prev.kind, token.kind) {
        (Kind::LBrace, _) => Separator::Lines(1),
        (Kind::RBrace, _) => Separator::Lines(breaks.clamp(1, 2)),
        _ if breaks > 0 => Separator::Lines(breaks.min(2)),
        _ => spacing(source, prev, token),
    }
}

/// Spacing between two tokens on the same line.
fn spacing(source: &str, prev: Token, token: Token) -> Separator {
    use Kind::*;
    match (prev.kind, token.kind) {
        // Paths and qualified names (`../shared/a.ndl`, `local.eu-north`) are kept as written.
        (Dot | Slash, _) | (_, Dot | Slash) => {
            if source[prev.end..token.start].is_empty() {
                Separator::None
            } else {
                Separator::Space
            }
        }
        (_, RParen | RBracket | Comma | Colon) | (LParen | LBracket, _) => Separator::None,
        (Ident, LParen) => Separator::None,
        _ => Separator::Space,
    }
}

/// Whether the next code token closes a list, making a comma before it a trailing one.
fn closes_list(rest: &[Token]) -> bool {
    rest.iter()
        .find(|t| !t.is_trivia())
        .is_some_and(|t| matches!(t.kind, Kind::RBracket | Kind::RParen))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fmt(source: &str) -> String {
        let formatted = format(source).expect("formats");
        assert_eq!(
            format(&formatted).as_deref(),
            Some(formatted.as_str()),
            "formatting is idempotent"
        );
        formatted
    }

    #[test]
    fn lays_out_blocks() {
        assert_eq!(
            fmt(
                "provider local:fake{region eu-north{zones[ a,b , c, ] addresses   \"127.0.1.0/24\"}\n\n\n\nlimit machine 1}"
            ),
            "provider local: fake {\n    region eu-north {\n        zones [a, b, c] addresses \"127.0.1.0/24\"\n    }\n\n    limit machine 1\n}\n"
        );
    }

    #[test]
    fn handlers_and_empty_blocks() {
        assert_eq!(
            fmt(
                "platform p { service s { region local . eu-north\n http handle ( request ) { respond ( 200 , \"hi\\n\" ) } } }\nplatform q {   }"
            ),
            "platform p {\n    service s {\n        region local . eu-north\n        http handle(request) {\n            respond(200, \"hi\\n\")\n        }\n    }\n}\nplatform q {}\n"
        );
    }

    #[test]
    fn keeps_comments_and_imports() {
        let source = "\n\n// header\nimport ../shared/a.ndl   // trailing\n\n\nplatform p { // opens\n\n    // inside\n  service s {}\n\n}\n\n";
        assert_eq!(
            fmt(source),
            "// header\nimport ../shared/a.ndl // trailing\n\nplatform p { // opens\n    // inside\n    service s {}\n}\n"
        );
    }

    #[test]
    fn breaks_arguments_only_after_comments() {
        assert_eq!(
            fmt("platform p {\nservice s {\nhttp h(r) {\nrespond(\n200, // ok\n\"x\")\n}\n}\n}"),
            "platform p {\n    service s {\n        http h(r) {\n            respond(200, // ok\n                \"x\")\n        }\n    }\n}\n"
        );
    }

    #[test]
    fn leaves_files_that_dont_lex_alone() {
        assert_eq!(format("platform p { \"open\n}"), None);
        assert_eq!(format("platform # {}"), None);
        assert_eq!(format("").as_deref(), Some(""));
    }

    #[test]
    fn formats_the_examples_without_changing_them() {
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/supernova-2");
        for name in ["platform.ndl", "resources.ndl"] {
            let source = std::fs::read_to_string(dir.join(name)).unwrap();
            assert_eq!(fmt(&source), source, "{name} is already formatted");
        }
    }
}
