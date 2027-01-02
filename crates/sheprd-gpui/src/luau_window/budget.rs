//! Keeps every JSON snapshot published to a Moonframe provider within
//! Moonframe's hard limits (`MAX_ENTRIES = 10_000` JSON values and
//! `MAX_JSON = 1 MiB` serialized bytes, from `moonframe-providers::json`).
//!
//! First, `null` fields are stripped from objects: in Luau a missing table key
//! and a `nil` value are identical, and stripping `null` fields cuts a typical
//! multi-device workspace snapshot roughly in half with zero data loss. Only if
//! a very large fleet still exceeds the limit does [`fit`] shed lower-priority
//! redundant lists while preserving chrome, device headers, the selected
//! device's project groups, and the focused workspace and its agents.

use crate::chat::turns::{Hidden, marker, refit_timeline};
use serde_json::Value;

/// Matches `moonframe_providers::MAX_ENTRIES`.
pub(super) const MAX_ENTRIES: usize = 10_000;
/// Matches `moonframe_providers::json::MAX_JSON`.
pub(super) const MAX_JSON: usize = 1024 * 1024;

/// Exact node count as counted by `moonframe_providers::json::convert`.
pub(super) fn count_values(value: &Value) -> usize {
    match value {
        Value::Array(items) => 1 + items.iter().map(count_values).sum::<usize>(),
        Value::Object(fields) => 1 + fields.values().map(count_values).sum::<usize>(),
        _ => 1,
    }
}

#[cfg(test)]
fn within_limits(value: &Value) -> bool {
    count_values(value) <= MAX_ENTRIES
        && serde_json::to_string(value).is_ok_and(|json| json.len() <= MAX_JSON)
}

/// Removes `Value::Null` keys from objects recursively. Array elements are
/// never removed so list indices stay intact.
/// Count the retained nodes on the same pass.
fn strip_nulls(value: &mut Value) -> usize {
    let mut count = 1;
    match value {
        Value::Object(fields) => {
            fields.retain(|_, v| {
                if v.is_null() {
                    return false;
                }
                count += strip_nulls(v);
                true
            });
        }
        Value::Array(items) => {
            for item in items {
                count += strip_nulls(item);
            }
        }
        _ => {}
    }
    count
}

/// Ensures `value` fits within Moonframe's provider publish limits.
pub(super) fn fit(value: &mut Value) {
    let before = strip_nulls(value);
    if before <= MAX_ENTRIES
        && serde_json::to_string(value).is_ok_and(|json| json.len() <= MAX_JSON)
    {
        return;
    }
    shed(value, before);
    tracing::debug!(
        before,
        after = count_values(value),
        limit = MAX_ENTRIES,
        "Trimmed Moonframe provider snapshot to stay within publish limits"
    );
}

fn shed(value: &mut Value, mut count: usize) {
    let Some(root) = value.as_object_mut() else {
        return;
    };

    // 1. Shed `search` lists from non-selected devices, then the selected one.
    if drop_device_field(root, "search", false, &mut count) {
        return;
    }
    if drop_device_field(root, "search", true, &mut count) {
        return;
    }

    // 2. Shed `workspaces` from non-selected devices one at a time, keeping
    // device headers and metadata intact.
    if drop_device_field(root, "workspaces", false, &mut count) {
        return;
    }

    // 3. The selected device's workspaces also live in `root.workspaces`;
    // drop the duplicate copy under `devices` before touching `root.workspaces`.
    if drop_device_field(root, "workspaces", true, &mut count) {
        return;
    }

    // 4. Compact long histories before trimming the rest of the sidebar.
    if trim_chat_turns(root) {
        return;
    }

    // 5. Shed agents that do not belong to the focused workspace, keeping
    // focused agents intact while non-focused workspaces are trimmed next.
    let focused = focused_workspace(root);
    trim_other_agents(root, focused.as_ref());
    if within_limits_obj(root) {
        return;
    }

    // 6. Trim non-focused workspaces, always keeping the focused workspace.
    trim_workspaces(root);
    if within_limits_obj(root) {
        return;
    }

    // 7. Only if still over after non-focused agents and workspaces are gone,
    // trim the remaining (focused) agents.
    trim_array_tail(root, "agents");
    if within_limits_obj(root) {
        return;
    }

    // 8. Provider-agnostic safety net (also covers `sheprd_details` lists such
    // as `files`, `git.changes`, `git.commits`, or oversized strings).
    trim_details_lists(root);
    if within_limits_obj(root) {
        return;
    }
    shrink_largest_arrays(root);
}

