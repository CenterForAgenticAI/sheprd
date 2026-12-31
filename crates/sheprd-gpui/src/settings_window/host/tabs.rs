//! The strip of tabs above Settings, one for each place, once there is a host
//! to pick. Tabs that do not fit are listed under a button at the end.
// i18n: migrated
use super::{Place, place_name};
use crate::{
    config::{Theme, corners},
    direction::Logical,
    dropdown::Choice,
    i18n::fl,
    settings_window::{SettingsWindow, inputs::DropdownField, ui},
};
use gpui::{prelude::*, *};
use sheprd_client::RemoteHost;

const HEIGHT: f32 = 34.;
const PADDING: f32 = 10.;
const TAB_PADDING: f32 = 12.;
const TAB_MAX: f32 = 200.;
const MARK: f32 = 13.;
const MARK_GAP: f32 = 7.;
const TEXT: f32 = 12.;
/// What the button after the tabs needs besides its text.
const MORE_EXTRA: f32 = 2. * PADDING + 8. + 12.;

/// Which tabs show, in order, and which are listed under the button. The
/// `selected` one always shows, in the last visible spot if it is further on.
fn fit(widths: &[f32], selected: usize, room: f32, more: f32) -> (Vec<usize>, Vec<usize>) {
    let all = 0..widths.len();
    if widths.iter().sum::<f32>() <= room {
        return (all.collect(), Vec::new());
    }
    let mut left = room - more - widths.get(selected).copied().unwrap_or_default();
    let mut shown = Vec::new();
    for (index, width) in widths.iter().enumerate() {
        if index == selected {
            continue;
        }
        left -= width;
        if left < 0. {
            break;
        }
        shown.push(index);
    }
    if selected < widths.len() {
        shown.push(selected);
        shown.sort_unstable();
    }
    let rest = all.filter(|index| !shown.contains(index)).collect();
    (shown, rest)
}

