# Mobile screen audit: iOS and Android against the design system

Date: 2026-12-08. Branch `feat/mobile-screen-audit`, at `main` with PR #2098
(the mobile design system) merged. This audit changes no app code. It
proposes changes for approval.

## How it was done

- **iOS:** `just ios-build` (unsigned Debug), on a fresh iPhone 17 (iOS 26.5)
  and an iPad Air 11-inch (M3) simulator. Launched with `-demo YES`,
  `-sampleChat`, `-gitHubDemo signedIn` and `-tab settings`, and driven by
  accessibility taps with `axe`. Captured with `xcrun simctl io screenshot`.
- **Android:** SDK installed in `~/Library/Android/sdk` (platform 36, build
  tools 36.0.0, emulator, `google_apis` arm64 image) with Homebrew
  `openjdk@21`. Built with `./gradlew :app:assembleDirectDebug` and run on a
  Pixel 8 AVD named `audit`. Entered the demo with **Explore the Demo** and
  drove it with `adb` and `uiautomator dump`. Captured with
  `adb exec-out screencap`.
- **Code:** two read-only sweeps of `ios/SheprdRemote/Views/` and
  `android/.../ui/`, one per platform, looked for raw sizes, colors and radii,
  small targets, and duplicated components. Code-only findings that were not
  seen on screen are marked *(code)*.
