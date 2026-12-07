//! Linode / Akamai Cloud REST API v4 adapter.
//! Filters regions by `Metadata` capability (required for cloud-init), passes
//! gzip + base64 `metadata.user_data` (keeping well below Linode's 16 KiB limit),
//! sends SSH public keys via `authorized_keys`, and generates an ephemeral strong
//! `root_pass` required by the Linode create API.

use super::super::{
    cloud_init::gzip_cloud_init,
    error::{Error, Result},
    provider::{AccountCatalog, CreateServerRequest, HttpClient, ServerDeployProvider},
    sizes::{
        CpuArch, Currency, RELAY_TAG, SERVER_TAG, ServerProvider, ServerRegion, ServerSize,
        ServerSummary, SshKeySummary,
    },
};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use serde::{Deserialize, Serialize};

pub const LINODE_API_BASE: &str = "https://api.linode.com/v4";
const LINODE_IMAGE: &str = "linode/ubuntu24.04";

#[derive(Clone, Debug)]
pub struct LinodeProvider {
    http: HttpClient,
}

impl Default for LinodeProvider {
    fn default() -> Self {
        Self::new(LINODE_API_BASE)
    }
}

impl LinodeProvider {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            http: HttpClient::new(base_url),
        }
    }
}

impl ServerDeployProvider for LinodeProvider {
    fn kind(&self) -> ServerProvider {
        ServerProvider::Linode
    }

    fn fetch_catalog(&self, token: &str) -> Result<AccountCatalog> {
        #[derive(Deserialize)]
        struct TypesResp {
            #[serde(default)]
            data: Vec<RawType>,
        }
        #[derive(Deserialize)]
        struct RegionsResp {
            #[serde(default)]
            data: Vec<RawRegion>,
        }
        #[derive(Deserialize)]
        struct KeysResp {
            #[serde(default)]
            data: Vec<RawKey>,
        }
        #[derive(Deserialize)]
        struct InstancesResp {
            #[serde(default)]
            data: Vec<RawInstance>,
        }

        let types: TypesResp = self.http.get_json(token, "/linode/types?page_size=200")?;
        let regions_resp: RegionsResp = self.http.get_json(token, "/regions?page_size=200")?;
        let ssh_keys = self
            .http
            .get_json::<KeysResp>(token, "/profile/sshkeys?page_size=100")
            .map(|r| r.data.into_iter().map(RawKey::into_summary).collect())
            .unwrap_or_default();
        let servers = self
            .http
            .get_json::<InstancesResp>(token, "/linode/instances?page_size=100")
            .map(|r| {
                r.data
                    .into_iter()
                    .filter(|inst| inst.tags.iter().any(|t| t == SERVER_TAG))
                    .map(RawInstance::into_summary)
                    .collect()
            })
            .unwrap_or_default();

        // Only regions supporting cloud-init Metadata can run our bootstrap.
        let mut regions: Vec<ServerRegion> = regions_resp
            .data
            .into_iter()
            .filter(|r| {
                r.status == "ok"
                    && r.capabilities.iter().any(|c| c == "Metadata")
                    && r.capabilities.iter().any(|c| c == "Linodes")
            })
            .map(|r| ServerRegion {
                slug: r.id,
                name: if r.label.is_empty() {
                    r.country.to_uppercase()
                } else {
                    r.label
                },
                available: true,
            })
            .collect();
        regions.sort_by(|a, b| a.slug.cmp(&b.slug));

        let sizes = types
            .data
            .into_iter()
            .filter(|t| t.class != "gpu" && t.memory >= ServerSize::MIN_MEMORY_MB)
            .map(RawType::into_size)
            .collect();

        Ok(AccountCatalog {
            sizes,
            regions,
            ssh_keys,
            servers,
        })
    }

    fn list_servers(&self, token: &str) -> Result<Vec<ServerSummary>> {
        #[derive(Deserialize)]
        struct InstancesResp {
            #[serde(default)]
            data: Vec<RawInstance>,
        }
        let resp: InstancesResp = self
            .http
            .get_json(token, "/linode/instances?page_size=100")?;
        Ok(resp
            .data
            .into_iter()
            .filter(|inst| inst.tags.iter().any(|t| t == SERVER_TAG))
            .map(RawInstance::into_summary)
            .collect())
    }

