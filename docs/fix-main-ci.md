# Fixing a failed main

Merges reach `main` before every platform has checked them, so `main` fails
now and then. The `fix-main-ci` automation
([script](../.herdr/automations/fix-main-ci.luau)) starts an agent when CI, iOS
or Android fails on a push to `main`, and lands its fix.

1. GitHub's `workflow_run` webhook starts it. Failures of the same commit
   within ten minutes are one run.
2. `scripts/main-fix.py needed` ends the run, at no token cost, when a fix is
   already open, when the newest finished runs passed, or when a fix merged in
   the last four hours has not been through CI on `main` yet.
3. An agent fixes the cause in a worktree of its own and commits. It changes
   nothing when a newer commit already fixes it, or a runner or the network
   was at fault.
4. `scripts/main-fix.py land` pushes, opens a pull request labeled `main-fix`
   and `full-ci`, so it runs every platform, and waits for every check.
5. It merges the pull request, or leaves it for you, by the rule below. When a
   check fails, the agent gets one more try, then a notification asks for you.

## What merges by itself

Only a commit whose every check passed, and only when, against `main`:

- every file is a Rust, Swift or Kotlin test file, added or modified: no
  fixtures, scripts, workflows, or test runner settings;
- every helper function and constant in it is unchanged;
- every existing function, attribute and check is still there, unchanged, in the
  same order, test and `if`, including the values written in them;
- no condition, loop or match arm is added, changed or removed in an existing file;
- the script can read the whole file: one with code it cannot follow waits;
- nothing added can skip a test: `#[ignore]`, `#[cfg]`, `#[should_panic]`,
  `XCTSkip`, `@Ignore`, retries, any `return`, and the like, even when
  moved from another test;
- it changes at most 10 files and 400 lines.

Most fixes wait: of 45 `test:` commits from December 2026, 4 would have merged.
A test given a longer limit in its setup merges, and one whose assertion
got a longer limit waits for you. The pull request says why it waits. The rule
reads text, so it catches mistakes, not an agent set on hiding something: a
changed variable that an unchanged check compares with can still weaken that
check. Ask it about any change with
`python3 scripts/main-fix.py review BASE HEAD`.

The script merges the exact commit it checked, as the `gh` user. GitHub's
auto-merge would also take a commit pushed later, and a merge by a workflow's
own token starts no CI on `main`.

## What the agent can do

It is an ordinary Claude chat on your computer, with your files and your `gh`
sign-in, and nobody watching. The rule above holds what the script merges, not
what the agent could run itself: its prompt tells it not to push or merge, and
nothing enforces that. It reads the logs of failed runs, which print what tests
and dependencies on `main` print. Someone who controls those can already run
code here, as the agent runs the same tests, so the logs add little to that,
but turn this on only where you would let an agent fix CI unattended.

## Turning it on

On one computer that stays on, signed in to `gh` as the owner (CI on `main`
runs only for the owner's pushes), with a Sheprd that has `sheprd-automate
hooks` and with **Settings > Remote control > Receive webhooks** on:

```sh
cd ~/code/herdr-gpui   # the main checkout, on an up-to-date main
sheprd-automate repo add .
sheprd-automate caps tokens-per-day 30000000   # the default, 10 million, may stop a long fix
sheprd-automate install-service
sheprd-automate approve .herdr/automations/fix-main-ci.luau
sheprd-automate hooks github add .herdr/automations/fix-main-ci.luau --trigger main-failed --yes
```

`sheprd-automate run-now .herdr/automations/fix-main-ci.luau` starts it by hand.
`sheprd-automate pause .herdr/automations/fix-main-ci.luau` stops it. A change
to the script waits for a new approval; a change to `scripts/main-fix.py` does not.
