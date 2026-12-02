# Sheprd's automatic PreToolUse file lock hook; fail-open outside Sheprd.
if (-not $env:HERDR_PANE_ID -and -not $env:HC_TERMINAL_ID) { exit 0 }
$program = if ($env:SHEPRD_BINARY) { $env:SHEPRD_BINARY } else { 'sheprd' }
if (-not (Get-Command $program -ErrorAction SilentlyContinue)) { exit 0 }
$inputText = [Console]::In.ReadToEnd()
$err = ($inputText | & $program lock hook pre-tool-use 2>&1 | Out-String).Trim()
$code = $LASTEXITCODE
if ($code -eq 2) {
  if ($err.StartsWith('Unknown option:') -or $err.StartsWith('Usage:')) { exit 0 }
  [Console]::Error.WriteLine($err)
  exit 2
}
exit 0
