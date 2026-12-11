//! Controls that carry a value, each sending `{ id, value }` to `update`.

use super::*;
use crate::{
    chat::widgets::{bounded_input, slider_value, snap},
    mods::kit::Field,
    search_input::SearchInput,
};
use sheprd_mods::{Choice, Input, Slider, changed};
use std::{cell::RefCell, rc::Rc};

/// The slider being dragged, by its key.
#[derive(Clone)]
struct Dragged(String);

impl Painter<'_> {
    /// A control under its label, when it has one.
    fn labelled(&self, label: Option<&String>, control: impl IntoElement) -> AnyElement {
        let Some(label) = label else {
            return control.into_any_element();
        };
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .min_w_0()
            .child(
                div()
                    .text_size(px(self.text_size(Size::Small)))
                    .text_color(rgb(self.theme.subtext()))
                    .child(SharedString::from(label.clone())),
            )
            .child(control)
            .into_any_element()
    }

    /// The box fields and selects share.
    fn face(&self) -> Div {
        let theme = self.theme;
        let face = div()
            .flex()
            .items_center()
            .min_w_0()
            .h(px(self.size * 2.2))
            .border_color(line(theme));
        match self.look {
            Look::Quiet => face.border_b_1(),
            Look::Card | Look::Tiles => face
                .px(px(9.))
                .border_1()
                .rounded(px(corners::CONTROL))
                .bg(rgb(theme.background)),
            Look::Instrument => face.px(px(8.)).border_1(),
        }
    }

    pub(in crate::mods::render) fn input(
        &self,
        input: &Input,
        cx: &mut Context<SheprdWindow>,
    ) -> AnyElement {
        let theme = self.theme;
        let origin = self.origin();
        let key = origin.key(&input.id);
        let selector = format!("kit-input-{}", input.id);
        let face = self
            .face()
            .id(SharedString::from(key.clone()))
            .debug_selector(move || selector.clone())
            .w_full()
            .cursor_text()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        let face = match self.view.mods.kit.field(&key) {
            Some(field) => {
                let font = crate::config::FontConfig {
                    size: self.size,
                    ..self.view.config.ui.clone()
                };
                field.entity.update(cx, |entity, cx| {
                    entity.set_appearance(font, theme.clone(), cx);
                });
                if let Some(value) = &input.value
                    && origin.answered(self.view)
                {
                    field.settle(value, cx);
                }
                face.child(div().flex_1().min_w_0().child(field.entity.clone()))
            }
            None => {
                let input = input.clone();
                let value = input.value.as_ref().filter(|value| !value.is_empty());
                let empty = value.is_none();
                let shown = value.unwrap_or(&input.placeholder);
                self.stop(face)
                    .role(Role::TextInput)
                    .aria_label(SharedString::from(
                        input.label.as_ref().unwrap_or(&input.placeholder).clone(),
                    ))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(rgb(if empty { theme.muted } else { theme.foreground }))
                            .child(SharedString::from(shown.clone())),
                    )
                    .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        view.edit_kit_input(&origin, &input, window, cx);
                    }))
            }
        };
        self.labelled(input.label.as_ref(), face)
    }

    pub(in crate::mods::render) fn tabs(
        &self,
        choice: &Choice,
        cx: &mut Context<SheprdWindow>,
    ) -> AnyElement {
        let theme = self.theme;
        let look = self.look;
        let line = line(theme);
        let bar = div().flex().flex_wrap().items_center();
        let bar = match look {
            Look::Quiet => bar.gap(px(16.)).border_b_1().border_color(line),
            Look::Card | Look::Tiles => bar
                .gap(px(2.))
                .p(px(2.))
                .rounded(px(corners::CONTROL))
                .bg(wash(theme, 8)),
            Look::Instrument => bar.border_1().border_color(line),
        };
        let bar = bar.children(choice.options.iter().enumerate().map(|(index, option)| {
            let on = *option == choice.value;
            let origin = self.origin();
            let msg = changed(&choice.id, Data::from(option.as_str()));
            let selector = format!("kit-tab-{}-{index}", choice.id);
            let tab = self
                .stop(div().id(SharedString::from(format!(
                    "{}-{index}",
                    origin.key(&choice.id)
                ))))
                .debug_selector(move || selector.clone())
                .role(Role::Tab)
                .aria_selected(on)
                .cursor_pointer()
                .whitespace_nowrap()
                .text_color(rgb(if on {
                    theme.foreground
                } else {
                    theme.subtext()
                }))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    origin.send(view, msg.clone(), window, cx);
                }))
                .child(SharedString::from(option.clone()));
            match look {
                Look::Quiet => tab
                    .pb(px(6.))
                    .mb(px(-1.))
                    .border_b_2()
                    .border_color(if on { accent(theme) } else { rgba(0) })
                    .when(on, |tab| tab.font_weight(FontWeight::SEMIBOLD)),
                Look::Card | Look::Tiles => tab
                    .px(px(10.))
                    .py(px(3.))
                    .rounded(px(corners::CONTROL - 2.))
                    .when(on, |tab| tab.bg(rgb(theme.background)).shadow_sm()),
                Look::Instrument => tab
                    .px(px(10.))
                    .py(px(3.))
                    .when(index > 0, |tab| tab.border_l_1().border_color(line))
                    .when(on, |tab| tab.bg(rgb(theme.primary_wash()))),
            }
        }));
        // The bar hugs its tabs, except the quiet one, whose line spans.
        let bar = match look {
            Look::Quiet => bar.w_full().into_any_element(),
            _ => div().flex().child(bar).into_any_element(),
        };
        self.labelled(choice.label.as_ref(), bar)
    }

    pub(in crate::mods::render) fn select(
        &self,
        choice: &Choice,
        cx: &mut Context<SheprdWindow>,
    ) -> AnyElement {
        let theme = self.theme;
        let key = self.origin().key(&choice.id);
        let open = self.view.mods.kit.open.as_ref() == Some(&key);
        let selector = format!("kit-select-{}", choice.id);
        let toggled = key.clone();
        let button = self
            .stop(self.face().id(SharedString::from(key.clone())))
            .debug_selector(move || selector.clone())
            .role(Role::ComboBox)
            .aria_expanded(open)
            .aria_label(SharedString::from(
                choice.label.as_ref().unwrap_or(&choice.value).clone(),
            ))
            .gap(px(6.))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                view.mods.kit.open = (!open).then(|| toggled.clone());
                cx.notify();
            }))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(SharedString::from(choice.value.clone())),
            )
            .child(
                svg()
                    .path("icons/chevron-down.svg")
                    .flex_none()
                    .size(px(11.))
                    .text_color(rgb(theme.muted)),
            );
        let list = open.then(|| self.options(choice, &key, cx));
        let control = div().flex().child(div().child(button).children(list));
        self.labelled(choice.label.as_ref(), control)
    }

    /// The open select's options, over everything else.
    fn options(
        &self,
        choice: &Choice,
        key: &str,
        cx: &mut Context<SheprdWindow>,
    ) -> impl IntoElement + use<> {
        let theme = self.theme;
        let active = theme.active;
        let rows = choice.options.iter().enumerate().map(|(index, option)| {
            let on = *option == choice.value;
            let origin = self.origin();
            let msg = changed(&choice.id, Data::from(option.as_str()));
            let selector = format!("kit-option-{}-{index}", choice.id);
            div()
                .id(SharedString::from(format!("{key}-{index}")))
                .debug_selector(move || selector.clone())
                .role(Role::ListBoxOption)
                .aria_selected(on)
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .px(px(8.))
                .py(px(4.))
                .rounded(self.radius(corners::SMALL))
                .cursor_pointer()
                .whitespace_nowrap()
                .hover(move |row| row.bg(rgb(active)))
                .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    view.mods.kit.open = None;
                    origin.send(view, msg.clone(), window, cx);
                    cx.notify();
                }))
                .child(SharedString::from(option.clone()))
                .when(on, |row| {
                    row.child(
                        svg()
                            .path("icons/check.svg")
                            .flex_none()
                            .size(px(11.))
                            .text_color(accent(theme)),
                    )
                })
        });
        let list = div()
            .id(SharedString::from(format!("{key}-list")))
            .occlude()
            .p(px(4.))
            .rounded(self.radius(corners::CONTROL))
            .border_1()
            .border_color(line(theme))
            .bg(rgb(theme.surface))
            .text_color(rgb(theme.foreground))
            .text_size(px(self.size))
            .shadow_md()
            .children(rows)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(cx.listener(|view, _, _, cx| {
                view.mods.kit.open = None;
                cx.notify();
            }));
        deferred(anchored().snap_to_window_with_margin(px(8.)).child(list)).with_priority(1)
    }

    pub(in crate::mods::render) fn slider(
        &self,
        slider: &Slider,
        cx: &mut Context<SheprdWindow>,
    ) -> AnyElement {
        let theme = self.theme;
        let Slider {
            min,
            max,
            step,
            value,
            ..
        } = *slider;
        let origin = self.origin();
        let key = origin.key(&slider.id);
        let id = slider.id.clone();
        let share = ((value - min) / (max - min)).clamp(0., 1.) as f32;
        let dragged = key.clone();
        let selector = format!("kit-slider-{}", slider.id);
        let track = div()
            .id(SharedString::from(format!("{key}-track")))
            .debug_selector(move || selector.clone())
            .role(Role::Slider)
            .aria_label(SharedString::from(
                slider.label.as_ref().unwrap_or(&slider.id).clone(),
            ))
            .flex_1()
            .min_w(px(60.))
            .h(px(20.))
            .flex()
            .items_center()
            .cursor_pointer()
            .child(
                div()
                    .w_full()
                    .h(px(6.))
                    .rounded(self.radius(3.))
                    .bg(wash(theme, 9))
                    .child(
                        div()
                            .h_full()
                            .w(relative(share))
                            .rounded(self.radius(3.))
                            .bg(accent(theme)),
                    ),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_drag(Dragged(key.clone()), |_, _, _, cx| cx.new(|_| Empty))
            .on_drag_move({
                let (origin, id) = (origin.clone(), id.clone());
                cx.listener(move |view, event: &DragMoveEvent<Dragged>, window, cx| {
                    if event.drag(cx).0 != dragged {
                        return;
                    }
                    let width = f32::from(event.bounds.size.width).max(1.);
                    let along = event.event.position.x - event.bounds.left();
                    let next = slider_value(f64::from(f32::from(along) / width), min, max, step);
                    if next != value {
                        origin.send(view, changed(&id, Data::Number(next)), window, cx);
                    }
                })
            });
        let stepper = |name: &'static str, glyph: &'static str, delta: f64| {
            let (origin, id) = (origin.clone(), id.clone());
            let next = snap(value + delta, min, max, step);
            let selector = format!("kit-slider-{id}-{name}");
            self.stop(div().id(SharedString::from(format!("{key}-{name}"))))
                .debug_selector(move || selector.clone())
                .role(Role::Button)
                .aria_label(glyph)
                .flex_none()
                .px(px(6.))
                .rounded(self.radius(corners::SMALL))
                .text_color(rgb(theme.subtext()))
                .cursor_pointer()
                .hover(|button| button.bg(rgb(theme.active)))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    if next != value {
                        origin.send(view, changed(&id, Data::Number(next)), window, cx);
                    }
                }))
                .child(glyph)
        };
        let control = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .w_full()
            .child(stepper("less", "−", -step))
            .child(track)
            .child(stepper("more", "+", step))
            .child(
                div()
                    .flex_none()
                    .min_w(px(self.size * 2.4))
                    .text_right()
                    .child(value.to_string()),
            );
        self.labelled(slider.label.as_ref(), control)
    }
}

