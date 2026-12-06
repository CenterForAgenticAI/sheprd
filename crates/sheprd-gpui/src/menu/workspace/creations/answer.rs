//! Following a background creation's answers: the created checkout is
//! landed, or a branch Git will not check out twice is reused.

use super::{LISTING_GRACE, Phase, Step, reuse};
use crate::{
    NavigationTarget, SheprdWindow,
    i18n::{Localize, fl},
    menu::{WorkspaceAction, endpoint_error, worktree_open},
    state::{Answer, DialogResponse},
};
use crate::{
    control::protocol::work::{Progress, ProgressState},
    space_progress::SpaceProgress,
};
use gpui::Context;
use sheprd_client::Method;
use sheprd_remote::{teleport::Host, work};
use std::{sync::atomic::AtomicBool, time::Instant};

impl SheprdWindow {
    /// Take creation `key`'s answer if it has arrived, and act on it.
    pub(super) fn advance_creation(&mut self, key: u64, cx: &mut Context<Self>) {
        let Some(item) = self.creations.items.iter().find(|item| item.key == key) else {
            return;
        };
        let Some(index) = self
            .endpoints
            .iter()
            .position(|endpoint| endpoint.id == item.endpoint_id)
        else {
            self.creations.remove(key);
            return cx.notify();
        };
        let live = if index == self.selected_endpoint {
            &self.live
        } else {
            &self.endpoints[index].live
        };
        if let Phase::Ready {
            workspace,
            since,
            created,
        } = &item.phase
        {
            let listed = live.snapshot.as_ref().is_some_and(|snapshot| {
                snapshot
                    .workspaces
                    .iter()
                    .any(|listed| listed.workspace_id == *workspace)
            });
            if listed || since.elapsed() >= LISTING_GRACE {
                // A new checkout's own row marks it done for a few seconds,
                // in whichever way its layout draws progress. A reused one
                // was not made now, and progress an agent already reports
                // there is theirs to change.
                if listed && *created {
                    let (host, workspace) = (item.endpoint_id.clone(), workspace.clone());
                    let marked = SpaceProgress::update(cx, |all| {
                        let now = Instant::now();
                        all.get(&host, &workspace, now).is_none().then(|| {
                            all.set(
                                &host,
                                &workspace,
                                Some(Progress {
                                    state: ProgressState::Done,
                                    label: None,
                                }),
                                now,
                            )
                        })
                    });
                    if marked.is_some() {
                        crate::space_progress::schedule(cx);
                    }
                }
                self.creations.remove(key);
                cx.notify();
            }
            return;
        }
        let Some(request) = item.request.id.clone() else {
            return;
        };
        // A new connection or daemon boot never answers the old request.
        let lost = self.endpoints[index].generation != item.request.generation
            || live
                .snapshot
                .as_ref()
                .is_some_and(|snapshot| snapshot.boot_id != item.request.boot);
        if lost {
            if let Some(item) = self.creations.get_mut(key) {
                item.fail(fl!("worktree-creations-connection-lost"));
            }
            return cx.notify();
        }
        let step = item.request.step;
        let commanded = item.after.asked.is_some();
        let answer = if index == self.selected_endpoint {
            self.take_answer(Answer::Creation, &request)
        } else if commanded && step == Step::Create {
            // A command waits on its own device, shown or not, so it is
            // read from that device's mailbox directly.
            self.endpoints[index]
                .connection
                .inbox
                .try_lock()
                .ok()
                .and_then(|mut inbox| inbox.take_answer(Answer::Creation, &request))
        } else {
            // Only the selected device's answers are projected; another
            // one's waits in its mailbox until it is selected again.
            return;
        };
        let Some(answer) = answer else {
            return;
        };
        if let Some(item) = self.creations.get_mut(key) {
            item.request.id = None;
        }
        match step {
            Step::Create => self.creation_answered(key, answer, cx),
            Step::List => self.reuse_listed(key, answer, cx),
            Step::Open => self.reuse_opened(key, answer, cx),
        }
        cx.notify();
    }

    fn creation_answered(&mut self, key: u64, answer: DialogResponse, cx: &mut Context<Self>) {
        let response = match answer {
            Ok(response) => response,
            Err(error) => return self.creation_failed(key, error.to_string()),
        };
        if let Some(error) = response.get("error") {
            let (code, message) = endpoint_error(error);
            let refusal = format!("{code}: {message}");
            // Reusing asks the shown device, so a creation on another one
            // reports Git's refusal instead.
            if code == "worktree_create_failed"
                && self.creation_shown(key)
                && self.reuse_checkout(key, &refusal)
            {
                return;
            }
            return self.creation_failed(key, refusal);
        }
        self.creation_ready(key, &response, "worktree_created", cx);
    }

