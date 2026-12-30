## Summary

An agent often works on several pull requests in one chat, and finding them again meant scrolling through its commands. The rail now lists them, with the branch's own one first.

- The branch's pull request shows its checks, reviews, and **Merge now** once it is ready.
- Others the chat **mentions** follow, colored by where they stand.
- `[chat] rail` still turns the whole pane off. Follow-up to #1440.

## Screenshots

The same chat, before and after.

| Before | With the Pull requests section |
| --- | --- |
| ![The chat without the section](https://github.com/sheprd-labs/sheprd/raw/preview/before.png) | ![The chat with it](https://github.com/sheprd-labs/sheprd/raw/preview/after.png) |

## Validation

- [x] `cargo test -p sheprd-gpui --lib rail_pull_requests`
- [x] Checked in the native window on Linux and macOS
- [ ] CI

```rust
let own = self.chat_own_pull_request(chat);
rows.extend(mentioned.iter().map(|pull| (pull, false)));
```