fn text_width(text: SharedString, mut font: Font, window: &Window) -> f32 {
    // As wide as when selected, so picking a tab never moves the others.
    font.weight = FontWeight::SEMIBOLD;
    let run = TextRun {
        len: text.len(),
        font,
        color: black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window
        .text_system()
        .shape_line(text, px(TEXT), &[run], None);
    f32::from(line.width).ceil()
}

/// A computer for this one, whether it is connected for a host.
fn mark(place: &Place, connected: bool, theme: &Theme) -> Div {
    let mark = div()
        .flex_none()
        .size(px(MARK))
        .flex()
        .items_center()
        .justify_center();
    match place {
        Place::Here => mark.child(
            svg()
                .path("icons/computer.svg")
                .size(px(MARK))
                .text_color(rgb(theme.subtext())),
        ),
        Place::Host(_) => mark.child(div().size(px(7.)).rounded_full().bg(rgb(if connected {
            theme.ink(theme.palette[2])
        } else {
            theme.muted
        }))),
    }
}

/// How a listed host is reached, and whether it is not connected now.
fn detail(place: &Place, connected: bool) -> Option<SharedString> {
    let Place::Host(host) = place else {
        return None;
    };
    let via = match host.host {
        RemoteHost::Ssh(_) => "SSH", // i18n: data
        RemoteHost::Wsl(_) => "WSL", // i18n: data
    };
    Some(if connected {
        via.into()
    } else {
        fl!("settings-place-offline", via = via).into()
    })
}

impl SettingsWindow {
    /// The places the tabs offer, each with whether it is connected.
    fn places_now(&self, cx: &App) -> Vec<(Place, bool)> {
        let source = self.source.upgrade();
        self.places(cx)
            .into_iter()
            .map(|place| {
                let connected = match &place {
                    Place::Here => true,
                    Place::Host(host) => source.as_ref().is_some_and(|source| {
                        let source = source.read(cx);
                        source
                            .endpoints
                            .iter()
                            .enumerate()
                            .any(|(index, endpoint)| {
                                endpoint.connection.target.remote_host().as_ref()
                                    == Some(&host.host)
                                    && source.endpoint_online(index)
                            })
                    }),
                };
                (place, connected)
            })
            .collect()
    }

    /// Redraws the tabs when the main window's hosts changed.
    pub(in crate::settings_window) fn sync_places(&mut self, cx: &mut Context<Self>) {
        let places = self.places_now(cx);
        if self.places_seen != places {
            self.places_seen = places;
            cx.notify();
        }
    }

    /// Lists the places without a tab, keeping them: hosts can come and go
    /// before one is picked.
    pub(super) fn open_places(
        &mut self,
        places: Vec<(Place, bool)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let choices = places
            .iter()
            .map(|(place, connected)| Choice {
                label: place_name(place),
                detail: detail(place, *connected),
            })
            .collect();
        self.places_listed = places.into_iter().map(|(place, _)| place).collect();
        self.open_dropdown_choices(DropdownField::Place, choices, window, cx);
    }

    /// Goes to the place the open list has at `index`.
    pub(in crate::settings_window) fn pick_place(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let listed = std::mem::take(&mut self.places_listed);
        self.go_to_place(listed.into_iter().nth(index), window, cx);
    }

    fn go_to_place(&mut self, place: Option<Place>, window: &mut Window, cx: &mut Context<Self>) {
        self.dropdown = None;
        window.focus(&self.focus, cx);
        if let Some(place) = place {
            self.request_place(place, self.section, true, window, cx);
        }
        cx.notify();
    }

    /// Closes the list once nothing is left to list: its button is gone, and
    /// it would show again with the next one.
    fn close_places(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .dropdown
            .as_ref()
            .is_some_and(|open| open.field == DropdownField::Place)
        {
            self.places_listed.clear();
            self.close_dropdown(window, cx);
        }
    }

    pub(in crate::settings_window) fn place_tabs(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        const FIELD: DropdownField = DropdownField::Place;
        let places = self.places_now(cx);
        if places.len() < 2 {
            self.close_places(window, cx);
            return None;
        }
        // One just picked is marked at once, while the last one still saves.
        let target = self
            .next
            .as_ref()
            .map_or_else(|| self.place(), |next| next.place.clone());
        let selected = places
            .iter()
            .position(|(place, _)| place.same(&target))
            .unwrap_or(0);
        let font = self.ui_font().font();
        let widths: Vec<f32> = places
            .iter()
            .map(|(place, _)| {
                let text = text_width(place_name(place), font.clone(), window);
                (text + 2. * TAB_PADDING + MARK + MARK_GAP).min(TAB_MAX)
            })
            .collect();
        let more = |count: usize| SharedString::from(fl!("settings-place-more", count = count));
        let more_width = text_width(more(places.len()), font, window) + MORE_EXTRA;
        let room = self.viewport_width - 2. * PADDING;
        let (shown, rest) = fit(&widths, selected, room, more_width);
        if rest.is_empty() {
            self.close_places(window, cx);
        }
        let enabled = !self.quitting && (self.closing.is_none() || self.next.is_some());
        let theme = &self.theme;
        let tabs = shown.into_iter().filter_map(|index| {
            let (place, connected) = places.get(index)?;
            let active = index == selected;
            let place = place.clone();
            Some(
                div()
                    .id(("settings-place-tab", index))
                    .debug_selector(move || format!("settings-place-tab-{index}"))
                    .role(Role::Tab)
                    .aria_label(place_name(&place))
                    .aria_selected(active)
                    .flex_none()
                    .w(px(widths.get(index).copied()?))
                    .h_full()
                    .px(px(TAB_PADDING))
                    .row()
                    .items_center()
                    .gap(px(MARK_GAP))
                    .border_b_2()
                    .border_color(if active {
                        rgb(theme.primary()).into()
                    } else {
                        transparent_black()
                    })
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .text_color(rgb(if active {
                        theme.foreground
                    } else {
                        theme.subtext()
                    }))
                    .child(mark(&place, *connected, theme))
                    .child(div().min_w_0().truncate().child(place_name(&place)))
                    .when(enabled, |tab| {
                        tab.cursor_pointer()
                            .rounded_t(px(corners::SMALL))
                            .hover(|tab| tab.bg(rgb(theme.active)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.go_to_place(Some(place.clone()), window, cx)
                            }))
                    }),
            )
        });
        let tabs: Vec<_> = tabs.collect();
        let hidden: Vec<(Place, bool)> = rest
            .iter()
            .filter_map(|index| places.get(*index).cloned())
            .collect();
        let button = (!hidden.is_empty()).then(|| {
            let view = cx.entity().downgrade();
            let (opener, picker, dismisser) = (view.clone(), view.clone(), view);
            let label = more(hidden.len());
            ui::dropdown(
                theme,
                FIELD.selector(),
                label.clone(),
                false,
                enabled,
                self.dropdown.as_ref().filter(|open| open.field == FIELD),
                move |window, cx| {
                    let hidden = hidden.clone();
                    let _ = opener.update(cx, |this, cx| this.open_places(hidden, window, cx));
                },
                move |index, window, cx| {
                    let _ = picker.update(cx, |this, cx| this.pick_place(index, window, cx));
                },
                move |window, cx| {
                    let _ = dismisser.update(cx, |this, cx| this.close_dropdown(window, cx));
                },
            )
            .min_w_0()
            .border_0()
            .bg(transparent_black())
            .text_color(rgb(theme.subtext()))
            .hover(|button| button.bg(rgb(theme.active)))
            .role(Role::Button)
            .aria_label(label)
        });
        Some(
            div()
                .debug_selector(|| "settings-place-tabs".into())
                .flex_none()
                .h(px(HEIGHT))
                .px(px(PADDING))
                .row()
                .items_center()
                .bg(rgb(theme.surface))
                .border_b_1()
                .border_color(rgb(theme.active))
                .child(
                    div()
                        .id("settings-places")
                        .role(Role::TabList)
                        .aria_label(fl!("settings-place-label"))
                        .h_full()
                        .row()
                        .children(tabs),
                )
                .children(button),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::fit;

    #[test]
    fn tabs_that_do_not_fit_are_listed_but_never_the_selected_one() {
        let widths = [100., 80., 80., 80.];
        assert_eq!(fit(&widths, 0, 340., 60.), (vec![0, 1, 2, 3], vec![]));
        assert_eq!(fit(&widths, 0, 330., 60.), (vec![0, 1, 2], vec![3]));
        assert_eq!(fit(&widths, 3, 330., 60.), (vec![0, 1, 3], vec![2]));
        assert_eq!(fit(&widths, 2, 50., 60.), (vec![2], vec![0, 1, 3]));
    }
}
