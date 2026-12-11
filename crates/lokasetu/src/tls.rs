//! Certificates. Locally, a development root certificate authority (CA) issues short-lived
//! certificates for whatever the fake provider serves. Trust the root once, and browsers and
//! `lokasetu get` accept every deployment.

use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    path::{Path, PathBuf},
};

use rcgen::{
    BasicConstraints, CertificateParams, CidrSubnet, DistinguishedName, DnType,
    ExtendedKeyUsagePurpose, GeneralSubtree, IsCa, Issuer, KeyPair, KeyUsagePurpose,
    NameConstraints, SanType,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use time::{Duration, OffsetDateTime};

use crate::{Result, write_private};

/// A certificate chain and its private key.
pub struct Identity {
    pub chain: Vec<CertificateDer<'static>>,
    key: PrivateKeyDer<'static>,
}

impl Clone for Identity {
    fn clone(&self) -> Self {
        Self {
            chain: self.chain.clone(),
            key: self.key.clone_key(),
        }
    }
}

impl Identity {
    pub fn new(chain: Vec<CertificateDer<'static>>, key: PrivateKeyDer<'static>) -> Self {
        Self { chain, key }
    }

    /// A self-signed certificate for `names`. Clients must trust `chain[0]` itself.
    pub fn self_signed(names: &[&str]) -> Result<Self> {
        let names: Vec<String> = names.iter().map(|name| (*name).to_owned()).collect();
        let rcgen::CertifiedKey { cert, signing_key } = rcgen::generate_simple_self_signed(names)?;
        Ok(Self {
            chain: vec![cert.der().clone()],
            key: pkcs8(&signing_key),
        })
    }

    pub fn key(&self) -> PrivateKeyDer<'static> {
        self.key.clone_key()
    }
}

fn pkcs8(key: &KeyPair) -> PrivateKeyDer<'static> {
    PrivatePkcs8KeyDer::from(key.serialize_der()).into()
}

/// The names a development certificate may cover: localhost, the loopback range 127.0.0.0/8
/// (the fake provider hands out addresses from it) and ::1. The root is constrained to them,
/// so its key can never vouch for a real site, even if it leaks.
const LOCAL_DNS: &str = "localhost";
const LOOPBACK_V4: (Ipv4Addr, [u8; 4]) = (Ipv4Addr::new(127, 0, 0, 0), [255, 0, 0, 0]);
const LOCAL_V6: Ipv6Addr = Ipv6Addr::LOCALHOST;

/// The development root CA, kept in a directory such as `~/.lokasetu/ca`:
/// `ca.pem` (to trust), `ca.der` (for `lokasetu get`) and `ca-key.pem` (private, mode 0600).
pub struct DevCa {
    pub dir: PathBuf,
    pub cert: CertificateDer<'static>,
    issuer: Issuer<'static, KeyPair>,
}

impl DevCa {
    pub fn default_dir() -> Result<PathBuf> {
        Ok(crate::home()?.join("ca"))
    }

    pub fn cert_pem(dir: &Path) -> PathBuf {
        dir.join("ca.pem")
    }

    pub fn cert_der(dir: &Path) -> PathBuf {
        dir.join("ca.der")
    }

    fn key_pem(dir: &Path) -> PathBuf {
        dir.join("ca-key.pem")
    }

    /// Load the root from `dir`, creating it first if there is none. The flag says whether
    /// it was created, in which case it still has to be trusted.
    pub fn load_or_create(dir: &Path) -> Result<(Self, bool)> {
        if Self::key_pem(dir).exists() {
            return Ok((Self::load(dir)?, false));
        }
        Ok((Self::create(dir)?, true))
    }

    fn params() -> Result<CertificateParams> {
        let mut params = CertificateParams::new(Vec::<String>::new())?;
        let mut name = DistinguishedName::new();
        name.push(DnType::OrganizationName, "Lokasetu");
        name.push(DnType::CommonName, "Lokasetu development root");
        params.distinguished_name = name;
        params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
        params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
        params.name_constraints = Some(NameConstraints {
            permitted_subtrees: vec![
                GeneralSubtree::DnsName(LOCAL_DNS.into()),
                GeneralSubtree::IpAddress(CidrSubnet::V4(LOOPBACK_V4.0.octets(), LOOPBACK_V4.1)),
                GeneralSubtree::IpAddress(CidrSubnet::V6(LOCAL_V6.octets(), [255; 16])),
            ],
            excluded_subtrees: vec![],
        });
        Ok(params)
    }

    fn create(dir: &Path) -> Result<Self> {
        let key = KeyPair::generate()?;
        let mut params = Self::params()?;
        let now = OffsetDateTime::now_utc();
        params.not_before = now - Duration::days(1);
        params.not_after = now + Duration::days(10 * 365);
        let cert = params.self_signed(&key)?;

        std::fs::create_dir_all(dir)?;
        write_private(&Self::key_pem(dir), key.serialize_pem().as_bytes())?;
        std::fs::write(Self::cert_pem(dir), cert.pem())?;
        std::fs::write(Self::cert_der(dir), cert.der())?;
        Ok(Self {
            dir: dir.to_owned(),
            cert: cert.der().clone(),
            issuer: Issuer::new(params, key),
        })
    }

    /// The issuer only needs the root's name, key-identifier method, key usages and key, all
    /// of which `params()` reproduces exactly, so the certificate isn't parsed.
    fn load(dir: &Path) -> Result<Self> {
        let key = KeyPair::from_pem(&std::fs::read_to_string(Self::key_pem(dir))?)?;
        let cert = CertificateDer::from(std::fs::read(Self::cert_der(dir))?);
        Ok(Self {
            dir: dir.to_owned(),
            cert,
            issuer: Issuer::new(Self::params()?, key),
        })
    }

    /// A certificate for localhost, ::1, 127.0.0.1 and `ips` (which must be loopback
    /// addresses), valid for 30 days. Short lifetimes keep it within the limits macOS enforces
    /// for TLS server certificates.
    pub fn issue_local(&self, ips: &[IpAddr]) -> Result<Identity> {
        let key = KeyPair::generate()?;
        let mut params = CertificateParams::new(vec![LOCAL_DNS.to_owned()])?;
        let mut addresses = vec![IpAddr::V4(Ipv4Addr::LOCALHOST), IpAddr::V6(LOCAL_V6)];
        for ip in ips {
            if !ip.is_loopback() {
                return Err(format!(
                    "the development root can't vouch for {ip}, which isn't a loopback address"
                )
                .into());
            }
            if !addresses.contains(ip) {
                addresses.push(*ip);
            }
        }
        params
            .subject_alt_names
            .extend(addresses.into_iter().map(SanType::IpAddress));
        params
            .distinguished_name
            .push(DnType::CommonName, LOCAL_DNS);
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        let now = OffsetDateTime::now_utc();
        params.not_before = now - Duration::hours(1);
        params.not_after = now + Duration::days(30);
        let cert = params.signed_by(&key, &self.issuer)?;
        Ok(Identity {
            chain: vec![cert.der().clone(), self.cert.clone()],
            key: pkcs8(&key),
        })
    }
}
