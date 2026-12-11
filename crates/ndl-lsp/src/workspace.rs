//! Open documents, the projects they belong to, and what's wrong with them.
//!
//! A project is a directory with a `platform.ndl` and the files it imports. A file belongs to
//! the project of the nearest directory above it with a `platform.ndl`, if that project imports
//! it; otherwise it stands alone and only its syntax is checked. Open documents are read from
//! the editor, everything else from disk.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

use lokasetu::{
    ndl,
    project::{self, ENTRY},
};
use lsp_types::{Diagnostic, DiagnosticSeverity, Range, Uri};

use crate::{
    outline::{Outline, outline},
    syntax::{LineIndex, lex},
};

#[derive(Default)]
pub struct Workspace {
    /// Open documents, including ones that aren't files yet.
    texts: HashMap<Uri, String>,
    /// The URI the editor uses for each open file, by canonical path.
    open: HashMap<PathBuf, Uri>,
    /// Files given diagnostics by the last check of each project (or lone file), so they can be
    /// cleared when they have none.
    published: HashMap<PathBuf, HashSet<PathBuf>>,
}

/// A project's files in the order Lokasetu loads them.
pub struct Project {
    /// The directory holding `platform.ndl`, or `None` for a file on its own.
    pub root: Option<PathBuf>,
    pub files: Vec<SourceFile>,
    /// Imports that can't be read, by the file and byte range that names them.
    import_errors: Vec<(PathBuf, usize, usize, String)>,
}

pub struct SourceFile {
    pub path: PathBuf,
    pub text: String,
    pub outline: Outline,
}

impl Workspace {
    /// Record an opened or changed document; returns its path if it is a file.
    pub fn open(&mut self, uri: Uri, text: String) -> Option<PathBuf> {
        self.texts.insert(uri.clone(), text);
        let path = self.path(&uri)?;
        self.open.insert(path.clone(), uri);
        Some(path)
    }

    pub fn close(&mut self, uri: &Uri) -> Option<PathBuf> {
        self.texts.remove(uri);
        let path = self.path(uri)?;
        self.open.remove(&path);
        Some(path)
    }

    /// An open document's text.
    pub fn document(&self, uri: &Uri) -> Option<&str> {
        self.texts.get(uri).map(String::as_str)
    }

    pub fn path(&self, uri: &Uri) -> Option<PathBuf> {
        uri_to_path(uri).map(|path| canonical(&path))
    }

    /// The URI to report `path` under: the editor's own for open documents.
    pub fn uri(&self, path: &Path) -> Uri {
        self.open
            .get(path)
            .cloned()
            .unwrap_or_else(|| path_to_uri(path))
    }

    /// A file's text: from the editor if it is open, otherwise from disk.
    pub fn text(&self, path: &Path) -> Option<String> {
        match self.open.get(path).and_then(|uri| self.texts.get(uri)) {
            Some(text) => Some(text.clone()),
            None => std::fs::read_to_string(path).ok(),
        }
    }

    /// The project `path` belongs to, or a project of just that file.
    pub fn project(&self, path: &Path) -> Project {
        let root = path
            .ancestors()
            .skip(1)
            .find(|dir| dir.join(ENTRY).is_file())
            .map(Path::to_owned);
        if let Some(root) = root {
            let project = self.load(Some(root));
            if project.files.iter().any(|file| file.path == path) {
                return project;
            }
        }
        Project::single(path.to_owned(), self.text(path).unwrap_or_default())
    }

    /// Follow imports from `root/platform.ndl` the way [`ndl::load`] does, even through files
    /// that don't parse.
    fn load(&self, root: Option<PathBuf>) -> Project {
        let mut project = Project {
            files: Vec::new(),
            import_errors: Vec::new(),
            root: root.clone(),
        };
        let Some(root) = root else {
            return project;
        };
        let mut seen = HashSet::new();
        let mut queue = vec![(root.join(ENTRY), None::<(PathBuf, usize, usize)>)];
        while let Some((path, imported_from)) = queue.pop() {
            let path = canonical(&path);
            let Some(text) = self.text(&path) else {
                if let Some((from, start, end)) = imported_from {
                    project.import_errors.push((
                        from,
                        start,
                        end,
                        format!("cannot read {}", path.display()),
                    ));
                }
                continue;
            };
            if !seen.insert(path.clone()) {
                continue;
            }
            let outline = outline(&text, &lex(&text));
            let dir = path.parent().unwrap_or(Path::new("."));
            for import in &outline.imports {
                let target = dir.join(&import.path);
                queue.push((target, Some((path.clone(), import.start, import.end))));
            }
            project.files.push(SourceFile {
                path,
                text,
                outline,
            });
        }
        project
    }

