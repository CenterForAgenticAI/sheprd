# Google Play Data Safety Answers

Answers for **Play Console → App content → Data safety**, matching
`https://sheprd.org/privacy/` and the Android implementation (`org.sheprd.remote`).

Traffic sent directly to the user's own paired computers (over LAN, Tailscale, or an
end-to-end encrypted Sheprd relay tunnel) is **not** collected by us: we never receive or
read it.

## Overview

- **Does your app collect or share any of the required user data types?** Yes (see below)
- **Is all of the user data collected by your app encrypted in transit?** Yes (TLS 1.3 / HTTPS and Noise + ML-KEM-768)
- **Do you provide a way for users to request that their data is deleted?**
  - The app does **not** create or require an account.
  - Users can clear local caches in **Settings → Privacy & Storage**, unpair computers in **Settings → Computers**, turn off Push Relay in **Settings → Notifications** (which revokes every sealed push handle), and uninstall the app to remove all local files and Android Keystore keys.

## Data Types

| Category | Data type | Collected | Shared | Optional | Purpose |
| --- | --- | --- | --- | --- | --- |
| Device or other IDs | Device or other IDs (FCM registration token) | Yes | No | Yes (can disable Push Relay in Settings) | App functionality |
| Audio / Messages (optional) | Voice dictation audio processed by Android's configured system speech recognizer (may use the user's configured speech service if not on-device), or text sent to a user-selected cloud TTS provider | Yes (only when user taps Voice dictation or enables a cloud voice provider) | No | Yes (off by default; user-initiated) | App functionality |
| Everything else (Location, Personal info, Financial, Health, Photos/Videos, Contacts, App activity, Diagnostics) | — | No | No | — | — |

### Notes for Reviewers

- **FCM registration token:** Sealed on-device into an opaque handle that only `push.sheprd.org` can open when forwarding an encrypted push to Firebase Cloud Messaging. The relay never stores or logs tokens or notification contents, and notification payloads are end-to-end encrypted (`ECDH P-256 + HKDF-SHA256 + AES-256-GCM`) so neither the relay nor Google sees message contents.
- **Optional GitHub sign-in:** Uses OAuth Device Flow directly against `github.com`. Tokens are encrypted with Android Keystore AES-256-GCM and sent only to GitHub's APIs; Sheprd servers never receive them.
- **Bluetooth (`BLUETOOTH_SCAN`):** Declared with `android:usesPermissionFlags="neverForLocation"`. Used solely for nearby pairing and optional desk-presence detection; location data is never accessed or derived.
- **No analytics, ads, or crash-reporting SDKs:** `dependenciesInfo` is disabled and `allowBackup="false"`.
