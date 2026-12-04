# Sheprd's automatic turn-end file lock release hook; fail-open outside Sheprd.
if (-not $env:HERDR_PANE_ID -and -not $env:HC_TERMINAL_ID) { exit 0 }
$program = if ($env:SHEPRD_BINARY) { $env:SHEPRD_BINARY } else { 'sheprd' }
if (-not (Get-Command $program -ErrorAction SilentlyContinue)) { exit 0 }
& $program lock hook release-turn | Out-Null
exit 0
