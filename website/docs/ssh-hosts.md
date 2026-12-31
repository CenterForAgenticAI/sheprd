---
title: SSH hosts
blurb: Your build box in the same window.
status: shipped
platforms: macOS, Linux, Windows
---

# SSH hosts

Sheprd shows the terminals and agents of other machines in the same window as your own. This page covers adding a machine over SSH, how the connection works, what stays local, ports, machine load, and what happens when a connection drops.

## How it works

Each SSH host runs its own Herdr daemon, and that daemon owns the host's terminals and agents. Sheprd connects to it by running Herdr's remote bridge over SSH from your computer; the remote daemon never proxies anything, and nothing on your computer has to stay open for the host's agents to keep working. Closing Sheprd leaves every daemon and its terminals running.

A host needs:

- an installed POSIX Herdr,
- noninteractive SSH authentication (a key or an agent),
- a host key you already trust.

For hosts that need MFA or a password, set `ControlMaster auto` with a `ControlPath` in `~/.ssh/config` and log in once with `ssh HOST` in a terminal. Sheprd reuses that master connection while it lives.

On macOS and Linux, Sheprd's own short commands on a host (Git reads, avatars, usage, scripts) share one SSH login per host, so hosts that rate-limit new SSH connections are not flooded. Large transfers such as [Teleport](teleport.md) get a second login of their own, and terminals keep their own connection. These shared logins never touch a master of yours, and they end with the app.

With many hosts, at most four of these logins sign in at once. A security key that asks for a touch on each login is then asked one host after another rather than by every host together, and each login's 30-second limit starts on its turn.

Set `ForwardAgent yes` only for hosts you trust. Herdr servers that support it then keep remote panes' `SSH_AUTH_SOCK` working across reconnects.

## Adding a machine

Choose **Add Device…** in the device picker at the bottom left of the sidebar. One dialog adds every kind of device: a rail on its left lists SSH hosts (then WSL distributions on Windows) and, under **Cloud**, the cloud providers you use (see [Cloud machines](cloud.md)).

The SSH form takes an SSH target, an optional label, and an optional remote session (default: `default`). An empty label names the device after the target as you typed it, such as `user@host`.

### Nearby devices

Under the SSH target, **Nearby devices** suggests hosts to add. Opening the dialog starts a search of about ten seconds; **Search again** repeats it. Suggestions come from:

- **SSH config**: concrete `Host` aliases in `~/.ssh/config` and the files it `Include`s. Patterns, `Match` blocks, and git hosting services are skipped.
- **Tailscale**: online Linux, macOS, and BSD peers from `tailscale status --json`, by their MagicDNS name.
- **Bonjour**: hosts that advertise `_ssh._tcp` on the local network, such as a Mac with Remote Login on.

Nothing is scanned, so a host that runs SSH without announcing it appears only through your SSH config or Tailscale. Typing filters the list; **Tab** completes the dimmed rest of a match, and **Up** and **Down** pick a row. **Enter** otherwise adds exactly what the field shows.

> **macOS 15 and later.** The first search asks for Local Network access. If you denied it, **Open Local Network Settings** in the dialog goes to the setting; turn on Herdr there and search or add again, without restarting the app.

### What Add device checks

**Add device** first checks the host over non-interactive SSH. It never installs or starts anything while checking.

- **Herdr running, or installed but stopped**: the device is saved. A stopped server is started.
- **Herdr missing**: the dialog asks "Herdr was not detected on the host. Should we install it?" An outdated Herdr asks to update it instead.
- **SSH needs a prompt** (unknown host key, password, passphrase), or the check failed: the dialog offers to continue in a terminal.

Accepting the setup opens a new workspace on your local Herdr and runs the setup there, with your own `ssh`, SSH config, and keys, exactly as a terminal would. If the host refused every key, it runs `ssh-copy-id` first. Answer any prompts in that workspace. Sheprd collects no credentials; the saved device appears on its own once setup succeeds.

### Skipping host key verification

**Skip host key verification (dangerous)**, off by default, connects without checking the host's key, now and on every later connection. It is meant for hosts that keep no key to check, such as the `*.coder` aliases `coder config-ssh` writes. The choice is saved under `[ssh] skip_host_key_verification` in the local config, by target. To verify the host again, delete the target from that list, or remove the device and add it again with the box clear.

**Let my other computers reach it too**, off by default, adds the host to your fleet (**Settings > Fleet**), so your other computers open terminals on it through your [relays](relays.md) without setting up SSH on each. This computer keeps using its own SSH either way. A server gets `sheprd-relay-agent` in your own account, which connects out and opens no port; a computer running Sheprd joins the fleet instead, and each can then open terminals on the other. The connection is encrypted end to end: a relay sees network addresses, public keys, timing and sizes. Every computer in the fleet can open a terminal on the host, so remove a lost one in **Settings > Fleet**. Until this computer is in a fleet, the form only explains the choice.

## Another computer running Sheprd, on another network

You can pair two computers sitting next to each other even if they use different Wi-Fi networks. Bluetooth finds the other computer. A [relay](relays.md) carries the connection over the internet. The computer you add needs SSH listening on port 22 (**Remote Login** on macOS). Windows can connect to another computer but cannot be added this way.

