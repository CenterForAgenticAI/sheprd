//! A request can still be in flight while the last status says "current"
//! or "error". Give both desktop and scripts the same view of that overlap.
use super::{Error, HostUpdate, Phase, Remote, Step};
use crate::{
    SheprdWindow, automations::Machine, control::protocol::app::HostUpdateStatus,
    endpoint::Endpoint, notifications::safe_text,
};

#[derive(Debug)]
pub(crate) enum Activity<'a> {
    Reading,
    Sending,
    Waiting(Option<&'a Error>),
    Failed(&'a Error),
    Report(&'a Remote),
}

impl HostUpdate {
    pub(crate) fn activity(&self) -> Activity<'_> {
        if let Some(install) = &self.install {
            if let Some(error) = &install.failed {
                return Activity::Failed(error);
            }
            if install.request_id.is_some() {
                return Activity::Sending;
            }
            if !self.remote().is_some_and(|r| r.phase.busy()) {
                return Activity::Waiting(
                    self.read
                        .as_ref()
                        .and_then(|read| read.as_ref().err())
                        .map(AsRef::as_ref),
                );
            }
        }
        match &self.read {
            Some(Ok(remote)) => Activity::Report(remote),
            Some(Err(error)) if !self.refreshing() => Activity::Failed(error),
            _ => Activity::Reading,
        }
    }

    pub(crate) fn current_version(&self) -> Option<&str> {
        self.remote()
            .and_then(|r| r.current.as_deref())
            .or_else(|| self.install.as_ref()?.from.as_deref())
    }

    fn status(&self) -> HostUpdateStatus {
        let mut download = None;
        let mut detail = None;
        let state = match self.activity() {
            Activity::Reading => "reading",
            Activity::Sending => "sending",
            Activity::Waiting(problem) => {
                if let Some(error) = problem {
                    detail = Some(safe_text(&error.to_string(), 300));
                }
                "updating"
            }
            Activity::Failed(error) => {
                detail = Some(safe_text(&error.to_string(), 300));
                "error"
            }
            Activity::Report(remote) => {
                detail = remote.detail.clone();
                match remote.phase {
                    Phase::Offered => "available",
                    Phase::Current => "current",
                    Phase::Idle => "idle",
                    Phase::Off => "disabled",
                    Phase::Failed => "error",
                    Phase::Authorizing => "authorizing",
                    Phase::Rejected => "rejected",
                    Phase::Working(step) => match step {
                        Step::Checking => "checking",
                        Step::Downloading(bytes) => {
                            download = bytes;
                            "downloading"
                        }
                        Step::Installing => "installing",
                        Step::Upgrading => "upgrading",
                        Step::Restarting => "restarting",
                        Step::Cancelling => "cancelling",
                    },
                }
            }
        };
        HostUpdateStatus {
            state: state.into(),
            current: self.current_version().map(str::to_owned),
            download,
            detail,
        }
    }
}

impl SheprdWindow {
    pub(crate) fn remote_update_status(&self, endpoint: &Endpoint) -> Option<HostUpdateStatus> {
        if !endpoint.enabled {
            return None;
        }
        let machine = Machine::of(&endpoint.connection.target)?;
        Some(self.remote_updates.host(&machine)?.status())
    }
}
