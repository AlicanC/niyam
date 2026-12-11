//! A lexer for editors. Unlike Lokasetu's, it keeps comments, never stops at an error (bad
//! characters and unterminated strings become tokens of their own), and records where every
//! token starts and ends, so the formatter can rebuild a file and features can map positions.

use lsp_types::{Position, Range};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Ident,
    Int,
    /// A string literal; `terminated` is false when the line ended first.
    Str {
        terminated: bool,
    },
    /// `// …` up to the end of the line, without the line break.
    Comment,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    LParen,
    RParen,
    Comma,
    Colon,
    Dot,
    Slash,
    /// A character NDL doesn't use.
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Token {
    pub kind: Kind,
    /// Byte offsets into the source.
    pub start: usize,
    pub end: usize,
    /// Line breaks between the previous token (or the start of the file) and this one.
    pub newlines_before: u32,
}

impl Token {
    pub fn text<'a>(&self, source: &'a str) -> &'a str {
        &source[self.start..self.end]
    }

    pub fn is_trivia(&self) -> bool {
        self.kind == Kind::Comment
    }
}

pub fn lex(source: &str) -> Vec<Token> {
    let bytes = source.as_bytes();
    let mut tokens = Vec::new();
    let mut pos = 0;
    let mut newlines = 0;
    while let Some(c) = source[pos..].chars().next() {
        let start = pos;
        let next = |p: usize| source[p..].chars().next();
        let kind = match c {
            '\n' => {
                newlines += 1;
                pos += 1;
                continue;
            }
            c if c.is_whitespace() => {
                pos += c.len_utf8();
                continue;
            }
            '{' => Kind::LBrace,
            '}' => Kind::RBrace,
            '[' => Kind::LBracket,
            ']' => Kind::RBracket,
            '(' => Kind::LParen,
            ')' => Kind::RParen,
            ',' => Kind::Comma,
            ':' => Kind::Colon,
            '.' => Kind::Dot,
            '/' if bytes.get(pos + 1) == Some(&b'/') => {
                pos = source[pos..].find('\n').map_or(source.len(), |n| pos + n);
                // Keep a `\r` before the line break out of the comment.
                let end = source[start..pos].trim_end().len() + start;
                tokens.push(Token {
                    kind: Kind::Comment,
                    start,
                    end,
                    newlines_before: newlines,
                });
                newlines = 0;
                continue;
            }
            '/' => Kind::Slash,
            c if c.is_alphabetic() || c == '_' => {
                pos += c.len_utf8();
                while let Some(c) =
                    next(pos).filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-')
                {
                    pos += c.len_utf8();
                }
                tokens.push(Token {
                    kind: Kind::Ident,
                    start,
                    end: pos,
                    newlines_before: newlines,
                });
                newlines = 0;
                continue;
            }
            c if c.is_ascii_digit() => {
                while next(pos).is_some_and(|c| c.is_ascii_digit()) {
                    pos += 1;
                }
                tokens.push(Token {
                    kind: Kind::Int,
                    start,
                    end: pos,
                    newlines_before: newlines,
                });
                newlines = 0;
                continue;
            }
            '"' => {
                pos += 1;
                let mut terminated = false;
                while let Some(c) = next(pos) {
                    match c {
                        '\n' => break,
                        '"' => {
                            pos += 1;
                            terminated = true;
                            break;
                        }
                        '\\' => {
                            pos += 1;
                            if let Some(c) = next(pos).filter(|c| *c != '\n') {
                                pos += c.len_utf8();
                            }
                        }
                        c => pos += c.len_utf8(),
                    }
                }
                let end = if terminated {
                    pos
                } else {
                    source[start..pos].trim_end().len() + start
                };
                tokens.push(Token {
                    kind: Kind::Str { terminated },
                    start,
                    end,
                    newlines_before: newlines,
                });
                newlines = 0;
                continue;
            }
            _ => Kind::Error,
        };
        pos += c.len_utf8();
        tokens.push(Token {
            kind,
            start,
            end: pos,
            newlines_before: newlines,
        });
        newlines = 0;
    }
    tokens
}

/// Converts between byte offsets and LSP positions (lines and UTF-16 columns, from 0).
pub struct LineIndex<'a> {
    source: &'a str,
    /// Byte offset where each line starts.
    starts: Vec<usize>,
}

impl<'a> LineIndex<'a> {
    pub fn new(source: &'a str) -> Self {
        let mut starts = vec![0];
        starts.extend(source.match_indices('\n').map(|(i, _)| i + 1));
        Self { source, starts }
    }

    pub fn position(&self, offset: usize) -> Position {
        let offset = offset.min(self.source.len());
        let line = self.starts.partition_point(|&start| start <= offset) - 1;
        let column = self.source[self.starts[line]..offset]
            .chars()
            .map(char::len_utf16)
            .sum::<usize>();
        Position::new(line as u32, column as u32)
    }

    pub fn range(&self, start: usize, end: usize) -> Range {
        Range::new(self.position(start), self.position(end))
    }

    /// The byte offset of `position`, clamped to its line.
    pub fn offset(&self, position: Position) -> usize {
        let Some(&start) = self.starts.get(position.line as usize) else {
            return self.source.len();
        };
        let line = &self.source[start..];
        let line = &line[..line.find('\n').unwrap_or(line.len())];
        let mut units = 0;
        for (i, c) in line.char_indices() {
            if units >= position.character as usize {
                return start + i;
            }
            units += c.len_utf16();
        }
        start + line.len()
    }

    /// The byte offset of a Lokasetu span: a line and a column in characters, both from 1.
    pub fn span_offset(&self, line: u32, column: u32) -> usize {
        let Some(&start) = self.starts.get(line.saturating_sub(1) as usize) else {
            return self.source.len();
        };
        self.source[start..]
            .char_indices()
            .nth(column.saturating_sub(1) as usize)
            .map_or(self.source.len(), |(i, _)| start + i)
    }

    pub fn end(&self) -> Position {
        self.position(self.source.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(source: &str) -> Vec<(Kind, &str, u32)> {
        lex(source)
            .iter()
            .map(|t| (t.kind, t.text(source), t.newlines_before))
            .collect()
    }

    #[test]
    fn keeps_comments_and_line_breaks() {
        assert_eq!(
            kinds("// hi\nregion eu-north {\n\n  limit 2 }"),
            vec![
                (Kind::Comment, "// hi", 0),
                (Kind::Ident, "region", 1),
                (Kind::Ident, "eu-north", 0),
                (Kind::LBrace, "{", 0),
                (Kind::Ident, "limit", 2),
                (Kind::Int, "2", 0),
                (Kind::RBrace, "}", 0),
            ]
        );
    }

    #[test]
    fn survives_errors() {
        assert_eq!(
            kinds("a # \"open\nb \"x\\\"y\""),
            vec![
                (Kind::Ident, "a", 0),
                (Kind::Error, "#", 0),
                (Kind::Str { terminated: false }, "\"open", 0),
                (Kind::Ident, "b", 1),
                (Kind::Str { terminated: true }, "\"x\\\"y\"", 0),
            ]
        );
    }

    #[test]
    fn maps_positions_in_utf16() {
        let source = "a\n😀b c\n";
        let index = LineIndex::new(source);
        let c = source.find('c').unwrap();
        assert_eq!(index.position(c), Position::new(1, 4));
        assert_eq!(index.offset(Position::new(1, 4)), c);
        assert_eq!(index.span_offset(2, 4), c);
        assert_eq!(index.offset(Position::new(0, 99)), 1);
    }
}
