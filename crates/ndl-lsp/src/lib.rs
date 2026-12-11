//! A language server for NDL, the language Lokasetu projects are written in: diagnostics from
//! Lokasetu's own parser and project checks, formatting, completion, hover, go to definition,
//! document symbols and folding.

pub mod features;
pub mod format;
pub mod outline;
pub mod server;
pub mod syntax;
pub mod workspace;