    /// Check the project `path` belongs to. Returns diagnostics for `path`, for every file in the
    /// project with errors, and empty lists for files that had errors before and have none now.
    pub fn check(&mut self, path: &Path) -> Vec<(Uri, Vec<Diagnostic>)> {
        let project = self.project(path);
        let mut found: HashMap<PathBuf, Vec<Diagnostic>> = HashMap::new();
        for file in &project.files {
            found.entry(file.path.clone()).or_default();
        }
        for (file, start, end, message) in &project.import_errors {
            if let Some(source) = project.file(file) {
                let index = LineIndex::new(&source.text);
                found
                    .entry(file.clone())
                    .or_default()
                    .push(error(index.range(*start, *end), message.clone()));
            }
        }
        let (parsed, errors) = project.parse();
        for (path, diagnostic) in errors {
            found.entry(path).or_default().push(diagnostic);
        }
        let clean = found.values().all(Vec::is_empty);
        if let (Some(root), true) = (&project.root, clean) {
            let result = project::resolve(root, parsed)
                .and_then(|resolved| project::check_limits(&resolved));
            if let Err(diagnostic) = result {
                let (path, diagnostic) = project.convert(&diagnostic);
                found.entry(path).or_default().push(diagnostic);
            }
        }

        let key = project.root.clone().unwrap_or_else(|| path.to_owned());
        let with_errors: HashSet<PathBuf> = found
            .iter()
            .filter(|(_, list)| !list.is_empty())
            .map(|(path, _)| path.clone())
            .collect();
        let previous = self.published.insert(key, with_errors).unwrap_or_default();
        // Report on the file that changed, files with errors, and files whose errors are gone.
        found
            .into_iter()
            .filter(|(file, list)| file == path || !list.is_empty() || previous.contains(file))
            .map(|(file, list)| (self.uri(&file), list))
            .collect()
    }
}

impl Project {
    /// A project of one file, which may not be saved anywhere yet.
    pub fn single(path: PathBuf, text: String) -> Self {
        let outline = outline(&text, &lex(&text));
        Self {
            root: None,
            files: vec![SourceFile {
                path,
                text,
                outline,
            }],
            import_errors: Vec::new(),
        }
    }

    pub fn file(&self, path: &Path) -> Option<&SourceFile> {
        self.files.iter().find(|file| file.path == path)
    }

    /// Parse every file with Lokasetu's parser, which stops at a file's first error.
    fn parse(&self) -> (Vec<ndl::File>, Vec<(PathBuf, Diagnostic)>) {
        let mut parsed = Vec::new();
        let mut errors = Vec::new();
        for file in &self.files {
            match ndl::parse(&file.path, &file.text) {
                Ok(ast) => parsed.push(ast),
                Err(diagnostic) => errors.push(self.convert(&diagnostic)),
            }
        }
        (parsed, errors)
    }

    /// Syntax errors alone, for a document that isn't part of a project.
    pub fn syntax_errors(&self) -> Vec<Diagnostic> {
        self.parse().1.into_iter().map(|(_, d)| d).collect()
    }

    /// Turn a Lokasetu diagnostic into one for the editor, underlining the token it points at.
    fn convert(&self, diagnostic: &ndl::Diagnostic) -> (PathBuf, Diagnostic) {
        let path = canonical(&diagnostic.file);
        let range = match (self.file(&path), diagnostic.span) {
            (Some(file), Some(span)) => {
                let index = LineIndex::new(&file.text);
                let start = index.span_offset(span.line, span.column);
                let end = lex(&file.text)
                    .iter()
                    .find(|token| token.start == start)
                    .map_or_else(
                        || {
                            file.text[start..]
                                .chars()
                                .next()
                                .map_or(start, |c| start + c.len_utf8())
                        },
                        |token| token.end,
                    );
                index.range(start, end)
            }
            _ => Range::default(),
        };
        (path, error(range, diagnostic.message.clone()))
    }
}

fn error(range: Range, message: String) -> Diagnostic {
    Diagnostic {
        range,
        severity: Some(DiagnosticSeverity::ERROR),
        source: Some("ndl".into()),
        message,
        ..Diagnostic::default()
    }
}

fn canonical(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_owned())
}

/// The path of a `file:` URI.
pub fn uri_to_path(uri: &Uri) -> Option<PathBuf> {
    let rest = uri.as_str().strip_prefix("file://")?;
    // Skip the authority (usually empty, sometimes `localhost`).
    let path = &rest[rest.find('/')?..];
    let bytes = path.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = path.get(i + 1..i + 3)?;
            decoded.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            decoded.push(bytes[i]);
            i += 1;
        }
    }
    let path = String::from_utf8(decoded).ok()?;
    // `file:///C:/x` on Windows.
    let path = match path.as_bytes() {
        [b'/', drive, b':', ..] if drive.is_ascii_alphabetic() => &path[1..],
        _ => &path,
    };
    Some(PathBuf::from(path))
}

pub fn path_to_uri(path: &Path) -> Uri {
    let text = path.to_string_lossy().replace('\\', "/");
    let mut uri = String::from("file://");
    if !text.starts_with('/') {
        uri.push('/');
    }
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                uri.push(byte as char)
            }
            _ => uri.push_str(&format!("%{byte:02X}")),
        }
    }
    uri.parse().expect("an encoded file URI is valid")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_file_uris() {
        let uri: Uri = "file:///Users/me/my%20project/a.ndl".parse().unwrap();
        let path = uri_to_path(&uri).unwrap();
        assert_eq!(path, PathBuf::from("/Users/me/my project/a.ndl"));
        assert_eq!(path_to_uri(&path), uri);
        let other: Uri = "untitled:Untitled-1".parse().unwrap();
        assert_eq!(uri_to_path(&other), None);
    }
}
