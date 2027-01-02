# Skills across computers

Open Settings → Agents & chat → Skills or run **sheprd ui settings skills**.
The source is this computer’s ~/.agents/skills folder. The other computers
are enabled SSH targets in this window. Duplicate sessions share one target.
Each end needs a POSIX shell and Python 3. Opening the page reads inventories.
Press Refresh after editing files or changing hosts.

- **Skills** shows where an individual skill is available.
- **Hosts** shows what needs attention on a computer. Search includes ready
  items. Details lets you switch between views.
- **Sync** opens a review for the selected skill or host. The review covers
  the entire selection even during a search. Check the file list for private
  data. Missing skills start selected. Different copies start unchecked,
  since either computer could have the newer version.
- **Apply** sends only checked folders. Each copy is independent. Sheprd
  verifies the source and destination again and keeps the previous folder
  under ~/.agents/.sheprd-backups on that host. If an edit invalidates the
  review, refresh and compare before trying again. Backups stay until you
  remove them. Closing the window can interrupt a batch.

Ready means the folder matches, including executable bits. For bloodshot-short
Sheprd also checks for macOS, FFmpeg, ffprobe, rsync, and an executable
scripts/bloodshot in the BLOODSHOT checkout or ~/code/bloodshot. The host's
noninteractive shell can have a different PATH from a terminal. Sheprd never
runs skill scripts or installs dependencies. Start a new agent session if
an existing one has cached its skills.

Only user folders containing SKILL.md are copied. Repository, bundled and
plugin skills are outside this catalog. Copies are one way and on demand.
A remote-only skill stays on that computer. Each inventory allows 512 folders,
64 MiB and 16,384 entries in total. A single folder allows 256 files and
4 MiB. Links, special files, hidden paths, common private key files and
unsupported names block a copy. A local .installed-by-app marker stays
local. A destination protected by such a marker cannot be replaced.