    fn create_server(&self, token: &str, req: &CreateServerRequest) -> Result<ServerSummary> {
        #[derive(Serialize)]
        struct Metadata {
            user_data: String,
        }
        #[derive(Serialize)]
        struct Body<'a> {
            label: &'a str,
            region: &'a str,
            #[serde(rename = "type")]
            plan_type: &'a str,
            image: &'static str,
            root_pass: String,
            booted: bool,
            tags: [&'static str; 2],
            #[serde(skip_serializing_if = "Vec::is_empty")]
            authorized_keys: Vec<String>,
            metadata: Metadata,
        }

        let gz = gzip_cloud_init(&req.user_data)?;
        let user_data_b64 = BASE64.encode(gz);
        let authorized_keys: Vec<String> = req
            .ssh_keys
            .iter()
            .filter_map(|k| k.public_key.clone())
            .filter(|k| !k.trim().is_empty())
            .collect();
        let body = Body {
            label: &req.name,
            region: &req.region,
            plan_type: &req.size,
            image: LINODE_IMAGE,
            root_pass: ephemeral_root_password()?,
            booted: true,
            tags: [SERVER_TAG, RELAY_TAG],
            authorized_keys,
            metadata: Metadata {
                user_data: user_data_b64,
            },
        };
        let resp: RawInstance = self.http.post_json(token, "/linode/instances", &body)?;
        Ok(resp.into_summary())
    }

    fn get_server(&self, token: &str, id: &str) -> Result<ServerSummary> {
        let resp: RawInstance = self
            .http
            .get_json(token, &format!("/linode/instances/{id}"))?;
        Ok(resp.into_summary())
    }

    fn destroy_server(&self, token: &str, id: &str) -> Result<()> {
        self.http.delete(token, &format!("/linode/instances/{id}"))
    }
}

/// Generates a strong ephemeral password satisfying Linode's complexity policy
/// (upper, lower, digit, symbol, >= 24 chars). Never stored or logged.
fn ephemeral_root_password() -> Result<String> {
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes).map_err(Error::Entropy)?;
    let encoded = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
    Ok(format!("Sh9!{encoded}aZ"))
}

#[derive(Deserialize)]
struct RawRegion {
    id: String,
    #[serde(default)]
    label: String,
    #[serde(default)]
    country: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    capabilities: Vec<String>,
}

#[derive(Deserialize)]
struct RawPrice {
    #[serde(default)]
    hourly: f64,
    #[serde(default)]
    monthly: f64,
}

#[derive(Deserialize)]
struct RawType {
    id: String,
    #[serde(default)]
    label: String,
    #[serde(default)]
    class: String,
    memory: u32,
    vcpus: u32,
    disk: u32,
    #[serde(default)]
    price: Option<RawPrice>,
}

impl RawType {
    fn into_size(self) -> ServerSize {
        let (price_hourly, price_monthly) =
            self.price.map_or((0.0, 0.0), |p| (p.hourly, p.monthly));
        let desc = match self.class.as_str() {
            "dedicated" => "Dedicated CPU".to_owned(),
            "highmem" => "High Memory".to_owned(),
            "premium" => "Premium CPU".to_owned(),
            "standard" => "Shared CPU".to_owned(),
            "nanode" => "Nanode".to_owned(),
            _ => self.label,
        };
        ServerSize {
            slug: self.id,
            memory_mb: self.memory,
            vcpus: self.vcpus,
            // Linode reports disk in MB.
            disk_gb: self.disk / 1024,
            price_monthly,
            price_hourly,
            regions: Vec::new(),
            available: true,
            description: desc,
            currency: Currency::Usd,
            architecture: CpuArch::X86_64,
        }
    }
}

#[derive(Deserialize)]
struct RawKey {
    id: u64,
    label: String,
    #[serde(default)]
    ssh_key: String,
}

impl RawKey {
    fn into_summary(self) -> SshKeySummary {
        SshKeySummary {
            id: self.id.to_string(),
            name: self.label,
            fingerprint: String::new(),
            public_key: Some(self.ssh_key),
        }
    }
}

#[derive(Deserialize)]
struct RawSpecs {
    #[serde(default)]
    memory: u32,
    #[serde(default)]
    vcpus: u32,
}

#[derive(Deserialize)]
struct RawInstance {
    id: u64,
    label: String,
    status: String,
    #[serde(default)]
    region: String,
    #[serde(rename = "type", default)]
    plan_type: String,
    #[serde(default)]
    ipv4: Vec<String>,
    #[serde(default)]
    created: String,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    specs: Option<RawSpecs>,
}

impl RawInstance {
    fn into_summary(self) -> ServerSummary {
        let (vcpus, memory_mb) = self.specs.map_or((0, 0), |s| (s.vcpus, s.memory));
        let ipv4 = self
            .ipv4
            .into_iter()
            .find(|ip| !ip.is_empty() && ip != "0.0.0.0");
        ServerSummary {
            provider: ServerProvider::Linode,
            id: self.id.to_string(),
            name: self.label,
            status: self.status,
            region: self.region,
            size_slug: self.plan_type,
            vcpus,
            memory_mb,
            ipv4,
            created_at: self.created,
        }
    }
}
