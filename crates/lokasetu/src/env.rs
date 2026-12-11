//! Settings from the environment and `.env.local` files. The process environment wins, then
//! the nearest `.env.local` walking up from the project, then ones further up.

use std::{collections::HashMap, path::Path};

use crate::Result;

pub const FILE: &str = ".env.local";

#[derive(Debug, Default, Clone)]
pub struct Env {
    vars: HashMap<String, String>,
}

impl Env {
    /// Read every `.env.local` from `dir` up to the filesystem root.
    pub fn load(dir: &Path) -> Result<Self> {
        let dir = dir.canonicalize()?;
        let mut vars = HashMap::new();
        for ancestor in dir.ancestors() {
            let path = ancestor.join(FILE);
            if let Ok(source) = std::fs::read_to_string(&path) {
                for (key, value) in parse(&source) {
                    vars.entry(key).or_insert(value);
                }
            }
        }
        for (key, value) in std::env::vars() {
            vars.insert(key, value);
        }
        Ok(Self { vars })
    }

    pub fn from_pairs<'a>(pairs: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        Self {
            vars: pairs
                .into_iter()
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .collect(),
        }
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.vars
            .get(key)
            .map(String::as_str)
            .filter(|value| !value.is_empty())
    }

    /// The value of `key`, or an error saying what needs it.
    pub fn require(&self, key: &str, needed_for: &str) -> Result<&str> {
        self.get(key).ok_or_else(|| {
            format!("{key} is not set (in the environment or {FILE}); {needed_for} needs it").into()
        })
    }
}

/// `KEY=value` lines. Blank lines and `#` comments are skipped, `export ` is allowed, and
/// matching single or double quotes around a value are removed.
fn parse(source: &str) -> Vec<(String, String)> {
    source
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(|line| {
            let line = line.strip_prefix("export ").unwrap_or(line);
            let (key, value) = line.split_once('=')?;
            let value = value.trim();
            let unquoted = ['"', '\'']
                .iter()
                .find_map(|q| value.strip_prefix(*q).and_then(|v| v.strip_suffix(*q)))
                .unwrap_or(value);
            Some((key.trim().to_owned(), unquoted.to_owned()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_dotenv_lines() {
        let pairs = parse("# comment\nA=1\nexport B = \"two words\"\n\nC='x=y'\nnot a pair\n");
        assert_eq!(
            pairs,
            [
                ("A".into(), "1".into()),
                ("B".into(), "two words".into()),
                ("C".into(), "x=y".into())
            ]
        );
    }
}
