# Review an agent’s sandbox changes

Use a fresh sandbox and a Git checkout on the computer running the CLI.
The broker can run on another computer. The CLI reads the checkout locally
and sends files through the same broker connection used for commands.

From a checkout with at least one tracked file, try this example with an
unused sandbox name. The new file is staged in the guest and then edited again.

```sh
sheprd-machine-broker sandbox new review-box
sheprd-machine-broker sandbox import review-box .
sheprd-machine-broker sandbox run review-box -- sh -ec '
  cd /workspace
  test ! -e review-example.txt
  echo first > review-example.txt
  git add -- review-example.txt
  echo second >> review-example.txt
'
sheprd-machine-broker sandbox diff review-box
```

Both lines appear in the patch. To keep a copy for review, redirect stdout
yourself. Progress goes to stderr. From the same checkout, `git apply --check`
can tell you whether the patch still fits without changing files.

```sh
patch=$(mktemp)
sheprd-machine-broker sandbox diff review-box > "$patch" &&
  git apply --check "$patch"
```

## Commands

- `sandbox import NAME [DIR] [--socket PATH] [--json]` reads the current
  directory by default. From a subdirectory it copies only that subtree.
  It starts the sandbox if needed and refuses to overwrite `/workspace`.
  JSON contains `machine` and `directory`.
- `sandbox diff NAME [--socket PATH] [--json]` starts the sandbox if
  necessary and prints the patch. JSON adds a `patch` string. An unchanged
  workspace succeeds with empty patch text. There is no local directory
  argument or local checkout requirement for review.
- `sandbox task TEMPLATE DIR -- COMMAND [ARG...]` uses the same import
  and review in a disposable clone. Start with a template that has no
  `/workspace`. The command runs in `/workspace`. Stage new files with
  `git add` before it finishes if you want them in the patch.

Use the full `sheprd-machine-broker` prefix as in the example. Both `import`
and `task` pack the checkout locally before claiming a sandbox, so slow storage
doesn't consume lease time. Each standalone command claims and releases the
sandbox. A task uses one lease for upload, execution and patch collection.
With a forwarded socket, pass the same `--socket PATH` to each command,
before `--` for `run` and `task`. Only send source to a broker and sandbox
you trust to receive it.

## What crosses the boundary

Import reads the current bytes of regular files listed in the Git index.
It includes staged additions and any subsequent unstaged edits. Deleted
files stay absent. The guest gets a fresh repository with one commit
and a `refs/sheprd/import` reference to that baseline. No host history,
remotes, Git configuration or hooks are copied. Changes to the host checkout
after import have no effect on the diff.

Review compares the final guest worktree to the baseline, including commits,
staged and unstaged changes, deletions and executable-bit changes. New
untracked files are excluded on both sides. Git summarizes binary changes
without exporting binary contents. The guest controls its disk and its
responses, including the baseline. Treat the patch as untrusted input and
review it before applying anything. The CLI never applies it.

Import skips symlinks, hard links, submodules, special files, unsafe or
non-UTF-8 names and common secret locations such as `.env*`, `.ssh`,
`.npmrc`, `credentials.json` and private key files. It also screens for
recognizable private key and token patterns. **These checks cannot detect
every secret.** Check tracked files and local edits before import. If a
tracked file in the guest fails these checks, review stops to avoid
printing sensitive data. Remove it from the guest index or undo the unsafe
change before retrying.

The Linux Nix package uses Python and Git from the Nix store to pack the
checkout. Other builds use `/usr/bin/python3` (3.8 or newer) and `/usr/bin/git`.
The Ubuntu guest always uses its own tools under `/usr/bin`.
The index listing is limited to 8 MiB and 20,000 entries. File contents
are limited to 16 MiB each and 256 MiB total, with at most 128 MiB
compressed. Uploads use chunks of at most 144 KiB before base64 encoding.
The entire review must fit in 768 KiB of UTF-8 text without terminal
control characters. An oversized or truncated review fails without
printing a partial patch. For larger jobs, import a smaller subtree or
split the work.
