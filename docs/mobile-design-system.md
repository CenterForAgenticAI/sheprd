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
  Every tap target is at least 44 pt on iOS (`size.tapTarget`) and 48 dp on
  Android (`size.tapTargetAndroid`), even where the drawn control is
  smaller: pad it or give it a larger hit shape.
- **Motion:** durations in `motion` and curves in `easing`; see
  [Motion](#motion) for which interaction uses which.

## Motion

Motion shows where something came from and where it went. It is never
decoration. Both platform guides say the same: add motion only with a
purpose, keep frequent interactions brief, let people cancel motion, and
make it optional. Apple's guide is
[Motion](https://developer.apple.com/design/human-interface-guidelines/motion).
Material's is
[Motion](https://m3.material.io/styles/motion/overview), with
[predictive back](https://developer.android.com/design/ui/mobile/guides/patterns/predictive-back).

### Tokens

| Token | Value | Use |
|---|---|---|
| `motion.press` | 0.1 s | A control's pressed state |
| `motion.leave` | 0.15 s | Anything dismissed: a toast, menu, or card that goes away |
| `motion.push` | 0.22 s | Android push and pop (shared axis X) |
| `motion.quick` | 0.25 s | Chrome, toggles, section folds, list inserts, moves, and removals, status changes |
| `motion.fadeThrough` | 0.3 s | Android's switch between top-level tabs |
| `motion.arrive` | 0.35 s | Toasts and banners arriving: a spring with no bounce |
| `motion.orbitPeriod` | 0.9 s | One turn of the working orbit, on a shared clock |
| `easing.standard` | (0.2, 0, 0, 1) | Something that moves and stays on screen |
| `easing.enter` | (0.05, 0.7, 0.1, 1) | Something arriving (Material's emphasized decelerate) |
| `easing.exit` | (0.3, 0, 0.8, 0.15) | Something leaving for good (emphasized accelerate) |
| `easing.backProgress` | (0, 0, 0, 1) | Mapping a predictive back gesture's progress (standard decelerate) |

Leaving is faster than arriving. The curves are Material 3's own
(`androidx.compose.material3.tokens.MotionTokens`). iOS uses them through
`Animation.timingCurve(Tokens.Easing.enter, duration:)` wherever it does
not use a system transition. `arrive` is a spring: on iOS
`.spring(duration: Tokens.Motion.arrive)` (no bounce), on Android
`spring(dampingRatio = Spring.DampingRatioNoBouncy, stiffness = Spring.StiffnessMediumLow)`.

### Interactions

| Interaction | iOS | Android |
|---|---|---|
| Open a screen from a row (push) | The system push of `NavigationStack`, with an interactive edge swipe back. Never replace it. | Shared axis X over `motion.push`: the new screen enters from the end edge by about 30 dp while fading in with `easing.enter`; the old one moves about 30 dp toward the start while fading out with `easing.exit`. Back runs it in reverse. |
| Go back by gesture | The edge swipe follows the finger and can be cancelled. Never block it with a full-width horizontal gesture. | Predictive back (Android 14 and later): while the gesture runs, the leaving screen scales from 100% to 90% with 8 dp margins and the screen beneath scales from 110% to 100%. Progress maps through `easing.backProgress`; it fades through at 35%. Cancelling returns everything quickly. Use `PredictiveBackHandler` for in-app stacks, never a plain `BackHandler`, which turns the system animation off. |
| Switch tabs | Instant, as the system tab bar does. | Fade through over `motion.fadeThrough`, as the navigation bar does: the old tab fades out in its first third, the new one fades in after. No sliding. |
| Open a sheet, alert, or menu | System presentation. | System `ModalBottomSheet`, dialog, and menu motion, including their predictive back. |
| Fold or unfold a section | The chevron turns and rows insert over `motion.quick`. | The same: `animateContentSize`, or `AnimatedVisibility` with expand and shrink, over `motion.quick`. |
| Rows change: arrive, move, leave | Diffable data source with animated differences. | `Modifier.animateItem()` on every `LazyColumn` item with a stable key. Rows must never jump. |
| A status changes | The rail and glyph cross-fade over `motion.quick`; working starts the orbit. | The same. |
| Toast or banner | Arrives from the bottom edge with the `arrive` spring and leaves with a fade over `motion.leave`. | The same. |
| Needs-you card answered | The card collapses over `motion.quick` once the answer is acknowledged. A spinner or step shows within 50 ms before that. | The same. |
| Press a control | System button styles. | Material's ripple, plus the pressed state over `motion.press`. |
| Message effects (confetti, slam, …) | Their own timings, outside these tokens. | The same. |

### Reduce Motion

On iOS, `accessibilityReduceMotion` is the signal. On Android, an animator
duration scale of 0 or Remove animations is the signal; Compose's own
animations follow it, and custom loops must check it. Under Reduce Motion:

- Slides, scales, and the shared axis become cross-fades of the same
  duration, and the predictive back preview stays flat.
- Springs lose any bounce.
- The working orbit holds still and shows its static arc.
- Nothing animates into or out of a blur.
- Message effects play as their static end state.

## Platform guidelines

The design system sits on top of each platform's own guide, not in place of
it: Apple's [Human Interface Guidelines](https://developer.apple.com/design/human-interface-guidelines)
([Designing for iOS](https://developer.apple.com/design/human-interface-guidelines/designing-for-ios))
and Android's [Design for Android](https://developer.android.com/design/ui/mobile)
with [Material 3](https://m3.material.io/). Where the two differ, each app
follows its own platform. What follows is the part that shapes Sheprd's
screens.

| Topic | iOS | Android |
|---|---|---|
| Focus | Limit the controls on screen to what the task needs; put content first. | Don't overwhelm a view with actions; keep primary navigation within thumb reach. |
| Layout | Respect safe areas and use the system layout margins. Lay out by size class, never by device or orientation. On iPad, a regular width moves to a split view. | Draw edge to edge and pad for system bars, cutouts, and the keyboard (`imePadding`). Lay out by window size class: compact below 600 dp, medium to 840, expanded from 840. Medium and wider use the navigation rail and a list beside the detail. |
| Touch | 44 × 44 pt, never below 28 pt drawn; about 12 pt between bezeled controls. Every swipe action also has a button or menu item. | 48 × 48 dp, even beyond the drawn control. Every gesture also has a visible control or an accessibility action. |
| Type | Dynamic Type up to at least 200%; text styles only; adjacent views stack when text grows. 17 pt body, never below 11 pt. | Sizes in sp, from the type scale; test at the largest font scale. Body never below 12 sp. |
| Color | System colors and materials; check both appearances and Increase Contrast. | Material color roles from the brand scheme (dynamic color is opt-in); check both themes. |
| Contrast | 4.5:1 for text up to 17 pt, 3:1 for 18 pt and larger or bold. | 4.5:1 for text, 3:1 for icons and other non-text elements. |
| Color alone | Never: pair status with a glyph or shape. | The same. |
| Navigation | Tab bar for the four sections, navigation bar and push within one. Sheets for a focused task, sized to their content. | Navigation bar (rail when wider) for the four sections, top app bar and shared-axis push within one. Bottom sheets for short choices. Back always works and goes one level up, then to Home, before it leaves the app. |
| Feedback | Show that a tap landed at once (UI feedback rules); warn before an action that loses data. | The same. |
| Haptics | System patterns by meaning: selection while a value changes, light impact for a tap, success or error notifications for an outcome. Short, never constant, and off with the haptics setting. | `HapticFeedbackConstants` by meaning: `CONFIRM`, `REJECT`, `CLOCK_TICK`, `CONTEXT_CLICK`, `LONG_PRESS`, `TOGGLE_ON` and `TOGGLE_OFF`, behind the same setting. |
| Accessibility | Label every control for VoiceOver and Voice Control; support Full Keyboard Access; don't dismiss things on a timer when they need reading. | Semantics on every control, decorative images without descriptions, grouped rows; test with TalkBack and the Accessibility Scanner. |

Sheprd's own rules are stricter in places: text and glyphs stay at 13 or
more on both platforms (the type roles above), and a status always has its
glyph, rail, or orbit.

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
  never a fifth, labeled the same on iPhone, iPad, and Android. A full view
  opens as a pushed screen or a sheet, with the push of [Motion](#motion).
- A screen's state survives what the platform throws at it: rotation,
  appearance and font changes, and a trip to another screen and back keep
  the open screen, the scroll position, filters, and any typed draft.
- Every new interaction takes its row in the [Motion](#motion) table; a new
  kind of motion is added there, with its tokens, before it ships.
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
