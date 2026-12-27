//! The exporter: what it counts, what it says, and who it answers.

mod counting;
mod serving;
mod window;

use super::count::{Agent, Counted, Device, LINKS, STATES};

fn agent(pane: &str, state: &str) -> Agent {
    Agent {
        pane: pane.into(),
        backend: 1,
        kind: "claude",
        state: STATES.iter().position(|name| *name == state).unwrap(),
    }
}

fn device(link: &str, agents: Vec<Agent>) -> Device {
    Device {
        local: true,
        link: LINKS.iter().position(|name| *name == link).unwrap(),
        agents,
        tabs: [0, 3],
        workspaces: [0, 2],
        worktrees: [0, 1],
    }
}

fn counted(devices: impl IntoIterator<Item = (&'static str, Device)>) -> Counted {
    Counted {
        devices: devices
            .into_iter()
            .map(|(id, device)| (id.to_owned(), device))
            .collect(),
        ..Counted::default()
    }
}
