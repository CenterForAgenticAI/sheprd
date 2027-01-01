//! Only one draft change or merge may be in flight for a PR. The queued
//! job owns its reservation, even if its window goes away during the write.

use crate::pr_actions::{Error, Target};
use std::sync::{Arc, Weak};

#[derive(Default)]
pub struct Writes(Vec<Weak<Reservation>>);

pub struct Reservation {
    urls: Vec<String>,
}

impl Writes {
    pub fn busy(&self, url: &str) -> bool {
        self.0
            .iter()
            .filter_map(Weak::upgrade)
            .any(|write| write.urls.iter().any(|held| held.eq_ignore_ascii_case(url)))
    }

    pub fn draft(&mut self, target: &Target) -> crate::Result<Arc<Reservation>> {
        self.reserve(vec![target.url.clone()])
    }

    pub(super) fn merge(&mut self, target: &Target) -> crate::Result<Arc<Reservation>> {
        let mut urls = vec![target.url.clone()];
        if let Some(below) = &target.stack_below {
            let (base, _) = target.url.rsplit_once('/').ok_or(Error::Target)?;
            urls.extend(below.iter().map(|number| format!("{base}/{number}")));
        }
        self.reserve(urls)
    }

    fn reserve(&mut self, urls: Vec<String>) -> crate::Result<Arc<Reservation>> {
        self.0.retain(|write| write.strong_count() != 0);
        if urls.iter().any(|url| self.busy(url)) {
            return Err(Error::Busy.into());
        }
        let write = Arc::new(Reservation { urls });
        self.0.push(Arc::downgrade(&write));
        Ok(write)
    }
}
