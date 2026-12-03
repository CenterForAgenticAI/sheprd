locks-confirm-unlock-title = { $count ->
    [one] Break 1 file lock?
   *[other] Break { $count } file locks?
}
locks-confirm-unlock-note = Another tab holds these paths. Breaking its lock allows concurrent edits and may cause conflicting changes.
locks-confirm-unlock-row = { $path } — held by { $owner } ({ $provenance })
locks-confirm-unlock-cancel = Cancel
locks-confirm-unlock-confirm = Break lock

locks-badge-holding-aria = File locks held — click to manage
locks-badge-waiting-aria = Waiting on file lock — click to inspect
locks-tooltip-holding-header = { $count ->
    [one] Holding 1 file lock:
   *[other] Holding { $count } file locks:
}
locks-tooltip-waiting-header = Waiting for file lock:
locks-tooltip-lock-line = { $path } ({ $provenance }, { $ttl })
locks-tooltip-wait-line = { $paths } — blocked by { $blockers }
locks-tooltip-click-hint = Click badge to inspect or force unlock

locks-inspect-title = File locks — { $tab }
locks-inspect-held-heading = Held by this tab
locks-inspect-waiting-heading = Waiting on locks
locks-inspect-blockers-heading = Blocking locks
locks-inspect-empty = This tab holds no active file locks.
locks-inspect-meta = { $provenance } · { $ttl } remaining
locks-inspect-meta-reason = { $provenance } · { $ttl } remaining · { $reason }
locks-inspect-wait-row = Waiting { $elapsed } for { $paths }
locks-inspect-blocked-by = Held by { $owner }
locks-inspect-holder-blocked = Waiting on user input
locks-inspect-force-unlock = Force unlock
locks-inspect-unlock-all = Unlock all
locks-inspect-close = Close
