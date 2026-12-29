//! The Devices overview, which shows every device this window connects to, how many agents work on
//! each, the agent activity of the last two hours, and each machine's CPU,
//! memory, home disk and uptime. It lives on the Usage section's Machines
//! page. A window without the activity bar has no sections, so there it opens
//! as a tab, as `sheprd devices` does everywhere.
//!
//! Everything it shows is already in the window: the endpoints' snapshots,
//! the system load samples, and the activity history the tick keeps. Drawing
//! reads that prepared state only.
// i18n: migrated

mod chart;
pub(crate) mod fleet;
pub(crate) mod history;
#[cfg(feature = "diagram")]
pub(crate) mod map;
mod model;
pub(crate) mod network;
mod route;
mod table;
mod view;

#[cfg(test)]
mod tests;

pub(crate) use chart::{padded, sparkline};
pub(crate) use model::{Device, Link, Tally, online_tally};
pub(crate) use route::Route;
pub(crate) use view::{Look, Parts};

use crate::i18n::fl;
use crate::{
    SheprdWindow,
    browser::{Location, Store, TabId},
    capacity::{self, View},
    search_input::{self, SearchInput},
    sidebar::ActivityPanel,
    window::Flash,
};
use gpui::{prelude::*, *};
use std::collections::HashMap;

/// Where an overview shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    Tab(TabId),
    /// The Usage section's Machines page.
    Usage,
}

/// One open overview's own state.
pub(crate) struct Page {
    pub(crate) focus: FocusHandle,
    pub(crate) search: Entity<SearchInput>,
    pub(crate) scroll: ScrollHandle,
    /// Whether "View all devices" opened a lane per device.
    pub(crate) lanes: bool,
    /// The devices whose rows are open on their agents, by endpoint id.
    pub(crate) expanded: std::collections::HashSet<String>,
    /// The devices whose history shows as full charts, by endpoint id.
    pub(crate) charted: std::collections::HashSet<String>,
    /// Whether the devices show as a map rather than a table.
    pub(crate) map_shown: bool,
    #[cfg(feature = "diagram")]
    pub(crate) map: map::Map,
    /// Active section (Overview / Network / Pairing) and topology selections.
    pub(crate) network: network::State,
    _changed: Subscription,
}

/// The search field over the sidebar's Devices layout.
pub(crate) struct TreeSearch {
    pub(crate) input: Entity<SearchInput>,
    _changed: Subscription,
}

/// The overview's state in a window: the activity history, kept whether or
/// not a tab shows it so a newly opened one has a past, each tab's page, and
/// the Devices layout's search while that layout is in use.
#[derive(Default)]
pub(crate) struct Overview {
    pub(crate) history: history::History,
    pub(crate) pages: HashMap<TabId, Page>,
    /// The Machines page's, kept while another section or page shows.
    pub(crate) usage: Option<Page>,
    /// What the devices' own services recorded, for the Machines page.
    pub(crate) fleet: fleet::Fleet,
    pub(crate) tree_search: Option<TreeSearch>,
}

impl Overview {
    pub(crate) fn page(&self, place: Place) -> Option<&Page> {
        match place {
            Place::Tab(id) => self.pages.get(&id),
            Place::Usage => self.usage.as_ref(),
        }
    }

    pub(crate) fn page_mut(&mut self, place: Place) -> Option<&mut Page> {
        match place {
            Place::Tab(id) => self.pages.get_mut(&id),
            Place::Usage => self.usage.as_mut(),
        }
    }
}