- **Screenshots:** on the
  [`pr-assets-mobile-screen-audit`](https://github.com/sheprd-labs/sheprd/tree/pr-assets-mobile-screen-audit)
  branch (iOS, Android, and labelled `evidence` composites, all JPEG under
  3 MB), outside the main history.

Severity: **broken** (does not work, loses data, or is unusable),
**wrong** (works but misleads or breaks a rule), **polish** (styling or
consistency).

## Summary: what to fix first

The person suspected Android was in worse shape, and it is. Its worst problems
are navigation and state: rotating, changing appearance, or going Back loses
where the user was and what they typed. iOS has fewer problems, but two of
them are severe: a broken push from the workspace screen, and a squeezed
button in GitHub detail. Neither app uses most of the design system yet.
Apart from `AgentIcon`, `AnswerCard`, the Settings rows and a few pills, the
shared components (`EmptyState`, `Toast`, `BannerCard`, `SectionHeader`,
`IconCircleButton`, `Composer`, `SearchField`) have no call sites outside
`Design/` and the catalogs.

### Proposed PRs, in order

1. **Android navigation and state (broken).** *Android only.* Opened as
   [#2123](https://github.com/sheprd-labs/sheprd/pull/2123).
   - **State lost on configuration change.** Keep root navigation (tab,
     `detailStack`, `settingsPage`, open sheets) in `rememberSaveable` or a
     saver-backed holder (`RootScreen.kt:154-162`). Rotating or changing
     appearance now drops the open chat, workspace or diff and returns to
     Home.
   - **Tab torn down under the detail.** Keep the tab root composed under the
     detail screen (`RootScreen.kt:420-450`). Today it is destroyed, so Home's
     search, filters, folds and scroll position, and the open GitHub item, are
     lost.
   - **Drafts not kept.** Keep composer drafts and picked photos per pane in
     the controller (`ChatScreen.kt:198-199`).
   - **Diff Back.** Add a `BackHandler` to the Changes diff
     (`WorkspaceDetailScreen.kt:473-543`). Back now skips the file list.
   - **Tab Back.** Back on a non-Home tab should return to Home, not exit the
     app (`RootScreen.kt:300`).
   - **Push transition (phase 2).** Add it with `AnimatedContent` and
     `Tokens.Motion.pushMillis`.
2. **iOS broken screens.** *iOS only.* Opened as
   [#2122](https://github.com/sheprd-labs/sheprd/pull/2122).
   - Fix the workspace screen's second-level push: Changes, chats and
     terminals open invisibly and appear only after Back.
   - Fix the squeezed **Open on GitHub** button in PR and issue detail; build
     that state with `EmptyState`.
   - Fill the demo gaps: Changes, the New Workspace agent list, PR detail, and
     the PR link that opens `example.com`.
3. **Error and feedback states, both platforms.**
   - **Android raw exception.** Remove the raw Java exception on GitHub
     settings and show an `EmptyState` or `BannerCard` with a plain sentence.
   - **Android PR detail.** Give it a sign-in action and **Open on GitHub**.
   - **Toasts (phase 2).** Replace Snackbars with `Toast`, and add toasts
     for send, upload, close and diff failures.
   - **Confirmations.** Confirm **Close Pane** and **Forget computer** with a
     system alert.
   - **iOS `AnswerCard`.** Show a step while it sends.
4. **Android design-system adoption (phase 2).**
   - **Components:** filled `SearchField` and `Composer`, plain `EmptyState`,
     muted `SectionHeader` and Settings headers.
   - **Icons:** Rounded everywhere (about 300 uses in 46 files).
   - **Theme shapes:** 16, 22 and 28.
   - **Glyphs and targets:** no glyph under 13 (the context ring shows 9 sp),
     and 48 dp targets (`size.tapTargetAndroid`).
   - **Terminal:** Enter key and status-bar fixes.
   - **Diff:** themed colors, full-width rows, and the code font.
5. **iOS design-system adoption.**
   - **Tap targets:** 44 pt via `IconCircleButton` in the composer, next-step
     pill, agent panel and iPad live machine.
   - **Type roles:** `caption2` (11 pt) becomes `caption`.
   - **Colors:** status and tone literals become `Tokens`.
   - **Live Activity and widget palette (phase 2):** working is green there
     and amber in the tokens.
   - **Components:** `EmptyState` instead of a bare `ContentUnavailableView`,
     and `SectionHeader` on iPad Home.
6. **Cross-platform parity.**
   - **Section names and order:** Favorites or Starred, Idle or Idle & Done.
   - **iPad tab label:** Chats or Home.
   - **Android features:** the session sheet, the agent activity panel,
     composer mic and talk buttons, and the PR row anatomy.
   - **Demo data:** one demo shared by both platforms.

7. **Motion, both platforms**, following the new
   [Motion](../mobile-design-system.md#motion) section.
   - **Android:**
     - `animateItem()` on list rows.
     - Fade-through tab switches.
     - Animated section folds.
     - `PredictiveBackHandler` for the in-app stacks.
     - Hand-picked durations become `Tokens.Motion` and `Tokens.Easing`.
     - Message effects play their static end state when animations are off.
   - **iOS:**
     - Durations become tokens.
     - Reduce Motion cross-fades in the chat screen and agent panel.
   - **Shared:** the push itself is in PR 1.

PRs 1 and 2 touch only behavior and add no component. PRs 4 and 5 replace
one-off styling with existing components. Nothing here needs a new component,
so no mockup is needed yet. If a shared agent-picker grid is wanted (see
Creation sheets), that would be new and needs a mockup first.

![Top broken items, iOS navigation and GitHub detail](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/evidence-top-broken-1.jpg)

![Top broken items, Android state, diff Back, raw exception](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/evidence-top-broken-2.jpg)

## Phase 2 items mapped to screens

| Phase 2 item | Where it applies |
|---|---|
| Android filled search field | Home (`HomeSearchPill`), Workspaces (`WorkspacesScreen.kt:362`), PRs (`PullRequestsScreen.kt:125`), Issues (`IssuesView.kt:143`) |
| Android filled composer | Chat (`ChatComposer.kt:57-171` duplicates `ComposerBar`; radius 24, no mic) |
| Rounded icons | Every Android screen; heaviest in Home (19), IssueDetail (15), WorkspacesScreen (14), WorkspaceDetail (14), ChatScreen (11), ServerDeploySheet (10) |
| Push transition | Android detail stack (`RootScreen.kt:420`); Settings has its own 220 ms slide |
| Toasts instead of snackbars | Android `RootScreen.kt:152, 238, 320, 394`; no equivalent of iOS `CreationToast`, `ConnectionToast` or `SyncBar` |
| Muted Settings headers | Android `SettingsRows.kt:83` (`colorScheme.primary`), and the same blue headers in workspace detail ("3 tabs"), Changes ("2 changed files"), GitHub ("Review requested", "Conversation"), session sheet ("PERMISSIONS") |
| Plain EmptyState | Android `EmptyStateView.kt:51` (bordered card with halo, 10 uses): Home search with no match, tablet detail placeholder. iOS: Changes "Cannot show the changes" card, PR/issue "Not read from GitHub" |
| Rounded font | Android theme typography has no rounded family yet (the Font page offers "Rounded" as a typeface only) |
| Widget and Live Activity palette | iOS `Shared/LiveActivityParts.swift:6-18`: working is green and waiting is amber, against the tokens' amber and red. `Tokens.swift` is not in the widget target (`project.yml:283-285`). Android `NeedsYouWidget.kt`: Glance `error`/`primary` colors and raw 11/12 sp |
| Remaining small glyphs | Android: `ContextRing` 9 sp label (`CommonParts.kt:129`), terminal Enter "↵", 14 dp glyphs (`ChatComposer.kt:147`, `HomeScreen.kt:475, 485`, `AgentRowCards.kt:87`). iOS: `caption2` in `NextStepPill`, `AgentInteractionCard`, Workspaces gauges, GitHub labels, `ComputersSettingsView`, index strips (11 pt) |

## Home

| iOS | Android |
|---|---|
| ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/ios-home-dark.jpg) | ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/android-home-dark.jpg) |
| ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/ios-home-light.jpg) | ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/android-home-2-dark.jpg) |

- **Wrong, parity:** the sections differ.
  - Section order: iOS puts Favorites first, then Needs you, Working, Idle.
    Android puts Needs you first, then Starred, Working, Idle & Done.
  - Names: Favorites or Starred, Idle or Idle & Done. Pick one set and one
    order. The design system puts what needs you first, which argues for
    Android's order with iOS's names.
