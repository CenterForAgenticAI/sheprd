# sheprd-machine-agent for Windows guests (PowerShell 5.1+ / .NET built-in)
#
# Speaks Sheprd's bounded 4-byte big-endian length-prefixed JSON protocol over
# the virtio-serial port `\\.\Global\org.sheprd.agent.0` (provided by the
# virtio-win `vioserial` driver). Run inside the logged-in desktop user session.

param(
    [string]$DevicePath = "\\.\Global\org.sheprd.agent.0",
    [string]$AuthToken = $env:SHEPRD_AGENT_AUTH_TOKEN
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms

Add-Type @"
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using Microsoft.Win32.SafeHandles;

public sealed class SheprdExecResult {
    public int? Status;
    public string Stdout;
    public string Stderr;
    public bool Truncated;
    public bool TimedOut;
}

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

    [DllImport("user32.dll", SetLastError = true)]
    private static extern uint SendInput(uint nInputs, INPUT[] pInputs, int cbSize);

    [DllImport("user32.dll")]
    public static extern short VkKeyScanW(char ch);

    [StructLayout(LayoutKind.Sequential)]
    private struct INPUT {
        public uint type;
        public InputUnion u;
    }

    [StructLayout(LayoutKind.Explicit)]
    private struct InputUnion {
        [FieldOffset(0)] public MOUSEINPUT mi;
        [FieldOffset(0)] public KEYBDINPUT ki;
        [FieldOffset(0)] public HARDWAREINPUT hi;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct MOUSEINPUT {
        public int dx;
        public int dy;
        public uint mouseData;
        public uint dwFlags;
        public uint time;
        public UIntPtr dwExtraInfo;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct KEYBDINPUT {
        public ushort wVk;
        public ushort wScan;
        public uint dwFlags;
        public uint time;
        public UIntPtr dwExtraInfo;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct HARDWAREINPUT {
        public uint uMsg;
        public ushort wParamL;
        public ushort wParamH;
    }

    private const uint INPUT_KEYBOARD = 1;
    private const uint KEYEVENTF_EXTENDEDKEY = 0x0001;
    private const uint KEYEVENTF_KEYUP = 0x0002;
    private const uint KEYEVENTF_UNICODE = 0x0004;

    public const uint MOUSEEVENTF_LEFTDOWN = 0x0002;
    public const uint MOUSEEVENTF_LEFTUP = 0x0004;
    public const uint MOUSEEVENTF_RIGHTDOWN = 0x0008;
    public const uint MOUSEEVENTF_RIGHTUP = 0x0010;
    public const uint MOUSEEVENTF_MIDDLEDOWN = 0x0020;
    public const uint MOUSEEVENTF_MIDDLEUP = 0x0040;

    private static bool IsExtendedKey(ushort vk) {
        switch (vk) {
            case 0x21: // PageUp
            case 0x22: // PageDown
            case 0x23: // End
            case 0x24: // Home
            case 0x25: // Left
            case 0x26: // Up
            case 0x27: // Right
            case 0x28: // Down
            case 0x2D: // Insert
            case 0x2E: // Delete
            case 0x5B: // LWin
            case 0x5C: // RWin
                return true;
            default:
                return false;
        }
    }

    private static INPUT MakeVkInput(ushort vk, bool keyUp) {
        uint flags = keyUp ? KEYEVENTF_KEYUP : 0;
        if (IsExtendedKey(vk)) {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        INPUT input = new INPUT();
        input.type = INPUT_KEYBOARD;
        input.u.ki.wVk = vk;
        input.u.ki.wScan = 0;
        input.u.ki.dwFlags = flags;
        return input;
    }

    private static INPUT MakeUnicodeInput(char ch, bool keyUp) {
        INPUT input = new INPUT();
        input.type = INPUT_KEYBOARD;
        input.u.ki.wVk = 0;
        input.u.ki.wScan = (ushort)ch;
        input.u.ki.dwFlags = KEYEVENTF_UNICODE | (keyUp ? KEYEVENTF_KEYUP : 0);
        return input;
    }

    private static void DispatchInputs(INPUT[] inputs) {
        if (inputs.Length == 0) {
            return;
        }
        int cbSize = Marshal.SizeOf(typeof(INPUT));
        uint sent = SendInput((uint)inputs.Length, inputs, cbSize);
        if (sent != (uint)inputs.Length) {
            throw new IOException("SendInput failed with Win32 error " + Marshal.GetLastWin32Error());
        }
    }

    public static void SendUnicodeText(string text) {
        if (string.IsNullOrEmpty(text)) {
            return;
        }
        int i = 0;
        while (i < text.Length) {
            char ch = text[i];
            if (ch == '\r') {
                if (i + 1 < text.Length && text[i + 1] == '\n') {
                    i++;
                }
                DispatchInputs(new INPUT[] { MakeVkInput(0x0D, false), MakeVkInput(0x0D, true) });
            } else if (ch == '\n') {
                DispatchInputs(new INPUT[] { MakeVkInput(0x0D, false), MakeVkInput(0x0D, true) });
            } else if (ch == '\t') {
                DispatchInputs(new INPUT[] { MakeVkInput(0x09, false), MakeVkInput(0x09, true) });
            } else {
                DispatchInputs(new INPUT[] { MakeUnicodeInput(ch, false), MakeUnicodeInput(ch, true) });
            }
            i++;
        }
    }

    public static void SendKeyCombo(ushort vk, ushort[] modifiers) {
        List<ushort> pressed = new List<ushort>();
        try {
            if (modifiers != null) {
                for (int i = 0; i < modifiers.Length; i++) {
                    DispatchInputs(new INPUT[] { MakeVkInput(modifiers[i], false) });
                    pressed.Add(modifiers[i]);
                }
            }
            DispatchInputs(new INPUT[] { MakeVkInput(vk, false), MakeVkInput(vk, true) });
        } finally {
            for (int i = pressed.Count - 1; i >= 0; i--) {
                try {
                    DispatchInputs(new INPUT[] { MakeVkInput(pressed[i], true) });
                } catch {}
            }
        }
    }

    public static bool FixedTimeEquals(string expected, string actual) {
        if (expected == null || actual == null) {
            return false;
        }
        byte[] a = Encoding.UTF8.GetBytes(expected);
        byte[] b = Encoding.UTF8.GetBytes(actual);
        int diff = a.Length ^ b.Length;
        int len = Math.Min(a.Length, b.Length);
        for (int i = 0; i < len; i++) {
            diff |= a[i] ^ b[i];
        }
        return diff == 0;
    }

    private sealed class TailDrainer {
        private readonly Stream _stream;
        private readonly int _limit;
        private readonly MemoryStream _buf = new MemoryStream();
        private readonly object _lock = new object();
        private bool _truncated = false;
        private readonly Thread _thread;

        public TailDrainer(Stream stream, int limit) {
            _stream = stream;
            _limit = limit;
            _thread = new Thread(Run);
            _thread.IsBackground = true;
            _thread.Start();
        }

        private void Run() {
            byte[] chunk = new byte[65536];
            try {
                while (true) {
                    int n = _stream.Read(chunk, 0, chunk.Length);
                    if (n <= 0) {
                        break;
                    }
                    lock (_lock) {
                        _buf.Write(chunk, 0, n);
                        if (_buf.Length > _limit) {
                            byte[] all = _buf.ToArray();
                            int start = all.Length - _limit;
                            _buf.SetLength(0);
                            _buf.Write(all, start, _limit);
                            _truncated = true;
                        }
                    }
                }
            } catch {}
        }

        public bool Join(int timeoutMs) {
            return _thread.Join(Math.Max(0, timeoutMs));
        }

        public string Snapshot(out bool truncated) {
            lock (_lock) {
                truncated = _truncated;
                return Encoding.UTF8.GetString(_buf.ToArray());
            }
        }
    }

    private static void KillProcessTree(int pid) {
        try {
            ProcessStartInfo psi = new ProcessStartInfo("taskkill.exe", "/F /T /PID " + pid);
            psi.UseShellExecute = false;
            psi.CreateNoWindow = true;
            psi.RedirectStandardOutput = true;
            psi.RedirectStandardError = true;
            using (Process killer = Process.Start(psi)) {
                if (killer != null) {
                    killer.WaitForExit(2000);
                }
            }
        } catch {}
    }

    public static string QuoteWindowsArg(string arg) {
        if (string.IsNullOrEmpty(arg)) {
            return "\"\"";
        }
        bool needsQuotes = false;
        for (int i = 0; i < arg.Length; i++) {
            char c = arg[i];
            if (c == ' ' || c == '\t' || c == '"') {
                needsQuotes = true;
                break;
            }
        }
        if (!needsQuotes) {
            return arg;
        }
        StringBuilder sb = new StringBuilder();
        sb.Append('"');
        int backslashes = 0;
        for (int i = 0; i < arg.Length; i++) {
            char c = arg[i];
            if (c == '\\') {
                backslashes++;
            } else if (c == '"') {
                sb.Append('\\', backslashes * 2 + 1);
                sb.Append('"');
                backslashes = 0;
            } else {
                if (backslashes > 0) {
                    sb.Append('\\', backslashes);
                    backslashes = 0;
                }
                sb.Append(c);
            }
        }
        if (backslashes > 0) {
            sb.Append('\\', backslashes * 2);
        }
        sb.Append('"');
        return sb.ToString();
    }

    public static SheprdExecResult RunProcess(string fileName, string[] args, string cwd, int timeoutMs, int maxOutputBytes) {
        ProcessStartInfo psi = new ProcessStartInfo();
        psi.FileName = fileName;
        if (args != null && args.Length > 0) {
            string[] quoted = new string[args.Length];
            for (int i = 0; i < args.Length; i++) {
                quoted[i] = QuoteWindowsArg(args[i]);
            }
            psi.Arguments = string.Join(" ", quoted);
        }
        if (!string.IsNullOrEmpty(cwd)) {
            psi.WorkingDirectory = cwd;
        }
        psi.UseShellExecute = false;
        psi.RedirectStandardOutput = true;
        psi.RedirectStandardError = true;
        psi.CreateNoWindow = true;

        using (Process proc = Process.Start(psi)) {
            if (proc == null) {
                throw new IOException("Failed to start process: " + fileName);
            }
            TailDrainer stdout = new TailDrainer(proc.StandardOutput.BaseStream, maxOutputBytes);
            TailDrainer stderr = new TailDrainer(proc.StandardError.BaseStream, maxOutputBytes);

            bool exited = proc.WaitForExit(timeoutMs);
            if (!exited) {
                KillProcessTree(proc.Id);
                try { proc.Kill(); } catch {}
                proc.WaitForExit(2000);
            }

            if (!stdout.Join(2000) || !stderr.Join(2000)) {
                KillProcessTree(proc.Id);
                stdout.Join(1000);
                stderr.Join(1000);
            }

            bool outCut;
            bool errCut;
            SheprdExecResult res = new SheprdExecResult();
            res.Status = exited ? (int?)proc.ExitCode : null;
            res.Stdout = stdout.Snapshot(out outCut);
            res.Stderr = stderr.Snapshot(out errCut);
            res.Truncated = outCut || errCut;
            res.TimedOut = !exited;
            return res;
        }
    }
}
"@

$MaxRequestBytes = 1048576
$MaxExecOutputBytes = 1048576
$DefaultExecTimeoutMs = 120000
$MaxExecTimeoutMs = 600000

function Get-OptionalProp([object]$Obj, [string]$Name, [object]$Default = $null) {
    if ($null -eq $Obj) { return $Default }
    $prop = $Obj.PSObject.Properties[$Name]
    if ($null -eq $prop) { return $Default }
    return $prop.Value
}

function Resolve-VirtualKey([string]$KeyName) {
    if ([string]::IsNullOrEmpty($KeyName)) { return $null }
    $lower = $KeyName.ToLowerInvariant()
    switch ($lower) {
        "return" { return [uint16]0x0D }
        "enter" { return [uint16]0x0D }
        "tab" { return [uint16]0x09 }
        "space" { return [uint16]0x20 }
        "backspace" { return [uint16]0x08 }
        "delete_backward" { return [uint16]0x08 }
        "delete" { return [uint16]0x2E }
        "forward_delete" { return [uint16]0x2E }
        "escape" { return [uint16]0x1B }
        "esc" { return [uint16]0x1B }
        "insert" { return [uint16]0x2D }
        "home" { return [uint16]0x24 }
        "end" { return [uint16]0x23 }
        "pageup" { return [uint16]0x21 }
        "page_up" { return [uint16]0x21 }
        "pagedown" { return [uint16]0x22 }
        "page_down" { return [uint16]0x22 }
        "left" { return [uint16]0x25 }
        "up" { return [uint16]0x26 }
        "right" { return [uint16]0x27 }
        "down" { return [uint16]0x28 }
        "f1" { return [uint16]0x70 }
        "f2" { return [uint16]0x71 }
        "f3" { return [uint16]0x72 }
        "f4" { return [uint16]0x73 }
        "f5" { return [uint16]0x74 }
        "f6" { return [uint16]0x75 }
        "f7" { return [uint16]0x76 }
        "f8" { return [uint16]0x77 }
        "f9" { return [uint16]0x78 }
        "f10" { return [uint16]0x79 }
        "f11" { return [uint16]0x7A }
        "f12" { return [uint16]0x7B }
        default {
            if ($KeyName.Length -eq 1) {
                $scan = [SheprdWin32]::VkKeyScanW($KeyName[0])
                if ($scan -ne -1) {
                    return [uint16]($scan -band 0xFF)
                }
            }
            return $null
        }
    }
}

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
    if (-not [string]::IsNullOrEmpty($AuthToken)) {
        $supplied = Get-OptionalProp $Req "auth" $null
        if ($null -eq $supplied -or -not ($supplied -is [string]) -or -not [SheprdWin32]::FixedTimeEquals($AuthToken, $supplied)) {
            return @{ ok = $false; error = "invalid"; message = "authentication required" }
        }
    }
    $op = Get-OptionalProp $Req "op" $null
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
            $rawX = Get-OptionalProp $Req "x" $null
            $rawY = Get-OptionalProp $Req "y" $null
            if ($null -eq $rawX -or $null -eq $rawY) {
                return @{ ok = $false; error = "invalid"; message = "click needs x and y" }
            }
            $x = [int]$rawX
            $y = [int]$rawY
            $rawCount = Get-OptionalProp $Req "count" 1
            $count = if ($null -ne $rawCount) { [Math]::Max(1, [Math]::Min(3, [int]$rawCount)) } else { 1 }
            $button = [string](Get-OptionalProp $Req "button" "left")
            if ($button -eq "right") {
                $down = [SheprdWin32]::MOUSEEVENTF_RIGHTDOWN
                $up = [SheprdWin32]::MOUSEEVENTF_RIGHTUP
            } elseif ($button -eq "middle") {
                $down = [SheprdWin32]::MOUSEEVENTF_MIDDLEDOWN
                $up = [SheprdWin32]::MOUSEEVENTF_MIDDLEUP
            } else {
                $down = [SheprdWin32]::MOUSEEVENTF_LEFTDOWN
                $up = [SheprdWin32]::MOUSEEVENTF_LEFTUP
            }
            [SheprdWin32]::SetCursorPos($x, $y) | Out-Null
            for ($i = 0; $i -lt $count; $i++) {
                [SheprdWin32]::mouse_event($down, 0, 0, 0, [UIntPtr]::Zero)
                [SheprdWin32]::mouse_event($up, 0, 0, 0, [UIntPtr]::Zero)
            }
            return @{ ok = $true }
        }
        "type" {
            $text = Get-OptionalProp $Req "text" $null
            if ($null -eq $text -or -not ($text -is [string])) {
                return @{ ok = $false; error = "invalid"; message = "type needs text" }
            }
            [SheprdWin32]::SendUnicodeText($text)
            return @{ ok = $true }
        }
        "key" {
            $keyName = Get-OptionalProp $Req "key" $null
            if ($null -eq $keyName -or -not ($keyName -is [string])) {
                return @{ ok = $false; error = "invalid"; message = "key needs key name" }
            }
            $vk = Resolve-VirtualKey $keyName
            if ($null -eq $vk) {
                return @{ ok = $false; error = "invalid"; message = "unknown key: $keyName" }
            }
            $rawMods = Get-OptionalProp $Req "modifiers" @()
            $modVks = New-Object System.Collections.Generic.List[uint16]
            foreach ($mod in @($rawMods)) {
                if ($null -eq $mod) { continue }
                switch (([string]$mod).ToLowerInvariant()) {
                    "shift" { $modVks.Add([uint16]0xA0) }
                    "control" { $modVks.Add([uint16]0xA2) }
                    "ctrl" { $modVks.Add([uint16]0xA2) }
                    "alt" { $modVks.Add([uint16]0xA4) }
                    "option" { $modVks.Add([uint16]0xA4) }
                    "cmd" { $modVks.Add([uint16]0x5B) }
                    "command" { $modVks.Add([uint16]0x5B) }
                    "meta" { $modVks.Add([uint16]0x5B) }
                    "super" { $modVks.Add([uint16]0x5B) }
                    "fn" { return @{ ok = $false; error = "unsupported"; message = "fn modifier is not supported on Windows" } }
                    default { return @{ ok = $false; error = "invalid"; message = "unknown modifier: $mod" } }
                }
            }
            [SheprdWin32]::SendKeyCombo($vk, $modVks.ToArray())
            return @{ ok = $true }
        }
        "exec" {
            $rawArgv = Get-OptionalProp $Req "argv" $null
            $argv = @($rawArgv)
            if ($null -eq $rawArgv -or $argv.Count -eq 0 -or [string]::IsNullOrEmpty([string]$argv[0])) {
                return @{ ok = $false; error = "invalid"; message = "exec needs argv" }
            }
            $rawTimeout = Get-OptionalProp $Req "timeout_ms" $DefaultExecTimeoutMs
            $timeoutMs = if ($null -ne $rawTimeout) { [Math]::Max(1, [Math]::Min($MaxExecTimeoutMs, [int]$rawTimeout)) } else { $DefaultExecTimeoutMs }
            $cwd = Get-OptionalProp $Req "cwd" $null
            if ($null -ne $cwd) {
                $cwd = [string]$cwd
                if (-not (Test-Path -LiteralPath $cwd -PathType Container)) {
                    return @{ ok = $false; error = "invalid"; message = "no directory $cwd" }
                }
            }
            [string[]]$extraArgs = if ($argv.Count -gt 1) { [string[]]($argv[1..($argv.Count - 1)]) } else { [string[]]@() }
            $res = [SheprdWin32]::RunProcess([string]$argv[0], $extraArgs, $cwd, $timeoutMs, $MaxExecOutputBytes)
            return @{
                ok = $true
                status = $res.Status
                stdout = $res.Stdout
                stderr = $res.Stderr
                truncated = $res.Truncated
                timed_out = $res.TimedOut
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