impl SheprdWindow {
    /// Shows the Devices overview on the Usage section's Machines page, or,
    /// without the activity bar, in a tab of the focused workspace, bringing
    /// back the one already open there.
    pub(crate) fn open_devices_overview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_devices_section(None, window, cx);
    }

    /// Shows the Devices overview on its Network topology.
    pub(crate) fn open_devices_network(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_devices_section(Some(network::Section::Network), window, cx);
    }

    fn open_devices_section(
        &mut self,
        section: Option<network::Section>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.activity_bar_leads() {
            self.dismiss_menu(window, cx);
            self.show_activity_panel(ActivityPanel::Usage, window, cx);
            self.set_machines_view(
                View {
                    page: capacity::Page::Machines,
                    ..self.machines.view
                },
                cx,
            );
            if let (Some(section), Some(page)) = (section, self.devices_overview.usage.as_mut()) {
                page.network.section = section;
            }
            cx.notify();
            return;
        }
        let Some((scope, workspace)) = self.browser_key() else {
            self.show_flash(Flash::warning(fl!("devices-overview-no-workspace")), cx);
            return;
        };
        let existing = cx.try_global::<Store>().and_then(|store| {
            store
                .in_workspace(&scope, &workspace)
                .find(|tab| matches!(tab.location, Some(Location::Devices)))
                .map(|tab| tab.id)
        });
        let opened = existing.or_else(|| {
            Store::update(cx, |store| {
                store.open(scope, &workspace, Some(Location::Devices), None)
            })
        });
        let Some(id) = opened else {
            self.show_flash(Flash::warning(fl!("devices-overview-too-many-tabs")), cx);
            return;
        };
        self.dismiss_menu(window, cx);
        self.ensure_overview_page(id, cx);
        if let (Some(section), Some(page)) = (section, self.devices_overview.pages.get_mut(&id)) {
            page.network.section = section;
        }
        self.show_browser_tab(id, window, cx);
        if let Some(page) = self.devices_overview.pages.get(&id) {
            window.focus(&page.focus, cx);
        }
        cx.notify();
    }

    fn device_search(
        &self,
        font: crate::config::FontConfig,
        // Formatted again when the language changes.
        placeholder: impl Fn() -> String + 'static,
        cx: &mut Context<Self>,
    ) -> (Entity<SearchInput>, Subscription) {
        let theme = self.theme.clone();
        let search = cx.new(|cx| {
            let mut input = SearchInput::new(cx);
            input.set_placeholder_with(placeholder, cx);
            input.set_appearance(font, theme, cx);
            input
        });
        let changed = cx.subscribe(&search, |_, _, _: &search_input::Changed, cx| cx.notify());
        (search, changed)
    }

    fn ensure_overview_page(&mut self, id: TabId, cx: &mut Context<Self>) {
        if !self.devices_overview.pages.contains_key(&id) {
            let page = self.new_overview_page(cx);
            self.devices_overview.pages.insert(id, page);
        }
    }

    /// Gives the Machines page its overview once it shows.
    pub(crate) fn ensure_usage_devices(&mut self, cx: &mut Context<Self>) {
        if self.usage_devices_shown() && self.devices_overview.usage.is_none() {
            self.devices_overview.usage = Some(self.new_overview_page(cx));
            cx.notify();
        }
    }

    /// Whether the Usage section shows its Machines page.
    pub(crate) fn usage_devices_shown(&self) -> bool {
        self.activity_section() == Some(ActivityPanel::Usage)
            && self.machines.view.page == capacity::Page::Machines
    }

    /// Shows the terminals again before a click on the Machines page opens
    /// one there, with Back returning to it. A tab already sits among them.
    pub(crate) fn leave_devices_section(
        &mut self,
        place: Place,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if place == Place::Usage {
            self.show_activity_panel(ActivityPanel::Workspaces, window, cx);
            self.activity.return_to = Some(ActivityPanel::Usage);
        }
    }

    fn new_overview_page(&mut self, cx: &mut Context<Self>) -> Page {
        let (search, changed) = self.device_search(
            self.config.ui.clone(),
            || fl!("devices-overview-search"),
            cx,
        );
        Page {
            focus: cx.focus_handle(),
            search,
            scroll: ScrollHandle::new(),
            lanes: false,
            expanded: Default::default(),
            charted: Default::default(),
            map_shown: false,
            #[cfg(feature = "diagram")]
            map: Default::default(),
            network: network::State::default(),
            _changed: changed,
        }
    }

    /// Runs every window tick: records what each device shows for the
    /// activity history, gives restored overview tabs of the focused
    /// workspace a page, and drops the pages of closed tabs.
    pub(crate) fn poll_devices_overview(&mut self, cx: &mut Context<Self>) {
        let now = std::time::Instant::now();
        let wall = std::time::SystemTime::now();
        // Counted straight from each host's sessions: this runs every tick, open
        // overview or not, and needs none of a row's display data.
        let selected = self.selected_endpoint;
        let counts = self
            .endpoints
            .iter()
            .enumerate()
            .filter_map(|(index, endpoint)| {
                let live = if index == selected {
                    &self.live
                } else {
                    &endpoint.live
                };
                let tally = online_tally(endpoint, live, &self.sessions(index))?;
                Some((index, tally.counts()))
            })
            .collect::<Vec<_>>();
        let endpoints = &self.endpoints;
        let counts = counts
            .into_iter()
            .map(|(index, counts)| (endpoints[index].id.as_str(), counts));
        self.devices_overview.history.observe(now, wall, counts);
        self.sync_tree_search(cx);
        self.ensure_usage_devices(cx);
        if self.usage_devices_shown() {
            self.read_fleet_metrics(self.machines.view.shown(), false, cx);
        }
        self.sync_overview_appearance(cx);
        let Some(store) = cx.try_global::<Store>() else {
            self.devices_overview.pages.clear();
            return;
        };
        self.devices_overview
            .pages
            .retain(|id, _| store.get(*id).is_some());
        let Some((scope, workspace)) = self.browser_key() else {
            return;
        };
        let missing: Vec<TabId> = store
            .in_workspace(&scope, &workspace)
            .filter(|tab| {
                matches!(tab.location, Some(Location::Devices))
                    && !self.devices_overview.pages.contains_key(&tab.id)
            })
            .map(|tab| tab.id)
            .collect();
        for id in missing {
            self.ensure_overview_page(id, cx);
        }
    }

    /// Search fields follow a theme or font change.
    fn sync_overview_appearance(&self, cx: &mut Context<Self>) {
        let overview = &self.devices_overview;
        for page in overview.pages.values().chain(&overview.usage) {
            let (font, theme) = (self.config.ui.clone(), self.theme.clone());
            page.search.update(cx, |input, cx| {
                input.set_appearance(font, theme, cx);
            });
        }
    }

    /// Gives the Devices layout its search field while it is in use, in the
    /// sidebar's face, and drops it, with what it held, otherwise.
    fn sync_tree_search(&mut self, cx: &mut Context<Self>) {
        if self.config.layout.mode != crate::config::LayoutMode::Devices {
            self.devices_overview.tree_search = None;
            return;
        }
        let font = self.config.sidebar.clone();
        match &self.devices_overview.tree_search {
            Some(search) => {
                let theme = self.theme.clone();
                search.input.update(cx, |input, cx| {
                    input.set_appearance(font, theme, cx);
                });
            }
            None => {
                let (input, changed) =
                    self.device_search(font, || fl!("devices-overview-tree-search"), cx);
                // The sidebar's heading frames it.
                input.update(cx, |input, cx| input.set_frameless(cx));
                self.devices_overview.tree_search = Some(TreeSearch {
                    input,
                    _changed: changed,
                });
                cx.notify();
            }
        }
    }

    /// Whether an overview is on show or in a tab, so every host's load is sampled.
    pub(crate) fn devices_overview_open(&self) -> bool {
        !self.devices_overview.pages.is_empty() || self.usage_devices_shown()
    }

    /// Every device the window knows, in sidebar order, read from the live
    /// state each draws from.
    pub(crate) fn overview_devices(&self) -> Vec<Device> {
        self.endpoints
            .iter()
            .enumerate()
            .map(|(index, endpoint)| {
                let live = if index == self.selected_endpoint {
                    &self.live
                } else {
                    &endpoint.live
                };
                Device::with_online(
                    index,
                    endpoint,
                    live,
                    &self.shown_sessions(index),
                    self.endpoint_online(index),
                )
            })
            .collect()
    }
}
