# Share this session dialog (Phase 2 read-only session sharing).

remote-share-title = Share this session
remote-share-subtitle = Read-only · Agent stays on this machine
remote-share-subtitle-host = Read-only · Hosted on { $host }
remote-share-subtitle-relayed = Read-only · Relayed via this machine ({ $host })
remote-share-subtitle-probing = Checking { $host }…
remote-share-probing = Checking remote control on { $host }…
remote-share-host-unsupported = { $host } cannot host this share, and this machine cannot relay sessions from this host type.
remote-share-off = Remote control is off
remote-share-off-detail = Turn on Remote control in Settings to create expiring read-only links over a relay.
remote-share-unavailable = Session sharing is not available in this window.
remote-share-open-settings = Open Remote control settings

remote-share-permissions-label = Access
remote-share-view-only = View only
remote-share-view-only-detail = Guests can read permitted messages. No prompts, approvals, files, or terminals.

remote-share-mode-label = Sharing mode
remote-share-mode-live = Live
remote-share-mode-static = Snapshot
remote-share-mode-live-note = Streams live while this computer stays online.
remote-share-mode-static-note = Uploads an encrypted copy to the relay. Stays viewable until it expires, even when this computer is off.
remote-share-mode-static-probing = Checking how long this relay keeps snapshots…
remote-share-mode-static-unsupported = This relay does not keep static snapshots. Pick another relay or share live.

remote-share-history-label = Conversation history
remote-share-history-from-now = From this point
remote-share-history-all = Entire conversation

remote-share-tools-label = Tool output
remote-share-tools-off = Excluded
remote-share-tools-on = Include tool text
remote-share-tools-note = File paths, diffs, images, and terminal handles always stay excluded.

remote-share-card-label = Link preview
remote-share-card-none = No image
remote-share-card-activity = Activity
remote-share-card-transcript = Transcript
remote-share-card-loading = Drawing the link preview…
remote-share-card-unsupported = This host can't draw link previews yet.
remote-share-card-note = Shown wherever the link is posted. Anyone with the link can see this image, and sites like X keep a copy.
remote-share-card-from-now = Shared from this point, so the image shows no earlier messages.
remote-share-card-created = Link preview: { $card }
remote-share-card-relay-unsupported = This relay can't show link previews, so the link has no image.

remote-share-expiry-label = Link expires in
remote-share-expiry-15m = 15 min
remote-share-expiry-1h = 1 hour
remote-share-expiry-6h = 6 hours
remote-share-expiry-12h = 12 hours
remote-share-expiry-custom = Custom
remote-share-expiry-minutes = { $minutes } min
remote-share-expiry-hours = { $hours ->
    [one] 1 hour
   *[other] { $hours } hours
}
remote-share-expiry-hours-minutes = { $hours } h { $minutes } min
remote-share-expiry-days = { $days ->
    [one] 1 day
   *[other] { $days } days
}
remote-share-expiry-hint = You can stop sharing earlier at any time.
remote-share-expiry-static-hint = This relay keeps snapshots for up to { $max }. You can delete it earlier while online.

remote-share-relay-label = Relay
remote-share-relay-none = No relay listening. Configure a relay in Settings > Remote control to create a link.

remote-share-preview-label = Guest preview
remote-share-preview-loading = Loading guest preview…
remote-share-preview-empty-from-now = No prior messages will be shared. Guests only see messages sent after the link is created.
remote-share-preview-empty = No shareable messages yet.
remote-share-preview-count = { $count ->
    [one] { $count } message visible to guests
   *[other] { $count } messages visible to guests
}
remote-share-preview-warning = Selected text is shared as written and is not automatically redacted.
remote-share-preview-role-user = You
remote-share-preview-role-agent = Agent
remote-share-preview-role-tool = Tool

remote-share-create = Create invitation link
remote-share-creating = Creating link…
remote-share-create-static = Create snapshot link
remote-share-creating-static = Uploading snapshot…
remote-share-created-label = One-time invitation link
remote-share-created-static-label = Static snapshot link
remote-share-created-note = Anyone with this link can view this session until it expires.
remote-share-created-static-note = Anyone with this link can view this snapshot until it expires, even when this computer is off.
remote-share-copy = Copy link
remote-share-copied = Copied

remote-share-active-title = Active shares for this chat
remote-share-active-row = { $history } · { $tools } · { $relay }
remote-share-active-row-card = { $history } · { $tools } · { $card } · { $relay }
remote-share-active-snapshot = Snapshot
remote-share-stop = Stop sharing
remote-share-delete = Delete
remote-share-stopping = Stopping…
# Shown in the window when the dialog was closed before the stop failed.
remote-share-stop-failed = This chat may still be shared. Sharing could not be stopped: { $error }
remote-share-close = Close
remote-share-retry = Retry

# The popover under a shared chat's Live pill.
remote-share-live-title = Sharing this chat
remote-share-live-meta = View only · { $left } left
remote-share-live-meta-snapshot = Snapshot · { $left } left
remote-share-live-watching = { $count ->
    [one] { $count } guest watching
   *[other] { $count } guests watching
}
remote-share-live-nobody = Nobody watching yet
remote-share-live-loading = Checking who is watching…
remote-share-live-none = This chat is no longer shared.
remote-share-live-no-link = This link can't be shown again. Create another in Share settings.
remote-share-live-settings = Share settings…
remote-share-live-again = Share again…