- **Polish, parity:** section headers differ. iOS draws a status glyph in a
  circle; Android draws a colored dot, and its idle dot uses `StatusDone`
  (teal) instead of `Status.idle` (`AgentRowCards.kt:90`).
  - Use `SectionHeader` with `SectionLead.Status` on Android.
  - On iOS, the UIKit header (`HomeListController.swift:701-757`) re-implements
    `SectionHeader`. Its chevron is about 12 pt, and Working shows a static
    `ellipsis.circle.fill` instead of `WorkingOrbit`.
- **Polish, parity:** the `AnswerCard` buttons differ. Android fills
  **Always allow** and **Deny** in green tonal, so the card has three colored
  buttons; iOS has one prominent and two secondary. Use the design system's
  button kinds (prominent, secondary, quiet) on Android.
- **Wrong (Android):** the demo has no "Demo" bar with End and Pair, as iOS
  has. Its only cue is the **Pair real computer** chip; **Exit Demo** sits in
  Settings.
- **Polish (Android, landscape):** in the rail layout the list column clips
  the filter chips ("St…"), and the `AnswerCard` wraps **Deny** to a second
  line. The empty detail pane is the card-style `EmptyStateView` and should
  be a plain `EmptyState`.
- **Polish (Android):** "No matching agents" in search is the bordered
  `EmptyStateView` card, which should be a plain `EmptyState`.
- **Tap targets (Android) *(code)*:**
  - The `IconButton`s are shrunk to 36 dp (`HomeScreen.kt:243, 283`,
    `HomeSearchPill.kt:85`).
  - The section header is about 28 dp tall.
  - Each needs a 48 dp target (`size.tapTargetAndroid`).
- **Wrong (Android) *(code)*:** **Mark All Read** marks chats only
  (`HomeScreen.kt:327-334`); terminal agents stay unread.
- **Polish (Android) *(code)*:** swipe actions use iOS system gray and blue
  hex values (`RowSwipeActions.kt:52, 63`). They should use `Tone.other` and
  `colorScheme.primary`.
- **Polish (iOS):** the index letters are 11 pt (`HomeIndexStrip.swift:114`,
  `EdgeIndexStrip.swift:56`).

Sort and filter, iOS then Android:

| iOS sort | iOS filter | Android sort | Android filter |
|---|---|---|---|
| ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/ios-sheet-sort-agents-dark.jpg) | ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/ios-sheet-filter-agents-dark.jpg) | ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/android-sheet-sort-agents-dark.jpg) | ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/android-sheet-filter-agents-dark.jpg) |

- **Parity:** the menus differ.
  - Android's sort adds Computer and Collapse All Sections.
  - Android's filter adds Unread Only, Mark All Read, and tag filters.
  - iOS's filter groups Computers and Repositories under headings.
  - Align the items. Tags especially exist on both apps.

## Workspaces and workspace detail

| iOS | Android |
|---|---|
| ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/ios-workspaces-dark.jpg) | ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/android-workspaces-dark.jpg) |
| ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/ios-workspace-detail-dark.jpg) | ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/android-workspace-detail-dark.jpg) |
| ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/ios-workspace-detail-2-dark.jpg) | ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/android-workspace-detail-2-dark.jpg) |

- **Broken (iOS):** pushing from the workspace screen does not show the new
  screen. Reproduced three times from a fresh launch.
  - **Steps:** Workspaces → *forecast / main* → **Changes**, a chat row, or
    **zsh**.
  - **What happens:** the tab bar hides and the back button's label becomes
    the destination ("Changes", "zsh"), but the workspace screen stays on top.
    Further rows then do nothing.
  - **Back:** pressing it reveals the screen that should have opened.
  - **Scope:** the first push (list → workspace) works; only the second
    level fails. Check the `RouteLink` pushes inside `WorkspaceScreen`
    against the `workspacesPath` stack and its own `opened` state
    (`WorkspaceScreen.swift:84-95, 201-204`).
  - **Untested:** I saw this in the demo; it is likely with real computers
    too.
- **Wrong (iOS demo):** **Pull request #412** opens `https://example.com` in
  the in-app browser. The demo should open its own PR detail, as Android does
  for its issues.
- **Wrong (iOS demo):** **New tab** offers only **Terminal**. Android offers
  Terminal, Claude, and Other agents (Codex, Copilot, Gemini, OpenCode).
- **Polish (iOS):** some marks rely on color alone.
  - The connected dot and the 7 pt workspace status dots carry no glyph
    (`WorkspacesTab.swift`, `ComputersSettingsView.swift:152, 281`). Use
    `StatusRail` or `WorkspaceMark` with a glyph, per "never color alone".
  - "1 needs you" is a hand-made capsule, which should be
    `Pill(.filled, Status.blocked)`.
- **Polish (iOS):** the CPU and MEM gauges use `caption2`.
- **Polish (iOS) *(code)*:** the tiles in `WorkspaceScreen.swift` use 19, 14
  and 13 pt glyphs on 28 and 40 pt tiles, a 0.5 ratio. They should use
  `GlyphTile` or `SettingsIcon` at 0.62.
