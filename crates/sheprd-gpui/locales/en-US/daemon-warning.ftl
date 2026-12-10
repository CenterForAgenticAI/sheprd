# The notice shown when the local daemon's socket fails the checks the app
# makes before it reads local Git and pull request details. Each body says
# what failed, then how to fix it; "the GUI" is this app. When $command is
# "yes", a chmod command line follows the body on its own line.

daemon-warning-title = Local Git and PR details unavailable
daemon-warning-peer-user = The daemon's user could not be verified as your user. Run the local daemon as your user, then reconnect the GUI.
daemon-warning-not-socket = The standard local endpoint is missing or is not a socket. Connect to the standard local session to enable Git and PR details.
daemon-warning-other-socket = This is not the standard local session socket. Connect to the standard local session to enable Git and PR details.
daemon-warning-socket-permissions =
    { $command ->
        [yes] The daemon socket has untrusted ownership or write permissions. Check ownership and remove group/other write access, then reconnect the GUI.
       *[no] The daemon socket has untrusted ownership or write permissions. Make it owned by your user, remove group/other write access, then reconnect the GUI.
    }
daemon-warning-directory-permissions =
    { $command ->
        [yes] The daemon socket directory must be owned by your user and not world-writable. Check ownership and remove world-write access, then reconnect the GUI.
       *[no] The daemon socket directory must be owned by your user and not world-writable. Make it owned by your user, remove world-write access, then reconnect the GUI.
    }

# macOS only. The local Herdr server was started by an earlier run of this
# app that has quit (after an update or a relaunch), so macOS no longer applies
# this app's privacy access to programs in its panes. When $command is "yes",
# the stop command follows on its own line. Keep "Terminal > Reconnect" as written.
daemon-warning-privacy-title = Panes may lack privacy access
daemon-warning-privacy-body =
    { $command ->
        [yes] This Herdr server was started by an earlier run of Sheprd, so macOS no longer gives programs in its panes the access you granted Sheprd, such as Files & Folders or Local Network, and denies them without asking. To fix it, run the command below in a terminal, then Terminal > Reconnect. Stopping the server ends the programs running in its panes.
       *[no] This Herdr server was started by an earlier run of Sheprd, so macOS no longer gives programs in its panes the access you granted Sheprd, such as Files & Folders or Local Network, and denies them without asking. To fix it, stop this session's Herdr server, then Terminal > Reconnect. Stopping the server ends the programs running in its panes.
    }
