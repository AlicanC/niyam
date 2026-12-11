use std::{fmt, iter::Peekable, path::Path, str::Chars};

use super::{Diagnostic, Span};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Token {
    /// Letters, digits, `_` and `-`, starting with a letter or `_`: `eu-north`, `hello`.
    Ident(String),
    Int(u64),
    Str(String),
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
    Eof,
}

impl Token {
    /// The token as written, for tokens that can appear in a bare import path.
    pub fn path_text(&self) -> Option<&str> {
        match self {
            Self::Ident(text) => Some(text),
            Self::Dot => Some("."),
            Self::Slash => Some("/"),
            _ => None,
        }
    }
}

impl fmt::Display for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ident(text) => write!(f, "`{text}`"),
            Self::Int(value) => write!(f, "`{value}`"),
            Self::Str(_) => f.write_str("a string"),
            Self::LBrace => f.write_str("`{`"),
            Self::RBrace => f.write_str("`}`"),
            Self::LBracket => f.write_str("`[`"),
            Self::RBracket => f.write_str("`]`"),
            Self::LParen => f.write_str("`(`"),
            Self::RParen => f.write_str("`)`"),
            Self::Comma => f.write_str("`,`"),
            Self::Colon => f.write_str("`:`"),
            Self::Dot => f.write_str("`.`"),
            Self::Slash => f.write_str("`/`"),
            Self::Eof => f.write_str("the end of the file"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Spanned {
    pub token: Token,
    pub span: Span,
}

struct Cursor<'a> {
    chars: Peekable<Chars<'a>>,
    line: u32,
    column: u32,
}

impl Cursor<'_> {
    fn peek(&mut self) -> Option<char> {
        self.chars.peek().copied()
    }

    fn peek_second(&self) -> Option<char> {
        self.chars.clone().nth(1)
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.chars.next()?;
        if c == '\n' {
            self.line += 1;
            self.column = 1;
        } else {
            self.column += 1;
        }
        Some(c)
    }

    fn span(&self) -> Span {
        Span {
            line: self.line,
            column: self.column,
        }
    }

    fn take_while(&mut self, keep: impl Fn(char) -> bool) -> String {
        let mut text = String::new();
        while let Some(c) = self.peek().filter(|c| keep(*c)) {
            text.push(c);
            self.bump();
        }
        text
    }
}

/// Split `source` into tokens. `//` starts a comment that runs to the end of the line. The
/// last token is always `Eof`.
pub fn lex(file: &Path, source: &str) -> Result<Vec<Spanned>, Diagnostic> {
    let mut cursor = Cursor {
        chars: source.chars().peekable(),
        line: 1,
        column: 1,
    };
    let mut tokens = Vec::new();
    while let Some(c) = cursor.peek() {
        let span = cursor.span();
        let punctuation = match c {
            '{' => Some(Token::LBrace),
            '}' => Some(Token::RBrace),
            '[' => Some(Token::LBracket),
            ']' => Some(Token::RBracket),
            '(' => Some(Token::LParen),
            ')' => Some(Token::RParen),
            ',' => Some(Token::Comma),
            ':' => Some(Token::Colon),
            '.' => Some(Token::Dot),
            '/' if cursor.peek_second() != Some('/') => Some(Token::Slash),
            _ => None,
        };
        let token = if let Some(token) = punctuation {
            cursor.bump();
            token
        } else if c.is_whitespace() {
            cursor.bump();
            continue;
        } else if c == '/' {
            cursor.take_while(|c| c != '\n');
            continue;
        } else if c.is_alphabetic() || c == '_' {
            Token::Ident(cursor.take_while(|c| c.is_alphanumeric() || c == '_' || c == '-'))
        } else if c.is_ascii_digit() {
            let digits = cursor.take_while(|c| c.is_ascii_digit());
            let value = digits
                .parse()
                .map_err(|_| Diagnostic::at(file, span, format!("{digits} is too large")))?;
            Token::Int(value)
        } else if c == '"' {
            Token::Str(string(file, &mut cursor, span)?)
        } else {
            return Err(Diagnostic::at(
                file,
                span,
                format!("unexpected character `{c}`"),
            ));
        };
        tokens.push(Spanned { token, span });
    }
    tokens.push(Spanned {
        token: Token::Eof,
        span: cursor.span(),
    });
    Ok(tokens)
}

/// A string literal on one line, with `\n`, `\t`, `\"` and `\\` escapes.
fn string(file: &Path, cursor: &mut Cursor<'_>, start: Span) -> Result<String, Diagnostic> {
    cursor.bump();
    let mut text = String::new();
    loop {
        let at = cursor.span();
        match cursor.bump() {
            None | Some('\n') => return Err(Diagnostic::at(file, start, "unterminated string")),
            Some('"') => return Ok(text),
            Some('\\') => match cursor.bump() {
                Some('n') => text.push('\n'),
                Some('t') => text.push('\t'),
                Some('"') => text.push('"'),
                Some('\\') => text.push('\\'),
                other => {
                    let shown = other.map_or(String::new(), String::from);
                    return Err(Diagnostic::at(
                        file,
                        at,
                        format!("unknown escape `\\{shown}`"),
                    ));
                }
            },
            Some(c) => text.push(c),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(source: &str) -> Vec<Token> {
        lex(Path::new("t.ndl"), source)
            .unwrap()
            .into_iter()
            .map(|s| s.token)
            .collect()
    }

    #[test]
    fn lexes_identifiers_numbers_strings_and_punctuation() {
        assert_eq!(
            tokens("region eu-north { limit 12 } // note\nrespond(\"a\\n\")"),
            vec![
                Token::Ident("region".into()),
                Token::Ident("eu-north".into()),
                Token::LBrace,
                Token::Ident("limit".into()),
                Token::Int(12),
                Token::RBrace,
                Token::Ident("respond".into()),
                Token::LParen,
                Token::Str("a\n".into()),
                Token::RParen,
                Token::Eof,
            ]
        );
    }

    #[test]
    fn points_at_errors() {
        let error = lex(Path::new("t.ndl"), "ok\n  \"open").unwrap_err();
        assert_eq!(error.to_string(), "t.ndl:2:3: unterminated string");
        let error = lex(Path::new("t.ndl"), "a # b").unwrap_err();
        assert_eq!(error.to_string(), "t.ndl:1:3: unexpected character `#`");
    }
}