    /// Whether creation `key` runs on the device the window shows, whose
    /// connection the follow-up requests and setup script use.
    fn creation_shown(&self, key: u64) -> bool {
        self.creations
            .items
            .iter()
            .find(|item| item.key == key)
            .is_some_and(|item| item.endpoint_id == self.endpoints[self.selected_endpoint].id)
    }

    fn creation_failed(&mut self, key: u64, error: String) {
        if let Some(item) = self.creations.get_mut(key) {
            item.fail(error);
        }
    }

    /// Land a created or reused checkout: its note, setup script and agent,
    /// and this window's focus if the user is still where they asked from.
    fn creation_ready(
        &mut self,
        key: u64,
        response: &serde_json::Value,
        expected: &str,
        cx: &mut Context<Self>,
    ) {
        let result = &response["result"];
        let workspace = (result["type"] == expected)
            .then(|| result["workspace"]["workspace_id"].as_str())
            .flatten()
            .filter(|id| !id.is_empty())
            .map(str::to_owned);
        let Some(workspace) = workspace else {
            return self.creation_failed(key, fl!("workspace-dialog-unexpected"));
        };
        let Some(item) = self.creations.get_mut(key) else {
            return;
        };
        tracing::info!(
            category = "worktree_create",
            elapsed_ms = item.started.elapsed().as_millis() as u64,
            "Worktree ready"
        );
        let created = expected == "worktree_created";
        item.phase = Phase::Ready {
            workspace: workspace.clone(),
            since: Instant::now(),
            created,
        };
        let endpoint = item.endpoint_id.clone();
        let shown = endpoint == self.endpoints[self.selected_endpoint].id;
        let note = item.after.note.take().filter(|_| created);
        let landing = item.after.landing.take().filter(|_| created);
        let history = item.after.history.take();
        let notice = item.after.notice.take();
        let group = item.after.group.clone();
        let front = item.after.front.clone();
        let fence = (
            self.selection_epoch,
            self.endpoints[self.selected_endpoint].generation,
        );
        let setup = (created && shown)
            .then(|| {
                let item = self.creations.items.iter().find(|item| item.key == key)?;
                self.setup_launch(&item.after.target, fence, result, &workspace)
            })
            .flatten();
        if let Some(note) = note {
            // The daemon owns the checkout, so only its reported path is used.
            match result["workspace"]["worktree"]["checkout_path"].as_str() {
                Some(checkout) => {
                    self.write_note(Some(endpoint.clone()), note, checkout.to_owned(), cx);
                }
                None => self.local_error = Some(fl!("worktree-source-no-checkout-path")),
            }
        }
        if let Some(repo) = history {
            crate::dispatch::History::update(cx, |history| history.record(&repo, &endpoint));
        }
        if let Some(group) = group {
            self.collapsed_repos_mut().remove(&group);
        }
        if let Some(notice) = notice {
            self.local_transfer_notice(&fl!("worktree-source-already-exists"), notice, cx);
        }
        // Follow the new checkout only from where it was asked for, an
        // app-kept workspace included: by now the user may be typing
        // somewhere else.
        let asked = self
            .creations
            .get_mut(key)
            .and_then(|item| item.after.asked.take());
        let still_there = asked.is_none() && self.menu.page.is_none() && self.front() == front;
        if let Some(asked) = asked {
            let path = result["workspace"]["worktree"]["checkout_path"]
                .as_str()
                .unwrap_or_default();
            asked.made(&endpoint, &workspace, path);
        }
        if still_there {
            match result["root_pane"]["pane_id"]
                .as_str()
                .filter(|id| !id.is_empty())
            {
                Some(pane) => self.navigate_endpoint(&endpoint, NavigationTarget::Pane(pane), cx),
                None => {
                    self.navigate_endpoint(&endpoint, NavigationTarget::Workspace(&workspace), cx)
                }
            };
        }
        if let Some(launch) = landing {
            self.land(launch, response, cx);
        }
        // The setup script's tab comes to the front only with the checkout.
        if let Some(mut launch) = setup {
            launch.focus = still_there;
            if let Err(error) = self.start_worktree_script(launch, cx) {
                self.local_error = Some(fl!(
                    "workspace-dialog-setup-failed",
                    error = error.to_string()
                ));
            }
        }
    }

