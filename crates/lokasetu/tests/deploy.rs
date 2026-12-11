//! Deploys a small project and calls it over HTTP/3 and HTTPS. The project has no `domain`,
//! so it needs no network, credentials or /etc/hosts entries; examples/supernova-2 does.

use std::{
    net::{Ipv4Addr, SocketAddr},
    path::PathBuf,
    sync::Arc,
};

use lokasetu::{
    client::Trust,
    deploy::{Certificates, deploy},
    project,
    tls::DevCa,
};
use rustls::pki_types::{CertificateDer, ServerName};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lokasetu-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// A project like examples/supernova-2, without its domain and address range. Each test
/// passes its own name: tests run in parallel and must not share a directory.
fn fixture(name: &str) -> lokasetu::Result<PathBuf> {
    let dir = temp_dir(&format!("project-{name}"));
    std::fs::create_dir_all(&dir)?;
    std::fs::write(
        dir.join("resources.ndl"),
        "provider local: fake {\n  region eu-north { zones [a, b, c] }\n  limit address 1\n  limit machine 1\n}\n",
    )?;
    std::fs::write(
        dir.join("platform.ndl"),
        "import resources.ndl\nplatform supernova {\n  service hello {\n    region local.eu-north\n    \
         http handle(request) { respond(200, \"hello world\\n\") }\n  }\n}\n",
    )?;
    Ok(dir)
}

/// A fresh root in a temporary directory, so tests never touch ~/.lokasetu.
fn temp_ca(name: &str) -> lokasetu::Result<DevCa> {
    let dir = temp_dir(name);
    let (ca, created) = DevCa::load_or_create(&dir)?;
    assert!(created);
    Ok(ca)
}

async fn https_get(port: u16, root: CertificateDer<'static>) -> lokasetu::Result<String> {
    let mut roots = rustls::RootCertStore::empty();
    roots.add(root)?;
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()?
    .with_root_certificates(roots)
    .with_no_client_auth();
    let tcp = tokio::net::TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await?;
    let mut tls = tokio_rustls::TlsConnector::from(Arc::new(config))
        .connect(ServerName::try_from("localhost")?, tcp)
        .await?;
    tls.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .await?;
    let mut response = String::new();
    tls.read_to_string(&mut response).await?;
    Ok(response)
}

#[tokio::test]
async fn deploys_the_example_and_serves_hello_world() -> lokasetu::Result<()> {
    let ca = temp_ca("deploy")?;
    let project = project::load(&fixture("deploy")?)?;
    let deployment = deploy(
        &project,
        &Certificates {
            dev_ca: &ca,
            acme: None,
        },
    )
    .await?;

    let [service] = deployment.services.as_slice() else {
        panic!("expected one service")
    };
    assert_eq!(service.name, "hello");
    assert_eq!(
        (
            service.machine.provider.as_str(),
            service.machine.region.as_str()
        ),
        ("local", "eu-north")
    );
    assert_eq!(service.machine.zone, "a");
    let port = service.address.port;
    assert_eq!(service.url(), format!("https://localhost:{port}/"));
    assert!(!service.needs_name_resolution());

    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let h3 = lokasetu::client::get(addr, "localhost", "/", Trust::Root(ca.cert.clone())).await?;
    assert_eq!(h3.status, http::StatusCode::OK);
    assert_eq!(h3.body, b"hello world\n");

    let https = https_get(port, ca.cert.clone()).await?;
    assert!(https.starts_with("HTTP/1.1 200 OK\r\n"), "{https}");
    assert!(
        https.contains(&format!("alt-svc: h3=\":{port}\"; ma=86400\r\n")),
        "{https}"
    );
    assert!(https.ends_with("\r\n\r\nhello world\n"), "{https}");

    deployment.stop();
    Ok(())
}

#[tokio::test]
async fn a_root_constrained_to_localhost_still_issues_working_certificates() -> lokasetu::Result<()>
{
    // Reloading the root from disk must produce an issuer whose certificates chain to it.
    let ca = temp_ca("reload")?;
    let (reloaded, created) = DevCa::load_or_create(&ca.dir)?;
    assert!(!created);
    let project = project::load(&fixture("reload")?)?;
    let deployment = deploy(
        &project,
        &Certificates {
            dev_ca: &reloaded,
            acme: None,
        },
    )
    .await?;
    let port = deployment.services[0].address.port;
    let https = https_get(port, ca.cert.clone()).await?;
    assert!(https.starts_with("HTTP/1.1 200 OK"), "{https}");
    deployment.stop();
    Ok(())
}
