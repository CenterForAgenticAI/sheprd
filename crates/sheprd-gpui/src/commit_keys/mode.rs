//! Whether each commit waits for the person: chosen here or on a phone, and
//! passed on to every computer. The latest choice wins, wherever it was made.

use super::*;

impl CommitKeys {
    /// Whether commits wait for the person, by the latest choice known.
    pub(crate) fn confirms(cx: &App) -> bool {
        cx.try_global::<Self>()
            .and_then(|this| this.held.as_ref())
            .is_some_and(|held| held.mode.confirm)
    }

    pub(crate) fn set_confirm(cx: &mut App, confirm: bool) {
        if Self::confirms(cx) == confirm {
            return;
        }
        let Some(this) = cx.try_global::<Self>() else {
            return;
        };
        let before = this.held.as_ref().map_or(0, |held| held.mode.updated_ms);
        let updated_ms = crate::chat::now_ms().max(before.saturating_add(1));
        Self::adopt(
            cx,
            CommitKeyMode {
                confirm,
                updated_ms,
            },
        );
    }

    /// Takes `mode` when it is the latest, and passes it on.
    pub(super) fn adopt(cx: &mut App, mode: CommitKeyMode) {
        let this = cx.global::<Self>();
        let ours = this.held.as_ref().map(|held| held.mode).unwrap_or_default();
        let Some(original) = this.original.clone() else {
            return;
        };
        if ours.latest(mode) == ours || this.unread {
            return;
        }
        cx.update_global::<Self, _>(|this, _| {
            // Shown at once; the disk follows.
            this.held
                .get_or_insert(CommitKeyHeld {
                    updated_ms: 0,
                    public: None,
                    protection: None,
                    mode,
                })
                .mode = mode;
        });
        let write = cx
            .background_executor()
            .spawn(async move { original.adopt(mode) });
        cx.spawn(async move |cx| {
            let answer = write.await;
            cx.update(|cx| {
                cx.update_global::<Self, _>(|this, _| match answer {
                    // The key may have been made or removed as this began.
                    Ok(held) => {
                        if let Some(ours) = &mut this.held {
                            ours.mode = ours.mode.latest(held.mode);
                        }
                    }
                    Err(error) => this.error = Some(error.to_string()),
                });
                Self::ask_all(cx);
            });
        })
        .detach();
    }

    /// Hears what a phone changed through this computer: the choice, or the
    /// key's removal. The record alone is read, which opens no keychain.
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
        let read = cx
            .background_executor()
            .spawn(async move { commit_key::held(&agents) });
        cx.spawn(async move |cx| {
            let Ok(Some(here)) = read.await else {
                return;
            };
            cx.update(|cx| {
                Self::adopt(cx, here.mode);
                let this = cx.global::<Self>();
                let ours = this.held.as_ref().filter(|held| held.public.is_some());
                let excluded = this
                    .ledger
                    .as_ref()
                    .and_then(|ledger| ledger.get(HERE))
                    .is_some_and(|entry| entry.excluded);
                let gone = here.public.is_none()
                    && !excluded
                    && ours.is_some_and(|ours| here.updated_ms > ours.updated_ms);
                if gone && this.busy.is_none() {
                    Self::remove(cx);
                }
            });
        })
        .detach();
    }
}
