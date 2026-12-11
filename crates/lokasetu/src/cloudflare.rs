//! The few Cloudflare API calls Lokasetu needs: read a zone, and add or remove TXT records
//! for ACME DNS challenges. Authenticated with an API token that can edit the zone's DNS.

use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper_rustls::HttpsConnector;
use hyper_util::{
    client::legacy::{Client, connect::HttpConnector},
    rt::TokioExecutor,
};
use serde_json::{Value, json};

use crate::Result;

const API: &str = "https://api.cloudflare.com/client/v4";

pub struct Cloudflare {
    token: String,
    zone_id: String,
    client: Client<HttpsConnector<HttpConnector>, Full<Bytes>>,
}

impl Cloudflare {
    pub fn new(token: &str, zone_id: &str) -> Result<Self> {
        crate::install_crypto();
        let connector = hyper_rustls::HttpsConnectorBuilder::new()
            .with_platform_verifier()
            .https_only()
            .enable_http1()
            .build();
        Ok(Self {
            token: token.to_owned(),
            zone_id: zone_id.to_owned(),
            client: Client::builder(TokioExecutor::new()).build(connector),
        })
    }

    async fn call(&self, method: http::Method, path: &str, body: Option<Value>) -> Result<Value> {
        let request = http::Request::builder()
            .method(method.clone())
            .uri(format!("{API}{path}"))
            .header(
                http::header::AUTHORIZATION,
                format!("Bearer {}", self.token),
            )
            .header(http::header::CONTENT_TYPE, "application/json")
            .body(Full::new(
                body.map_or_else(Bytes::new, |b| Bytes::from(b.to_string())),
            ))?;
        let response = self.client.request(request).await?;
        let status = response.status();
        let bytes = response.into_body().collect().await?.to_bytes();
        let value: Value = serde_json::from_slice(&bytes)
            .map_err(|_| format!("Cloudflare {method} {path}: {status}, not JSON"))?;
        if value["success"].as_bool() != Some(true) {
            let errors: Vec<String> = value["errors"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|e| format!("{} ({})", e["message"].as_str().unwrap_or("?"), e["code"]))
                .collect();
            return Err(format!(
                "Cloudflare {method} {path}: {status}: {}",
                errors.join(", ")
            )
            .into());
        }
        Ok(value["result"].clone())
    }

    /// The zone's domain, such as `example.com`.
    pub async fn zone_name(&self) -> Result<String> {
        let zone = self
            .call(http::Method::GET, &format!("/zones/{}", self.zone_id), None)
            .await?;
        Ok(zone["name"]
            .as_str()
            .ok_or("Cloudflare returned a zone without a name")?
            .to_owned())
    }

    /// Add a TXT record and return its id.
    pub async fn create_txt(&self, name: &str, content: &str) -> Result<String> {
        let body = json!({ "type": "TXT", "name": name, "content": content, "ttl": 60,
                           "comment": "lokasetu ACME challenge; safe to delete" });
        let record = self
            .call(
                http::Method::POST,
                &format!("/zones/{}/dns_records", self.zone_id),
                Some(body),
            )
            .await?;
        Ok(record["id"]
            .as_str()
            .ok_or("Cloudflare returned a record without an id")?
            .to_owned())
    }

    pub async fn delete_record(&self, id: &str) -> Result<()> {
        self.call(
            http::Method::DELETE,
            &format!("/zones/{}/dns_records/{id}", self.zone_id),
            None,
        )
        .await?;
        Ok(())
    }
}
