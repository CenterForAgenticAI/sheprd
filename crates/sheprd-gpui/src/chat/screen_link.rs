//! Links an agent writes in its chat to a screen of its own computer, so the
//! person opens a workspace, worktree, tab, or agent it just made with a
//! click: `sheprd://workspace/WORKSPACE`, `sheprd://changes/WORKSPACE`,
//! `sheprd://chat/PANE`, or `sheprd://term/PANE`, with Herdr's ids. The
//! phone apps read the same links (`ScreenLink`). A link that names no
//! computer opens on the one whose chat shows it; a finder's names the host
//! it is on, `?on=HOST`, as this window lists it ([`crate::finder`]).

use super::{Surface, chats::ChatPane, core_pane};
use crate::{NavigationTarget, OwnedNavigationTarget, SheprdWindow};
use sheprd_chat_protocol::{
    find::{Place, Screen},
    thread::ThreadId,
};
use url::Url;

pub(crate) const SCHEME: &str = "sheprd";

/// Keep the scope and conversation together so a malformed selector
/// cannot silently become an unscoped pane link.
pub(super) struct Link {
    pub(super) target: OwnedNavigationTarget,
    pub(super) host: Option<String>,
    thread: Option<ThreadId>,
}

pub(super) fn parse(destination: &str) -> Option<Link> {
    let url = Url::parse(destination).ok()?;
    if url.scheme() != SCHEME {
        return None;
    }
    let kind = url.host_str()?.to_ascii_lowercase();
    let mut host = None;
    let mut thread = None;
    for (key, value) in url.query_pairs() {
        match key.as_ref() {
            "on" if host.is_none() && !value.is_empty() => host = Some(value.into_owned()),
            "thread" if thread.is_none() && kind == "chat" => thread = Some(value.parse().ok()?),
            "on" | "thread" => return None,
            _ => {}
        }
    }
    if thread.is_some() && host.is_none() {
        return None;
    }
    let mut segments = url.path_segments()?.filter(|segment| !segment.is_empty());
    let id = segments.next()?;
    if segments.next().is_some() {
        return None;
    }
    let id = percent_encoding::percent_decode_str(id)
        .decode_utf8()
        .ok()?
        .into_owned();
    let target = match kind.as_str() {
        "chat" | "term" => NavigationTarget::Pane(id),
        "workspace" | "changes" => NavigationTarget::Workspace(id),
        _ => return None,
    };
    Some(Link {
        target,
        host,
        thread,
    })
}

pub(crate) fn target(destination: &str) -> Option<OwnedNavigationTarget> {
    Some(parse(destination)?.target)
}

pub(crate) fn host(destination: &str) -> Option<String> {
    parse(destination)?.host
}

