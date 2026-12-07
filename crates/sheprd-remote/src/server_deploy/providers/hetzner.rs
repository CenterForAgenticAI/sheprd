//! Hetzner Cloud REST API v1 adapter.
//! Supports both Ampere ARM64 (`cax*`) and x86 Shared/Dedicated (`cpx*`/`ccx*`),
//! EUR pricing, per-location availability, and `sheprd-server=true` labels.

use super::super::{
    error::Result,
    provider::{AccountCatalog, CreateServerRequest, HttpClient, ServerDeployProvider},
    sizes::{
        CpuArch, Currency, RELAY_TAG, SERVER_TAG, ServerProvider, ServerRegion, ServerSize,
        ServerSummary, SshKeySummary,
    },
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const HETZNER_API_BASE: &str = "https://api.hetzner.cloud/v1";
const HETZNER_IMAGE: &str = "ubuntu-24.04";

#[derive(Clone, Debug)]
pub struct HetznerProvider {
    http: HttpClient,
}

impl Default for HetznerProvider {
    fn default() -> Self {
        Self::new(HETZNER_API_BASE)
    }
}

impl HetznerProvider {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            http: HttpClient::new(base_url),
        }
    }
}

impl ServerDeployProvider for HetznerProvider {
    fn kind(&self) -> ServerProvider {
        ServerProvider::Hetzner
    }

    fn fetch_catalog(&self, token: &str) -> Result<AccountCatalog> {
        #[derive(Deserialize)]
        struct TypesResp {
            #[serde(default)]
            server_types: Vec<RawServerType>,
        }
        #[derive(Deserialize)]
        struct LocationsResp {
            #[serde(default)]
            locations: Vec<RawLocation>,
        }
        #[derive(Deserialize)]
        struct KeysResp {
            #[serde(default)]
            ssh_keys: Vec<RawKey>,
        }
        #[derive(Deserialize)]
        struct ServersResp {
            #[serde(default)]
            servers: Vec<RawServer>,
        }

        let types: TypesResp = self.http.get_json(token, "/server_types?per_page=100")?;
        let locations: LocationsResp = self.http.get_json(token, "/locations?per_page=100")?;
        let ssh_keys = self
            .http
            .get_json::<KeysResp>(token, "/ssh_keys?per_page=100")
            .map(|r| r.ssh_keys.into_iter().map(RawKey::into_summary).collect())
            .unwrap_or_default();
        let servers = self
            .http
            .get_json::<ServersResp>(
                token,
                &format!("/servers?label_selector={SERVER_TAG}%3Dtrue&per_page=100"),
            )
            .map(|r| r.servers.into_iter().map(RawServer::into_summary).collect())
            .unwrap_or_default();

        let mut regions: Vec<ServerRegion> = locations
            .locations
            .into_iter()
            .map(|loc| ServerRegion {
                slug: loc.name,
                name: if loc.description.is_empty() {
                    loc.city
                } else {
                    loc.description
                },
                available: true,
            })
            .collect();
        regions.sort_by(|a, b| a.slug.cmp(&b.slug));

        let sizes = types
            .server_types
            .into_iter()
            .filter(|t| !t.deprecated)
            .map(RawServerType::into_size)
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
        struct ServersResp {
            #[serde(default)]
            servers: Vec<RawServer>,
        }
        let resp: ServersResp = self.http.get_json(
            token,
            &format!("/servers?label_selector={SERVER_TAG}%3Dtrue&per_page=100"),
        )?;
        Ok(resp
            .servers
            .into_iter()
            .map(RawServer::into_summary)
            .collect())
    }

    fn create_server(&self, token: &str, req: &CreateServerRequest) -> Result<ServerSummary> {
        #[derive(Serialize)]
        struct PublicNet {
            enable_ipv4: bool,
            enable_ipv6: bool,
        }
        #[derive(Serialize)]
        struct Body<'a> {
            name: &'a str,
            server_type: &'a str,
            location: &'a str,
            image: &'static str,
            start_after_create: bool,
            public_net: PublicNet,
            labels: BTreeMap<&'static str, &'static str>,
            #[serde(skip_serializing_if = "Vec::is_empty")]
            ssh_keys: Vec<u64>,
            user_data: &'a str,
        }
        #[derive(Deserialize)]
        struct Resp {
            server: RawServer,
        }

