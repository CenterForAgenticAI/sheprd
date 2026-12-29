# sheprd-share

Host a read-only session on a relay without running the remote control daemon.
The host selects a trusted relay and decides when to share. The guest speaks
[version 0](../sheprd-chat-protocol/src/sharing.rs) and can only read.

1. Open one [worker::Owner](src/worker.rs) per private state directory off
   the UI thread. Opening the store closes grants from previous runs.
2. Provide a Tokio watch channel of `Option<Snapshot>`. Send the current
   endpoint, cursor and reduced transcript together. Send `None` on disconnect.
3. After owner confirmation, call `owner.create` with the feed, history,
   content policy and lifetime, then `owner.invite` for a revocable grant.
4. Create an `Arc<Route>` for the share. Call [Route::listen](src/gateway.rs)
   with the host's trusted QUIC connection, listen token (empty for public
   relays), `owner.access(share)` and `Publish::default()`. Run `Serving::run`
   with a stop receiver. Keep the owner handle and listen token on the host.
5. Use `route.offer(invite.grant)` and [link::encode](src/link.rs) to make
   a long invitation. Treat the link as a credential. Only enable fragment
   splitting when the relay advertises invitation support.
6. Revoke a grant with `owner.revoke` or end the share with `owner.stop`.
   Stop the serving task and release the feed when the share ends.

The [native peer tests](src/gateway/peer/tests.rs) exercise both sides through
a loopback relay. Run them with `cargo test --locked -p sheprd-share`.