    /// Look for an existing checkout of the branch Git refused, so it can be
    /// opened instead. Returns whether the listing was asked for.
    fn reuse_checkout(&mut self, key: u64, refusal: &str) -> bool {
        let Some(item) = self.creations.items.iter().find(|item| item.key == key) else {
            return false;
        };
        if item.after.reuse.is_none() {
            return false;
        }
        let params = item.after.target.list_params();
        let Ok(id) = self.endpoints[self.selected_endpoint]
            .connection
            .request_creation(&item.request.boot, Method::WorktreeList, params)
        else {
            return false;
        };
        let Some(item) = self.creations.get_mut(key) else {
            return false;
        };
        if let Some(reuse) = &mut item.after.reuse {
            reuse.refusal = Some(refusal.to_owned());
        }
        item.request.id = Some(id);
        item.request.step = Step::List;
        item.phase = Phase::Reusing;
        true
    }

    /// Bring the listed checkout of the refused branch up to date off the UI
    /// thread, then open it. A missing match keeps Git's refusal: a
    /// checkout is never guessed from its diagnostic or a slug collision.
    fn reuse_listed(&mut self, key: u64, answer: DialogResponse, cx: &mut Context<Self>) {
        // Cloned, not taken: a failed listing or opening can be retried.
        let Some(reuse) = self
            .creations
            .items
            .iter()
            .find(|item| item.key == key)
            .and_then(|item| item.after.reuse.clone())
        else {
            return;
        };
        let refusal = reuse.refusal.clone().unwrap_or_default();
        let existing = answer.ok().and_then(|response| {
            let (source, entries) = worktree_open::listing(&response).ok()?;
            entries
                .into_iter()
                .find(|entry| {
                    !entry.is_detached && entry.branch.as_deref() == Some(reuse.branch.as_str())
                })
                .map(|entry| (source.repo_key, entry.path))
        });
        let Some((repository, path)) = existing else {
            return self.creation_failed(key, refusal);
        };
        // Pulling reaches the checkout's host directly, which only a trusted
        // endpoint may name.
        let host = self
            .pr_origin()
            .ok_or(sheprd_github::pull_request::Error::UntrustedEndpoint.into())
            .and_then(|_| {
                Host::new(&self.endpoints[self.selected_endpoint].connection.target)
                    .map_err(crate::Error::from)
            });
        let pull_path = path.clone();
        let pulled = cx.background_executor().spawn(async move {
            let host = host?;
            work::pull_existing(
                &host,
                &repository,
                &pull_path,
                &reuse.branch,
                reuse
                    .pull
                    .as_ref()
                    .map(|(remote, reference)| (remote.as_str(), reference.as_str())),
                &AtomicBool::new(false),
            )
            .map_err(crate::Error::from)
        });
        cx.spawn(async move |this, cx| {
            let result = pulled.await;
            let _ = this.update(cx, |this, cx| {
                this.reuse_open(key, &path, reuse::pull_notice(result));
                cx.notify();
            });
        })
        .detach();
    }

    /// Open the reused checkout at `path`, keeping how its pull went.
    fn reuse_open(&mut self, key: u64, path: &str, notice: String) {
        let Some(item) = self.creations.items.iter().find(|item| item.key == key) else {
            return;
        };
        let endpoint = &self.endpoints[self.selected_endpoint];
        let sent = (|| {
            if endpoint.id != item.endpoint_id || endpoint.generation != item.request.generation {
                return Err(crate::Error::StaleConnection);
            }
            let snapshot = self
                .live
                .snapshot
                .as_ref()
                .filter(|snapshot| snapshot.boot_id == item.request.boot)
                .ok_or(crate::Error::StaleConnection)?;
            let (method, mut params) =
                item.after
                    .target
                    .request(snapshot, WorkspaceAction::OpenWorktree, path)?;
            params["focus"] = false.into();
            endpoint
                .connection
                .request_creation(&item.request.boot, method, params)
        })();
        let Some(item) = self.creations.get_mut(key) else {
            return;
        };
        match sent {
            Ok(id) => {
                item.request.id = Some(id);
                item.request.step = Step::Open;
                item.after.notice = Some(notice);
            }
            Err(error) => item.fail(error.localize()),
        }
    }

    fn reuse_opened(&mut self, key: u64, answer: DialogResponse, cx: &mut Context<Self>) {
        let response = match answer {
            Ok(response) => response,
            Err(error) => return self.creation_failed(key, error.to_string()),
        };
        if let Some(error) = response.get("error") {
            let (code, message) = endpoint_error(error);
            return self.creation_failed(key, format!("{code}: {message}"));
        }
        self.creation_ready(key, &response, "worktree_opened", cx);
    }
}