- **Polish (Android):** the header styles mix on one screen. "3 tabs" is blue
  and "NEW TAB" is uppercase; use one muted `SectionHeader`. The gauges read
  "CPU ▬ • 38%" with a stray dot.
- **Parity:** the detail screens differ. Android hides the navigation bar on
  workspace detail but keeps it on GitHub detail; iOS keeps the tab bar on
  the first push. Pick one rule per platform.
- **Broken (Android) *(code)*:** **Forget computer** on the computer detail
  runs with no confirmation (`WorkspaceDetailScreen.kt:782`). The design
  system requires a system alert naming the act ("Forget studio").
- **Broken (Android) *(code)*:** a missing machine leaves a blank screen
  (`WorkspaceDetailScreen.kt:686`). Show `EmptyState` instead.
- **Wrong (Android) *(code)*:** several actions fail silently and should
  report through `Toast`.
  - Close Workspace failures are ignored.
  - **Send failing log** and **Ask Agent for Name** show nothing.
  - Errors are inline text.
- **Clipping (Android) *(code)*:** in the computer's tag editor, the field sits
  in a `LazyColumn` without `imePadding`, and the tags sit in a non-wrapping
  `Row` that should be a `FlowRow`.

## Changes and diff

| iOS | Android |
|---|---|
| ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/ios-changes-revealed-dark.jpg) | ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/android-changes-dark.jpg) |
| | ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/android-diff-dark.jpg) |

- **Broken (Android):** Back from a file's diff closes Changes and lands on
  the workspace. It should return to the file list. Add a `BackHandler` in
  `WorkspaceDetailScreen.kt:473-543`.
- **Broken (Android):** changing appearance while in Changes drops back to
  Home (see Navigation and state).
- **Wrong (Android):** the diff renders poorly.
  - Highlight rows stop at the text's width, so the red and green bars are
    ragged, and long lines clip with no wrap or visible scroll.
  - The colors are hard-coded dark values in both appearances
    (`WorkspaceDetailScreen.kt:502-535`), and the text is a raw 12 sp
    `FontFamily.Monospace`.
  - Use full-width rows, `Tone.ready` and `Tone.attention` at
    `Opacity.tint`, and `LocalCodeFontFamily` at 13.
- **Wrong (iOS demo):** Changes shows "Cannot show the changes" in a warning
  card, and repeats the demo notice under Pull request checks. Android's
  demo shows two files with real diffs; give iOS the same demo diff. Also, a
  warning in a card is the old style; use the plain `EmptyState`.
- **Polish (both):** the diff counts use `.green` and `.red` literals
  (`ChatCells.swift:703`, `EntryView.swift:125`, `ChatTurn.swift:155`). They
  should use `Tone.ready` and `Tone.attention`.

## Chat: transcript, composer, next step, session, agent panel

| iOS | Android |
|---|---|
| ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/ios-sample-chat-dark.jpg) | ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/android-chat-weather-dark.jpg) |
| ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/ios-sample-session-dark.jpg) | ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/android-chat-tap-claude-dark.jpg) |
| ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/ios-sample-activity-dark.jpg) | *(no equivalent screen)* |

- **Broken (Android):** rotating the phone loses the open chat and the typed
  draft and lands on Home. The same happens on an appearance change, so a
  long message can be lost.
- **Wrong (iOS):** the glass is hard to read through.
  - The title ribbon ("Weather widget" and its star) and the pinned prompt
    card float over the transcript, and text shows through both (on iPad you
    can read "…under the system's daily limit." behind the ribbon).
  - The ribbon also repeats the navigation title.
  - Give the ribbon an opaque or blurred backing, or fold it into the
    navigation title.
- **Wrong (iOS):** the composer controls are too small.
  - The mic, talk, send and stop buttons are hand-built 36 pt circles
    (`Composer.swift:198-245`). The button that removes a picture is about
    17 pt (`Composer.swift:265-272`).
  - The next-step pill's dismiss and send are 28 and 32 pt, and its "Next"
    label is `caption2` (`NextStepPill.swift:16, 28-36`).
  - Use `IconCircleButton` with a 44 target, and `caption` semibold.
- **Wrong (Android):** the composer is missing controls. It has no mic or
  talk button (iOS has both). Send is a disabled gray circle until text is
  typed, and stop uses `Color.White`. Replace `ChatComposerCard` and
  `RoundButton` with `Composer` and `IconCircleButton` (phase 2 filled
  composer).
- **Wrong (Android):** the context ring's label is 9 sp, below 13
  (`CommonParts.kt:121-129`).
- **Parity (Android):** the session sheet shows only usage and Auto-accept.
  iOS adds Name (with Name from Chat), Share This Session, the agent picker,
  model and effort.
- **Parity (Android):** the chat header has no Activity button. The
  activity panel is thin, and its pull requests are plain, untappable text
  (`ChatScreen.kt:816-820`). iOS shows PRs, sub-agents with stop, shells, and
  changed files.
