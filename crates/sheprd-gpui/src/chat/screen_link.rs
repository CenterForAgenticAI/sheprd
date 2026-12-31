//! Links an agent writes in its chat to a screen of its own computer, so the
//! person opens a workspace, worktree, tab, or agent it just made with a
//! click: `sheprd://workspace/WORKSPACE`, `sheprd://changes/WORKSPACE`,
//! `sheprd://chat/PANE`, or `sheprd://term/PANE`, with Herdr's ids. The
//! phone apps read the same links (`ScreenLink`). A link that names no
//! computer opens on the one whose chat shows it; a finder's names the host
//! it is on, `?on=HOST`, as this window lists it ([`crate::finder`]).

use super::{Surface, chats::ChatPane, core_pane};
use crate::{NavigationTarget, OwnedNavigationTarget, SheprdWindow};
use sheprd_chat_protocol::{find::chat_link, thread::ThreadId};
use url::Url;

pub(crate) const SCHEME: &str = "sheprd";

/// Keep the scope and conversation together so a malformed selector
/// cannot silently become an unscoped pane link.
pub(super) enum Link {
    Screen {
        target: OwnedNavigationTarget,
        host: Option<String>,
    },
    Thread {
        host: String,
        id: ThreadId,
    },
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
            "thread" if thread.is_none() && kind == "chat-thread" => {
                thread = Some(value.parse().ok()?)
            }
            "on" | "thread" => return None,
            _ => {}
        }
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
        "chat-thread" => {
            return Some(Link::Thread {
                host: host?,
                id: thread?,
            });
        }
        "chat" | "term" => NavigationTarget::Pane(id),
        "workspace" | "changes" => NavigationTarget::Workspace(id),
        _ => return None,
    };
    Some(Link::Screen { target, host })
}

#[cfg(test)]
pub(crate) fn target(destination: &str) -> Option<OwnedNavigationTarget> {
    match parse(destination)? {
        Link::Screen { target, .. } => Some(target),
        Link::Thread { .. } => None,
    }
}

pub(crate) fn host(destination: &str) -> Option<String> {
    match parse(destination)? {
        Link::Screen { host, .. } => host,
        Link::Thread { host, .. } => Some(host),
    }
}

impl SheprdWindow {
    /// A focused core shell must not expose a chat behind it.
    pub(crate) fn focused_link_pane(
        &self,
        window: &gpui::Window,
        cx: &gpui::App,
    ) -> Option<String> {
        self.focused_core_key(window, cx)
            .or_else(|| self.live.snapshot.as_ref()?.focused_pane_id.clone())
    }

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
                let mut hosts = (0..self.endpoints.len()).filter(|&index| {
                    self.herdr_link_endpoint(index, &target.pane_id).as_ref()
                        == Some(&target.endpoint)
                        && self.chat_route_for(index).as_ref() == Some(&target.route)
                });
                let index = hosts.next()?;
                if hosts.next().is_some() {
                    return None;
                }
                Some((index, target.pane_id.clone()))
            }
        }
    }

    fn herdr_link_endpoint(
        &self,
        index: usize,
        pane: &str,
    ) -> Option<sheprd_chat_protocol::EndpointId> {
        let mut agents = self
            .endpoint_snapshot(index)?
            .agents
            .iter()
            .filter(|agent| agent.pane_id == pane);
        let agent = agents.next()?;
        if agents.next().is_some() {
            return None;
        }
        super::endpoint_of(&agent.tokens)
    }

    /// Herdr pane keys can repeat even on two sessions of the same SSH route.
    /// Core keys already carry the host scope.
    pub(crate) fn chat_for_link(&self, key: &str, index: usize) -> Option<&ChatPane> {
        if core_pane::parse_key(key).is_some() {
            return self.chats.unique_link_chat(|chat| {
                let target = &chat.target;
                target.surface != Surface::Herdr && target.pane_id == key
            });
        }
        let endpoint = self.herdr_link_endpoint(index, key)?;
        let route = self.chat_route_for(index)?;
        self.chats.unique_link_chat(|chat| {
            let target = &chat.target;
            target.surface == Surface::Herdr
                && target.pane_id == key
                && target.endpoint == endpoint
                && target.route == route
        })
    }

    pub(crate) fn chat_reference(&self, chat: &ChatPane) -> Option<(String, String)> {
        let thread = chat
            .session
            .transcript()
            .thread
            .as_ref()
            .map(|thread| thread.id);
        // A cached or pending snapshot cannot establish a legacy threadless chat.
        if chat.target.existing.is_some()
            || !chat.session.synced()
            || (thread.is_none() && !chat.session.live())
        {
            return None;
        }
        let (index, pane) = self.chat_address(chat)?;
        let host = self.endpoints.get(index).filter(|host| host.enabled)?;
        let url = chat_link(&pane, &host.id, thread);
        // Display titles may contain verbatim user prompts.
        Some((host.id.clone(), format!("[Sheprd chat]({url})"))) // i18n: data
    }

    pub(super) fn scoped_destination(&self, link: Link) -> Option<(String, OwnedNavigationTarget)> {
        // The sender's "local" can be this window's "ssh:studio". A thread
        // identifies the conversation across clients. Take both the host and
        // the pane from its unique loaded match, never from the pasted URL.
        match link {
            Link::Thread { id, .. } => {
                let (index, pane) = self.chat_address(self.chats.by_thread(id)?)?;
                Some((
                    self.endpoints[index].id.clone(),
                    NavigationTarget::Pane(pane),
                ))
            }
            Link::Screen { host, target } => Some((host?, target)),
        }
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
        let base = "sheprd://chat-thread/core:t7?on=ssh:studio";
        let link = chat_link("core:t7", "ssh:studio", Some(id));
        assert_eq!(link, format!("{base}&thread={id}"));
        assert_eq!(host(&link).as_deref(), Some("ssh:studio"));
        assert!(matches!(parse(&link), Some(Link::Thread {id: found, ..}) if found == id));
        assert!(target(&link).is_none());
        assert!(parse(base).is_none());
        assert!(parse(&format!("{link}&thread={id}")).is_none());
        assert!(parse(&format!("{base}&thread=invalid")).is_none());
        assert!(parse(&format!("sheprd://chat-thread/p?thread={id}")).is_none());
        assert!(parse(&format!("sheprd://chat/p?on=local&thread={id}")).is_none());
        assert_eq!(
            chat_link("core:t7", "local", None),
            "sheprd://chat/core:t7?on=local"
        );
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
