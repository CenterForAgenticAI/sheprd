# Setting up every other host like this computer, in a window of its own: herdr-core,
# sheprd-acp for chats, the coding agents this computer has, and the
# repositories the window shows here. $host is a device's name in the sidebar;
# $agent is a coding agent's product name, such as Claude Code.

host-setup-title = Set up all hosts
host-setup-installing-title = Setting up hosts
host-setup-sign-in-title = Sign in on each host
host-setup-done-title = Hosts set up

host-setup-reading-local = Reading what this computer has…
# $read and $total count hosts.
host-setup-reading-hosts = Read { $read } of { $total } hosts…
# $agents lists the agents' product names; $repos counts repositories.
host-setup-from-local = Like this computer: { $agents }, and { $repos ->
    [one] one repository
   *[other] { $repos } repositories
}.
host-setup-from-local-no-agents = Like this computer: { $repos ->
    [one] one repository
   *[other] { $repos } repositories
}. It has no coding agent this window installs.
host-setup-no-hosts = There is no other host to set up. Add or turn on a device first.
host-setup-note = Ticked items install on each host without asking. Agents that need a sign-in ask for it afterwards, one host at a time. Closing this window stops the setup.

host-setup-reading = Reading…
# $error is why the host could not be read, in the system's or SSH's words.
host-setup-read-failed = Could not read it: { $error }
host-setup-host-ready = Has everything
host-setup-have = Installed

# The item names in a host's list.
host-setup-item-core = herdr-core
host-setup-item-chats = Chats (sheprd-acp)

# How an item would install, beside it.
host-setup-method-signed-suite = Signed Sheprd release
host-setup-method-pinned = Sheprd's pinned build
host-setup-method-bundled = This Sheprd's build
host-setup-method-mise = With mise
host-setup-method-installer = With its own installer
host-setup-method-npm = With npm
host-setup-method-clone = git clone into the same folder

# Why an item cannot install on a host.
host-setup-need-curl = Needs curl on the host
host-setup-need-node = Needs Node.js (npm) or mise on the host
host-setup-need-git = Needs git on the host
host-setup-need-folder = The folder there holds something else
host-setup-unsupported = This host cannot install it

host-setup-progress-waiting = Waiting…
host-setup-progress-running = Installing…
host-setup-progress-done = Installed

# $count is how many items are ticked, over every host.
host-setup-install = { $count ->
    [one] Install one item
   *[other] Install { $count } items
}
host-setup-continue = Continue
host-setup-cancel = Cancel
host-setup-close = Close

# $index and $total count sign-ins.
host-setup-sign-in-count = Sign-in { $index } of { $total }
host-setup-sign-in-heading = { $agent } on { $host }
host-setup-sign-in-asked = Open the sign-in to run this on { $host }. It shows a link or a code to finish on this computer.
host-setup-sign-in-waiting = Finish signing in to { $agent } in its tab on { $host } in the main window, then choose Signed in here.
host-setup-sign-in-checking = Checking…
host-setup-sign-in-not-yet = { $host } has no { $agent } sign-in yet.
host-setup-open = Open sign-in
host-setup-check = Signed in
host-setup-skip = Skip
host-setup-skip-host = Skip this host
# The workspace a sign-in opens in on a host that has none.
host-setup-workspace = Setup
# A hint in the main window once a sign-in tab opened there.
host-setup-sign-in-opened = Sign in to { $agent } on { $host } here, then choose Signed in in the Set up all hosts window.
host-setup-sign-in-not-opened = Could not open a sign-in on { $host }. Is herdr-core installed and connected there?

# $installed, $failed, $signed, and $skipped count items and sign-ins.
host-setup-done-body = { $installed ->
    [one] One item installed
   *[other] { $installed } items installed
}, { $failed } failed. { $signed ->
    [one] One sign-in done
   *[other] { $signed } sign-ins done
}, { $skipped } skipped.
# $item is what did not install; $error says why.
host-setup-done-failure = { $host }: { $item }: { $error }
# A host the setup could not read, so it set nothing up there.
host-setup-done-unread = { $host }: could not read it, so nothing was set up: { $error }
host-setup-local-failed = Could not read this computer: { $error }

host-setup-repair = Install Sheprd…
host-setup-missing = Sheprd is missing on this device.
host-setup-suite-title = Install Sheprd
host-setup-suite-summary = Review the tools missing on each device.
host-setup-suite-note = Install the signed release in your home folder. Existing tools and running sessions stay in place. Open Sheprd on the device to enable app updates.
host-setup-item-suite = Sheprd with chats (sheprd-acp), terminals, remote control and other tools
host-setup-suite-checking = Checking the device and release…
host-setup-suite-download = Downloading Sheprd… { $percent }%
host-setup-suite-transfer = Copying to device… { $percent }%
host-setup-suite-install = Verifying and installing Sheprd…
host-setup-suggest = Install Sheprd and its tools on { $host }
host-setup-banner = Sheprd is missing on { $hosts }. Install the app and its tools, including sheprd-acp for chats?
host-setup-suite-chats = Installing sheprd-acp for chats…
host-setup-suite-core = Installing herdr-core for terminals…
