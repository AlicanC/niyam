//! NDL, the language Lokasetu projects are written in. This is a first slice: providers with
//! regions, zones and limits, and platforms with HTTP services whose handlers respond with a
//! fixed status and body.
//!
//! ```text
//! import resources.ndl
//!
//! provider local: fake {
//!     region eu-north { zones [a, b, c] }
//!     limit machine 1
//! }
//!
//! platform supernova {
//!     service hello {
//!         region local.eu-north
//!         http handle(request) {
//!             respond(200, "hello world\n")
//!         }
//!     }
//! }
//! ```

mod lexer;
mod parser;

use std::{
    collections::HashSet,
    fmt,
    path::{Path, PathBuf},
};

pub use parser::parse;

/// A position in a source file, 1-based.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub line: u32,
    pub column: u32,
}

/// An error in a project's sources, pointing at where it is.
#[derive(Debug)]
pub struct Diagnostic {
    pub file: PathBuf,
    pub span: Option<Span>,
    pub message: String,
}

impl Diagnostic {
    pub fn at(file: &Path, span: Span, message: impl Into<String>) -> Self {
        Self {
            file: file.to_owned(),
            span: Some(span),
            message: message.into(),
        }
    }

    pub fn in_file(file: &Path, message: impl Into<String>) -> Self {
        Self {
            file: file.to_owned(),
            span: None,
            message: message.into(),
        }
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.span {
            Some(Span { line, column }) => {
                write!(
                    f,
                    "{}:{line}:{column}: {}",
                    self.file.display(),
                    self.message
                )
            }
            None => write!(f, "{}: {}", self.file.display(), self.message),
        }
    }
}

impl std::error::Error for Diagnostic {}

/// An identifier and where it was written.
#[derive(Debug, Clone)]
pub struct Name {
    pub text: String,
    pub span: Span,
}

/// `a.b.c`
#[derive(Debug, Clone)]
pub struct QualifiedName {
    pub parts: Vec<Name>,
    pub span: Span,
}

#[derive(Debug)]
pub struct File {
    pub path: PathBuf,
    pub items: Vec<Item>,
}

#[derive(Debug)]
pub enum Item {
    Import(Import),
    Provider(Provider),
    Platform(Platform),
}

#[derive(Debug)]
pub struct Import {
    pub path: String,
    pub span: Span,
}

/// `provider NAME: KIND { region …; domain …; limit … }`
#[derive(Debug)]
pub struct Provider {
    pub name: Name,
    pub kind: Name,
    pub regions: Vec<Region>,
    pub limits: Vec<Limit>,
    /// Services from this provider are named under this domain and get certificates for it.
    pub domain: Option<QualifiedName>,
}

#[derive(Debug)]
pub struct Region {
    pub name: Name,
    pub zones: Vec<Name>,
    /// An address range, such as `127.0.1.0/24`, and where it was written.
    pub addresses: Option<(String, Span)>,
}

/// `limit RESOURCE COUNT`: at most COUNT of RESOURCE from this provider.
#[derive(Debug)]
pub struct Limit {
    pub resource: Name,
    pub count: u64,
    pub span: Span,
}

#[derive(Debug)]
pub struct Platform {
    pub name: Name,
    pub services: Vec<Service>,
}

#[derive(Debug)]
pub struct Service {
    pub name: Name,
    pub region: Option<QualifiedName>,
    pub http: Option<HttpHandler>,
}

/// `http NAME(PARAM) { … }`
#[derive(Debug)]
pub struct HttpHandler {
    pub name: Name,
    pub param: Name,
    pub body: Vec<Statement>,
    pub span: Span,
}

#[derive(Debug)]
pub enum Statement {
    /// `NAME(ARGS)`
    Call { name: Name, args: Vec<Expr> },
}

#[derive(Debug)]
pub enum Expr {
    Int(u64, Span),
    Str(String, Span),
}

impl Expr {
    pub fn span(&self) -> Span {
        match self {
            Self::Int(_, span) | Self::Str(_, span) => *span,
        }
    }
}

/// Parse `entry` and every file it imports, transitively. Imports are relative to the file
/// that names them; each file is read once.
pub fn load(entry: &Path) -> Result<Vec<File>, Diagnostic> {
    let mut files = Vec::new();
    let mut seen = HashSet::new();
    let mut queue = vec![(entry.to_owned(), None::<(PathBuf, Span)>)];
    while let Some((path, imported_from)) = queue.pop() {
        let source = std::fs::read_to_string(&path).map_err(|error| match &imported_from {
            Some((from, span)) => Diagnostic::at(
                from,
                *span,
                format!("cannot read {}: {error}", path.display()),
            ),
            None => Diagnostic::in_file(&path, format!("cannot read: {error}")),
        })?;
        let canonical = path.canonicalize().unwrap_or_else(|_| path.clone());
        if !seen.insert(canonical) {
            continue;
        }
        let file = parse(&path, &source)?;
        let dir = path.parent().unwrap_or(Path::new("."));
        for item in &file.items {
            if let Item::Import(import) = item {
                queue.push((dir.join(&import.path), Some((path.clone(), import.span))));
            }
        }
        files.push(file);
    }
    Ok(files)
}
