//! Cross-host personal script sync (`personal put` over SSH) and pinning
//! favorite automations to the sidebar Droplets shelf.

use super::{Machine, fetch};
use crate::{SheprdWindow, config::Config, i18n::fl, teleport::Host, window::Flash};
use gpui::*;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

/// One remote host eligible to receive a synced personal script.
#[derive(Clone)]
struct RemoteTarget {
    label: String,
    host: Host,
}

impl SheprdWindow {
    /// Whether any connected remote host has `herdr-automate` available.
    pub(super) fn has_syncable_remote_hosts(&self) -> bool {
        self.automations
            .hosts
            .iter()
            .any(|host| !host.machine.is_local() && host.status().is_some())
    }

    /// Pushes the local personal script at `local_path` (with `hash`) to every
    /// connected remote host via `sheprd-automate personal put`.
    pub(crate) fn sync_personal_script_to_remotes(
        &mut self,
        local_path: String,
        name: String,
        hash: String,
        cx: &mut Context<Self>,
    ) {
        let targets: Vec<RemoteTarget> = self
            .automations
            .hosts
            .iter()
            .filter(|host| !host.machine.is_local() && host.status().is_some())
            .map(|host| RemoteTarget {
                label: host.label.clone(),
                host: host.host.clone(),
            })
            .collect();
        if targets.is_empty() {
            self.show_flash(Flash::hint(fl!("automations-sync-none")), cx);
            return;
        }
        let filename = Path::new(&local_path)
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_else(|| format!("{name}.luau"));
        let cancelled = self.automations.cancelled();
        let path_buf = PathBuf::from(&local_path);
        let name_for_msg = name.clone();
        let hash_for_push = hash.clone();
        let work = cx.background_executor().spawn(async move {
            let bytes = fs::read(&path_buf).map_err(|e| format!("{local_path}: {e}"))?;
            let bytes = Arc::new(bytes);
            let mut ok = 0usize;
            let mut failed = 0usize;
            for target in &targets {
                let res = fetch::act_with_input(
                    &target.host,
                    &["personal", "put", &filename, "--sha256", &hash_for_push],
                    bytes.as_slice(),
                    &cancelled,
                );
                match res {
                    Ok(_) => ok += 1,
                    Err(error) => {
                        tracing::warn!(
                            category = "automations",
                            host = %target.label,
                            script = %filename,
                            %error,
                            "personal script sync failed"
                        );
                        failed += 1;
                    }
                }
            }
            Ok::<(usize, usize), String>((ok, failed))
        });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok((ok, 0)) => {
                        this.show_flash(
                            Flash::success(fl!(
                                "automations-sync-done",
                                name = name_for_msg.as_str(),
                                count = ok
                            )),
                            cx,
                        );
                    }
                    Ok((ok, failed)) => {
                        this.show_flash(
                            Flash::warning(fl!(
                                "automations-sync-partial",
                                name = name_for_msg.as_str(),
                                ok = ok,
                                failed = failed
                            )),
                            cx,
                        );
                    }
                    Err(error) => {
                        this.show_flash(Flash::warning(error), cx);
                    }
                }
                this.automations.refresh();
                this.poll_automations(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// When `[automations] sync_personal = true`, automatically pushes local
    /// personal scripts whose hash is missing or out-of-date on ready remote
    /// hosts, at most once per `(machine, filename, hash)`.
    pub(super) fn maybe_auto_sync_personal(&mut self, cx: &mut Context<Self>) {
        if !self.config.automations.sync_personal {
            return;
        }
        let Some(local_status) = self
            .automations
            .host(&Machine::Local)
            .and_then(|host| host.status())
            .cloned()
        else {
            return;
        };
        let is_synced_copy = |path: &str| {
            Path::new(path)
                .parent()
                .and_then(Path::file_name)
                .is_some_and(|dir| dir == "synced")
        };
        let mut seen_filenames = std::collections::HashSet::new();
        let local_personal: Vec<(String, String, String)> = local_status
            .scripts
            .iter()
            .filter(|script| {
                script.repo.is_none() && script.plan.is_some() && !is_synced_copy(&script.path)
            })
            .filter_map(|script| {
                let filename = Path::new(&script.path)
                    .file_name()?
                    .to_string_lossy()
                    .into_owned();
                if !seen_filenames.insert(filename.clone()) {
                    return None;
                }
                Some((script.path.clone(), filename, script.hash.clone()))
            })
            .collect();
        if local_personal.is_empty() {
            return;
        }
        struct SyncJob {
            target: RemoteTarget,
            key: (Machine, String, String),
            local_path: String,
            filename: String,
            hash: String,
        }
        let mut jobs: Vec<SyncJob> = Vec::new();
        for host in &self.automations.hosts {
            if host.machine.is_local() {
                continue;
            }
            let Some(remote_status) = host.status() else {
                continue;
            };
            for (local_path, filename, hash) in &local_personal {
                let already_present = remote_status.scripts.iter().any(|remote| {
                    remote.repo.is_none()
                        && is_synced_copy(&remote.path)
                        && Path::new(&remote.path)
                            .file_name()
                            .is_some_and(|f| f.to_string_lossy() == *filename)
                        && remote.hash == *hash
                });
                // Forget older hashes for this `(machine, filename)` so reverting
                // a script (A -> B -> A) still re-syncs A when the remote holds B.
                self.automations
                    .synced_personal
                    .retain(|(m, f, h)| !(*m == host.machine && *f == *filename && *h != *hash));
                let key = (host.machine.clone(), filename.clone(), hash.clone());
                if !already_present && self.automations.synced_personal.insert(key.clone()) {
                    jobs.push(SyncJob {
                        target: RemoteTarget {
                            label: host.label.clone(),
                            host: host.host.clone(),
                        },
                        key,
                        local_path: local_path.clone(),
                        filename: filename.clone(),
                        hash: hash.clone(),
                    });
                }
            }
        }
        if jobs.is_empty() {
            return;
        }
        let cancelled = self.automations.cancelled();
        let work = cx.background_executor().spawn(async move {
            let mut synced_any = false;
            let mut failed_keys = Vec::new();
            for job in jobs {
                let Ok(bytes) = fs::read(&job.local_path) else {
                    failed_keys.push(job.key);
                    continue;
                };
                if fetch::act_with_input(
                    &job.target.host,
                    &["personal", "put", &job.filename, "--sha256", &job.hash],
                    bytes.as_slice(),
                    &cancelled,
                )
                .is_ok()
                {
                    synced_any = true;
                } else {
                    failed_keys.push(job.key);
                }
            }
            (synced_any, failed_keys)
        });
        cx.spawn(async move |this, cx| {
            let (synced_any, failed_keys) = work.await;
            let _ = this.update(cx, |this, cx| {
                for key in failed_keys {
                    this.automations.synced_personal.remove(&key);
                }
                if synced_any {
                    this.automations.refresh();
                    this.poll_automations(cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Pins or unpins an automation script on the sidebar Droplets shelf and
    /// persists `[automations] pinned` to `config-gpui.local.toml`.
    pub(crate) fn toggle_pin_automation(
        &mut self,
        name: String,
        path: String,
        cx: &mut Context<Self>,
    ) {
        let mut pinned = self.config.automations.pinned.clone();
        if self.config.automations.is_pinned(&name, &path) {
            pinned.retain(|entry| entry != &name && entry != &path);
        } else {
            pinned.push(name);
        }
        self.config.automations.pinned = pinned.clone();
        cx.notify();
        cx.background_executor()
            .spawn(async move {
                if let Err(error) = Config::save_pinned_automations(&pinned) {
                    tracing::warn!(category = "automations", %error, "failed to save pinned droplets");
                }
            })
            .detach();
    }
}
