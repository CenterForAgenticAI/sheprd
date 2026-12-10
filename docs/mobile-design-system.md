# Mobile design system

The iOS app (`ios/`, SwiftUI and UIKit) and the Android app (`android/`,
Jetpack Compose) share one design system: the same tokens, the same
components under the same names, and a Design Catalog in each app that draws
every component in every state. Build a new mobile screen from these parts,
and on both platforms in the same change unless the person asks for one.

Each platform keeps its own chrome: iOS uses Liquid Glass, inset-grouped
lists, the tab bar and system sheets, while Android uses Material 3 with
Sheprd's brand scheme, the navigation bar or rail, and grouped cards. What is
shared is everything a person would recognize as Sheprd: status and tone
colors, agent and repository colors, row anatomy, cards, pills, toasts, and
the vocabulary of icons, motion, and haptics.

## Where it lives

| What | Where |
|---|---|
| Tokens, the one source | `design/mobile-tokens.json` |
| Generator and its tests | `scripts/mobile-tokens.py`, `scripts/test_mobile_tokens.py` |
| Generated tokens | `ios/SheprdRemote/Design/Tokens.swift`, `android/app/src/main/kotlin/org/sheprd/remote/ui/design/Tokens.kt` |
| Components | `ios/SheprdRemote/Design/`, `android/app/src/main/kotlin/org/sheprd/remote/ui/design/` |
| Catalog | `ios/SheprdRemote/Design/Catalog/`, `android/.../ui/design/catalog/` |
| Catalog screenshots | `just mobile-catalog-shots` |

Change a token in the JSON, run `just mobile-tokens`, and commit the JSON with
both generated files. `just check-mobile-tokens` (part of `just ci` and CI's
checks job) fails when they differ. Never edit a generated file by hand.

## Opening the catalog

- iOS: launch with `-catalog YES`, or `-catalog YES -catalogPage ID` for one
  page. Debug builds also list it in Settings.
- Android: start `MainActivity` with the extra `catalog=true`, and
  `catalogPage=ID` for one page. Debug builds also list it in Settings.

The catalog follows the font, text size, and appearance chosen in Settings,
and iOS's Differentiate Without Color or Android's Color Correction, so check
a component there under each of them. Its pages are Foundations, Status and
identity, Lists, Controls, Surfaces, and four specimen screens (Home,
Settings, a chat with a needs-you card, a creation sheet) built only from
catalog parts with the demo data.

## Tokens

All values are points on iOS and dp on Android.

- **Status:** blocked (needs you) red, working amber, done teal, idle green,
  unknown gray. A status is never shown by color alone: it comes with the
  rail, a glyph, or the working orbit.
- **Tone** (pull requests, checks, diffs): attention red, held orange,
  waiting gold, queued brown, ready green, merged purple, other gray, each
  paired with its glyph.
- **Agent tiles:** one brand color per agent; agents without one draw on a
  neutral fill. **Repository and tag tints:** eight colors picked by the sum
  of the name's Unicode scalars, so a name has the same color on both apps.
- **Surfaces and accent:** iOS keeps system backgrounds and the system tint.
  Android uses its brand scheme; wallpaper colors are an opt-in setting.
- **Spacing:** 2, 4, 6, 8, 12, 16, 20, 24. Screen margins and card padding
  are 16; a row's leading inset is 20, leaving room for the status rail.
- **Radius:** xs 8 (chips, keys), sm 12 (code, grouped lists), md 16 (cards,
  bubbles), lg 22 (composer, banners, needs-you card), xl 28 (empty states,
  sheets), and capsules for pills and toasts. A tile's radius is its size ×
  0.28.
- **Icons:** no glyph is smaller than 13, except the glyph inside a status
  badge (11). Use 16 next to caption text, 20 in rows and buttons, 24 in
  toolbars and navigation. A glyph on a tile is about 0.62 of the tile.
  Every tap target is at least 44.
- **Motion:** quick (0.25 s, chrome and toggles), arrive (0.35 s spring,
  toasts and banners), push (0.22 s), and the working orbit (one turn every
  0.9 s on a shared clock). All of them hold still under Reduce Motion.

## Type roles

Use a role, never a raw size, so text follows the user's font and text-size
settings.

| Role | iOS | Android |
|---|---|---|
| Screen title | largeTitle bold | headlineMedium |
| Section title | headline semibold | titleMedium |
| Row title (semibold when unread) | body | bodyLarge |
| Row preview | subheadline | bodyMedium |
| Meta (computer · workspace) | caption | labelSmall |
| Time and counts | footnote, monospaced digits | labelMedium, tabular numbers |
| Pill | caption semibold | labelSmall semibold |
| Code | the user's monospace font, 13 | `LocalCodeFontFamily`, 13 |

## Components

The same name on both platforms. A screen uses these and the tokens rather
than one-off styling. When none fits, do not invent one in place: show the
person a mockup of the new component and wait for their confirmation. Once
confirmed, add it on both platforms, to both catalogs, and to this table in
the same change.

| Component | Use |
|---|---|
| `AgentIcon` | An agent's tile, small 20, medium 28 (rows), large 40, with an optional `StatusBadge` for blocked, working, or done. |
| `WorkingOrbit`, `StatusRail`, `WorkspaceMark` | Status: the turning arc, the 3.5 rail at a row's leading edge, the 10 mark beside a workspace. |
| `Pill` | Tinted (tone at 15%), filled (selected filters), or neutral; PR, tag, and count pills are pills. |
| `UncommittedMark`, `RepositoryAvatar` | The gold pencil tile and a repository's initial on its tint. |
| `SectionHeader` | Muted: fold chevron, optional status glyph, title, count. |
| Settings rows | Navigation, toggle, choice (iOS trailing checkmark, Android leading radio), and info rows, with an icon tile. |
| Buttons | Prominent (one per view), secondary, quiet, destructive, and `IconCircleButton` (36). Labels are verbs. |
| `AnswerCard` | The needs-you card: answers a question or permission in place. |
| `BannerCard` | Offers, notices, and tips: tinted card, icon tile, title, body, up to two actions. |
| `Toast` | A capsule above the navigation: state glyph or spinner, title, detail, at most one action. |
| `EmptyState` | Plain, no card: symbol, title, one sentence, up to two actions. |
| `NextStepPill`, `Composer` | The suggested next prompt and the message field with attach, mic, send, and stop. |

## Rules for new screens

- Navigation stays native: four tabs (Home, Workspaces, GitHub, Settings),
  never a fifth. A full view opens as a pushed screen or a sheet.
- Sheets fit short choices to their content and open forms large.
  Destructive confirmations use the system alert, its button naming the act
  ("Forget studio").
- Every row action reachable by swipe is also in the row's long-press menu.
- Feedback follows the [UI feedback rules](engineering-guide.md#ui-feedback):
  something visible within 50 ms, and a step with elapsed time for anything
  longer than a second, usually a `Toast`.
- Haptics go through each app's feedback helper, behind the haptics setting:
  tap, select, send, success, and stop.
- A visible change ships with catalog screenshots on both platforms in the
  pull request.
