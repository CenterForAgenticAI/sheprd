//! Hands the result of background work to a main view, in the window the
//! work was started from.

use super::{SheprdWindow, main_window::MainWindow};
use anyhow::{Context as _, Result};
use gpui::{AsyncApp, AsyncWindowContext, Context, WeakEntity, Window};

pub(crate) trait UpdateHere {
    /// Updates the view in the window `cx` was spawned in, or in the main
    /// window that shows it once that one has closed.
    ///
    /// GPUI's `update_in` takes the window that drew the view last instead. A
    /// dialog in a window of its own draws it too: the update then runs in the
    /// dialog, and is lost from when it closes until the main window redraws.
    fn update_here<R>(
        &self,
        cx: &mut AsyncWindowContext,
        update: impl FnOnce(&mut SheprdWindow, &mut Window, &mut Context<SheprdWindow>) -> R,
    ) -> Result<R>;
}

impl UpdateHere for WeakEntity<SheprdWindow> {
    fn update_here<R>(
        &self,
        cx: &mut AsyncWindowContext,
        update: impl FnOnce(&mut SheprdWindow, &mut Window, &mut Context<SheprdWindow>) -> R,
    ) -> Result<R> {
        let view = self.upgrade().context("the main view has closed")?;
        // Left in place by a window that could not be updated.
        let mut update = Some(update);
        let here = cx.update(|window, cx| {
            let update = update.take()?;
            Some(view.update(cx, |view, cx| update(view, window, cx)))
        });
        if let Ok(Some(done)) = here {
            return Ok(done);
        }
        let update = update.context("the update has already run")?;
        let main = AsyncApp::update(cx, |cx| {
            MainWindow::all(cx)
                .into_iter()
                .find(|main| main.entity(cx).is_ok_and(|shown| shown == view))
        })
        .context("no open window shows the main view")?;
        main.update(cx, update)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::sidebar::layout_tests::fixture_window;
    use gpui::{
        AnyWindowHandle, AppContext as _, Entity, IntoElement, ParentElement as _, Render, Task,
        TestAppContext, WindowId,
    };
    use std::time::Duration;

    const WORK: Duration = Duration::from_secs(1);

    /// Draws the main view's state in a window of its own, as dialogs do.
    struct Dialog(Entity<SheprdWindow>);

    impl Render for Dialog {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            gpui::div().child(self.0.read(cx).selected_endpoint.to_string())
        }
    }

    /// Starts work in `window` and says, once it is done, which window its
    /// result reached.
    fn work(
        view: &Entity<SheprdWindow>,
        window: AnyWindowHandle,
        cx: &mut TestAppContext,
    ) -> Task<Option<WindowId>> {
        cx.update_window(window, |_, window, cx| {
            view.update(cx, |_, cx| {
                cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(WORK).await;
                    this.update_here(cx, |_, window, _| window.window_handle().window_id())
                        .ok()
                })
            })
        })
        .unwrap()
    }

    /// GPUI takes the dialog for the view's window while it is open, and
    /// finds none at all once it closed.
    #[gpui::test]
    async fn a_result_reaches_an_open_window_whatever_a_dialog_drew(cx: &mut TestAppContext) {
        let main = cx.add_window(fixture_window);
        let view = main.entity(cx).unwrap();
        cx.run_until_parked();
        let drawn = view.clone();
        let dialog = cx.add_window(|_, _| Dialog(drawn));
        cx.run_until_parked();

        let here = work(&view, main.into(), cx);
        let there = work(&view, dialog.into(), cx);
        cx.executor().advance_clock(WORK);
        assert_eq!(here.await, Some(main.window_id()));
        assert_eq!(there.await, Some(dialog.window_id()));

        // Now the dialog closes before either is done.
        let here = work(&view, main.into(), cx);
        let there = work(&view, dialog.into(), cx);
        dialog
            .update(cx, |_, window, _| window.remove_window())
            .unwrap();
        assert!(
            view.downgrade()
                .update_in(&mut cx.to_async(), |_, _, _| ())
                .is_err(),
            "the view has a current window, so this test proves nothing"
        );
        cx.executor().advance_clock(WORK);
        assert_eq!(here.await, Some(main.window_id()));
        assert_eq!(there.await, Some(main.window_id()));
    }
}
