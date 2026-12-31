//! Whether each commit waits for the person, or for their phone to sign it:
//! chosen here or on a phone, and passed on to every computer. The latest
//! choice wins, but another computer alone may only have the rest ask more
//! ([`Entry::tightens`]).

use super::*;
use crate::control::protocol::signing::Approval;

impl CommitKeys {
    /// How commits are signed, by the latest choice known.
    pub(crate) fn approval(cx: &App) -> Approval {
        cx.try_global::<Self>()
            .map(Self::mode)
            .unwrap_or_default()
            .approval
    }

    fn mode(&self) -> CommitKeyMode {
        self.held.as_ref().map(|held| held.mode).unwrap_or_default()
    }

    /// The phones and tablets that sign for this computer.
    pub(crate) fn devices(cx: &App) -> Vec<Device> {
        cx.try_global::<Self>()
            .map(|this| this.devices.clone())
            .unwrap_or_default()
    }

    pub(crate) fn choose(cx: &mut App, approval: Approval) {
        let Some(before) = cx.try_global::<Self>().map(Self::mode) else {
            return;
        };
        // A key being made would outlast a choice to have none.
        if before.approval == approval || Self::busy(cx).is_some() {
            return;
        }
        let updated_ms = crate::chat::now_ms().max(before.updated_ms.saturating_add(1));
        Self::adopt(
            cx,
            CommitKeyMode {
                approval,
                updated_ms,
            },
        );
    }

    /// Hears the choice `id` follows. This computer's own copy is where a
    /// person's phone leaves it.
    pub(super) fn hear(cx: &mut App, id: &str, there: CommitKeyMode) {
        let this = cx.global::<Self>();
        let entry = this.ledger.as_ref().and_then(|ledger| ledger.get(id));
        let follow = id == HERE
            || entry
                .unwrap_or(&Entry::default())
                .tightens(this.mode(), there);
        if follow {
            Self::adopt(cx, there);
        }
    }

    /// Takes `mode` when it is the latest, and passes it on. When it says the
    /// phone signs, the original goes as well.
    fn adopt(cx: &mut App, mode: CommitKeyMode) {
        let now = crate::chat::now_ms();
        let this = cx.global::<Self>();
        let ours = this.mode();
        // One past now is a choice made here right after another.
        let mode = mode.made_by(now.max(ours.updated_ms.saturating_add(1)));
        let Some(original) = this.original.clone() else {
            return;
        };
        let lingers = ours.approval == Approval::Phone
            && this
                .held
                .as_ref()
                .is_some_and(|held| held.key.public().is_some());
        if (ours.latest(mode) == ours && !lingers) || this.unread {
            return;
        }
        let saving = cx.update_global::<Self, _>(|this, _| {
            // Shown at once; the disk follows.
            this.held
                .get_or_insert(CommitKeyHeld {
                    updated_ms: 0,
                    key: HeldKey::NONE,
                    mode,
                })
                .mode = ours.latest(mode);
            std::mem::replace(&mut this.saving, true)
        });
        // Whoever saves one already goes on until the latest is saved.
        if !saving {
            Self::save_mode(cx, original);
        }
    }

    /// Saves the choice, and any made meanwhile, one after the other: an
    /// earlier one that came last would count as the latest, and may take the
    /// key with it.
    fn save_mode(cx: &mut App, original: Arc<Original>) {
        cx.spawn(async move |cx| {
            loop {
                let mode = cx.update(|cx| cx.global::<Self>().mode());
                let write = cx.background_executor().spawn({
                    let original = original.clone();
                    async move { original.adopt(mode, crate::chat::now_ms()) }
                });
                let answer = write.await;
                let saved = cx.update(|cx| {
                    cx.update_global::<Self, _>(|this, _| {
                        this.saved(answer);
                        this.saving = this.mode() != mode;
                        !this.saving
                    })
                });
                if saved {
                    break;
                }
            }
            cx.update(Self::ask_all);
        })
        .detach();
    }

    fn saved(&mut self, answer: Result<CommitKeyHeld, Error>) {
        let held = match answer {
            Ok(held) => held,
            Err(error) => {
                self.error = Some(error.to_string());
                return;
            }
        };
        // The key may have been made or removed as this began.
        let Some(ours) = &mut self.held else {
            return;
        };
        ours.mode = ours.mode.latest(held.mode);
        if held.mode.approval == Approval::Phone {
            ours.key = held.key;
            ours.updated_ms = held.updated_ms;
        }
    }

    /// Hears what a phone changed through this computer: the choice, or the
    /// removal of a key, which it names. The record alone is read, which
    /// opens no keychain.
    pub(super) fn follow_here(cx: &mut App) {
        let Some(this) = cx.try_global::<Self>() else {
            return;
        };
        let Some(agents) = this.agents.clone() else {
            return;
        };
        if this.ledger.is_none() || this.busy.is_some() {
            return;
        }
        let carrier = this.carrier.clone();
        let read = cx
            .background_executor()
            .spawn(async move { (commit_key::held(&agents), carrier.devices()) });
        cx.spawn(async move |cx| {
            let (here, devices) = read.await;
            cx.update(|cx| {
                if cx.global::<Self>().devices != devices {
                    cx.update_global::<Self, _>(|this, _| this.devices = devices);
                }
            });
            let Ok(Some(here)) = here else {
                return;
            };
            cx.update(|cx| {
                Self::adopt(cx, here.mode);
                let HeldKey::Removed {
                    everywhere: Some(key),
                } = here.key
                else {
                    return;
                };
                if Self::public(cx) == Some(key) {
                    Self::remove(cx);
                }
            });
        })
        .detach();
    }
}
