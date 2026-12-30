# Plan: plugins

People extend or replace any part of Sheprd's window with plugins they install
from a git repository, turn on from the ones Sheprd ships, or build in a Sheprd
chat. A plugin is a Moonframe package, the format Moonframe Simple uses, so one
that only uses shared places and data runs in both.

## Starting point

- The Moonframe window (default on macOS and Linux) is already laid out by Luau
  mods in `crates/sheprd-gpui/moonframe/app`. Moonframe loads packages between
  the app's mods and the user's folder, by name: a package's `mods/worktrees`
  takes the place of Sheprd's.
- Newer Moonframe than the pinned `a27247c` has the rest: the plugins window,
  Git installs, plugin repositories, a reviewed list, permissions, updates with
  Go Back, per-plugin settings, `mod new/link/test/index`, and a skill that
  teaches agents to write one. See Moonframe's `docs/plugins.md`.
- Sheprd's own [mods](mods.md) (`@sheprd/ui`, `gpui-mods/`) are a second,
  smaller Luau API with fixed places. They also draw in the classic window.
- **Settings > Plugins** is taken by the values Herdr's plugins report.

## Decisions

| Question | Decision |
| --- | --- |
| Format | Moonframe packages, unchanged. No Sheprd manifest. |
| Existing mods | Legacy: they keep loading as they do, with no new places or elements. The skill teaches plugins once phase 3 ships. |
| Window | The Moonframe window only. The classic window is being demoted, and says in Settings that it has no plugins. |
| Access to Sheprd | Asked for by permission, as for chats in Simple. Off unless the user agreed. |
| Shell | `main.luau` stays Sheprd's, so a broken plugin cannot take away the way to turn it off. |
| Shared code | Install, consent, list, updates, and permission questions stay in Moonframe. Only UI-free rules a second app needs move to Moonkit. |

## Places

| Part | Add to it (`region`) | Replace it (a mod named) |
| --- | --- | --- |
| Status bar | `status`, `status-right` | `status` |
| Right panel | `right`, a section or tab | `panel` |
| Header | `header`, an icon with a panel | `header`, `crumbs` |
| Left pane | `sidebar` | `worktrees`, `agents`, `actions`, `devices` |
| Whole left pane | | `navigation`, picked in Settings as in Simple |
| Activity bar | `activity`, an app | `activity` |
| Chat right pane | `chat-rail` | `chat-rail` |
| Settings | `settings`, the plugin's own page | never |

Region names are Simple's wherever it has the place. The terminals, chats and
browser pages are native views: a plugin moves around them, not inside them.
The chat right pane is drawn within the native `body` region today, so it has to
become a region of its own first.

## Permissions

`Bridge::receive` in `luau_window.rs` ignores which mod sent a message, and
`app.sheprd` is published to every mod. Packages can already be loaded by the
pinned Moonframe, so this gate comes before anything that offers plugins.

| Permission | Allows |
| --- | --- |
| `sheprd.read` | Names, branches, paths and status of workspaces, agents and hosts |
| `sheprd.navigate` | Focusing workspaces, panes and panels |
| `sheprd.commands` | Running catalog commands on the user's click |

Moonframe's permission list is fixed to its chat ones. It needs a way for a host
to declare its own (name, title, icon, explanation) and to ask whether a sender
has one. That is an upstream Moonframe change, useful to Moonmux and Moonmail
too. Taking the place of a Sheprd mod must be asked about at install as well.

## Phases

1. **Moonframe update.** Pin a revision with plugins; no change for users.
   `0607acf` compiles with no source change, and `sheprd --check` loads a linked
   package's `worktrees` mod in place of Sheprd's. `flake.nix`'s `moonframeHash`
   moves with it, and both windows need native QA. Moonkit follows the branch
   Moonframe does, and Moonframe's use of `sheprd-chat-protocol` is patched to
   this checkout, so the app holds one copy of each.
2. **Host permissions.** Moonframe: host-declared permissions. Sheprd: enforce
   them in the bridge and on `app.sheprd*`. Tests: an ungranted package reads
   nothing and runs nothing; a timer cannot run a command.
3. **Settings and places.** The plugins page in Settings, Herdr's values under
   Herdr's own heading, and the regions above.
4. **Shipped plugins.** Off by default, on by default, and the ones people add.
   Moving built-in layouts (War Room, Fleet Table, Swarm Radar) out of the shell
   into optional plugins tests replacement on real code. Reviewed-list entries
   use `"apps": ["sheprd"]`.
5. **Build one here.** **New Plugin…** makes a folder with a git repository,
   links it, and opens a chat with the plugin skill. Saves reload it. Errors go
   back to the chat, and **Share** pushes it. `sheprd plugin` covers the same.
6. **Chat right pane** as a region, then Windows once Moonframe keeps its files
   there.

## Safety

- A plugin that fails shows its error in its own place. Moonframe already uses
  Sheprd's part when a replacement does not load; one that loads but fails to
  draw needs the same, plus a button there to turn it off.
- `sheprd --classic` opens a window that loads no plugins.
- Plugins from an address, unlike reviewed ones, always ask first.
- Agents cannot install from elsewhere or answer a permission question.