- **Wrong (Android) *(code)*:**
  - A send error appears as a red `labelSmall` line with no retry
    (`ChatScreen.kt:591-593`); use `Toast` with Retry.
  - Permission cards render only when a `ChatItem` exists
    (`ChatScreen.kt:538`), so a terminal agent opened as a chat may never
    show its question.
- **Polish (iOS):** in the agent panel:
  - The stop buttons are 30 pt and red.
  - The section tints are purple, teal and pink literals.
  - The headers are hand-made and should use `SectionHeader`
    (`AgentPanel.swift:97-107, 191-198, 385-391`).
- **Polish (iOS):** `AgentInteractionCard` duplicates `AnswerCard`.
  - It has an "URGENT" `caption2` label and a 24 pt dismiss.
  - It uses orange, purple, green and red literals.
  - **Possible bug:** `dismissed` is `@State` (line 29), so a dismissal may
    not survive cell reuse.
- **Polish (both):** code text uses the wrong font. On Android,
  `ToolStepsCard`, `ChatEffects` and `HtmlFenceCard` use
  `FontFamily.Monospace` or raw 13 sp; they should use `LocalCodeFontFamily`.
- **Not verified:** on iOS, `-sampleChat YES -draft /` put "/" in the
  composer but showed no slash-command list. The sample chat may have no
  commands; check with a real chat.

## Terminal

| iOS | Android dark | Android light |
|---|---|---|
| ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/ios-terminal-dark.jpg) | ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/android-terminal-dark.jpg) | ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/android-terminal-light.jpg) |

- **Wrong (Android):** the Enter button is a large blue pill around a tiny
  "↵" glyph, about 8 sp (`TerminalScreen.kt` raw `Button`). Use
  `IconCircleButton` with a 20 glyph, or a key cap.
- **Wrong (Android, light):** the terminal stays dark, but the status bar
  icons turn dark for light mode, so the clock almost disappears. Force light
  status-bar icons on the terminal screen.
- **Wrong (Android):** the key caps are about 28 dp tall, under the 48 dp
  minimum (`size.tapTargetAndroid`). The input
  is a stock `OutlinedTextField` (phase 2: filled field).
- **Broken (Android) *(code)*:** scrolling and closing are unreliable.
  - Pan-to-scroll and pinch use `detectTransformGestures` on the parent of a
    `LazyColumn` (`TerminalScreen.kt:269-276`). The child takes the drags, so
    scrolling back through history rarely works. Check this on a device.
  - **Close Pane** closes without confirmation (`:238-241`).
  - Uploads show no progress or result (`:143-160`).
- **Parity:** iOS types straight into the terminal with no text field, and
  its key bar is two full-width rows that scroll sideways. Android adds a
  "Type into terminal…" field and a shorter second row. Decide on one model.
- **Polish (iOS):** the key caps are about 30 pt tall. The error text is
  `.orange` (`TerminalScreen.swift:137, 141`), and the pane chips are a custom
  capsule; they should use `Pill`.

## GitHub: pull requests, issues, detail, sign-in

| iOS | Android |
|---|---|
| ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/ios-github-prs-dark.jpg) | ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/android-github-dark.jpg) |
| ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/ios-github-pr-detail-dark.jpg) | ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/android-github-tap-dark.jpg) |
| ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/ios-github-issues-dark.jpg) | ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/android-github-issues-dark.jpg) |
| ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/ios-github-issue-detail-dark.jpg) | ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/android-github-issue-detail-dark.jpg) |

- **Broken (iOS):** in PR and issue detail, **Open on GitHub** becomes a
  60 × 272 pt blue bar with no visible label. A `.glassProminent` `Link`
  inside `ContentUnavailableView` inside a `List` `Section` gets squeezed
  (`PullRequestDetailScreen.swift:339-353`). Issue detail has the same code
  (`IssueDetailScreen.swift:233-246`), but its demo loads, so I saw it only on
  PR detail. Build the state with `EmptyState`,
  whose actions use `buttonKind`, outside the inset section.
- **Wrong (iOS demo):** with `-gitHubDemo signedIn`, PR detail still says
  "Not read from GitHub". The demo should show a PR conversation; Android's
  demo issue detail has one.
- **Broken (Android):** PR detail is a dead end. It shows one line, "Sign in
  to GitHub to inspect pull request details.", with no sign-in action and no
  body button; **Open on GitHub** is only in the toolbar. Use `EmptyState`
  with **Sign In** and **Open on GitHub**.
- **Broken (Android, tablet) *(code)*:** PR and issue detail render inside the
  360 dp list column while the right pane still says "Pick a chat or
  workspace" (`GitHubScreen.kt:133-155`). Route it through `detailStack`.
- **Parity:** PR rows differ.
  - iOS shows the author's avatar, check counts by tone, and the computer
    holding a workspace.
  - Android shows the branch and +/- counts, but no checks and no avatar.
  - Section headers: iOS uses inset-grouped uppercase ("REVIEW REQUESTED"),
    Android uses blue "Review requested (1)". Both should be `SectionHeader`.
