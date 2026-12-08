# Why launch at login could not be turned on or off (Windows and Linux).
# sheprd-launcher.exe is a file name.

# $path is where the launcher should be.
error-launch-at-login-no-launcher = Launch at login needs sheprd-launcher.exe beside the app, at { $path }
error-launch-at-login-current-exe = Could not find the running executable
# $operation is what failed on the startup entry in the registry.
error-launch-at-login-registry = { $operation ->
    [open] Could not open the startup entry
    [read] Could not read the startup entry
    [write] Could not write the startup entry
   *[remove] Could not remove the startup entry
}
# $path is the running executable path that cannot be written to a desktop entry.
error-launch-at-login-invalid-executable-path = Launch at login cannot write executable path { $path }
# $path is a symlink or non-regular file refused in the XDG autostart directory.
error-launch-at-login-unsafe-path = Refusing to use symlink or non-regular autostart path { $path }
# $path is the XDG autostart directory that could not be created.
error-launch-at-login-autostart-dir = Could not create the autostart directory { $path }
# $operation is what failed on the XDG autostart entry; $path is its path.
error-launch-at-login-autostart = { $operation ->
    [read] Could not read the autostart entry at { $path }
    [write] Could not write the autostart entry at { $path }
   *[remove] Could not remove the autostart entry at { $path }
}
