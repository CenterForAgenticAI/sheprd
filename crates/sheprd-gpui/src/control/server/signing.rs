//! `signing`: reads what `commit_keys` knows, or opens its Settings page.
//! Making, replacing, and removing the key stay with the person.
use super::{in_window, window_for};
use crate::{
    commit_keys::CommitKeys,
    control::protocol::{
        Call, ErrorCode, Response,
        signing::{Reply, SigningOp},
    },
};
use gpui::App;

pub(super) fn serve(call: Call<SigningOp>, cx: &mut App) -> Response {
    let Call { caller, op } = call;
    match op {
        SigningOp::Open => in_window(&caller, cx, |_, _, cx| {
            let view = cx.entity().downgrade();
            crate::settings_window::open_vault(view, None, cx);
            Response::done("Opening Vault in Settings.")
        }),
        SigningOp::Status => {
            if let Err(response) = window_for(&caller, cx) {
                return response;
            }
            if !CommitKeys::managed(cx) {
                return Response::error(
                    ErrorCode::Unsupported,
                    "Another Sheprd on this computer manages the signing key",
                );
            }
            Response::Signing {
                reply: Reply {
                    public: CommitKeys::public(cx),
                    computers: CommitKeys::computers(cx),
                },
            }
        }
    }
}
