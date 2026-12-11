//! lokasetu deploy [DIR]   deploy the project in DIR (default: here) and keep it running
//! lokasetu ca             create the development root certificate and show how to trust it
//! lokasetu get URL        GET a URL over HTTP/3

use std::{
    net::{IpAddr, SocketAddr},
    path::Path,
    process::ExitCode,
};

use lokasetu::{
    Result,
    acme::Acme,
    client::Trust,
    deploy::{self, Certificates, Deployment},
    env::Env,
    project,
    tls::DevCa,
};
use rustls::pki_types::CertificateDer;

const USAGE: &str = "usage: lokasetu deploy [DIR] | lokasetu ca | lokasetu get URL";

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["deploy"] => deploy(".").await,
        ["deploy", dir] => deploy(dir).await,
        ["ca"] => ca(),
        ["get", url] => get(url).await,
        _ => Err(USAGE.into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("lokasetu: {error}");
            ExitCode::FAILURE
        }
    }
}

fn load_ca() -> Result<DevCa> {
    let (ca, created) = DevCa::load_or_create(&DevCa::default_dir()?)?;
    if created {
        eprintln!(
            "Created a development root certificate in {}.",
            ca.dir.display()
        );
        print_trust_instructions(&ca);
    }
    Ok(ca)
}

fn print_trust_instructions(ca: &DevCa) {
    let pem = DevCa::cert_pem(&ca.dir);
    eprintln!(
        "\nTo make browsers accept local deployments, trust it once. On macOS:\n\n  \
         security add-trusted-cert -r trustRoot -k ~/Library/Keychains/login.keychain-db {}\n\n\
         It can only vouch for localhost, 127.0.0.0/8 and ::1.\n",
        pem.display()
    );
}

fn ca() -> Result<()> {
    let (ca, created) = DevCa::load_or_create(&DevCa::default_dir()?)?;
    eprintln!(
        "{} development root certificate: {}",
        if created { "Created the" } else { "The" },
        DevCa::cert_pem(&ca.dir).display()
    );
    print_trust_instructions(&ca);
    Ok(())
}

async fn deploy(dir: &str) -> Result<()> {
    let dir = Path::new(dir);
    let project = project::load(dir)?;
    let env = Env::load(dir)?;
    let acme = if project.providers.iter().any(|p| p.domain.is_some()) {
        Some(Acme::from_env(&env, &lokasetu::home()?)?)
    } else {
        None
    };
    let dev_ca = load_ca()?;
    let certificates = Certificates {
        dev_ca: &dev_ca,
        acme: acme.as_ref(),
    };
    let deployment = deploy::deploy(&project, &certificates).await?;

    eprintln!("platform {}", deployment.platform);
    for service in &deployment.services {
        eprintln!(
            "  {}  on machine {}, address {}",
            service.name, service.machine, service.address
        );
    }
    print_missing_hosts(&deployment).await;
    eprintln!();
    for service in &deployment.services {
        eprintln!("  {}  {}", service.name, service.url());
    }
    eprintln!("\nctrl-c stops the platform");

    tokio::signal::ctrl_c().await?;
    deployment.stop();
    Ok(())
}

/// Names that don't resolve to their service's IP yet, with the /etc/hosts lines that fix it.
async fn print_missing_hosts(deployment: &Deployment) {
    let mut missing = Vec::new();
    for service in deployment
        .services
        .iter()
        .filter(|s| s.needs_name_resolution())
    {
        let resolved: Vec<IpAddr> =
            tokio::net::lookup_host((service.host.as_str(), service.address.port))
                .await
                .map(|addrs| addrs.map(|a| a.ip()).collect())
                .unwrap_or_default();
        if !resolved.contains(&service.address.ip) {
            missing.push(format!("{} {}", service.address.ip, service.host));
        }
    }
    if missing.is_empty() {
        return;
    }
    eprintln!("\nThese names don't point at their services yet. Add them to /etc/hosts:\n");
    for line in &missing {
        eprintln!("  {line}");
    }
    eprintln!(
        "\nfor example:\n\n  printf '{}\\n' | sudo tee -a /etc/hosts",
        missing.join("\\n")
    );
}

async fn get(url: &str) -> Result<()> {
    let uri: http::Uri = url.parse()?;
    if uri.scheme_str() != Some("https") {
        return Err("only https:// URLs are supported".into());
    }
    let host = uri.host().ok_or("the URL has no host")?;
    let port = uri.port_u16().unwrap_or(443);
    let path = uri.path_and_query().map_or("/", |p| p.as_str());
    let addr: SocketAddr = tokio::net::lookup_host((host, port))
        .await?
        .find(SocketAddr::is_ipv4)
        .ok_or_else(|| format!("{host} has no IPv4 address"))?;

    // Local names use the development root; everything else, what the OS trusts.
    let trust = if host == "localhost" || addr.ip().is_loopback() && host.parse::<IpAddr>().is_ok()
    {
        let root = std::fs::read(DevCa::cert_der(&DevCa::default_dir()?)).map_err(|error| {
            format!("no development root certificate ({error}); run `lokasetu ca`")
        })?;
        Trust::Root(CertificateDer::from(root))
    } else {
        Trust::Platform
    };
    let response = lokasetu::client::get(addr, host, path, trust).await?;
    eprintln!("{} (HTTP/3)", response.status);
    print!("{}", String::from_utf8_lossy(&response.body));
    Ok(())
}
