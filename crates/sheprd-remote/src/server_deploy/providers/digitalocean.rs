//! DigitalOcean REST API v2 adapter.

use super::super::{
    error::Result,
    provider::{AccountCatalog, CreateServerRequest, HttpClient, ServerDeployProvider},
    sizes::{
        CpuArch, Currency, DROPLET_IMAGE, RELAY_TAG, SERVER_TAG, ServerProvider, ServerRegion,
        ServerSize, ServerSummary, SshKeySummary,
    },
};
use serde::{Deserialize, Serialize};

pub const DIGITALOCEAN_API_BASE: &str = "https://api.digitalocean.com/v2";

#[derive(Clone, Debug)]
pub struct DigitalOceanProvider {
    http: HttpClient,
}

impl Default for DigitalOceanProvider {
    fn default() -> Self {
        Self::new(DIGITALOCEAN_API_BASE)
    }
}

impl DigitalOceanProvider {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            http: HttpClient::new(base_url),
        }
    }
}

impl ServerDeployProvider for DigitalOceanProvider {
    fn kind(&self) -> ServerProvider {
        ServerProvider::DigitalOcean
    }

    fn fetch_catalog(&self, token: &str) -> Result<AccountCatalog> {
        #[derive(Deserialize)]
        struct SizesResp {
            #[serde(default)]
            sizes: Vec<RawSize>,
        }
        #[derive(Deserialize)]
        struct RegionsResp {
            #[serde(default)]
            regions: Vec<ServerRegion>,
        }
        #[derive(Deserialize)]
        struct KeysResp {
            #[serde(default)]
            ssh_keys: Vec<RawKey>,
        }
        #[derive(Deserialize)]
        struct DropletsResp {
            #[serde(default)]
            droplets: Vec<RawDroplet>,
        }

        let sizes: SizesResp = self.http.get_json(token, "/sizes?per_page=200")?;
        let regions: RegionsResp = self.http.get_json(token, "/regions?per_page=200")?;
        let ssh_keys = self
            .http
            .get_json::<KeysResp>(token, "/account/keys?per_page=200")
            .map(|r| r.ssh_keys.into_iter().map(RawKey::into_summary).collect())
            .unwrap_or_default();
        let servers = self
            .http
            .get_json::<DropletsResp>(
                token,
                &format!("/droplets?tag_name={SERVER_TAG}&per_page=100"),
            )
            .map(|r| {
                r.droplets
                    .into_iter()
                    .map(RawDroplet::into_summary)
                    .collect()
            })
            .unwrap_or_default();

        let mut available_regions: Vec<ServerRegion> = regions
            .regions
            .into_iter()
            .filter(|r| r.available)
            .collect();
        available_regions.sort_by(|a, b| a.slug.cmp(&b.slug));

        Ok(AccountCatalog {
            sizes: sizes.sizes.into_iter().map(RawSize::into_size).collect(),
            regions: available_regions,
            ssh_keys,
            servers,
        })
    }

    fn list_servers(&self, token: &str) -> Result<Vec<ServerSummary>> {
        #[derive(Deserialize)]
        struct DropletsResp {
            #[serde(default)]
            droplets: Vec<RawDroplet>,
        }
        let resp: DropletsResp = self.http.get_json(
            token,
            &format!("/droplets?tag_name={SERVER_TAG}&per_page=100"),
        )?;
        Ok(resp
            .droplets
            .into_iter()
            .map(RawDroplet::into_summary)
            .collect())
    }

    fn create_server(&self, token: &str, req: &CreateServerRequest) -> Result<ServerSummary> {
        #[derive(Serialize)]
        struct Body<'a> {
            name: &'a str,
            region: &'a str,
            size: &'a str,
            image: &'static str,
            monitoring: bool,
            tags: [&'static str; 2],
            ssh_keys: Vec<u64>,
            user_data: &'a str,
        }
        #[derive(Deserialize)]
        struct Resp {
            droplet: RawDroplet,
        }
        let ssh_key_ids: Vec<u64> = req
            .ssh_keys
            .iter()
            .filter_map(|k| k.id.parse::<u64>().ok())
            .collect();
        let body = Body {
            name: &req.name,
            region: &req.region,
            size: &req.size,
            image: DROPLET_IMAGE,
            monitoring: true,
            tags: [SERVER_TAG, RELAY_TAG],
            ssh_keys: ssh_key_ids,
            user_data: &req.user_data,
        };
        let resp: Resp = self.http.post_json(token, "/droplets", &body)?;
        Ok(resp.droplet.into_summary())
    }

    fn get_server(&self, token: &str, id: &str) -> Result<ServerSummary> {
        #[derive(Deserialize)]
        struct Resp {
            droplet: RawDroplet,
        }
        let resp: Resp = self.http.get_json(token, &format!("/droplets/{id}"))?;
        Ok(resp.droplet.into_summary())
    }

    fn destroy_server(&self, token: &str, id: &str) -> Result<()> {
        self.http.delete(token, &format!("/droplets/{id}"))
    }
}

#[derive(Deserialize)]
struct RawSize {
    slug: String,
    memory: u32,
    vcpus: u32,
    disk: u32,
    price_monthly: f64,
    price_hourly: f64,
    #[serde(default)]
    regions: Vec<String>,
    #[serde(default)]
    available: bool,
    #[serde(default)]
    description: String,
}

impl RawSize {
    fn into_size(self) -> ServerSize {
        ServerSize {
            slug: self.slug,
            memory_mb: self.memory,
            vcpus: self.vcpus,
            disk_gb: self.disk,
            price_monthly: self.price_monthly,
            price_hourly: self.price_hourly,
            regions: self.regions,
            available: self.available,
            description: self.description,
            currency: Currency::Usd,
            architecture: CpuArch::X86_64,
        }
    }
}

#[derive(Deserialize)]
struct RawKey {
    id: u64,
    name: String,
    #[serde(default)]
    fingerprint: String,
    #[serde(default)]
    public_key: Option<String>,
}

impl RawKey {
    fn into_summary(self) -> SshKeySummary {
        SshKeySummary {
            id: self.id.to_string(),
            name: self.name,
            fingerprint: self.fingerprint,
            public_key: self.public_key,
        }
    }
}

#[derive(Deserialize)]
struct RawDroplet {
    id: u64,
    name: String,
    status: String,
    #[serde(default)]
    memory: u32,
    #[serde(default)]
    vcpus: u32,
    #[serde(default)]
    size_slug: String,
    #[serde(default)]
    created_at: String,
    #[serde(default)]
    region: Option<RawRegion>,
    #[serde(default)]
    networks: Option<RawNetworks>,
}

#[derive(Deserialize)]
struct RawRegion {
    slug: String,
}

#[derive(Deserialize)]
struct RawNetworks {
    #[serde(default)]
    v4: Vec<RawNetworkV4>,
}

#[derive(Deserialize)]
struct RawNetworkV4 {
    ip_address: String,
    #[serde(rename = "type")]
    kind: String,
}

impl RawDroplet {
    fn into_summary(self) -> ServerSummary {
        let ipv4 = self
            .networks
            .and_then(|n| n.v4.into_iter().find(|net| net.kind == "public"))
            .map(|net| net.ip_address);
        ServerSummary {
            provider: ServerProvider::DigitalOcean,
            id: self.id.to_string(),
            name: self.name,
            status: self.status,
            region: self.region.map(|r| r.slug).unwrap_or_default(),
            size_slug: self.size_slug,
            vcpus: self.vcpus,
            memory_mb: self.memory,
            ipv4,
            created_at: self.created_at,
        }
    }
}
