//! Who spent the allowance: the log's calls added up by program and feature.

use super::{Call, FILE, OLDER};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::{BufRead as _, BufReader},
    path::Path,
};

/// One feature of one program, as one account.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Total {
    pub program: String,
    pub source: String,
    pub account: Option<String>,
    pub gh: bool,
    pub resource: String,
    pub calls: u64,
    /// The points GitHub said they cost.
    pub points: u64,
    pub refused: u64,
}

/// What the log in `dir` holds since `since_ms`, the costliest first.
pub fn totals(dir: &Path, since_ms: u64) -> std::io::Result<Vec<Total>> {
    let mut totals: BTreeMap<_, Total> = BTreeMap::new();
    for name in [OLDER, FILE] {
        let file = match fs::File::open(dir.join(name)) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        for line in BufReader::new(file).split(b'\n') {
            let Ok(call) = serde_json::from_slice::<Call>(&line?) else {
                continue;
            };
            if call.at_ms < since_ms {
                continue;
            }
            let key = (
                call.program.clone(),
                call.source.clone(),
                call.account.clone(),
                call.gh,
                call.resource.clone(),
            );
            let total = totals.entry(key).or_insert_with(|| Total {
                program: call.program,
                source: call.source,
                account: call.account,
                gh: call.gh,
                resource: call.resource,
                ..Total::default()
            });
            total.calls += 1;
            total.points = total.points.saturating_add(call.cost.unwrap_or(0));
            total.refused += u64::from(call.refused);
        }
    }
    let mut totals: Vec<Total> = totals.into_values().collect();
    totals.sort_by_key(|total| std::cmp::Reverse((total.points, total.calls)));
    Ok(totals)
}