- **Polish (iOS):** GitHub colors and sizes are off the tokens.
  - PR and issue state colors are `.green`, `.purple` and `.red`
    (`PullRequestParts.swift:70-127`).
  - `PullRequestStatePill` is custom, with a green gradient.
  - The avatar palette is its own ten colors; it should use `Tokens.repo`.
  - Label pills and the "Repo on…" line are `caption2`.
  - The reaction "+" is 9 pt.
- **Polish (Android) *(code)*:**
  - The PRs/Issues segmented control is fixed at 176 dp, which is tight at
    large text sizes.
  - Issue labels draw `Color.White` on label colors, which can be unreadable
    on light labels.
- **Not reached:** GitHub's signed-out tab and the device sign-in sheet on
  iOS, because combining `-demo` with `-tab` did not start the demo (see
  Could not reach). The Android sign-in entry is on the Settings GitHub page
  below.

## Settings and subpages

| iOS | Android |
|---|---|
| ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/ios-settings-dark.jpg) | ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/android-settings-dark.jpg) |
| ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/ios-set-github-dark.jpg) | ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/android-set-github-dark.jpg) |
| ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/ios-set-notifications-dark.jpg) | ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/android-set-notifications-dark.jpg) |

Also captured:
- iOS `set-computers`, `fleet`, `relays`, `llm-providers`, `chats`, `voice`,
  `terminal-keys`, `sounds---haptics`, `font---text-size`,
  `privacy---storage`, and `vault`.
- Android `set-computers`, `fleet`, `relays`, `llm-providers`,
  `chats---shortcuts`, `prompts`, `voice`, `terminal-keys`,
  `sounds---haptics`, `font---text-size`, and `privacy---storage`.

- **Broken (Android):** the GitHub settings page shows a raw exception to the
  user. The "Computer token lease unavailable" card reads
  `com.android.org.conscrypt.OpenSSLX509CertificateFactory$ParsingException:
  Error parsing private key`. That is in the demo; with real computers it
  would show whatever the lease failure throws.
  - Map errors to a sentence.
  - Use `BannerCard` with the tone `held`.
  - The page also has two prominent buttons (**Sign In with GitHub** and
    **Sign In on This Phone**); keep one.
- **Wrong (Android, phase 2):** Settings section headers ("Connection",
  "Experience", "Debug", "Security & About") use `colorScheme.primary`
  (`SettingsRows.kt:83`); they should be muted.
- **Wrong (Android) *(code)*:** in the Vault editor, the failure banner's
  dismiss is `{}` (`VaultEditor.kt:103`), and the form has no `imePadding`.
- **Polish (Android) *(code)*:**
  - About ten `OutlinedTextField`s (Prompts, GitHub, Connection, Preferences,
    vault) should be `FilledField`.
  - Radius 14 is used about 15 times; it should be `Radius.sm` or `md`.
  - Providers use private orange, red and green colors
    (`ProvidersUsagePage.kt:177-179`).
- **Parity:** the pages are organized differently.
  - Android has Prompts as its own page; iOS puts it inside Chats.
  - Android puts Appearance inline on the root; iOS has a row.
  - Android Notifications shows an "Android notifications are off" banner
    with **Allow Notifications**, which is good; iOS has no equivalent.
- **Polish (iOS):**
  - Notifications has both **Start Test Activity** and **Start a sample
    activity**, which look like the same action.
  - Sounds & Haptics shows only **Effect Sounds** in the simulator. That is
    correct: the Haptics toggle appears only where the device can play
    haptics (`SettingsPages.swift:102`, `FeedbackSettings.canTap`).
- **Polish (iOS) *(code)*:** colors and pills are off the tokens.
  - `ProvidersUsageView` has about 19 orange, red and green literals.
  - `ComputersSettingsView` has a custom `badgePill`, a duplicated "needs
    you" pill, and `caption2` text.
  - `RelaysView` has a 9 pt dot.
  - `ForgetComputer` uses `.red` with radius 20, and should use
    `buttonKind(.destructive)`.
- **Sim-only, not findings:** iOS shows "Keychain: A required entitlement
  isn't present" on Settings, Voice and Vault, because `just ios-build` is
  unsigned. Android's Vault page captures black because it sets `FLAG_SECURE`
  on purpose (`VaultSettingsPage.kt:106`).

## Pairing, onboarding, server deploy

| iOS | Android |
|---|---|
| ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/ios-onboarding-dark.jpg) | ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/android-onboarding-dark.jpg) |
| ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/ios-pair-dark.jpg) | ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/android-sheet-pair-real-computer-dark.jpg) |
| ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/ios-deploy-dark.jpg) | ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/android-sheet-deploy-dark.jpg) |

- **Broken (Android):** the Pair a Computer sheet opens half-height, and the
  QR area and its button are cut off at the bottom. The sheet is a
  non-scrolling `Column` (`PairScreen.kt:149-425`). Open it large
  (`skipPartiallyExpanded`) and make it scroll.