fn within_limits_obj(root: &serde_json::Map<String, Value>) -> bool {
    let count = 1 + root.values().map(count_values).sum::<usize>();
    if count > MAX_ENTRIES {
        return false;
    }
    serde_json::to_string(root).is_ok_and(|json| json.len() <= MAX_JSON)
}

fn drop_device_field(
    root: &mut serde_json::Map<String, Value>,
    field: &str,
    selected: bool,
    count: &mut usize,
) -> bool {
    let len = root
        .get("devices")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    for index in (0..len).rev() {
        let matches = root
            .get("devices")
            .and_then(Value::as_array)
            .and_then(|devices| devices.get(index))
            .is_some_and(|device| (device["selected"] == true) == selected);
        if !matches {
            continue;
        }
        let Some(list) = root
            .get_mut("devices")
            .and_then(Value::as_array_mut)
            .and_then(|devices| devices.get_mut(index))
            .and_then(Value::as_object_mut)
            .and_then(|device| device.get_mut(field))
            .and_then(Value::as_array_mut)
            .filter(|list| !list.is_empty())
        else {
            continue;
        };
        // The array itself stays. Only traverse the removed rows, rather
        // than recounting the entire fleet after clearing each device.
        *count -= list.iter().map(count_values).sum::<usize>();
        list.clear();
        if *count <= MAX_ENTRIES
            && serde_json::to_string(root).is_ok_and(|json| json.len() <= MAX_JSON)
        {
            return true;
        }
    }
    false
}

fn trim_chat_turns(root: &mut serde_json::Map<String, Value>) -> bool {
    let Some(turns) = root.get_mut("chat_turns").and_then(Value::as_object_mut) else {
        return false;
    };
    let total = turns.get("total").and_then(Value::as_u64);
    let deleted = turns.get("deleted") == Some(&Value::Bool(true));
    let Some(mut prompts) = turns
        .get("entries")
        .and_then(Value::as_array)
        .filter(|entries| !entries.is_empty())
        .cloned()
    else {
        return false;
    };
    // The marker of those left out, which counts anew below.
    prompts.retain(|entry| entry.get("day").is_none());
    // Below four prompts a first, a gap and a last would save no rows.
    // Keep the remaining ticks while the caller sheds unrelated data.
    while prompts.len() > 3 {
        let Some(last) = prompts.drain(1..=prompts.len() / 2).next_back() else {
            break;
        };
        let hidden = Hidden {
            prompts: total
                .and_then(|total| usize::try_from(total).ok())
                .map(|total| total.saturating_sub(prompts.len())),
            deleted,
        };
        let mut entries = prompts.clone();
        let mut marker = marker(last["id"].as_str().unwrap_or_default(), hidden);
        strip_nulls(&mut marker);
        entries.insert(1, marker);
        set_chat_turns(root, entries);
        if within_limits_obj(root) {
            return true;
        }
    }
    false
}

fn set_chat_turns(root: &mut serde_json::Map<String, Value>, entries: Vec<Value>) {
    if let Some(turns) = root.get_mut("chat_turns").and_then(Value::as_object_mut) {
        refit_timeline(turns, entries.len());
        turns.insert("entries".to_owned(), Value::Array(entries));
    }
}

