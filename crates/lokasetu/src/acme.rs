//! Real certificates from Let's Encrypt, proven with DNS-01 challenges through Cloudflare.
//!
//! Settings (environment or `.env.local`, see [`crate::env`]), named as acme.sh names them:
//! `CF_Token` (a Cloudflare API token that can edit the zone's DNS), `CF_Zone_ID`, `LE_EMAIL`,
//! and optionally `ACME_DNS_API=dns_cf`. `LOKASETU_ACME=staging` uses Let's Encrypt's staging
//! environment, whose certificates browsers don't trust but whose rate limits are generous.
//!
//! Certificates and the ACME account are kept under the Lokasetu home (`~/.lokasetu`), keys
//! with mode 0600, and reused until they are 30 days old.

use std::{
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use instant_acme::{
    Account, AccountCredentials, AuthorizationStatus, ChallengeType, Identifier, LetsEncrypt,
    NewAccount, NewOrder, OrderStatus, RetryPolicy,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject};

use crate::{Result, cloudflare::Cloudflare, env::Env, tls::Identity, write_private};

/// Renew certificates older than this. Let's Encrypt certificates last 90 days today, and
/// will get shorter; 30 days leaves room for both.
const RENEW_AFTER: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// How long to give Cloudflare to publish a TXT record before asking Let's Encrypt to check.
const DNS_SETTLE: Duration = Duration::from_secs(10);

pub struct Acme {
    email: String,
    staging: bool,
    home: PathBuf,
    cloudflare: Cloudflare,
}

impl Acme {
    pub fn from_env(env: &Env, home: &Path) -> Result<Self> {
        const WHY: &str = "getting certificates for a provider's `domain`";
        if let Some(api) = env.get("ACME_DNS_API").filter(|api| *api != "dns_cf") {
            return Err(
                format!("ACME_DNS_API={api} isn't supported; only dns_cf (Cloudflare) is").into(),
            );
        }
        Ok(Self {
            email: env.require("LE_EMAIL", WHY)?.to_owned(),
            staging: env.get("LOKASETU_ACME") == Some("staging"),
            home: home.to_owned(),
            cloudflare: Cloudflare::new(
                env.require("CF_Token", WHY)?,
                env.require("CF_Zone_ID", WHY)?,
            )?,
        })
    }

    fn environment(&self) -> &'static str {
        if self.staging {
            "staging"
        } else {
            "production"
        }
    }

    fn directory_url(&self) -> &'static str {
        if self.staging {
            LetsEncrypt::Staging.url()
        } else {
            LetsEncrypt::Production.url()
        }
    }

    /// A certificate for `name` (which may be a wildcard, `*.example.com`), from the cache when
    /// it is fresh enough.
    pub async fn certificate(&self, name: &str) -> Result<Identity> {
        let dir = self
            .home
            .join("certs")
            .join(self.environment())
            .join(name.replace('*', "_wildcard"));
        if let Some(identity) = cached(&dir)? {
            return Ok(identity);
        }

        let zone = self.cloudflare.zone_name().await?;
        let base = name.trim_start_matches("*.");
        if base != zone && !base.ends_with(&format!(".{zone}")) {
            return Err(format!("{name} is not in the Cloudflare zone {zone} (CF_Zone_ID)").into());
        }

        eprintln!(
            "Requesting a certificate for {name} from Let's Encrypt ({})…",
            self.environment()
        );
        let account = self.account().await?;
        let mut order = account
            .new_order(&NewOrder::new(&[Identifier::Dns(name.to_owned())]))
            .await?;

        let mut records = Vec::new();
        let challenged = self.answer_challenges(&mut order, &mut records).await;
        for id in &records {
            if let Err(error) = self.cloudflare.delete_record(id).await {
                eprintln!("warning: couldn't delete the ACME TXT record {id}: {error}");
            }
        }
        challenged?;

        let (key_pem, chain_pem) = (
            order.finalize().await?,
            order.poll_certificate(&RetryPolicy::default()).await?,
        );
        std::fs::create_dir_all(&dir)?;
        let _ = std::fs::remove_file(dir.join("key.pem"));
        write_private(&dir.join("key.pem"), key_pem.as_bytes())?;
        std::fs::write(dir.join("chain.pem"), &chain_pem)?;
        std::fs::write(dir.join("issued"), now_secs().to_string())?;
        eprintln!("Got it; saved in {}.", dir.display());
        identity(&chain_pem, &key_pem)
    }

    /// Publish a TXT record for every pending authorization, then wait for the order.
    /// Record ids are pushed as they are created, so the caller can remove them either way.
    async fn answer_challenges(
        &self,
        order: &mut instant_acme::Order,
        records: &mut Vec<String>,
    ) -> Result<()> {
        let mut authorizations = order.authorizations();
        while let Some(authorization) = authorizations.next().await {
            let mut authorization = authorization?;
            match authorization.status {
                AuthorizationStatus::Pending => {}
                AuthorizationStatus::Valid => continue,
                other => return Err(format!("authorization is {other:?}").into()),
            }
            let mut challenge = authorization
                .challenge(ChallengeType::Dns01)
                .ok_or("Let's Encrypt offered no DNS-01 challenge")?;
            let Identifier::Dns(domain) = challenge.identifier().identifier else {
                return Err("expected a DNS identifier".into());
            };
            let record = format!("_acme-challenge.{domain}");
            let value = challenge.key_authorization().dns_value();
            records.push(self.cloudflare.create_txt(&record, &value).await?);
            eprintln!(
                "Published {record}; waiting {}s for DNS…",
                DNS_SETTLE.as_secs()
            );
            tokio::time::sleep(DNS_SETTLE).await;
            challenge.set_ready().await?;
        }
        match order.poll_ready(&RetryPolicy::default()).await? {
            OrderStatus::Ready => Ok(()),
            status => Err(format!(
                "Let's Encrypt didn't accept the challenge (order is {status:?})"
            )
            .into()),
        }
    }

    /// The saved ACME account, or a new one registered with `LE_EMAIL`.
    async fn account(&self) -> Result<Account> {
        let path = self
            .home
            .join("acme")
            .join(format!("{}.json", self.environment()));
        if let Ok(json) = std::fs::read_to_string(&path) {
            let credentials: AccountCredentials = serde_json::from_str(&json)?;
            return Ok(Account::builder()?.from_credentials(credentials).await?);
        }
        let contact = format!("mailto:{}", self.email);
        let (account, credentials) = Account::builder()?
            .create(
                &NewAccount {
                    contact: &[&contact],
                    terms_of_service_agreed: true,
                    only_return_existing: false,
                },
                self.directory_url().to_owned(),
                None,
            )
            .await?;
        std::fs::create_dir_all(path.parent().unwrap_or(&self.home))?;
        write_private(
            &path,
            serde_json::to_string_pretty(&credentials)?.as_bytes(),
        )?;
        Ok(account)
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn cached(dir: &Path) -> Result<Option<Identity>> {
    let Ok(issued) = std::fs::read_to_string(dir.join("issued")) else {
        return Ok(None);
    };
    let age = now_secs().saturating_sub(issued.trim().parse().unwrap_or(0));
    if age >= RENEW_AFTER.as_secs() {
        return Ok(None);
    }
    let chain = std::fs::read_to_string(dir.join("chain.pem"))?;
    let key = std::fs::read_to_string(dir.join("key.pem"))?;
    identity(&chain, &key).map(Some)
}

fn identity(chain_pem: &str, key_pem: &str) -> Result<Identity> {
    let chain =
        CertificateDer::pem_slice_iter(chain_pem.as_bytes()).collect::<Result<Vec<_>, _>>()?;
    let key = PrivateKeyDer::from_pem_slice(key_pem.as_bytes())?;
    Ok(Identity::new(chain, key))
}
