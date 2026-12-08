//! In-process Beads task provider for demo mode. Produces JSON payloads matching
//! `bd list --json --all --limit 0` and `bd blocked --json`, and journals task
//! claims, releases, and deletions into the demo [`Journal`].

use crate::journal::{Effect, Journal};
use chrono::{Duration, Utc};
use serde_json::json;
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::{Arc, Mutex, PoisonError},
};

/// In-memory demo Beads state shared across the demo app.
#[derive(Clone)]
pub struct DemoBeads {
    journal: Journal,
    host: String,
    deleted: Arc<Mutex<HashSet<(String, String)>>>,
    claims: Arc<Mutex<HashMap<(String, String), String>>>,
    seeded: Arc<Mutex<HashSet<String>>>,
}

impl DemoBeads {
    pub fn new(host: impl Into<String>, journal: Journal) -> Self {
        Self {
            journal,
            host: host.into(),
            deleted: Arc::new(Mutex::new(HashSet::new())),
            claims: Arc::new(Mutex::new(HashMap::new())),
            seeded: Arc::new(Mutex::new(HashSet::new())),
        }
    }

    fn prefix_for(repository: &str) -> (&str, &str) {
        let project = Path::new(repository)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("demo");
        let prefix = project
            .split('-')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or("demo");
        (project, prefix)
    }

    /// Ensures the first seeded task's initial assignee (`claude`) lives in
    /// `claims` so `claim()` refuses to overwrite an already-owned bead.
    fn ensure_seeded(&self, repository: &str, claims: &mut HashMap<(String, String), String>) {
        let mut seeded = self.seeded.lock().unwrap_or_else(PoisonError::into_inner);
        if seeded.insert(repository.to_owned()) {
            let (_, prefix) = Self::prefix_for(repository);
            let id1 = format!("{prefix}-101");
            claims
                .entry((repository.to_owned(), id1))
                .or_insert_with(|| "claude".to_owned());
        }
    }

    /// Returns `(list_json, blocked_json)` for the repository at `repository`.
    pub fn sync(&self, repository: &str) -> (Vec<u8>, Vec<u8>) {
        let (project, prefix) = Self::prefix_for(repository);
        let now = Utc::now();
        let deleted = self.deleted.lock().unwrap_or_else(PoisonError::into_inner);
        let mut claims = self.claims.lock().unwrap_or_else(PoisonError::into_inner);
        self.ensure_seeded(repository, &mut claims);

        let id1 = format!("{prefix}-101");
        let id2 = format!("{prefix}-102");
        let id3 = format!("{prefix}-103");
        let id4 = format!("{prefix}-104");

        let assignee_of = |id: &str| -> Option<String> {
            claims.get(&(repository.to_owned(), id.to_owned())).cloned()
        };

        let raw = vec![
            (
                id1.clone(),
                json!({
                    "id": id1,
                    "title": format!("Harden retry budget in {project}"),
                    "description": "Cap exponential backoff and surface retry counts in telemetry.",
                    "acceptance_criteria": "Unit tests cover saturation and reset after a healthy tick.",
                    "status": "in_progress",
                    "priority": 1,
                    "created_by": "maya-chen",
                    "assignee": assignee_of(&id1),
                    "labels": ["reliability", "demo"],
                    "created_at": (now - Duration::hours(18)).to_rfc3339(),
                    "updated_at": (now - Duration::minutes(22)).to_rfc3339()
                }),
            ),
            (
                id2.clone(),
                json!({
                    "id": id2,
                    "title": format!("Add dark-mode contrast checks for {project}"),
                    "description": "Verify badges and focused borders meet WCAG AA in dark themes.",
                    "status": "open",
                    "priority": 2,
                    "created_by": "alex-rivera",
                    "assignee": assignee_of(&id2),
                    "labels": ["ui", "a11y"],
                    "created_at": (now - Duration::days(2)).to_rfc3339(),
                    "updated_at": (now - Duration::hours(5)).to_rfc3339()
                }),
            ),
            (
                id3.clone(),
                json!({
                    "id": id3,
                    "title": format!("Roll out canary metrics for {project}"),
                    "description": "Blocked until retry budget telemetry lands.",
                    "status": "blocked",
                    "priority": 1,
                    "created_by": "demo-engineer",
                    "assignee": assignee_of(&id3),
                    "labels": ["observability"],
                    "dependencies": [{ "depends_on_id": id1, "type": "blocks" }],
                    "created_at": (now - Duration::days(1)).to_rfc3339(),
                    "updated_at": (now - Duration::hours(3)).to_rfc3339()
                }),
            ),
            (
                id4.clone(),
                json!({
                    "id": id4,
                    "title": format!("Clean up deprecated feature flags in {project}"),
                    "description": "Remove legacy v1 compatibility flags once rollout finishes.",
                    "status": "open",
                    "priority": 3,
                    "created_by": "demo-engineer",
                    "assignee": assignee_of(&id4),
                    "labels": ["cleanup"],
                    "created_at": (now - Duration::days(4)).to_rfc3339(),
                    "updated_at": (now - Duration::days(1)).to_rfc3339()
                }),
            ),
        ];

        let list: Vec<_> = raw
            .into_iter()
            .filter(|(id, _)| !deleted.contains(&(repository.to_owned(), id.clone())))
            .map(|(_, value)| value)
            .collect();
        let blocked = if deleted.contains(&(repository.to_owned(), id3.clone()))
            || deleted.contains(&(repository.to_owned(), id1.clone()))
        {
            json!([])
        } else {
            json!([{ "id": id3, "blocked_by": [id1] }])
        };

        (
            serde_json::to_vec(&list).unwrap_or_else(|_| b"[]".to_vec()),
            serde_json::to_vec(&blocked).unwrap_or_else(|_| b"[]".to_vec()),
        )
    }

    pub fn delete(&self, repository: &str, id: &str) {
        self.deleted
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert((repository.to_owned(), id.to_owned()));
        self.journal.record(
            Effect::BeadsAction,
            &self.host,
            None,
            format!("Would have deleted bead {id} in {repository}"),
        );
    }

    pub fn claim(&self, repository: &str, id: &str) -> Option<String> {
        let mut claims = self.claims.lock().unwrap_or_else(PoisonError::into_inner);
        self.ensure_seeded(repository, &mut claims);
        let key = (repository.to_owned(), id.to_owned());
        let holder = "demo-engineer".to_owned();
        let taken = if let std::collections::hash_map::Entry::Vacant(entry) = claims.entry(key) {
            entry.insert(holder.clone());
            Some(holder)
        } else {
            None
        };
        self.journal.record(
            Effect::BeadsAction,
            &self.host,
            None,
            format!("Would have claimed bead {id} in {repository}"),
        );
        taken
    }

    pub fn release(&self, repository: &str, id: &str, holder: &str) {
        let mut claims = self.claims.lock().unwrap_or_else(PoisonError::into_inner);
        self.ensure_seeded(repository, &mut claims);
        let key = (repository.to_owned(), id.to_owned());
        if claims.get(&key).is_some_and(|h| h == holder) {
            claims.remove(&key);
        }
        self.journal.record(
            Effect::BeadsAction,
            &self.host,
            None,
            format!("Would have released bead {id} ({holder}) in {repository}"),
        );
    }
}