fn label(text: &str) -> String {
    crate::notifications::safe_text(text, 100)
        .replace(['[', ']', '\\', '`', '<', '>'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

impl SheprdWindow {
    /// The pane as its own host names it. A remote core's window key
    /// already includes the scope, which belongs only in the host field.
    fn chat_address(&self, chat: &ChatPane) -> Option<(usize, String)> {
        let target = &chat.target;
        match &target.surface {
            Surface::Core(terminal) => Some((self.core_host()?, core_pane::key(terminal))),
            Surface::RemoteCore { host, terminal } => {
                let index = self
                    .endpoints
                    .iter()
                    .position(|e| e.id == host.endpoint())?;
                Some((index, core_pane::key(terminal)))
            }
            Surface::Herdr => {
                let index = (0..self.endpoints.len()).find(|&index| {
                    self.chat_route_for(index).as_ref() == Some(&target.route)
                        && self.endpoint_snapshot(index).is_some_and(|snapshot| {
                            snapshot.agents.iter().any(|agent| {
                                agent.pane_id == target.pane_id
                                    && super::endpoint_of(&agent.tokens).as_ref()
                                        == Some(&target.endpoint)
                            })
                        })
                })?;
                Some((index, target.pane_id.clone()))
            }
        }
    }

    pub(crate) fn chat_reference(
        &self,
        chat: &ChatPane,
        cx: &gpui::App,
    ) -> Option<(String, String)> {
        let (index, pane) = self.chat_address(chat)?;
        let host = &self.endpoints[index];
        let transcript = chat.session.transcript();
        let mut url = Place {
            fields: &[],
            screen: Screen::Pane(&pane),
            on: &host.id,
        }
        .link();
        if let Some(thread) = &transcript.thread {
            url.push_str(&format!("&thread={}", thread.id));
        }
        let title = transcript
            .thread
            .as_ref()
            .and_then(|t| t.space_title.as_ref())
            .map(|name| name.title.clone())
            .or_else(|| {
                (index == self.selected_endpoint)
                    .then(|| self.chat_pane_name(chat, cx))
                    .flatten()
            })
            .unwrap_or_else(|| chat.session.agent().to_owned());
        let text = format!(
            "[Sheprd chat · {} · {}]({url})", // i18n: data
            label(&title),
            label(&host.label)
        );
        Some((host.id.clone(), text))
    }

    pub(super) fn scoped_destination(&self, link: Link) -> Option<(String, OwnedNavigationTarget)> {
        // The sender's "local" can be this window's "ssh:studio". A thread
        // identifies the conversation across clients. Take both the host and
        // the pane from its unique loaded match, never from the pasted URL.
        if let Some(id) = link.thread {
            let (index, pane) = self.chat_address(self.chats.by_thread(id)?)?;
            return Some((
                self.endpoints[index].id.clone(),
                NavigationTarget::Pane(pane),
            ));
        }
        Some((link.host?, link.target))
    }

    pub(super) fn open_scoped_link(
        &mut self,
        link: Link,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) {
        let Some((host, target)) = self.scoped_destination(link) else {
            self.show_flash(
                crate::window::Flash::warning(crate::i18n::fl!("finder-link-gone")),
                cx,
            );
            return;
        };
        self.open_place(Some(&host), &target, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copied_links_keep_the_thread_and_cannot_degrade_to_a_pane() {
        let id = ThreadId::random();
        let base = "sheprd://chat/core:t7?on=ssh:studio";
        let link = format!("{base}&thread={id}");
        assert_eq!(host(&link).as_deref(), Some("ssh:studio"));
        assert_eq!(parse(&link).and_then(|link| link.thread), Some(id));
        assert_eq!(
            target(&link),
            Some(NavigationTarget::Pane("core:t7".into()))
        );
        assert!(target(&format!("{link}&thread={id}")).is_none());
        assert!(target(&format!("{base}&thread=invalid")).is_none());
        assert!(target(&format!("sheprd://chat/p?thread={id}")).is_none());
        assert_eq!(label("One]\n[Two"), "One Two");
    }

    #[test]
    fn reads_each_kind() {
        let pane = |id: &str| Some(NavigationTarget::Pane(id.to_owned()));
        let workspace = |id: &str| Some(NavigationTarget::Workspace(id.to_owned()));
        assert_eq!(target("sheprd://chat/wF9:p1"), pane("wF9:p1"));
        assert_eq!(target("sheprd://term/wF9:p2"), pane("wF9:p2"));
        assert_eq!(target("sheprd://workspace/wF9"), workspace("wF9"));
        assert_eq!(target("sheprd://changes/wF9"), workspace("wF9"));
        assert_eq!(target("SHEPRD://Workspace/wF9"), workspace("wF9"));
        assert_eq!(target("sheprd://term/w%201"), pane("w 1"));
    }

    #[test]
    fn refuses_anything_else() {
        for text in [
            "https://x.dev/workspace/wF9",
            "herdr-remote://chat?id=1&pane=p",
            "sheprd://settings/push",
            "sheprd://workspace",
            "sheprd://workspace/",
            "sheprd://workspace/a/b",
            "sheprd://chat/t7?on=",
            "sheprd://chat/t7?on=local&on=ssh:studio",
            "/tmp/workspace/wF9",
        ] {
            assert_eq!(target(text), None, "{text}");
        }
    }

    #[test]
    fn a_finders_link_names_the_host_it_opens_on() {
        use sheprd_chat_protocol::find::{Place, Screen};
        let line = Place {
            fields: &[],
            screen: Screen::Workspace("w 1/2"),
            on: "ssh:me@studio & co",
        }
        .line();
        let link = line.rsplit(' ').next().unwrap_or_default();
        assert_eq!(
            target(link),
            Some(NavigationTarget::Workspace("w 1/2".into()))
        );
        assert_eq!(host(link).as_deref(), Some("ssh:me@studio & co"));
        assert_eq!(host("sheprd://chat/wF9:p1"), None);
        assert_eq!(host("sheprd://chat/wF9:p1?on="), None);
        assert_eq!(host("https://example.org/?on=local"), None);
    }
}
