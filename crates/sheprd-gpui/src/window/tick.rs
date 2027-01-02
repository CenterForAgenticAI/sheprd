//! The window's periodic poll tick, folding worker, daemon, and background
//! results into [`SheprdWindow`] state.

use super::SheprdWindow;
use crate::{sidebar, state::LiveState};
use gpui::{Context, Window};

impl SheprdWindow {
    pub(super) fn tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.updater.set_channel(self.config.updates.channel);
        self.updater
            .set_auto_update(self.config.updates.auto_update);
        if self.updater.poll() {
            match self.updater.commit_restart() {
                Ok(true) => {
                    crate::machine::request_quit(cx);
                    return;
                }
                Ok(false) => {}
                // i18n: data
                Err(error) => eprintln!("App update restart failed: {error}"),
            }
            if self.update_window.is_open() {
                self.refresh_changelog(cx);
            }
            cx.notify();
        }
        crate::remote::Supervisor::follow_updater(&mut self.updater, cx);
        if self
            .avatars
            .as_mut()
            .is_some_and(|avatars| avatars.poll(std::time::Instant::now()))
        {
            cx.notify();
        }
        if self.project_activity.take_changed() {
            cx.notify();
        }
        if let Some(expiry) = self.chat_button_expiry.get()
            && crate::palette::unix_now() >= expiry
        {
            self.chat_button_expiry.set(None);
            cx.notify();
        }
        if let Some(chrome) = self.sidebar_preferences.as_mut().and_then(|p| p.loaded()) {
            self.apply_stored_chrome(chrome);
            cx.notify();
        }
        let old_pane = self
            .live
            .snapshot
            .as_ref()
            .and_then(|s| s.focused_pane_id.clone());
        let focused_tab = |live: &LiveState| {
            live.snapshot
                .as_ref()
                .map(|s| (s.focused_workspace_id.clone(), s.focused_tab_id.clone()))
        };
        let old_tab = focused_tab(&self.live);
        self.poll_endpoints(cx);
        self.refresh_pane_menu_neighbors(cx);
        let own = window.window_handle().window_id();
        self.follow_focus(own, std::time::Instant::now(), cx);
        if self
            .icon_font_notice
            .observe(self.config.icon_font_missing, self.live.surface.as_deref())
        {
            cx.notify();
        }
        // A config reload rebuilds the GUI config card; a language switch,
        // which only redraws the windows, writes it again here.
        let config = &self.config;
        if self.gui_config_diagnostic.relocale(|| config.diagnostic()) {
            cx.notify();
        }
        self.post_system_notifications(window, cx);
        self.ring_bell(window);
        self.poll_integrations(cx);
        self.poll_links(window, cx);
        if self.settings.task.is_none() {
            let mut reload = false;
            for endpoint in &self.endpoints {
                reload |= endpoint.connection.take_settings_reload();
            }
            if reload {
                self.load_shared_settings(cx);
            }
        }
        // Switching Herdr tabs, from a shortcut, an agent, or the sidebar,
        // moves the group holding the window's connection to the new tab, or
        // brings the terminal back from behind a page. Arriving in another
        // workspace does the same for that workspace's group, so its tab is
        // the one just navigated to.
        if let (Some((old_workspace, old_tab)), Some((workspace, Some(tab)))) =
            (old_tab, focused_tab(&self.live))
            && (old_workspace != workspace || old_tab.as_ref() != Some(&tab))
        {
            self.terminal_focus_moved(&tab, old_workspace != workspace, cx);
        }
        // After the focus check: a swap replaces `live` with another
        // connection's, which is not a move of this one's focus.
        if self.poll_group_terminals() {
            self.redraw_terminal(cx);
        }
        self.reconcile_group_terminals(cx);
        // After polling: a connection that just got its first snapshot, or a
        // reconnect, is told the theme without waiting for it to change.
        self.sync_host_theme();
        self.save_group_layouts(cx);
        self.poll_browser(window, cx);
        self.poll_remote_browser(window, cx);
        self.poll_remote_work(window, cx);
        self.poll_chats(window, cx);
        self.apply_pending_drafts(std::time::Instant::now(), window, cx);
        self.poll_auto_rename_spaces(cx);
        // The welcome tour comes before the other one-time offers, which
        // wait while it shows.
        self.tick_tour(window, cx);
        self.offer_app_rename(window, cx);
        self.offer_browser_skill(window, cx);
        self.tick_suggestions(cx);
        self.poll_sessions(cx);
        self.flush_scrollbar(cx);
        self.flush_split(cx);
        self.poll_find(window, cx);
        self.follow_terminal_note(window, cx);
        self.follow_selection(cx);
        self.poll_copy_mode(window, cx);
        #[cfg(windows)]
        crate::taskbar::button::track(window);
        #[cfg(any(target_os = "macos", target_os = "linux", windows))]
        crate::app_badge::sync(window.window_handle().window_id(), &self.endpoints, cx);
        self.observe_agent_work(window, cx);
        self.cancel_stale_image();
        self.poll_file_transfer(cx);
        self.poll_host_drops(cx);
        self.update_workspace_dialog(window, cx);
        self.poll_teleport(window, cx);
        self.poll_carry(window, cx);
        crate::link::follow::poll(self, window, cx);
        #[cfg(windows)]
        crate::jump_list::JumpList::observe(window.window_handle().window_id(), self, cx);
        #[cfg(windows)]
        crate::taskbar::button::set_progress(
            window.window_handle().window_id(),
            crate::taskbar::button::Bar::from_progress(self.taskbar_progress()),
        );
        self.poll_fan_out(window, cx);
        self.poll_dispatch(window, cx);
        self.poll_device_setup(window, cx);
        self.poll_worktree_script(window, cx);
        #[cfg(feature = "cloud")]
        {
            self.poll_cloud_setup(std::time::Instant::now(), cx);
            self.poll_cloud_setup_tab(cx);
        }
        self.poll_editor_open(cx);
        self.poll_editor_returns(window, cx);
        self.poll_worktree_source(cx);
        self.poll_kept_worktree(window, cx);
        self.poll_kept_scripts(cx);
        self.poll_hover_menu(std::time::Instant::now(), window, cx);
        if self.tick_flash(std::time::Instant::now()) {
            cx.notify();
        }
        self.poll_tab_rename(window, cx);
        self.poll_pane_rename(window, cx);
        self.poll_pane_processes(cx);
        if old_pane
            != self
                .live
                .snapshot
                .as_ref()
                .and_then(|s| s.focused_pane_id.clone())
        {
            self.discard_composition(cx);
        }
        self.poll_github(window, cx);
        if self.apply_reported_pull_requests(cx) {
            cx.notify();
        }
        if self.poll_gitlab_avatars() {
            cx.notify();
        }
        let closed_pr_inputs = self.closed_project_pr_inputs(cx);
        if self.update_workspace_pr_with_closed(&closed_pr_inputs)
            | self.sync_closed_project_prs(cx)
        {
            cx.notify();
        }
        self.publish_remote_pull_requests(cx);
        self.publish_remote_browser_tabs(cx);
        self.publish_remote_machines(cx);
        self.publish_github_account(cx);
        self.sync_remote_hosts(window, cx);
        self.reach_device_tags(cx);
        self.report_agent_focus(window, cx);
        if self.update_git() | self.update_rail_merge(cx) | self.update_rail_reviewers(cx) {
            cx.notify();
        }
        self.update_merged_cleanup(window, cx);
        self.follow_removed_front(cx);
        self.update_auto_pull(cx);
        self.poll_cli_updater(cx);
        if self.follow_changes_panel(cx) {
            cx.notify();
        }
        if self.update_usage(cx) {
            cx.notify();
        }
        self.publish_remote_usage(cx);
        if self.activity_section() == Some(sidebar::ActivityPanel::Usage) {
            self.poll_machines(false);
            if self.usage_activity_shown() {
                self.poll_usage_activity(cx);
            }
            // Every page's Share on X shares the You span, so it is read
            // whichever page shows.
            self.poll_usage_you(cx);
        }
        self.poll_devices_overview(cx);
        self.poll_demo_journal(cx);
        self.poll_core_terminals(window, cx);
        self.poll_finish_alerts(cx);
        self.poll_overview(cx);
        self.poll_inbox_shortcut(cx);
        self.poll_security(cx);
        self.poll_traces(cx);
        self.poll_pods(cx);
        self.poll_memory(cx);
        self.poll_library(cx);
        self.poll_automations(cx);
        self.poll_remote_updates(window, cx);
        self.poll_system_load(cx);
        self.poll_mods(window, cx);
        let network_quality = crate::network_quality::poll(self.config.show_network_quality, cx);
        if network_quality != self.network_quality_seen {
            self.network_quality_seen = network_quality;
            cx.notify();
        }
        self.update_checkpoints(cx);
        self.update_port_forwards(cx);
        if self.update_listening_ports() {
            cx.notify();
        }
        if self.update_local_ports() {
            cx.notify();
        }
        #[cfg(feature = "azure")]
        self.update_cloud_activity();
        if self.live.missing_installation
            && self.needs_herdr_install()
            && !self.install_warning_shown
        {
            self.install_warning_shown = true;
            self.show_install_modal(window, cx);
        }
        self.announce_version_mismatch(window, cx);
        self.resize();
        self.refresh_palette(window, cx);
        self.report_focus();
        self.sync_window_title(window);
    }
}
