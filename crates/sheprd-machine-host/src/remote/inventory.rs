//! Read-only discovery through the running desktop's existing connections.
//! Both calls block and belong on a worker.

use sheprd_control_protocol::{
    protocol::{
        Call, Caller, Request, Response,
        app::{self, WindowInfo, WindowOp},
        tabs::{self, TabOp},
    },
    socket,
};
use std::collections::HashMap;

pub use sheprd_control_protocol::protocol::tabs::{GuestOs, MachineInfo, MachineState};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Control(#[from] sheprd_control_protocol::Error),
    #[error("Could not locate Sheprd’s state directory")]
    MissingState,
    #[error("Unexpected reply from Sheprd")]
    Unexpected,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Host {
    pub id: String,
    pub label: String,
    pub status: String,
    /// The window whose connection serves this host.
    pub window: u64,
}

impl Host {
    pub fn online(&self) -> bool {
        self.status == "online"
    }

    fn request(&self) -> Request {
        Request::Tab(Call {
            caller: Caller {
                window: Some(self.window),
                ..Caller::default()
            },
            op: TabOp::MachineOn {
                host: self.id.clone(),
                request: Box::new(TabOp::MachineList),
            },
        })
    }

    pub fn machines(&self) -> Result<Vec<MachineInfo>, Error> {
        match call(self.request())? {
            Response::Tab {
                reply: tabs::Reply::Machines { machines, .. },
            } => Ok(machines),
            _ => Err(Error::Unexpected),
        }
    }
}

fn call(request: Request) -> Result<Response, Error> {
    let state = sheprd_client::local_path::state_dir().ok_or(Error::MissingState)?;
    let path = socket::address(&state)?;
    match socket::call(&path, &request)? {
        Response::Error { code, message } => {
            Err(sheprd_control_protocol::Error::Rejected { code, message }.into())
        }
        reply => Ok(reply),
    }
}

pub fn hosts() -> Result<Vec<Host>, Error> {
    match call(Request::Window(Call {
        caller: Caller::default(),
        op: WindowOp::List,
    }))? {
        Response::App {
            reply: app::Reply::Windows { windows },
        } => Ok(remote_hosts(windows)),
        _ => Err(Error::Unexpected),
    }
}

/// Keep sidebar order, preferring a window that can reach the host. The
/// local broker already supplies this computer, even without a desktop.
fn remote_hosts(windows: Vec<WindowInfo>) -> Vec<Host> {
    let mut positions = HashMap::new();
    let mut hosts: Vec<Host> = Vec::new();
    for window in windows {
        for info in window.hosts {
            if info.id == "local" {
                continue;
            }
            let index = *positions.entry(info.id.clone()).or_insert(hosts.len());
            let host = Host {
                id: info.id,
                label: info.label,
                status: info.status,
                window: window.id,
            };
            if let Some(existing) = hosts.get_mut(index) {
                if !existing.online() && host.online() {
                    *existing = host;
                }
            } else {
                hosts.push(host);
            }
        }
    }
    hosts
}

#[cfg(test)]
mod tests {
    use crate::remote::inventory::{WindowInfo, remote_hosts};
    use serde_json::json;
    use sheprd_control_protocol::protocol::{Call, Caller, Request, tabs::TabOp};

    fn window(id: u64, status: &str) -> serde_json::Result<WindowInfo> {
        serde_json::from_value(json!({
            "id": id, "title": "", "active": false, "fullscreen": false,
            "width": 900, "height": 600, "workspace": null,
            "hosts": [
                {"id":"local", "label":"Here", "status":"online", "selected":true},
                {"id":"ssh:a", "label":"Mini", "status":status, "selected":false},
                {"id":"ssh:b", "label":"Mini", "status":"disabled", "selected":false}
            ]
        }))
    }

    #[test]
    fn inventory_uses_the_connected_window_and_host_id_even_for_matching_labels()
    -> serde_json::Result<()> {
        let hosts = remote_hosts(vec![
            window(1, "reconnecting")?,
            window(2, "online")?,
            window(3, "detached")?,
        ]);
        assert_eq!(hosts.len(), 2);
        assert_eq!(hosts[1].id, "ssh:b");
        assert!(!hosts[1].online());
        assert_eq!(
            hosts[0].request(),
            Request::Tab(Call {
                caller: Caller {
                    window: Some(2),
                    ..Caller::default()
                },
                op: TabOp::MachineOn {
                    host: "ssh:a".into(),
                    request: Box::new(TabOp::MachineList)
                },
            })
        );
        Ok(())
    }
}
