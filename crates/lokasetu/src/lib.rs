//! Lokasetu: runs a platform's services on resources from providers, and connects them.
//!
//! A project is a directory with a `platform.ndl` (see [`ndl`]). `lokasetu deploy` loads it,
//! checks it against the limits its providers declare, allocates machines and addresses, and
//! runs the services over HTTP/3 and HTTPS.

pub mod acme;
pub mod client;
pub mod cloudflare;
pub mod deploy;
pub mod env;
pub mod ndl;
pub mod project;
pub mod server;
pub mod tls;

pub use lokasetu_provider as provider;

pub type Error = Box<dyn std::error::Error + Send + Sync>;
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Where Lokasetu keeps per-user state: `$LOKASETU_HOME`, or `~/.lokasetu`.
pub fn home() -> Result<std::path::PathBuf> {
    if let Some(home) = std::env::var_os("LOKASETU_HOME") {
        return Ok(home.into());
    }
    let home = std::env::var_os("HOME").ok_or("HOME is not set; set LOKASETU_HOME instead")?;
    Ok(std::path::PathBuf::from(home).join(".lokasetu"))
}

/// Make ring rustls's process-wide default, for clients that use the platform's verifier.
pub(crate) fn install_crypto() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

/// Write a new file only its owner can read.
pub(crate) fn write_private(path: &std::path::Path, contents: &[u8]) -> Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?.write_all(contents)?;
    Ok(())
}
