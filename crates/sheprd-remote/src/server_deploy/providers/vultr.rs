//! Vultr REST API v2 adapter.
//! Resolves Ubuntu 24.04 LTS x64 `os_id` dynamically (with fallback 2284),
//! base64-encodes `user_data`, handles UUID instance/SSH-key IDs, and filters
//! Vultr's placeholder `"0.0.0.0"` IP while provisioning.

use super::super::{
    error::Result,
    provider::{AccountCatalog, CreateServerRequest, HttpClient, ServerDeployProvider},
    sizes::{
        CpuArch, Currency, RELAY_TAG, SERVER_TAG, ServerProvider, ServerRegion, ServerSize,
        ServerSummary, SshKeySummary,
    },
};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use serde::{Deserialize, Serialize};

pub const VULTR_API_BASE: &str = "https://api.vultr.com/v2";
const FALLBACK_UBUNTU_24_OS_ID: u32 = 2284;

#[derive(Clone, Debug)]
pub struct VultrProvider {
    http: HttpClient,
}

impl Default for VultrProvider {
    fn default() -> Self {
        Self::new(VULTR_API_BASE)
    }
}

impl VultrProvider {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            http: HttpClient::new(base_url),
        }
    }

    fn resolve_ubuntu_os_id(&self, token: &str) -> u32 {
        #[derive(Deserialize)]
        struct OsResp {
            #[serde(default)]
            os: Vec<RawOs>,
        }
        #[derive(Deserialize)]
        struct RawOs {
            id: u32,
            #[serde(default)]
            name: String,
            #[serde(default)]
            arch: String,
            #[serde(default)]
            family: String,
        }
        self.http
            .get_json::<OsResp>(token, "/os?per_page=200")
            .ok()
            .and_then(|r| {
                r.os.into_iter().find(|os| {
                    os.family.eq_ignore_ascii_case("ubuntu")
                        && os.name.contains("24.04")
                        && os.arch.eq_ignore_ascii_case("x64")
                })
            })
            .map_or(FALLBACK_UBUNTU_24_OS_ID, |os| os.id)
    }
}

impl ServerDeployProvider for VultrProvider {
    fn kind(&self) -> ServerProvider {
        ServerProvider::Vultr
    }

    fn fetch_catalog(&self, token: &str) -> Result<AccountCatalog> {
        #[derive(Deserialize)]
        struct PlansResp {
            #[serde(default)]
            plans: Vec<RawPlan>,
        }
        #[derive(Deserialize)]
        struct RegionsResp {
            #[serde(default)]
            regions: Vec<RawRegion>,
        }
        #[derive(Deserialize)]
        struct KeysResp {
            #[serde(default)]
            ssh_keys: Vec<RawKey>,
        }
        #[derive(Deserialize)]
        struct InstancesResp {
            #[serde(default)]
            instances: Vec<RawInstance>,
        }

        let plans: PlansResp = self.http.get_json(token, "/plans?per_page=500")?;
        let regions_resp: RegionsResp = self.http.get_json(token, "/regions?per_page=200")?;
        let ssh_keys = self
            .http
            .get_json::<KeysResp>(token, "/ssh-keys?per_page=200")
            .map(|r| r.ssh_keys.into_iter().map(RawKey::into_summary).collect())
            .unwrap_or_default();
        let servers = self
            .http
            .get_json::<InstancesResp>(token, &format!("/instances?tag={SERVER_TAG}&per_page=100"))
            .map(|r| {
                r.instances
                    .into_iter()
                    .map(RawInstance::into_summary)
                    .collect()
            })
            .unwrap_or_default();

        let mut regions: Vec<ServerRegion> = regions_resp
            .regions
            .into_iter()
            .map(|r| {
                let label = if r.city.is_empty() {
                    r.id.clone()
                } else if r.country.is_empty() {
                    r.city
                } else {
                    format!("{} ({})", r.city, r.country)
                };
                ServerRegion {
                    slug: r.id,
                    name: label,
                    available: true,
                }
            })
            .collect();
        regions.sort_by(|a, b| a.slug.cmp(&b.slug));

        let sizes = plans
            .plans
            .into_iter()
            .filter(|p| p.ram >= ServerSize::MIN_MEMORY_MB && !p.plan_type.starts_with("vcg"))
            .map(RawPlan::into_size)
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
            instances: Vec<RawInstance>,
        }
        let resp: InstancesResp = self
            .http
            .get_json(token, &format!("/instances?tag={SERVER_TAG}&per_page=100"))?;
        Ok(resp
            .instances
            .into_iter()
            .map(RawInstance::into_summary)
            .collect())
    }

    fn create_server(&self, token: &str, req: &CreateServerRequest) -> Result<ServerSummary> {
        #[derive(Serialize)]
        struct Body<'a> {
            region: &'a str,
            plan: &'a str,
            os_id: u32,
            label: &'a str,
            hostname: &'a str,
            tags: [&'static str; 2],
            #[serde(skip_serializing_if = "Vec::is_empty")]
            sshkey_id: Vec<String>,
            user_data: String,
        }
        #[derive(Deserialize)]
        struct Resp {
            instance: RawInstance,
        }

        let os_id = self.resolve_ubuntu_os_id(token);
        let sshkey_id: Vec<String> = req.ssh_keys.iter().map(|k| k.id.clone()).collect();
        let body = Body {
            region: &req.region,
            plan: &req.size,
            os_id,
            label: &req.name,
            hostname: &req.name,
            tags: [SERVER_TAG, RELAY_TAG],
            sshkey_id,
            user_data: BASE64.encode(req.user_data.as_bytes()),
        };
        let resp: Resp = self.http.post_json(token, "/instances", &body)?;
        Ok(resp.instance.into_summary())
    }

    fn get_server(&self, token: &str, id: &str) -> Result<ServerSummary> {
        #[derive(Deserialize)]
        struct Resp {
            instance: RawInstance,
        }
        let resp: Resp = self.http.get_json(token, &format!("/instances/{id}"))?;
        Ok(resp.instance.into_summary())
    }

    fn destroy_server(&self, token: &str, id: &str) -> Result<()> {
        self.http.delete(token, &format!("/instances/{id}"))
    }
}