- **Wrong (Android):** onboarding has two filled buttons in different colors
  (light blue Deploy and dark green Pair), against one prominent button per
  view. **Install Sheprd on Desktop** is missing, and **Explore the Demo** is a
  card with a play tile rather than iOS's quiet link.
- **Polish (Android):** the deploy promo inside the Pair sheet is a custom
  `Card`; it should be `BannerCard`. The segment labels ("Nearby (0)") are
  `maxLines = 1` and will truncate at large text sizes.
- **Polish (iOS) *(code)*:** pairing and nearby use hand-made controls.
  - The `ProximityCard` close button is 30 pt.
  - The `OpenNearbyViews` dismiss is 28 pt, and its result capsule is a
    hand-made toast that should be `Toast`.
  - `NearbyBanner` is a custom glass capsule.
- **Check:** the first time the simulator opened the Pair sheet, iOS asked for
  the microphone and then the camera. The camera is expected for the QR; the
  microphone prompt may have been left over from an earlier Talk tap. Check
  on a fresh install.

## Creation sheets and voice

| iOS New Workspace | Android New Workspace | iOS Talk | Android Talk |
|---|---|---|---|
| ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/ios-sheet-new-workspace-dark.jpg) | ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/android-sheet-new-workspace-dark.jpg) | ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/ios-sheet-talk-to-sheprd-dark.jpg) | ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/android-sheet-talk-to-sheprd-dark.jpg) |

- **Broken (iOS demo):** New Workspace's **Agent** section is an empty row,
  with no agents to pick. **Choose a folder** is disabled. Android's demo
  lists five agents with tiles. Give the iOS demo the same agents.
- **Wrong (iOS):** the demo notice is red error text under the form
  (`NewWorkspaceSheet.swift:87-90`). It is a notice, not an error; use
  `BannerCard` or footnote text. Forms in general use `.red` for errors; one
  shared error style would fix them all.
- **Parity:** the forms are built differently. Android shows **New
  worktree / Open folder** and an agent grid; iOS shows a **Start from**
  menu.
  - The agent grid is already copied between iOS `NewSheets.swift:120-135`
    and `SessionSheet.swift:180-195`.
  - A shared agent-picker component would be new. Per AGENTS.md it needs a
    mockup and your confirmation first.
- **Polish (Android):** in Talk, **Listen** is a small tonal button, and the
  sheet has no plan card until something is said. That is fine, but the plan
  card does not scroll *(code: `VoiceSheet.kt:143`)*.
- **Polish (iOS) *(code)*:** in `VoiceSheet`, the buttons are 36 pt tall, the
  check is a raw 44 pt `.green`, and the radius is 18 in three places.
  `TalkScreen` uses `Color(red:)` for the speaking tint; it should use
  `Tokens.agent["claude"]`.

## iPad and Android landscape