1. On the computer you want to add, click the **phone icon** at the top right. If a menu opens, choose **Pair device…**. Leave the window open. On a fresh install this turns on remote control and Sheprd’s public relays. If you already chose your relay settings, make sure at least one relay is listening.
2. On your computer, click the **computer icon** next to the phone. Click the name shown on the other screen. You can also open the list with **Pair with Another Computer** in the command palette or `sheprd run pair_computer`.
3. Compare the six digits on both screens. If they match, choose **Allow** on the computer you’re adding. Sheprd checks Herdr through the relay and saves the computer as a device. If either computer is in a fleet, you can also bring the other into it.

**Out of Bluetooth range?** Choose **Copy link** under the QR code on the computer you want to add. Send the link to yourself privately. On your computer, click the **computer icon**, paste the link and choose **Pair**. Compare the codes and approve as above. From a script, `sheprd remote add-link < link.txt` fills in the field for you.

### How safe a pairing link is

A link works once, for two minutes, and only while **Pair device** stays open. Anyone holding it during that time can ask to pair, so treat it like a password:

- **Send it only to yourself**, over something private: a message to yourself, a note, your own mail. Do not post it where others can read it.
- **Nothing is granted without Allow.** The computer you are adding shows who is asking and a code. If the name is not your computer, or the code is not the one your screen shows, choose **Deny**.
- **A stolen link mostly fails.** If someone claims it before you, your own claim voids the pairing for both. An old copy left in a chat is spent or expired.
- **The relay cannot pretend to be the other computer.** The link names that computer's keys and certificate, and your Sheprd checks them, so the relay only ever carries encrypted bytes.

Bluetooth is the stronger of the two: its code exchange stays safe even if someone listens in, where a link is only as private as the way you sent it. Use Bluetooth when the two computers are side by side.

What **Allow** grants is one line in the added computer's `~/.ssh/authorized_keys`, accepted only from that computer itself, so only its own relay sessions can use it. Revoking the device in **Remote control** removes the line.

### How the two recognize each other afterwards

Every later connection passes three checks, in order:

1. **The relay.** The added computer tells its relays which devices may reach it. Any other device hears that it is offline, and never reaches it.
2. **An end-to-end encrypted tunnel**, with post-quantum key exchange. Your computer checks the other's keys, kept from pairing, and the other admits only devices it allowed.
3. **SSH inside the tunnel**, with the host keys learned at pairing checked strictly, and your computer's own SSH key.

Only the connections Sheprd itself makes go through the relay. `git` over SSH, and an `ssh` you type in a terminal, still go direct.

## Managing saved hosts

Each device's header in the Spaces list starts with a mark: a monitor for this machine, a provider logo for a cloud device, and a terminal for an SSH host or WSL distribution. A host whose name ends in `.coder` shows the Coder logo, and a `*.ts.net` name or Tailscale address shows the Tailscale logo. Turn off **Show device icons** under Settings > Sidebar, or set `show_device_icons = false`, to hide the marks.

Right-click a saved SSH device's header to:

- **Rename** it. An empty name falls back to the SSH target.
- **Pause device** to keep it listed but stop connecting to it, until you choose it again. Its header turns grey and says *paused*, and nothing on it notifies; the host's own Herdr and terminals keep running. `sheprd host pause|resume HOST` does the same from a terminal.
- **Remove device…** to forget it. This only edits your local list; the host's own Herdr keeps running.
- **Forward port…** (see below).
- **Use server keybindings** (see below).

The device picker lists **All Devices**, **Local**, and your saved devices. `Cmd`-click (`Ctrl`-click on Linux and Windows) several devices to show only those. Each device row has a **Session** chip: click it to see that device's sessions, attach to one, or **Add session…**.

### Devices overview

**View > Devices Overview**, the activity card at the top of the device picker, or **Devices Overview** in the command palette opens **Usage > Machines**, which lists every device the window connects to:

- agents working and waiting for you on every machine together, over the last hour to 90 days, or the last two hours per device until one has a history;
- totals of working, blocked, and idle agents, and how many devices are online;
- one row per device with CPU, memory, free disk space in the home volume, and uptime.

**Table | Map** above the devices switches the rows for a host map: this computer on the left, then each way it reaches other devices (local sessions, SSH, relays, WSL, cloud), then the devices themselves, each with its agents or why it is not connected. A line through relays is dashed, one to a cloud machine dotted; an offline device and its line are red, one connecting amber, a disabled one grey.

**Each machine over time**, below the devices, charts each one's agents, CPU and memory over the range picked at the top, and says whether it needs replacing. Click a machine for its full charts. `sheprd metrics` prints the same numbers.

Each machine's Sheprd remote control service records its own agents, also while your window is closed, so there is no Grafana or Prometheus to set up. A machine whose Sheprd is too old, or has no such service, says so in its row. **Network** and **Pairing & Fleet** show how the devices reach each other.

The two-hour view starts empty each time the window opens; the rest is saved. With the activity bar off or in zen mode, the overview opens in a tab instead. `sheprd devices` always opens it in a tab, in the background.

