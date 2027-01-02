# Rewind a stopped chat

To keep the source running, [edit the prompt in a new chat](rich-chat.md#edit-and-rewind-a-prompt).

Run these commands in the original chat folder on its host. Quit the source
chat cleanly first. Keep other agents, editors and build jobs from writing
to the checkout during file restore.

1. Run `sheprd checkpoint list --json`. Find the selected turn's
   `turn.chat` and `turn.entry`. These are the thread and prompt entry
   arguments below. An older endpoint ID without a kept thread won't work.
2. Run `sheprd-acp rewind THREAD PROMPT_ENTRY` to preview the conversation
   **before** that prompt. Add `--edit-prompt` to include the selected text
   as an unsent draft. Reattach any files yourself. Add `--files` to preview
   the affected paths and backup ID. For the full patch, run `sheprd checkpoint diff AFTER BEFORE`
   using the row's `id` and `turn.before`.
3. Repeat the chosen command with `--apply`. Review the quoted messages and
   file list in a private terminal. Type the displayed confirmation. With
   `--files`, this is when the files change.
4. Run the printed `sheprd-acp --continuation ID AGENT` command once in
   the same folder. It opens a fresh chat with the original provider.
   Your next message sends the quoted context. No prompt, tool call,
   approval or external action is replayed. External effects remain.

## What is kept

The original thread and provider session stay intact. Reconstruction uses
visible local prompts and replies. It omits tool data, private notes,
thoughts and attachment metadata. Text you pasted may still be sensitive.
Preview shows control characters escaped. The private launch file stays
in Sheprd's thread directory until consumed. It contains the quote and any
requested draft.

The source writer lock excludes live chats and concurrent resumes. Pending
moves, uncertain or queued work, missing prompts, earlier trimmed history,
and guest prompts are reasons to stop. A plain rewind also refuses multiple
provider segments or an excerpt too large to quote. With `--edit-prompt`,
Sheprd uses the provider at that prompt and marks shortened history. If the
provider fails to start after consuming the launch, prepare another
conversation-only rewind.

## File recovery

File rewind supports local Git checkout roots on macOS and Linux. It requires
an unambiguous adjacent checkpoint pair for the prompt, the same branch and
HEAD, no staged changes, and working files matching the after checkpoint.
If later work changed the files, use conversation-only rewind or review
Worktree history separately. Checkpoints include non-ignored untracked files.

The matching after checkpoint serves as the current-state backup. Rewind
rechecks both commit IDs and working files under Sheprd's checkout write
claim, then uses a temporary index to restore the earlier tree. HEAD and
the real index stay in place. External writers can bypass the claim.
A filesystem failure can leave partial changes. Inspect the checkout before
retrying. To recover the saved files, run `sheprd checkpoint restore AFTER`
and review the desktop confirmation before normal checkpoint retention
expires the backup. File recovery does not change either chat.
