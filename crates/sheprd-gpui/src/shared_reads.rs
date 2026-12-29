//! What the app reads from GitHub on a timer, kept once for every window:
//! two windows showing one pull request ask about it once and show the same.

use gpui::{App, Global};
use std::{
    cell::{Ref, RefCell, RefMut},
    rc::Rc,
};

/// A `T` every window shares. A read that ends keeps its answer through its
/// own clone, so one whose window closed meanwhile does not stay in flight.
pub(crate) struct Shared<T>(Rc<RefCell<T>>);

impl<T> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T: Default> Default for Shared<T> {
    fn default() -> Self {
        Self(Rc::default())
    }
}

impl<T: 'static> Global for Shared<T> {}

impl<T: Default + 'static> Shared<T> {
    /// The app's one `T`, which the first window makes.
    pub(crate) fn of(cx: &mut App) -> Self {
        cx.default_global::<Self>().clone()
    }
}

impl<T> Shared<T> {
    pub(crate) fn borrow(&self) -> Ref<'_, T> {
        self.0.borrow()
    }

    pub(crate) fn borrow_mut(&self) -> RefMut<'_, T> {
        self.0.borrow_mut()
    }
}
