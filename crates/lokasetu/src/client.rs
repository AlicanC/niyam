//! An HTTP/3 client, for calling services where curl can't (macOS's curl has no HTTP/3).

use std::{net::SocketAddr, sync::Arc};

use bytes::Buf;
use quinn::crypto::rustls::QuicClientConfig;
use rustls::pki_types::CertificateDer;

use crate::{Result, server::crypto};

/// A response read in full.
pub struct Response {
    pub status: http::StatusCode,
    pub headers: http::HeaderMap,
    pub body: Vec<u8>,
}

/// Which certificates a client accepts.
pub enum Trust {
    /// Only certificates issued by this root, such as the development root.
    Root(CertificateDer<'static>),
    /// Whatever the operating system trusts, as browsers do.
    Platform,
}

/// Send `GET https://{server_name}{path}` to `addr` over HTTP/3.
pub async fn get(
    addr: SocketAddr,
    server_name: &str,
    path: &str,
    trust: Trust,
) -> Result<Response> {
    let builder = rustls::ClientConfig::builder_with_provider(crypto())
        .with_protocol_versions(&[&rustls::version::TLS13])?;
    let mut tls = match trust {
        Trust::Root(root) => {
            let mut roots = rustls::RootCertStore::empty();
            roots.add(root)?;
            builder.with_root_certificates(roots).with_no_client_auth()
        }
        Trust::Platform => {
            rustls_platform_verifier::BuilderVerifierExt::with_platform_verifier(builder)?
                .with_no_client_auth()
        }
    };
    tls.alpn_protocols = vec![b"h3".to_vec()];

    let local: SocketAddr = if addr.is_ipv6() {
        "[::]:0"
    } else {
        "0.0.0.0:0"
    }
    .parse()?;
    let mut endpoint = quinn::Endpoint::client(local)?;
    endpoint.set_default_client_config(quinn::ClientConfig::new(Arc::new(
        QuicClientConfig::try_from(tls)?,
    )));

    let connection = endpoint.connect(addr, server_name)?.await?;
    let (mut driver, mut sender) = h3::client::new(h3_quinn::Connection::new(connection)).await?;
    let drive = tokio::spawn(async move { driver.wait_idle().await });

    let request = http::Request::get(format!("https://{server_name}{path}")).body(())?;
    let mut stream = sender.send_request(request).await?;
    stream.finish().await?;
    let head = stream.recv_response().await?;
    let mut body = Vec::new();
    while let Some(mut chunk) = stream.recv_data().await? {
        body.extend_from_slice(&chunk.copy_to_bytes(chunk.remaining()));
    }

    // Dropping the last sender closes the connection with H3_NO_ERROR, which ends the driver.
    drop(stream);
    drop(sender);
    let closed = drive.await?;
    if !closed.is_h3_no_error() {
        return Err(closed.into());
    }
    endpoint.wait_idle().await;
    Ok(Response {
        status: head.status(),
        headers: head.headers().clone(),
        body,
    })
}
