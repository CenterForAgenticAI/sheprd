# Demo mode: a second app with made-up projects and agents.

# $path is a folder.
error-demo-already-running = A demo is already running in { $path }
# $error is the system's text.
error-demo-core = Could not run the demo's made-up core: { $error }
error-demo-declined = The phone was not approved
# $status is how the process ended; $log is the file holding its output.
error-demo-exited = The demo app quit as it started ({ $status }); see { $log }
# $error is the system's text.
error-demo-io = Could not set up the demo profile: { $error }
error-demo-no-daemon = The remote control daemon is not beside Sheprd, so no phone can see the demo
error-demo-no-phone = No running demo shows on phones; start one with sheprd demo start --phone
error-demo-no-state = No state directory: set HOME or XDG_STATE_HOME
error-demo-not-claimed = No phone claimed the pairing link in time
# $error is the daemon's or the system's text.
error-demo-pair = The demo's phone daemon refused: { $error }
error-demo-not-running = No demo is running
# $path is a folder.
error-demo-profile = { $path } is not a demo profile Sheprd made
# $error is the system's text.
error-demo-quit = The demo could not be asked to quit: { $error }
error-demo-unsupported = The demo is not available on this platform yet
# $log is the file holding the demo app's output.
error-demo-start-timeout = The demo app did not answer in time; see { $log }