With two or more other devices, the status bar's **Devices** item shows a dot for each, green when connected, amber while connecting, red when offline and grey when disabled, and how many are connected. Clicking it lists the devices that are not, with why. Clicking an unreachable one shows that device and its reconnect card, leaving any activity page; clicking a paused one resumes it. **Devices overview** opens Usage > Machines. Turn it off with **Devices** in **Settings > Status bar**, or:

```toml
[status_bar]
hosts = false
```

## Settings that stay local

Keybindings stay local on an SSH device, as with Herdr's default `--remote-keybindings local`. **Use server keybindings** in a device's right-click menu applies the `[keys]` profile that device's server publishes while it is selected, like `herdr --remote-keybindings server`. The choice is saved per device in `config-gpui.local.toml`:

```toml
[devices.ID]
keybindings = "server"
```

Only keybindings follow the server. Themes, the sidebar, and toasts stay local, and Sheprd never reads a remote host's `config.toml` for them. Pane borders, gaps, and scrollbars are drawn by each daemon, so they follow that host's own Herdr config.

One exception: **Settings > General > Session restore** lists a switch per connected SSH host. It edits only `[experimental] pane_history` in that host's Herdr config, keeping comments and other keys, then asks that host's daemons to reload. It applies to the host's Herdr tabs: a Herdr 2 terminal's output stays in the host's herdr-core while it runs, whatever the switch says, so a host reached only through herdr-core has no switch.

## Ports and forwarding

Workspaces that run a server show the ports it listens on as `:3000` chips under the workspace's sidebar row and, for the focused workspace, in the status bar. A port belongs to a workspace only when its process was started from one of that workspace's panes, so system services never show.

Clicking a chip on a remote host opens the page at `http://127.0.0.1:<port>` in a browser tab through an SSH tunnel started on the first click. The local port keeps the server's number when it is free; a privileged port moves up by 10000. The tunnel closes when the port stops listening, the host disconnects, or the window closes. Turn off **Show listening ports** in Settings, or set `show_listening_ports = false`, to hide them and stop scanning.

**Forward port…** in a device's menu forwards any port of the host to this computer, such as a dev server an agent started. The menu lists each forward as connecting, listening (with **Open**), or ended with the reason. Nothing reconnects: a forward ends when you stop it, when its host is disabled or removed, when the window closes, or when the app quits. From the command line:

```sh
sheprd ports
sheprd ports forward 5173
sheprd ports open 5173
sheprd ports unforward 5173
```

## Machine load

The status bar shows the selected host's CPU and memory, with cores, load averages, memory, free disk space, and uptime in its tooltip. With more than one host, each host row in the sidebar shows its own. Each connected Linux or macOS host is read every two seconds over its own SSH shell, one for the whole app however many windows show the host; other remote systems show it as unavailable. Turn off **Show CPU and memory** in Settings, or set `show_system_load = false`, to hide it.

GPU and video memory are off by default. Turn on **GPU and video memory** in Settings > Status bar (`show_gpu_load = true`) or **Show GPU and video memory** in Settings > Sidebar (`show_sidebar_gpu_load = true`). `sheprd system` prints the selected host's load.

## Dropped connections

Each host reconnects on its own, with backoff capped at 30 seconds. Hosts that dropped together, such as when the network goes away, retry at slightly different times rather than all at once. A selected host that drops stays selected: its last picture stays up, dimmed, under a card with the reason and a **Reconnect now** button, until the new connection draws its own frame. Keys typed meanwhile are not sent, and a flash says so.

The card names why SSH refused a host: an untrusted host key, failed authentication, an unreachable host, or no Herdr installed. Those need you, so such hosts wait the full 30 seconds between retries. After your computer sleeps, every live SSH link must answer within three seconds or reconnect, and dropped hosts are dialled at once.

**Terminal > Reconnect** retries the selected host immediately. **Detach** in the command palette disconnects it without stopping its daemon and pauses retries until you reconnect.

## Files dropped on a remote pane

Drop regular files onto an SSH pane to copy them to that host. A **Copying...** card shows progress and a Cancel button. Once every file arrives, their remote paths are pasted into the pane. Files land in a private `herdr-upload.*` directory under the remote `${TMPDIR:-/tmp}` and stay until you or the remote system removes them. Directories are rejected.

## On Windows

SSH hosts work through OpenSSH for Windows, with these differences:

- **No terminal setup.** A host that needs a password prompt, your key installed, or Herdr installed or updated cannot be set up from the dialog. It names what is needed; run `herdr machine add TARGET` in a terminal, then add the device again.
- **No connection sharing.** Windows OpenSSH has no `ControlMaster`, so each connection authenticates on its own. Keep a key in the OpenSSH Authentication Agent service (`ssh-agent`).
- **No Forward port… menu.** A listening port found on the host still opens.
- **No uploads.** Files and images dropped on an SSH pane are not copied yet.
- **No Teleport, fan-out, checkpoints, process lists, or pane moves** for SSH hosts from a Windows client.

See [Windows](windows.md) for the rest.
