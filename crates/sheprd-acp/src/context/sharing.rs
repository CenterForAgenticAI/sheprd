//! What the agent is told while its chat is shared live, so it takes more
//! care with secrets than when only the person reads it. Sheprd's own text,
//! not a template: what it says of guests has to match what the remote
//! control daemon shares (`docs/session-sharing/implementation.md`).

/// What the agent is told when sharing stops, after it heard [`guide`].
pub(super) const ENDED: &str = "This chat is no longer shared: guests stopped seeing it. \
     Messages from before may have been read or copied.\n";

/// What the agent is told while the chat is shared; `tools` says whether
/// guests see its tool calls too.
pub(super) fn guide(tools: bool) -> String {
    let (seen, commands) = if tools {
        (
            "your replies, and your tool calls with their titles and output",
            "- Tool output is shown too: do not run anything that prints one, such as `env` or \
             reading a `.env` or credentials file, and never write one into a command. Check \
             that a value is set without showing it.\n",
        )
    } else {
        ("and your replies, but not your tool calls", "")
    };
    format!(
        "This chat is shared live: guests with its link read the person's messages, {seen}, as \
         they are written. Sheprd does not remove secrets from them. Until a note says sharing \
         ended:\n\
         - Never write a password, API key, token, private key, one-time code, session cookie, \
         or a URL that holds one, whole or in part. Say where it is kept instead.\n\
         {commands}\
         - Never ask the person to send one in the chat, in an answer to a question, or in an \
         attached file. Have them set it outside the chat, or use a `:::secret` block with a \
         `dest:` where their app shows one: what they enter there stays out of the chat.\n\
         - Leave out private details the task does not need, such as personal data, customer \
         data, and internal addresses.\n\
         - If a secret was shown anyway, say so at once without repeating it, and advise the \
         person to stop sharing and replace it.\n"
    )
}