        let mut labels = BTreeMap::new();
        labels.insert(SERVER_TAG, "true");
        labels.insert(RELAY_TAG, "true");
        let ssh_keys: Vec<u64> = req
            .ssh_keys
            .iter()
            .filter_map(|k| k.id.parse::<u64>().ok())
            .collect();
        let body = Body {
            name: &req.name,
            server_type: &req.size,
            location: &req.region,
            image: HETZNER_IMAGE,
            start_after_create: true,
            public_net: PublicNet {
                enable_ipv4: true,
                enable_ipv6: true,
            },
            labels,
            ssh_keys,
            user_data: &req.user_data,
        };
        let resp: Resp = self.http.post_json(token, "/servers", &body)?;
        Ok(resp.server.into_summary())
    }

    fn get_server(&self, token: &str, id: &str) -> Result<ServerSummary> {
        #[derive(Deserialize)]
        struct Resp {
            server: RawServer,
        }
        let resp: Resp = self.http.get_json(token, &format!("/servers/{id}"))?;
        Ok(resp.server.into_summary())
    }

    fn destroy_server(&self, token: &str, id: &str) -> Result<()> {
        self.http.delete(token, &format!("/servers/{id}"))
    }
}

#[derive(Deserialize)]
struct RawLocation {
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    city: String,
}

#[derive(Deserialize)]
struct RawPriceAmount {
    #[serde(default)]
    gross: String,
    #[serde(default)]
    net: String,
}

impl RawPriceAmount {
    fn parse(&self) -> f64 {
        self.net
            .parse::<f64>()
            .or_else(|_| self.gross.parse::<f64>())
            .unwrap_or(0.0)
    }
}

#[derive(Deserialize)]
struct RawPrice {
    location: String,
    price_hourly: RawPriceAmount,
    price_monthly: RawPriceAmount,
}

#[derive(Deserialize)]
struct RawServerType {
    name: String,
    #[serde(default)]
    description: String,
    cores: u32,
    memory: f64,
    disk: u32,
    #[serde(default)]
    deprecated: bool,
    #[serde(default)]
    architecture: String,
    #[serde(default)]
    cpu_type: String,
    #[serde(default)]
    prices: Vec<RawPrice>,
}

impl RawServerType {
    fn into_size(self) -> ServerSize {
        let arch = if self.architecture.eq_ignore_ascii_case("arm") {
            CpuArch::Arm64
        } else {
            CpuArch::X86_64
        };
        let regions: Vec<String> = self.prices.iter().map(|p| p.location.clone()).collect();
        let first_price = self.prices.first();
        let price_monthly = first_price.map_or(0.0, |p| p.price_monthly.parse());
        let price_hourly = first_price.map_or(0.0, |p| p.price_hourly.parse());
        let desc = match (arch, self.cpu_type.as_str()) {
            (CpuArch::Arm64, _) => "Ampere ARM64".to_owned(),
            (CpuArch::X86_64, "dedicated") => "Dedicated x86".to_owned(),
            (CpuArch::X86_64, "shared") => "Shared x86".to_owned(),
            _ => self.description,
        };
        ServerSize {
            slug: self.name,
            memory_mb: (self.memory * 1024.0).round() as u32,
            vcpus: self.cores,
            disk_gb: self.disk,
            price_monthly,
            price_hourly,
            regions,
            available: !self.prices.is_empty(),
            description: desc,
            currency: Currency::Eur,
            architecture: arch,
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
struct RawServer {
    id: u64,
    name: String,
    status: String,
    #[serde(default)]
    created: String,
    #[serde(default)]
    datacenter: Option<RawDatacenter>,
    #[serde(default)]
    server_type: Option<RawSummaryType>,
    #[serde(default)]
    public_net: Option<RawPublicNet>,
}

#[derive(Deserialize)]
struct RawDatacenter {
    #[serde(default)]
    location: Option<RawLocName>,
}

#[derive(Deserialize)]
struct RawLocName {
    name: String,
}

#[derive(Deserialize)]
struct RawSummaryType {
    name: String,
    #[serde(default)]
    cores: u32,
    #[serde(default)]
    memory: f64,
}

#[derive(Deserialize)]
struct RawPublicNet {
    #[serde(default)]
    ipv4: Option<RawIpv4>,
}

#[derive(Deserialize)]
struct RawIpv4 {
    ip: String,
}

impl RawServer {
    fn into_summary(self) -> ServerSummary {
        let (size_slug, vcpus, memory_mb) = match self.server_type {
            Some(st) => (st.name, st.cores, (st.memory * 1024.0).round() as u32),
            None => (String::new(), 0, 0),
        };
        let region = self
            .datacenter
            .and_then(|d| d.location)
            .map(|l| l.name)
            .unwrap_or_default();
        let ipv4 = self
            .public_net
            .and_then(|n| n.ipv4)
            .map(|v| v.ip)
            .filter(|ip| !ip.is_empty());
        ServerSummary {
            provider: ServerProvider::Hetzner,
            id: self.id.to_string(),
            name: self.name,
            status: self.status,
            region,
            size_slug,
            vcpus,
            memory_mb,
            ipv4,
            created_at: self.created,
        }
    }
}
