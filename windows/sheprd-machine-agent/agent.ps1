# sheprd-machine-agent for Windows guests (PowerShell 5.1+ / .NET built-in)
#
# Speaks Sheprd's bounded 4-byte big-endian length-prefixed JSON protocol over
# the virtio-serial port `\\.\Global\org.sheprd.agent.0` (provided by the
# virtio-win `vioserial` driver). Run inside the logged-in desktop user session.

param(
    [string]$DevicePath = "\\.\Global\org.sheprd.agent.0"
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms

Add-Type @"
using System;
using System.IO;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;

public static class SheprdWin32 {
    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    public static extern SafeFileHandle CreateFile(
        string lpFileName,
        uint dwDesiredAccess,
        uint dwShareMode,
        IntPtr lpSecurityAttributes,
        uint dwCreationDisposition,
        uint dwFlagsAndAttributes,
        IntPtr hTemplateFile
    );

    public static FileStream OpenDevice(string path) {
        const uint GENERIC_READ = 0x80000000;
        const uint GENERIC_WRITE = 0x40000000;
        const uint OPEN_EXISTING = 3;
        SafeFileHandle handle = CreateFile(path, GENERIC_READ | GENERIC_WRITE, 0, IntPtr.Zero, OPEN_EXISTING, 0, IntPtr.Zero);
        if (handle.IsInvalid) {
            throw new IOException("Cannot open virtio-serial device: " + Marshal.GetLastWin32Error());
        }
        return new FileStream(handle, FileAccess.ReadWrite);
    }

    [DllImport("user32.dll")]
    public static extern bool SetCursorPos(int X, int Y);

    [DllImport("user32.dll")]
    public static extern void mouse_event(uint dwFlags, uint dx, uint dy, uint dwData, UIntPtr dwExtraInfo);

    public const uint MOUSEEVENTF_LEFTDOWN = 0x0002;
    public const uint MOUSEEVENTF_LEFTUP = 0x0004;
    public const uint MOUSEEVENTF_RIGHTDOWN = 0x0008;
    public const uint MOUSEEVENTF_RIGHTUP = 0x0010;
}
"@

$MaxRequestBytes = 1048576

function Read-Exact([System.IO.Stream]$Stream, [int]$Count) {
    $buf = New-Object byte[] $Count
    $read = 0
    while ($read -lt $Count) {
        $n = $Stream.Read($buf, $read, $Count - $read)
        if ($n -le 0) { return $null }
        $read += $n
    }
    return $buf
}

function Write-Frame([System.IO.Stream]$Stream, [hashtable]$Payload) {
    $json = $Payload | ConvertTo-Json -Compress -Depth 6
    $bytes = [System.Text.Encoding]::UTF8.GetBytes($json)
    $len = [BitConverter]::GetBytes([int]$bytes.Length)
    [Array]::Reverse($len)
    $Stream.Write($len, 0, 4)
    $Stream.Write($bytes, 0, $bytes.Length)
    $Stream.Flush()
}

function Handle-Request([object]$Req) {
    $op = $Req.op
    $bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    switch ($op) {
        "hello" {
            return @{
                ok = $true
                version = 1
                width = [int]$bounds.Width
                height = [int]$bounds.Height
                scale = 1.0
                accessibility = $true
                screen_recording = $true
                capabilities = @{
                    exec = $true
                    screenshot = $true
                    pointer = $true
                    keyboard = $true
                    text = $true
                    desktop_ready = $true
                }
            }
        }
        "screenshot" {
            $bmp = New-Object System.Drawing.Bitmap($bounds.Width, $bounds.Height)
            $gfx = [System.Drawing.Graphics]::FromImage($bmp)
            $gfx.CopyFromScreen($bounds.Location, [System.Drawing.Point]::Empty, $bounds.Size)
            $ms = New-Object System.IO.MemoryStream
            $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
            $b64 = [Convert]::ToBase64String($ms.ToArray())
            $gfx.Dispose(); $bmp.Dispose(); $ms.Dispose()
            return @{
                ok = $true
                width = [int]$bounds.Width
                height = [int]$bounds.Height
                png = $b64
            }
        }
        "click" {
            $x = [int]$Req.x
            $y = [int]$Req.y
            $count = if ($Req.count) { [Math]::Max(1, [Math]::Min(3, [int]$Req.count)) } else { 1 }
            $right = ($Req.button -eq "right")
            $down = if ($right) { [SheprdWin32]::MOUSEEVENTF_RIGHTDOWN } else { [SheprdWin32]::MOUSEEVENTF_LEFTDOWN }
            $up = if ($right) { [SheprdWin32]::MOUSEEVENTF_RIGHTUP } else { [SheprdWin32]::MOUSEEVENTF_LEFTUP }
            [SheprdWin32]::SetCursorPos($x, $y) | Out-Null
            for ($i = 0; $i -lt $count; $i++) {
                [SheprdWin32]::mouse_event($down, 0, 0, 0, [UIntPtr]::Zero)
                [SheprdWin32]::mouse_event($up, 0, 0, 0, [UIntPtr]::Zero)
            }
            return @{ ok = $true }
        }
        "type" {
            [System.Windows.Forms.SendKeys]::SendWait([string]$Req.text)
            return @{ ok = $true }
        }
        "exec" {
            $argv = @($Req.argv)
            if ($argv.Count -eq 0) {
                return @{ ok = $false; error = "invalid"; message = "exec needs argv" }
            }
            $timeoutMs = if ($Req.timeout_ms) { [int]$Req.timeout_ms } else { 120000 }
            $psi = New-Object System.Diagnostics.ProcessStartInfo
            $psi.FileName = $argv[0]
            if ($argv.Count -gt 1) {
                $psi.Arguments = ($argv[1..($argv.Count - 1)] | ForEach-Object { '"' + ($_ -replace '"', '\"') + '"' }) -join ' '
            }
            if ($Req.cwd) { $psi.WorkingDirectory = [string]$Req.cwd }
            $psi.UseShellExecute = $false
            $psi.RedirectStandardOutput = $true
            $psi.RedirectStandardError = $true
            $psi.CreateNoWindow = $true
            $proc = [System.Diagnostics.Process]::Start($psi)
            $exited = $proc.WaitForExit($timeoutMs)
            if (-not $exited) {
                try { $proc.Kill() } catch {}
            }
            $stdout = $proc.StandardOutput.ReadToEnd()
            $stderr = $proc.StandardError.ReadToEnd()
            return @{
                ok = $true
                status = if ($exited) { $proc.ExitCode } else { $null }
                stdout = $stdout
                stderr = $stderr
                truncated = $false
                timed_out = (-not $exited)
            }
        }
        default {
            return @{ ok = $false; error = "invalid"; message = "unknown op" }
        }
    }
}

Write-Host "sheprd-machine-agent listening on $DevicePath"
while ($true) {
    try {
        $stream = [SheprdWin32]::OpenDevice($DevicePath)
        try {
            while ($true) {
                $hdr = Read-Exact $stream 4
                if ($null -eq $hdr) { break }
                [Array]::Reverse($hdr)
                $len = [BitConverter]::ToInt32($hdr, 0)
                if ($len -le 0 -or $len -gt $MaxRequestBytes) {
                    Write-Frame $stream @{ ok = $false; error = "invalid"; message = "request length out of bounds" }
                    break
                }
                $body = Read-Exact $stream $len
                if ($null -eq $body) { break }
                $text = [System.Text.Encoding]::UTF8.GetString($body)
                try {
                    $req = $text | ConvertFrom-Json
                    $reply = Handle-Request $req
                } catch {
                    $reply = @{ ok = $false; error = "failed"; message = $_.Exception.Message }
                }
                Write-Frame $stream $reply
            }
        } finally {
            $stream.Dispose()
        }
    } catch {
        Start-Sleep -Milliseconds 500
    }
}
