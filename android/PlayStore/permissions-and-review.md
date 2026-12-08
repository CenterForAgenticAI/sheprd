# Play Console App Access, Permissions & Review Notes

Paste the relevant sections into **Play Console → App content**.

---

## App Access (Instructions for Reviewers)

Sheprd is a remote control for Sheprd, a free desktop application for macOS, Linux, and
Windows (https://sheprd.org) that runs AI coding agents and terminals on the user's own
computer. There is no Sheprd account and no login required.

**To review without a paired computer:**
1. Open the app.
2. On the welcome screen, tap **Explore the Demo**.
3. Demo Mode loads two sample computers (`Studio` and `MacBook Air`) with active chats,
   an inline permission card, workspaces with diffs, pull requests and issues, a terminal,
   and full Settings (including themes and coding fonts). All data is generated locally on
   the device and nothing is sent over the network.

**To review with a real computer:**
1. Install Sheprd on macOS, Linux, or Windows from https://sheprd.org.
2. Enable Remote Control in Sheprd Settings and click **Pair device**.
3. Tap **Pair a Computer** in the Android app and scan the QR code (or pair over nearby
   Bluetooth LE) and confirm the 6-digit verification code on the computer.

---

## Foreground Service Declaration (`FOREGROUND_SERVICE_DATA_SYNC`)

Play Console requires an explicit declaration and a short screen recording whenever an app
declares `android.permission.FOREGROUND_SERVICE_DATA_SYNC`.

- **Use case category:** Data sync — real-time bidirectional synchronization with the user's
  paired desktop computers while the user explicitly monitors active coding agents.
- **Why WorkManager / FCM alone is insufficient:** When a user turns on **Background Live
  Sync** in **Settings → Notifications**, Sheprd maintains an active live progress
  notification showing real-time agent status, tool steps, and inline Allow / Deny / Reply
  actions over the user's encrypted WebSocket connection (including LAN/Tailscale-only
  computers that cannot use cloud push).
- **User control & visibility:** Disabled by default (`LiveSyncService` only starts when the
  user explicitly toggles it on). Displays a persistent, user-visible ongoing notification
  while active, can be toggled off at any time, and cleanly stops itself in `onTimeout` on
  Android 15+.
- **Screen recording to attach (~20 seconds):** Open **Settings → Notifications**, toggle on
  **Background Live Sync** / Live Progress notifications, pull down the notification shade to
  show the ongoing Sheprd Live Progress notification, then toggle it off to show it dismiss.

---

## Sensitive Permissions Summary

- **Camera (`CAMERA`):** Optional (`android:required="false"`). Used to scan the pairing QR
  code shown on the user's desktop Sheprd window and to attach photos to a chat.
- **Microphone (`RECORD_AUDIO`):** Optional (`android:required="false"`). Used for
  voice dictation and spoken commands via Android's configured system speech recognizer when
  the user taps the microphone button.
- **Bluetooth (`BLUETOOTH_SCAN` with `neverForLocation`, `BLUETOOTH_CONNECT`):** Optional
  (`android:required="false"`). Used for nearby pairing with a desktop computer and optional
  desk-presence detection. Never used for location.
- **Notifications (`POST_NOTIFICATIONS`):** Delivers end-to-end encrypted agent alerts and
  inline approval prompts.
- **In-app APK installation (`REQUEST_INSTALL_PACKAGES`):** **Not declared** in the Google
  Play (`playRelease`) flavor. Verified automatically on every CI build.

---

## First-Time Play Console Setup Checklist

1. **Upload the signed `.aab`** from the GitHub Release (`android-v<YYYYMMDD>.<run>` →
   `Sheprd-android-<version>.aab`) to **Internal testing** first.
2. **Enroll in Play App Signing** and copy the **App signing key certificate SHA-256** from
   **Play Console → Setup → App signing** into:
   - Firebase Console → Project Settings → Android app (`org.sheprd.remote`) → SHA certificate
     fingerprints
   - Production `sheprd-push-relay` `fcm/config.json` → `signature_digests` (keep both the
     direct-release key SHA-256 and the Play App Signing SHA-256 so both sideload and Play
     installs attest cleanly!)
3. **Complete Play Console App Content forms** using `metadata.toml`, `data-safety.md`, and
   the sections above.
4. **Upload store graphics** (`512×512` icon, `1024×500` feature graphic, and Demo Mode phone
   screenshots).
5. **Smoke-test the Play Internal Testing install** on Pixel 10a (pairing, live sync, GitHub
   sign-in, and production FCM push delivery) before promoting to Closed/Production.
