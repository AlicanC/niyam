//! Serving HTTP. Every service listens twice on the same port: HTTP/3 over QUIC (UDP), and
//! HTTPS over TCP for clients that don't start with HTTP/3, which includes browsers on a
//! first visit. TCP responses advertise HTTP/3 with `alt-svc`.

use std::{convert::Infallible, net::SocketAddr, sync::Arc};

use bytes::Bytes;
use http_body_util::Full;
use hyper::{server::conn::http1, service::service_fn};
use hyper_util::rt::TokioIo;
use quinn::crypto::rustls::QuicServerConfig;
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

use crate::{Result, tls::Identity};

/// Answers requests. Only the request head is passed; bodies aren't read yet.
pub trait Handler: Send + Sync + 'static {
    fn handle(&self, request: &http::Request<()>) -> Reply;
}

#[derive(Debug, Clone)]
pub struct Reply {
    pub status: http::StatusCode,
    pub body: Bytes,
}

impl Reply {
    fn into_response<B>(self, body: B, alt_svc: Option<&str>) -> http::Response<B> {
        let mut response = http::Response::new(body);
        *response.status_mut() = self.status;
        let headers = response.headers_mut();
        headers.insert(
            http::header::CONTENT_TYPE,
            http::HeaderValue::from_static("text/plain; charset=utf-8"),
        );
        if let Some(value) = alt_svc.and_then(|v| http::HeaderValue::from_str(v).ok()) {
            headers.insert(http::header::ALT_SVC, value);
        }
        response
    }
}

pub(crate) fn crypto() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// TLS 1.3 only. 0-RTT stays off: replayed requests would repeat side effects.
fn tls_config(identity: Identity, alpn: &[u8]) -> Result<rustls::ServerConfig> {
    let key = identity.key();
    let mut config = rustls::ServerConfig::builder_with_provider(crypto())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_no_client_auth()
        .with_single_cert(identity.chain, key)?;
    config.alpn_protocols = vec![alpn.to_vec()];
    Ok(config)
}

/// HTTP/3 over QUIC.
pub struct Http3Server {
    endpoint: quinn::Endpoint,
}

impl Http3Server {
    fn config(identity: Identity) -> Result<quinn::ServerConfig> {
        let tls = tls_config(identity, b"h3")?;
        Ok(quinn::ServerConfig::with_crypto(Arc::new(
            QuicServerConfig::try_from(tls)?,
        )))
    }

    pub fn bind(addr: SocketAddr, identity: Identity) -> Result<Self> {
        Ok(Self {
            endpoint: quinn::Endpoint::server(Self::config(identity)?, addr)?,
        })
    }

    /// Serve on a socket that is already bound, such as one a provider handed over.
    pub fn from_socket(socket: std::net::UdpSocket, identity: Identity) -> Result<Self> {
        let endpoint = quinn::Endpoint::new(
            quinn::EndpointConfig::default(),
            Some(Self::config(identity)?),
            socket,
            Arc::new(quinn::TokioRuntime),
        )?;
        Ok(Self { endpoint })
    }

    pub fn local_addr(&self) -> Result<SocketAddr> {
        Ok(self.endpoint.local_addr()?)
    }

    /// Accept connections until the endpoint is closed.
    pub async fn run(self, handler: Arc<dyn Handler>) {
        while let Some(incoming) = self.endpoint.accept().await {
            let handler = handler.clone();
            tokio::spawn(async move {
                if let Err(error) = serve_h3_connection(incoming, handler).await {
                    eprintln!("connection failed: {error}");
                }
            });
        }
    }
}

async fn serve_h3_connection(incoming: quinn::Incoming, handler: Arc<dyn Handler>) -> Result<()> {
    let connection = incoming.await?;
    let mut h3 = h3::server::Connection::new(h3_quinn::Connection::new(connection)).await?;
    loop {
        match h3.accept().await {
            Ok(Some(resolver)) => {
                let handler = handler.clone();
                tokio::spawn(async move {
                    if let Err(error) = respond_h3(resolver, handler).await {
                        eprintln!("request failed: {error}");
                    }
                });
            }
            Ok(None) => return Ok(()),
            // The client closing the connection normally is not a failure.
            Err(error) if error.is_h3_no_error() => return Ok(()),
            Err(error) => return Err(error.into()),
        }
    }
}

async fn respond_h3(
    resolver: h3::server::RequestResolver<h3_quinn::Connection, Bytes>,
    handler: Arc<dyn Handler>,
) -> Result<()> {
    let (request, mut stream) = resolver.resolve_request().await?;
    let reply = handler.handle(&request);
    let body = reply.body.clone();
    stream.send_response(reply.into_response((), None)).await?;
    stream.send_data(body).await?;
    stream.finish().await?;
    Ok(())
}

/// HTTPS (HTTP/1.1 over TLS) on `listener`, advertising HTTP/3 on the same port.
pub async fn serve_https(
    listener: TcpListener,
    identity: Identity,
    handler: Arc<dyn Handler>,
) -> Result<()> {
    let acceptor = TlsAcceptor::from(Arc::new(tls_config(identity, b"http/1.1")?));
    let port = listener.local_addr()?.port();
    let alt_svc: Arc<str> = format!("h3=\":{port}\"; ma=86400").into();
    loop {
        let (stream, _) = match listener.accept().await {
            Ok(accepted) => accepted,
            Err(error) => {
                eprintln!("accept failed: {error}");
                continue;
            }
        };
        let (acceptor, handler, alt_svc) = (acceptor.clone(), handler.clone(), alt_svc.clone());
        tokio::spawn(async move {
            let stream = match acceptor.accept(stream).await {
                Ok(stream) => stream,
                // Browsers probing a certificate they don't trust yet end up here.
                Err(error) => return eprintln!("TLS handshake failed: {error}"),
            };
            let service = service_fn(move |request: http::Request<hyper::body::Incoming>| {
                let (parts, _body) = request.into_parts();
                let reply = handler.handle(&http::Request::from_parts(parts, ()));
                let body = Full::new(reply.body.clone());
                let response = reply.into_response(body, Some(&alt_svc));
                async move { Ok::<_, Infallible>(response) }
            });
            if let Err(error) = http1::Builder::new()
                .serve_connection(TokioIo::new(stream), service)
                .await
            {
                eprintln!("connection failed: {error}");
            }
        });
    }
}