fn focused_workspace(root: &serde_json::Map<String, Value>) -> Option<(String, String)> {
    root.get("workspaces")?
        .as_array()?
        .iter()
        .find(|row| row["focused"] == true)
        .and_then(|row| {
            Some((
                row["id"].as_str()?.to_owned(),
                row["endpoint"].as_str()?.to_owned(),
            ))
        })
}

fn trim_other_agents(
    root: &mut serde_json::Map<String, Value>,
    focused: Option<&(String, String)>,
) {
    let Some(len) = root.get("agents").and_then(Value::as_array).map(Vec::len) else {
        return;
    };
    let Some((workspace_id, endpoint)) = focused else {
        trim_array_tail(root, "agents");
        return;
    };
    let mut count = 1 + root.values().map(count_values).sum::<usize>();
    for index in (0..len).rev() {
        let keep = root["agents"]
            .as_array()
            .and_then(|agents| agents.get(index))
            .is_some_and(|agent| {
                agent["workspace"].as_str() == Some(workspace_id.as_str())
                    && agent["endpoint"].as_str() == Some(endpoint.as_str())
            });
        if keep {
            continue;
        }
        if let Some(agents) = root.get_mut("agents").and_then(Value::as_array_mut) {
            let removed = agents.remove(index);
            count = count.saturating_sub(count_values(&removed));
        }
        if count <= MAX_ENTRIES && within_limits_obj(root) {
            return;
        }
    }
}

fn trim_workspaces(root: &mut serde_json::Map<String, Value>) {
    let Some(len) = root
        .get("workspaces")
        .and_then(Value::as_array)
        .map(Vec::len)
    else {
        return;
    };
    let mut count = 1 + root.values().map(count_values).sum::<usize>();
    for index in (0..len).rev() {
        let is_focused = root["workspaces"]
            .as_array()
            .and_then(|rows| rows.get(index))
            .is_some_and(|row| row["focused"] == true);
        if is_focused {
            continue;
        }
        if let Some(rows) = root.get_mut("workspaces").and_then(Value::as_array_mut) {
            let removed = rows.remove(index);
            count = count.saturating_sub(count_values(&removed));
        }
        if count <= MAX_ENTRIES && within_limits_obj(root) {
            return;
        }
    }
}

fn trim_details_lists(root: &mut serde_json::Map<String, Value>) {
    trim_array_tail(root, "files");
    if within_limits_obj(root) {
        return;
    }
    for key in ["changes", "commits"] {
        while let Some(list) = root
            .get_mut("git")
            .and_then(Value::as_object_mut)
            .and_then(|git| git.get_mut(key))
            .and_then(Value::as_array_mut)
        {
            if list.is_empty() {
                break;
            }
            let keep = list.len() / 2;
            list.truncate(keep);
            if within_limits_obj(root) {
                return;
            }
        }
    }
}

fn trim_array_tail(root: &mut serde_json::Map<String, Value>, key: &str) {
    while let Some(list) = root.get_mut(key).and_then(Value::as_array_mut) {
        if list.is_empty() {
            break;
        }
        let keep = list.len() / 2;
        list.truncate(keep);
        if within_limits_obj(root) {
            return;
        }
    }
}

fn shrink_largest_arrays(root: &mut serde_json::Map<String, Value>) {
    loop {
        if within_limits_obj(root) {
            return;
        }
        let largest = root
            .iter()
            .filter_map(|(k, v)| {
                let len = v.as_array().filter(|a| !a.is_empty())?.len();
                Some((k.clone(), count_values(v), len))
            })
            .max_by_key(|(_, cost, _)| *cost);
        let Some((key, _, _)) = largest else {
            // An oversized timeline must disappear as a whole. Leaving its
            // box with no entries mounts an empty revision ruler over chat.
            root.remove("chat_turns");
            return;
        };
        if let Some(list) = root.get_mut(&key).and_then(Value::as_array_mut) {
            let keep = list.len() / 2;
            list.truncate(keep);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