| iPad Home | iPad chat | iPad Workspaces | Android landscape |
|---|---|---|---|
| ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/ios-ipad-home-dark.jpg) | ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/ios-ipad-chat-dark.jpg) | ![](https://raw.githubusercontent.com/sheprd-labs/sheprd/98521f5b1b6029de844f662bacabff1c96b2a756/ios-ipad-workspaces-dark.jpg) | *(not kept; described under Home)* |

- **Wrong (iPad):** the first tab is labeled **Chats**, while iPhone and
  Android say **Home**. The design system names four tabs: Home, Workspaces,
  GitHub, Settings.
- **Wrong (iPad):** the iPad Home list departs from iPhone.
  - Its section headers are plain titles, with no fold chevron, status glyph
    or count.
  - The needs-you row is a plain row without the inline `AnswerCard`.
  - Use the iPhone's `SectionHeader` and `AnswerCard`.
- **Polish (iPad) *(code)*:** in `LiveMachineView`, refresh, pause, expand and
  close are four 24 pt icon buttons with 12 pt glyphs
  (`LiveMachineView.swift:262-291`).
- **Android tablet:** I tested only phone landscape (≥ 600 dp gives the rail
  and split). See Home for the clipped chips and wrapped **Deny**, and GitHub
  for the detail rendered in the list column *(code)*.

## Motion

The design system had three durations and no rules for which interaction
moves how. It now has a [Motion](../mobile-design-system.md#motion) section:
tokens for durations and easing curves, a table of interactions per
platform, and Reduce Motion rules. Against it:

**Android**
- **Wrong: a tap on a row swaps screens with no motion.** The detail stack
  replaces the tab instantly (`RootScreen.kt:420`), so nothing shows that a
  screen was stacked. It should be the shared-axis push over `motion.push`;
  PR 1 adds it.
- **Wrong: no predictive back in the app.**
  - The manifest opts in (`enableOnBackInvokedCallback="true"`), but the
    in-app stacks use five plain `BackHandler`s and no
    `PredictiveBackHandler`.
  - The back gesture shows no preview inside the app, and a `BackHandler`
    turns the system's own animation off.
  - Use `PredictiveBackHandler` with the 90%/110% scale preview.
- **Wrong: rows jump.** No `LazyColumn` in Home, Workspaces, or GitHub uses
  `Modifier.animateItem()`. When a chat changes status, moves section, or
  arrives, rows jump instead of moving.
- **Polish: tab switches are instant.** They should fade through over
  `motion.fadeThrough`, as Material's navigation bar does.
- **Polish: section folds on Home snap open and shut.** Folding sets
  `AnimatedVisibility` or `animateContentSize` over `motion.quick`.
- **Polish: durations are hand-picked.**
  - The `tween` values are 90, 100, 120 (×5), 140, 150 (×4), 160, 200, 220,
    260 and 900 ms. None comes from `Tokens.Motion`.
  - Three use the legacy `FastOutSlowInEasing` rather than `Tokens.Easing`.
  - Settings has its own 220 ms slide (`SettingsScreen.kt:259`), the only
    push-like motion in the app.
- **Reduce motion:**
  - Compose's own animations follow the animator duration scale.
  - Only `StatusMarks.kt` checks it for a custom loop.
  - The full-screen message effects (`ChatEffects.kt`) do not, and should
    play their static end state.

**iOS**
- **Good:** pushes, sheets and the back swipe are the system's. The Home
  and Workspaces lists animate their differences and skip it under Reduce
  Motion (`HomeListController.swift:343`).
- **Broken:** the workspace screen's second push (see Workspaces) shows no
  push at all.
- **Polish: durations are off the tokens.**
  - About 50 files animate, and only three use `Tokens.Motion`.
  - The others pick `easeInOut(0.2)` (×7), `snappy(0.34)` (×3),
    `spring(0.35)` (×5), `spring(0.4)`, `easeInOut(0.3)` and others.
  - Map them to `quick`, `arrive` and `leave`, with `Tokens.Easing`.
- **Polish: Reduce Motion is checked in 14 files of about 50 that animate.**
  - The chat screen and the agent panel animate the most (14 and 13 call
    sites) and do not check it.
  - Under Reduce Motion, slides should become cross-fades.

## Navigation and state (Android, across screens)

- **Broken:** a configuration change (rotation, appearance, font) resets
  navigation to Home. **Seen:** with a draft in a chat, with workspace
  detail, and with Changes.
- **Broken:** a tab's state (Home search, filters and scroll, the GitHub
  selection) is destroyed when a detail screen opens. **Code:**
  `RootScreen.kt:420-450`.
- **Wrong:** Back on Settings, GitHub or Workspaces exits the app instead of
  returning to Home. **Seen:** Back from Settings went to the launcher.
- **Polish:** detail screens swap in with no motion (phase 2 push
  transition).
- **Polish:** `ShareTargetActivity` keeps its selections in plain `remember`
  *(code)*, so they reset on rotation.

## Widgets, Live Activity, notifications (not captured)

From code only; I did not capture these:

- **iOS Live Activity:** it uses its own `Palette` (working green, waiting
  amber) and agent colors in `Color(red:)`, against `Tokens`. Phase 2 lists
  this.
- **iOS widgets:** heavy use of `caption2`, and the widget target lacks
  `Tokens.swift`.
- **Android Glance widget:** raw 11 to 15 sp, radius 24, the Glance `error`
  and `primary` colors, and rows with no status rail or glyph.
- **Android notifications:** no `setColor` accent, and the actions use
  icon 0 (`SheprdNotifications.kt:126, 215, 275, 371`).
- **Share extension (iOS):** a raw 16 pt glyph in a hand-made 36 pt circle,
  radius 20, and `caption2`.

## Could not reach, and why

- **iOS with combined launch arguments.** `-demo YES` with `-tab`,
  `-openWorkspace`, `-demoChat` or `-openTerm` usually left the app on
  onboarding, without the demo. `-demo YES` alone worked, so I reached
  those screens by tapping.
  - This only affects the debug harness, not users. Fixing it would make
    `ios/tools/store_screenshots.sh`-style captures reliable.
  - `-demoChat` and `-openTerm` are documented in `ios/README.md`, so it is
    worth a look.
- **iOS Appearance:** a menu in place; I did not open it.
- **iOS Vault and voice providers:** the unsigned build has no keychain
  entitlement.
- **Android Vault:** `FLAG_SECURE` makes it capture black, by design.
- **Android terminal actions menu, Android computer detail,** and both
  platforms' **New Project** and **New Chat** sheets: not opened, for lack of
  time. The code findings above cover them.
- **Watch, notifications, widgets, Live Activities, share extension:** not
  captured.
- **Real computers:** everything ran in the demo. Behavior that needs a live
  daemon (send failures, uploads, scrollback) is marked *(code)*.

## Environment left behind

- **Android SDK:** in `~/Library/Android/sdk`, with an AVD named `audit`;
  its emulator is still running.
- **Android build config:** `android/local.properties` points at the SDK. It
  is gitignored.
- **`axe`:** installed with Homebrew (`cameroncooke/axe/axe`) for simulator
  taps.
- **Simulators:** `audit-iphone17` and `audit-ipad`, both iOS 26.5.
