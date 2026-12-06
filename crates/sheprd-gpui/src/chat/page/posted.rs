//! What a page live in a chat message posts: how tall its content is, which
//! the message fits, and results it sends with `herdr.send`, which go in the
//! chat's message box (`super::super::results`).

use crate::{
    SheprdWindow,
    browser::{ChatPagePost, PostedFrom, TabId},
};
use gpui::{Context, Window};

impl SheprdWindow {
    /// Applies what the chat page `id` posted. Only the local page's own
    /// frames are heard: a web page it embeds, or one it navigated to, is
    /// not.
    pub(crate) fn chat_page_posted(
        &mut self,
        id: TabId,
        body: &str,
        from: PostedFrom,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if from != PostedFrom::Preview {
            tracing::debug!("Ignored a post from a chat page that is not local");
            return;
        }
        let Some(post) = ChatPagePost::parse(body) else {
            return;
        };
        let Some(pane) = self
            .chats
            .panes_mut()
            .find(|pane| pane.pages.iter().any(|page| page.id == id))
        else {
            return;
        };
        match post {
            ChatPagePost::Size(height) => {
                let Some(page) = pane.pages.iter_mut().find(|page| page.id == id) else {
                    return;
                };
                if page.fit(height) {
                    let entry = page.key.entry;
                    pane.remeasure(entry);
                    cx.notify();
                }
            }
            ChatPagePost::Sent(result) => {
                let pane_id = pane.target.pane_id.clone();
                self.add_chat_result(&pane_id, result, window, cx);
            }
        }
    }
}
