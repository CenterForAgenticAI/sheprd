# Self-hosted runners

GitHub Team runs at most five hosted macOS jobs at once across the account,
and a pull request asks for up to four (`checks` with
default and all features, and the two `build-macos` release builds). Runs
waited one to three hours for a macOS runner while Linux and Windows
finished in about 35 minutes. Our own Macs take those jobs instead.

## What runs where

`CI_MACOS_RUNNER` is a repository variable (Settings > Secrets and variables >
Actions > Variables) holding a JSON list of runner labels:

```json
["self-hosted", "macOS", "ARM64", "tart"]
```

When it is set, `.github/workflows/ci.yml` sends the `checks` macOS legs,
`relay-agent` on macOS, and `build-macos` to runners with every label in it.
`CI_LINUX_ARM_RUNNER` does the same for the `checks` and `relay-agent` legs on
`ubuntu-24.04-arm`, for example with
`["self-hosted", "Linux", "ARM64"]`, on any of our ARM64 Ubuntu 24.04 VMs, and
`CI_LINUX_RUNNER` for the x86_64 `ubuntu-24.04` legs, for example with
`["self-hosted", "Linux", "X64", "mf-linux"]`: Ubuntu 24.04 libvirt VMs with
8 vCPU and 16 GB each, on two Linux hosts, shared with moonframehq/moonframe.
Each host suspends its idle VMs to disk and resumes them when a job asks for
their labels, so a job may wait a few seconds for one to wake (see
[Sharing the x86_64 VMs](#sharing-the-x86_64-vms)). Lightweight metadata and gate jobs
(`zizmor`, `commits`, `source-checks`, `website`, and `checks-passed`) stay on
GitHub-hosted `ubuntu-24.04` runners: they take seconds to a few minutes, need no warm `target/`
directory, and previously queued for 6–16 minutes behind 14-minute Rust builds
on the small self-hosted Linux VM pool (stalling every downstream job on
`commits` and delaying mergeability on `checks-passed`). All these runner
variables follow one rule, members' code only:

| Run | macOS runner |
|---|---|
| Pull request from a branch here, by the owner, a member, or a collaborator | Our Macs |
| `main` | Our Macs |
| Pull request from a fork | Hosted `macos-15` |
| Pull request a bot opened (Dependabot) | Hosted `macos-15` |

The author must be one GitHub lists as `OWNER`, `MEMBER`, or `COLLABORATOR`
on the pull request, so a fork's code never reaches our machines, nor does a
bot's: Dependabot's branches live here too, but bring in new dependencies'
build scripts. A member whose organization membership is private may be
listed otherwise, and then runs hosted. The iOS workflow's Swift tests and
simulator build run here only when `CI_IOS_RUNNER` names the labels of Macs
with Xcode 27, as not every Mac `CI_MACOS_RUNNER` names has it; without it
they run on GitHub's `xcode-27` image. Its TestFlight upload stays hosted,
since it imports signing keys. Windows and Linux release builds stay hosted. [Desktop release builds](#desktop-release-macs)
and the macOS Nix check use the same Macs as trusted pull requests.

Android's JVM tests and debug APK builds share one macOS slot under the
same `CI_MACOS_RUNNER` rule. The first build on each guest installs the
Android SDK, NDK, CMake and cargo-ndk. The guest keeps them, Gradle's local
dependency and build caches, and Cargo's `target/` between jobs. The
self-hosted job skips GitHub's Gradle cache transfers.

To check cache persistence, compare the **first** Gradle step on successive
runs on the same guest. The Android job summary reports whether the pinned
Kotlin plugin JAR and (for unit tests) Robolectric SDK JAR were present in
Gradle's dependency cache before the step. A miss after a version bump or on a
new guest is expected. `FROM-CACHE` means a task reused its output, not that
its Maven dependencies were cached.

CI tries Google's Maven Central mirror before Central for plugins and libraries.
The summary lists repositories that returned HTTP 429 in Gradle failure reports
and the number of wrapper retries. A warning remains even if a retry succeeds.
If limits recur, check for repeated cache misses before rerunning jobs:
[Sonatype warns that repeated overuse can extend blocks](https://central.sonatype.org/faq/429-error/#how-long-do-blocks-last).

[Tart supports nested virtualization only in Linux guests](https://tart.run/faq/).
After the build, a GitHub-hosted Ubuntu runner downloads the Play debug and
instrumentation APKs and runs them on an accelerated x86_64 emulator. It
doesn't need Gradle or Maven Central. Release builds, signing and Google
Play uploads stay on GitHub-hosted Ubuntu.

A members' pull request runs one pair of Linux checks, on our VMs too, while
`main` runs a pair on each architecture. `CI_LINUX_PR_RUNNER`, set to
`["self-hosted", "Linux"]`, lets a pull request's pair take whichever Linux
VM is free, ARM64 or x86_64, so it holds up `main`'s ARM64 legs less. The checks
keep `ubuntu-24.04-arm` in their names wherever they run. Without the
variable they follow `CI_LINUX_ARM_RUNNER`. The scaler wakes an x86_64 VM for
such a job, as it has every label the job asks for.
Windows, hosted and the slowest platform, runs on a pull request only
for what a Windows build reads (`scripts/ci-scope.py`).

Every pull request runs the macOS default-features leg. The all-features leg
runs on `main` and on a member's pull request labeled
`full-ci`; a fork's never runs it, as its jobs use the account's few hosted
macOS runners.

With a variable unset or empty, the jobs it moves use hosted runners, so
deleting it is the way back.

## Desktop release Macs

The two desktop release builds and the macOS Nix check use
`CI_MACOS_RUNNER` for pushes to main and manual releases. They can use
three slots at once. Standalone Nix checks follow the same member rule as
`ci.yml`. Unset the variable to return to hosted `macos-15`.

- Release builds start with a clean checkout, which also clears the previous
  job's Cargo target tree. They use a job-local sccache server and disk cache,
  bypassing the PR bucket. The release cache key includes macOS, Xcode and
  SDK build versions. See [release caching](../scripts/release/README.md#packaging-commands).
- Nix uses the guest's existing store. The first run on a guest without Nix
  verifies and installs the same pinned Nix daemon as the hosted installer.
  Update the Mac installer version and checksum together when updating
  `cachix/install-nix-action`. The job supplies its GitHub token only to the
  Nix commands, keeping it out of the persistent daemon configuration.
- Signing and notarization still run on a fresh GitHub-hosted Mac under the
  protected release environment. The shared build jobs receive no signing
  keys. Their outputs are signed, so the trust assumptions below also apply
  to the release binaries.

## Trust

A runner that outlives its job is shared by every run it takes, and a run's
build scripts and tests execute as the runner's user: they can leave a
doctored `target/`, a binary in `~/.cargo/bin`, or a LaunchAgent for the
next run. Only members' code runs on these runners, the same trust `main`
has. A runner that starts each job in a fresh Tart VM keeps nothing between
jobs, at the cost of building cold.

`runs-on` alone does not hold that line: a pull request runs its own copy
of the workflows, so a fork can name these runners' labels in it. Each
runner therefore has a job-started hook, `~/actions-runner/job-started.sh`
(`scripts/ci-runners/guest-job-started.sh`, set as
`ACTIONS_RUNNER_HOOK_JOB_STARTED` in the runner's `.env` by `setup`), which
fails a job before its first step unless it comes from a push,
a manual or scheduled run, or a pull request from a branch here by
the owner, a member, or a collaborator, not a bot. A pull request cannot
change a file on the runner. The hook reads the event the runner wrote into
its own work folder rather than trusting the job's `GITHUB_*` variables,
and runs only jobs of the repositories listed in
`~/actions-runner/job-started.repositories` (this one, written by `setup`),
whatever repositories the runner group lets reach the runners. `setup` refuses a runner too old for job
hooks (one that would ignore the variable and run every job) and checks
that the installed hook refuses a fork's pull request and lets a member's
run; `status` shows whether each runner has loaded the hook and when it
last ran it.

Merging an outside contributor's pull request runs its code on these runners,
in the push to `main`, so review it first. The repository also asks for approval
before running any outside contributor's workflows (Settings > Actions >
General > Approval for running fork pull request workflows > Require
approval for all external contributors).

## Organization runners and a public repository

Runners registered on the organization join a runner group, and a group
serves public repositories only once Settings > Actions > Runner groups >
(the group) > Allow public repositories is on. This repository is public:
without it its jobs wait for a runner forever.

## Preparing a Mac

1. In the image or user the runner works as, install Xcode 27 or later with
   its iOS platform (`xcodebuild -downloadPlatform iOS`), which the iOS
   workflow needs, Homebrew, and `brew install rustup python@3.12 jq
   openssl@3 just xcodegen swiftlint`, then `rustup-init -y`. The jobs need
   Python 3.11 or later first on `PATH`, `jq`, and `brew --prefix openssl@3`.
   Install the GitHub CLI (`brew install gh`) to restore the compiler cache
   from a previous release. Nix reuses the Mac's local store with or without `gh`.
2. Install Rosetta (`softwareupdate --install-rosetta --agree-to-license`):
   the x86_64 release build runs its CLI tests under it.
3. Register the runner with the labels `CI_MACOS_RUNNER` names, and run it
   as a service so it survives logouts.
4. Set `CI_MACOS_RUNNER` to those labels.

One runner takes one job at a time. With fewer runners than the jobs a few
runs ask for at once, runs wait for each other.

An Ubuntu runner needs passwordless `sudo` for
`scripts/install-linux-deps.sh`, Rust through `rustup` on the runner's
`PATH` (`~/actions-runner/.path`), and the packages that script installs.

## Managing the runners

`scripts/ci-runners/runners.sh` does all of this from any machine with SSH
access to the hosts, Mac minis whose CI VMs are Tart VMs kept running by
LaunchAgents named `com.sheprd.tartvm.<vm>`:

```sh
scripts/ci-runners/runners.sh resize setup cache warm m4-pro-1.local m4-pro-2.local
scripts/ci-runners/runners.sh wait m4-pro-1.local m4-pro-2.local
scripts/ci-runners/runners.sh status m4-pro-1.local
```

- `resize` stops each VM, gives it the sizes below (or `MACOS_CPU`,
  `MACOS_MEMORY_MB`, `MACOS_DISK_GB`, `LINUX_CPU`, `LINUX_MEMORY_MB`,
  `LINUX_DISK_GB`), and starts it again; the guest grows its file system.
  Two macOS VMs take 5 cores and 14 GB each, an Ubuntu VM 4 cores and 8 GB,
  which leaves a 12-core, 48 GB Mac mini 12 GB; giving the VMs 44 GB left
  the hosts compressing memory.
- `setup` installs what the Cirrus Labs base images lack
  (`guest-setup.sh`): Rust through `rustup`, `openssl@3` and a recent
  Python on macOS, with `just`, XcodeGen and SwiftLint, build tools and an
  8 GB swap file on Ubuntu, the runner's `.path` and `.env`, and the job-started hook (see Trust). A
  runner busy with a job is not restarted, so it picks the hook up only at
  the next `setup`. On a busy Mac, setup reports that Xcode preparation
  was deferred. Rerun it when idle. After verifying the hook, setup stops
  the Mac runner, keeps a selected Xcode 27 or later or finds one in
  `/Applications`, accepts its license and downloads the iOS platform if
  missing. If preparation fails, the runner stays disabled. Install Xcode
  if necessary and rerun `setup`. A failed setup skips subsequent changes
  to that VM and returns a nonzero status.
  The Ubuntu image has no swap, and one
  compiler process of the app takes over 5 GB: without swap the kernel kills
  compilers, and the Tart guest agent with them.
- `cache` gives every runner in the VM the shared compile cache (The compile
  cache, below). Without an action, `runners.sh` does `setup cache warm`.
- `warm` builds `main` once in the runner's own checkout with the commands
  `ci.yml` runs on that platform (`guest-warm.sh`), so the next job compiles
  only what changed. The runner stays stopped until the build ends, and the
  build refuses to start if it cannot stop it. Keep those commands in step
  with `ci.yml`. The build runs detached inside the VM, logging to `~/sheprd-ci-warm.log` there, and skips a runner that is running a job.
  On macOS, it also skips offline runners.
- `status` prints each VM's size, whether its runner runs, whether it has the
  compile cache, and how its last warm build ended; `wait` waits for warm builds to end first.

Actions skip a VM whose warm build is still running, and restart a VM whose
Tart guest agent does not answer within a minute, as `tart exec` needs it. Run `setup` and `warm`
again after recreating a VM from its base image.

## Sharing a Mac between repositories

On each shared Mac or Tart guest, keep both Actions listeners online. Unloading
one while it accepts a job can cancel that job. Instead, after checking the
event, each job's start hook waits for the same local build slot. GitHub can
show both runners as busy while only one job runs steps. Time spent waiting
counts toward the job timeout.

Run these commands as the account that owns both runner LaunchAgents, inside
the guest for Tart. Both runners must already have their start hooks configured.

```sh
scripts/ci-runners/macos/install-job-slot.sh
scripts/ci-runners/macos/test-job-slot.sh
```

The installer backs up the hooks in `~/.local/state/mf-job-slot/backup.*`,
registers existing workers, disables `com.moonframe.runner-exclusive` and loads
any missing listener. It leaves running jobs alone. Run it again after
replacing a runner or its hook, especially when updating Moonframe. Sheprd's
setup preserves slot enforcement via the runner's `.shared-mac-slot` marker.

On a shared Mac, `setup` locks the queue before checking for active workers.
If either repository is building, rerun setup when idle. A job arriving on
the other listener during Xcode preparation waits until setup returns.

The queue in `~/.local/state/mf-job-slot/workers.json` records worker PIDs and
start times in arrival order. Waiters sleep until earlier workers exit, including
post-job cleanup. The next arrival drops stale entries left by cancellations
or restarts. The test uses an isolated queue and local processes.

## Sharing the x86_64 VMs

Every libvirt VM has a runner for Moonframe and one for Sheprd, and none is
reserved for either. `scripts/ci-runners/libvirt/` holds what runs them:

- `mf-runner-scaler`, on each host, wakes VMs for queued jobs and suspends idle
  ones.
- `mf-runner-exclusive`, in each VM, keeps both runners online while the VM is
  awake, and stops those without a job when the host wants the VM back.
- `job-slot.py`, the Macs' queue, lets one job build at a time. Each runner's
  start hook ends by waiting for it (see
  [Sharing a Mac between repositories](#sharing-a-mac-between-repositories)).

A runner used to take a single job and go offline so the other repository had
its turn. GitHub hands out the next job the moment one ends, so it kept giving
jobs to runners that were just leaving: in six hours on 2026-12-29 the two
repositories lost 22 jobs, 21 of them timed to a runner's last job ending.

A VM can now accept a job of each repository. The second shows as running but
waits at "Set up runner" for the first to end, which counts toward its timeout,
even if another VM is free. Leave room in `timeout-minutes` for the longest job
on these VMs, about half an hour.

On a workstation, set `max_awake`, `reserve_gb`, `vm_gb` and `idle_minutes` in
`~/.config/mf-runner-scaler/config.json`, then restart the user service.
The scaler reserves the full `vm_gb` for each wake in the same poll. If
`MemAvailable` falls below the reserve or the awake cap drops, it drains the
excess VMs, idle ones first: their runners stop as their jobs end, and the VM
is then saved, even with jobs queued. A drain lasts until the scaler lifts it.
While jobs are queued it may lose one per runner, already handed out as the
last one ended: taking that job instead, and the one after, would never free
the VM.
Unreachable VMs count toward the cap but cannot be saved
until they answer. Running jobs can still consume memory until they finish.

Other unassigned VMs sleep after the idle timeout. If the GitHub queue poll
fails, the scaler still enforces both host limits. It leaves other runners
alone and skips wakes and idle timeouts until polling succeeds.

A runner with a job is not stopped: one stops only without a job, when its VM
drains or is suspended. GitHub shows the runners of a sleeping VM as offline:
that alone is no fault.

GitHub can cancel a job when a self-hosted runner never picks it up or fail
it when the runner loses communication with the server. With no steps
recorded, either outcome qualifies for recovery only when GitHub reports
the corresponding runner error in the job annotations.
`.github/workflows/rerun-lost-jobs.yml` checks for these when a run ends and
reruns failed pull request jobs, up to three attempts in all, unless a newer
run replaced it or the pull request closed. For other events it posts a
warning linking to the affected run. The owner must rerun the failed jobs
there so the workflow's actor checks pass. The scheduled scan applies the
same rules to the last six hours of runs.

The scaler asks GitHub for queued jobs every 20 seconds or so, and an account's
API limit (5,000 requests an hour) is shared by every tool that uses its
tokens. With the limit spent, the scaler sees no jobs and wakes no VM
for them. So it reads each organization as a
GitHub App, whose installation has a limit of its own. Once per organization:

1. Create the App at
   `https://github.com/organizations/ORG/settings/apps/new`: no webhook, the
   repository permission **Actions: Read-only**, and installable only on
   that account (so each organization needs its own).
2. Generate a private key, and install the App on the organization for the
   repository alone.
3. On each host, save the key as `~/.config/mf-runner-scaler/app-ID.pem`
   (mode 600), ID being the App's, and name the App in `config.json`:
   `"apps": {"moonframehq": 123, "sheprd-labs": 456}`.
4. Restart it: `systemctl --user restart mf-runner-scaler`.

The scaler refuses keys with any group or other permissions. Set the
key's mode to 600 before restarting the scaler.

For organizations missing from `apps`, the scaler uses `token`, a user's
token that can read Actions. If signing or token creation fails, or GitHub
denies or rate-limits an App read, the scaler logs the failure and retries
with `token` for that organization for five minutes. Without a user token,
the scaler reports the error and tries the App again on the next poll.

Install or update them with `scripts/ci-runners/libvirt/install.sh HOST...`.
It leaves the host's `~/.config/mf-runner-scaler/` (`config.json`, the Apps'
keys and `token`) as it is. Running jobs go on: a VM gets its
files at the scaler's next round, or when it wakes. That also adds the wait to
both runners' start hooks, and fails, to be tried again, while one has no hook.
After replacing a hook, restart the scaler to add the wait again. The previous
scaler is kept as
`~/.local/share/mf-runners/mf-runner-scaler.previous`.

## The build directory

A self-hosted job checks out without `git clean` and runs
`scripts/ci-clean-self-hosted.sh`, which removes everything Git does not
track except `target/`. On a runner that outlives its job, the next build
then compiles only what changed, and the hosted Rust cache is skipped.

`target/` keeps every feature set, profile, target, and dependency version
any branch built, so the same script prunes it before a job once it passes
three quarters of `SHEPRD_CI_TARGET_LIMIT_GB`, or the disk has less than
`SHEPRD_CI_MIN_FREE_GB` free for the build about to run:

1. Incremental caches go first: they only speed up rebuilding the
   workspace's own crates.
2. Then files no build has read in `SHEPRD_CI_STALE_DAYS`, by access time:
   old dependency versions, features, and branches. Cargo rebuilds what it
   finds missing.
3. Only if it is still over the limit, or the disk still short, does all of
   `target/` go.

| Setting | Default | `setup` writes |
|---|---|---|
| `SHEPRD_CI_TARGET_LIMIT_GB` | 80 | 100 on macOS, 70 on Ubuntu |
| `SHEPRD_CI_MIN_FREE_GB` | 25 | |
| `SHEPRD_CI_STALE_DAYS` | 3 | |

Set them in the runner's `.env` (`~/actions-runner/.env`) and restart it.
In a fresh VM per job there is no `target/` to keep and the step is
harmless.

## A host kept for overflow

A host that should help only when the others fall behind, such as a laptop,
sets `"min_queued"` in its `config.json`: it wakes a VM only while at least
that many jobs wait, across the repositories (1 by default). A VM it already
has awake still takes jobs. The XPS 14 runs with 4.

## The compile cache

The runners build through `sccache` on a cache on the LAN. A runner without
it still works, only slower, so nothing fails when a new VM lacks it:
`status` says `NO cache` and names the runners. `runners.sh cache` (`guest-cache.sh` in the VM) sets
up each of the VM's runners, Sheprd's and Moonframe's:

- `sccache` itself: a release with a pinned checksum on Ubuntu, Homebrew's on
  macOS.
- `~/.config/sccache-aws.env` (mode 600): the cache's `AWS_ACCESS_KEY_ID`,
  `AWS_SECRET_ACCESS_KEY` and `SCCACHE_ENDPOINT`. The keys stay out of the
  runner's `.env`, which every job inherits. A file already there is kept:
  delete it first to replace the keys.
- `~/.local/lib/sccache-wrap/sccache`, a copy of `sccache-wrap.sh`: it loads
  the keys and runs `sccache`, or the compiler itself while the cache does not
  answer. It must be named `sccache`: the `cc` crate sends C and C++ through
  `RUSTC_WRAPPER` only under that name, and caches Rust alone otherwise.
- `RUSTC_WRAPPER`, `CARGO_INCREMENTAL=0` and the cache's `SCCACHE_*` options
  in the runner's `.env`, each repository under its own
  `SCCACHE_S3_KEY_PREFIX`. An organization's runner is taken to serve the one
  repository in its `job-started.repositories`. `warm` builds with these too.

A runner is switched only after C compiled twice through the wrapper came
back from the cache, and restarted only while no job runs: run `cache` again
for one that was busy. One that is already set up is not restarted. Keys that
worked for no runner are not kept, so correct the settings and run it again.

The settings come from the first VM on the host that has them, so the keys
never leave it. On a host with none `cache` fails, though `warm` still runs:
put them in the host's `~/.config/sccache-runners.env` (mode 600) as
`NAME=value` lines, the three above, `SCCACHE_BUCKET`, `SCCACHE_REGION` and
`SCCACHE_S3_USE_SSL`. A runner outside Tart (a libvirt VM, or a Mac itself) takes the same lines by hand,
from a checkout on it:

```sh
scripts/ci-runners/guest-cache.sh apply < ~/.config/sccache-runners.env
```

## The compile cache on a Mac

`SCCACHE_ENDPOINT` names the cache. On a Mac, Local Network privacy gets in
the way:

- A tool a login agent starts, unsigned like `sccache` or Homebrew's
  binaries, cannot reach a LAN address. Apple's own `python3`, `ssh` and
  `curl` can, and `127.0.0.1` is never blocked.
- On some hosts it also blocks Tart's NAT: the VMs reach the internet but no
  private address, not even their gateway or the host.

`scripts/ci-runners/macos/install.sh`, run on the Mac, puts the cache at
`127.0.0.1:3900` either way, and the runners' `SCCACHE_ENDPOINT` names that:

- `install.sh forward` for runners on the Mac itself: a login agent runs
  `sccache-lan-forward` under Apple's Python, which forwards the port to
  the cache.
- `install.sh tunnel VM...` for runners in Tart VMs: a login agent per VM
  runs `tart-cache-tunnel`, which holds a reverse SSH tunnel from the host
  into the VM, with Apple's `ssh` and the key `~/.ssh/tart_tunnel` that the
  VM's `admin` user must accept. Start each VM with Remote Login and its
  Tart guest agent enabled before installing. Use VM names starting with a
  letter or digit and containing only letters, digits, dots, underscores and
  hyphens. The installer reads each VM's Ed25519 host key via `tart exec`
  and pins it in `~/.ssh/tart-host-VM` so IP changes are safe. Ensure cloned
  VMs have distinct host keys. After replacing a VM or rotating its host key,
  rerun the installer for that VM. Add the printed public key to the guest's
  `~admin/.ssh/authorized_keys` if needed.

Both name the cache by host name (`garage.localdomain:3900` unless given),
so a new address on the LAN needs no change. A Mac mini whose VMs reach the
LAN directly needs neither. Should the cache not answer at all, the runners
compile without it (`SCCACHE_IGNORE_SERVER_IO_ERROR=1`).