impl SheprdWindow {
    /// Turns a drawn field into one that is typed in, at its first click.
    fn edit_kit_input(
        &mut self,
        origin: &Origin,
        input: &Input,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = origin.key(&input.id);
        let entity = cx.new(|cx| {
            let mut entity = SearchInput::new(cx);
            entity.set_frameless(cx);
            entity.set_placeholder(&input.placeholder, cx);
            entity.set_text_quiet(input.value.as_deref().unwrap_or_default(), cx);
            entity.set_appearance(self.config.ui.clone(), self.theme.clone(), cx);
            entity
        });
        let heard = Rc::new(RefCell::new(entity.read(cx).text().to_owned()));
        // Compares the text rather than listening for `Changed`: an input
        // method can commit the characters it already shows, which changes
        // no text but is when the component should hear of them.
        let typed = cx.observe_in(&entity, window, {
            let (origin, id, heard) = (origin.clone(), input.id.clone(), heard.clone());
            move |view, entity, window, cx| {
                let field = entity.read(cx);
                if field.is_composing() || field.text() == *heard.borrow() {
                    return;
                }
                let value = bounded_input(field.text());
                if value != field.text() {
                    entity.update(cx, |entity, cx| entity.set_text_quiet(&value, cx));
                }
                if value == *heard.borrow() {
                    return;
                }
                value.clone_into(&mut heard.borrow_mut());
                origin.send(view, changed(&id, Data::String(value)), window, cx);
            }
        });
        let focus = entity.read(cx).focus.clone();
        let field = Field {
            entity,
            pane: origin.pane.clone(),
            heard,
            _typed: typed,
        };
        self.mods.kit.keep(key, field);
        window.focus(&focus, cx);
        cx.notify();
    }
}
