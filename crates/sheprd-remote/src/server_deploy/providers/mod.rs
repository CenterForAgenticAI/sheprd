//! Concrete VPS provider adapters implementing `ServerDeployProvider`.

pub mod digitalocean;
pub mod hetzner;
pub mod linode;
pub mod vultr;

pub use digitalocean::{DIGITALOCEAN_API_BASE, DigitalOceanProvider};
pub use hetzner::{HETZNER_API_BASE, HetznerProvider};
pub use linode::{LINODE_API_BASE, LinodeProvider};
pub use vultr::{VULTR_API_BASE, VultrProvider};