#[derive(Deserialize)]
struct RawRegion {
    id: String,
    #[serde(default)]
    city: String,
    #[serde(default)]
    country: String,
}

#[derive(Deserialize)]
struct RawPlan {
    id: String,
    vcpu_count: u32,
    ram: u32,
    disk: u32,
    monthly_cost: f64,
    #[serde(default)]
    hourly_cost: Option<f64>,
    #[serde(rename = "type", default)]
    plan_type: String,
    #[serde(default)]
    locations: Vec<String>,
}

impl RawPlan {
    fn into_size(self) -> ServerSize {
        let hourly = self.hourly_cost.unwrap_or(self.monthly_cost / 672.0);
        let desc = match self.plan_type.as_str() {
            "voc-c" => "CPU Optimized".to_owned(),
            "voc-g" => "General Purpose".to_owned(),
            "voc-m" => "Memory Optimized".to_owned(),
            "voc-s" => "Storage Optimized".to_owned(),
            "vhf" => "High Frequency".to_owned(),
            "vhp" => "High Performance".to_owned(),
            "vc2" => "Regular Cloud".to_owned(),
            other => other.to_owned(),
        };
        ServerSize {
            slug: self.id,
            memory_mb: self.ram,
            vcpus: self.vcpu_count,
            disk_gb: self.disk,
            price_monthly: self.monthly_cost,
            price_hourly: hourly,
            regions: self.locations,
            available: true,
            description: desc,
            currency: Currency::Usd,
            architecture: CpuArch::X86_64,
        }
    }
}

#[derive(Deserialize)]
struct RawKey {
    id: String,
    name: String,
    #[serde(default)]
    ssh_key: Option<String>,
}

impl RawKey {
    fn into_summary(self) -> SshKeySummary {
        SshKeySummary {
            id: self.id,
            name: self.name,
            fingerprint: String::new(),
            public_key: self.ssh_key,
        }
    }
}

#[derive(Deserialize)]
struct RawInstance {
    id: String,
    #[serde(default)]
    label: String,
    #[serde(default)]
    hostname: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    region: String,
    #[serde(default)]
    plan: String,
    #[serde(default)]
    vcpu_count: u32,
    #[serde(default)]
    ram: u32,
    #[serde(default)]
    main_ip: String,
    #[serde(default)]
    date_created: String,
}

impl RawInstance {
    fn into_summary(self) -> ServerSummary {
        let name = if self.label.trim().is_empty() {
            self.hostname
        } else {
            self.label
        };
        let ipv4 = Some(self.main_ip).filter(|ip| !ip.is_empty() && ip != "0.0.0.0");
        ServerSummary {
            provider: ServerProvider::Vultr,
            id: self.id,
            name,
            status: self.status,
            region: self.region,
            size_slug: self.plan,
            vcpus: self.vcpu_count,
            memory_mb: self.ram,
            ipv4,
            created_at: self.date_created,
        }
    }
}
