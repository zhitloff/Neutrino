//! Reusable interface elements: buttons, pills, cards, switches and chips.

use rune::tok::motion;
use rune::{
    Color, El, LineCap, Shadow, Shape, TextStyle, Tx, canvas, el, row, text,
};

use crate::state::State;
use crate::theme::{SMALL, TINY, Theme};

const CARD_CELL: TextStyle = TextStyle::new(17.0, 680.0).tracking(-0.1);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ButtonKind {
    Primary,
    Secondary,
    Ghost,
    Danger,
    Subtle,
}

pub(super) fn button<S: 'static>(
    t: Theme,
    kind: ButtonKind,
    label: impl Into<String>,
    enabled: bool,
    on_press: impl Fn(&mut S) + 'static,
) -> El {
    button_tx(t, kind, label, enabled, move |s: &mut S, _tx: &mut Tx| on_press(s))
}

pub(super) fn button_tx<S: 'static>(
    t: Theme,
    kind: ButtonKind,
    label: impl Into<String>,
    enabled: bool,
    on_press: impl Fn(&mut S, &mut Tx) + 'static,
) -> El {
    let el = button_element(t, kind, label.into(), enabled);
    if enabled { el.on_press(on_press) } else { el }
}

pub(super) fn button_element(t: Theme, kind: ButtonKind, label: String, enabled: bool) -> El {
    let (bg, fg, border) = if !enabled {
        (t.control_track, t.text_secondary, None)
    } else {
        match kind {
            ButtonKind::Primary => (t.accent, t.on_accent, None),
            ButtonKind::Secondary => (t.card, t.text, Some(t.card_border_strong)),
            ButtonKind::Ghost => (Color::TRANSPARENT, t.text_secondary, None),
            ButtonKind::Danger => (t.danger.alpha(0.14), t.danger, Some(t.danger.alpha(0.32))),
            ButtonKind::Subtle => (t.control_track, t.text, None),
        }
    };
    let hover = match kind {
        ButtonKind::Primary => t.accent_hover,
        ButtonKind::Danger => t.danger.alpha(0.22),
        ButtonKind::Secondary => t.hover,
        _ => t.hover,
    };
    let press = match kind {
        ButtonKind::Primary => t.accent_press,
        _ => t.press,
    };
    let mut element = el()
        .px(14.0)
        .py(7.0)
        .min_h(34.0)
        .radius(9.0)
        .center()
        .focusable(enabled)
        .role("button")
        .label(label.clone())
        .disabled(!enabled)
        .fill(bg)
        .hover_fill(hover)
        .press_fill(press)
        .child(text(label).font(SMALL).color(fg));
    if let Some(border) = border {
        element = element.border(1.0, border).border_layout();
    }
    if let Some(shadow) = (enabled && kind == ButtonKind::Primary).then_some(t.accent.alpha(0.28)) {
        element = element.box_shadow(Shadow {
            x: 0.0,
            y: 2.0,
            blur: 14.0,
            spread: 0.0,
            color: shadow,
            inset: false,
        });
    }
    if enabled { element } else { element.opacity(0.55) }
}

pub(super) fn pill(_t: Theme, label: &str, color: Color) -> El {
    row()
        .px(10.0)
        .py(4.0)
        .radius(999.0)
        .gap(6.0)
        .center_y()
        .w_fit()
        .h_fit()
        .fill(color.alpha(0.14))
        .border(1.0, color.alpha(0.30))
        .border_layout()
        .child(el().size(6.0, 6.0).radius(3.0).fill(color))
        .child(text(label.to_string()).font(TINY).color(color))
}

pub(super) fn card(t: Theme) -> El {
    rune::col()
        .w_full()
        .gap(14.0)
        .padding(18.0)
        .radius(14.0)
        .fill(t.card)
        .border(1.0, t.card_border)
        .border_layout()
}

pub(super) fn spinner(color: Color, size: f32, angle: f32) -> El {
    let shape = Shape::new()
        .view_box(20.0, 20.0)
        .stroke_svg("M10 2.2 A7.8 7.8 0 1 1 2.2 10", 2.4, LineCap::Round, color);
    canvas(shape).size(size, size).rotate(angle)
}

pub(super) fn callout(t: Theme, color: Color, message: &str) -> El {
    row()
        .w_full()
        .gap(10.0)
        .padding(11.0)
        .radius(10.0)
        .items_start()
        .fill(color.alpha(0.12))
        .border(1.0, color.alpha(0.28))
        .border_layout()
        .child(el().size(7.0, 7.0).radius(3.5).fill(color).mt(5.0))
        .child(
            text(message.to_string())
                .font(SMALL)
                .color(t.text)
                .wrap()
                .grow(1.0)
                .shrink(),
        )
}

pub(super) fn switch<S: 'static>(
    t: Theme,
    key: &str,
    label: &str,
    value: bool,
    enabled: bool,
    on_press: impl Fn(&mut S) + 'static,
) -> El {
    let knob = el()
        .key(format!("{key}-knob"))
        .size(16.0, 16.0)
        .radius(8.0)
        .fill(t.knob)
        .absolute(if value { 18.0 } else { 2.0 }, 2.0)
        .motion(motion::SNAPPY);
    let mut toggle = el()
        .key(key.to_string())
        .size(36.0, 20.0)
        .radius(10.0)
        .focusable(enabled)
        .role("switch")
        .label(label.to_string())
        .checked(value)
        .disabled(!enabled)
        .fill(if value { t.accent } else { t.control_off })
        .child(knob);
    if enabled {
        toggle = toggle.on_press(on_press);
    } else {
        toggle = toggle.opacity(0.45);
    }
    toggle
}

pub(super) fn chip<S: 'static>(
    t: Theme,
    label: &str,
    active: bool,
    enabled: bool,
    on_press: impl Fn(&mut S) + 'static,
) -> El {
    let mut e = el()
        .px(10.0)
        .py(5.0)
        .radius(7.0)
        .center()
        .focusable(enabled)
        .role("radio")
        .label(label.to_string())
        .checked(active)
        .disabled(!enabled)
        .fill(if active { t.accent } else { Color::TRANSPARENT })
        .hover_fill(if active { t.accent_hover } else { t.hover })
        .press_fill(if active { t.accent_press } else { t.press })
        .child(
            text(label.to_string())
                .font(TINY)
                .color(if active { t.on_accent } else { t.text_secondary }),
        );
    if enabled {
        e = e.on_press(on_press);
    } else {
        e = e.opacity(0.5);
    }
    e
}

pub(super) fn segmented(t: Theme, children: impl IntoIterator<Item = El>) -> El {
    row()
        .w_fit()
        .gap(2.0)
        .padding(3.0)
        .radius(9.0)
        .fill(t.control_track)
        .children(children)
}

pub(super) fn stat_tile(t: Theme, label: &str, value: &str, hint: &str) -> El {
    rune::col()
        .grow(1.0)
        .min_w(0.0)
        .shrink()
        .gap(2.0)
        .padding(12.0)
        .radius(11.0)
        .fill(t.card)
        .border(1.0, t.card_border)
        .border_layout()
        .child(
            text(label.to_string())
                .font(TINY)
                .color(t.text_secondary),
        )
        .child(
            text(value.to_string())
                .font(CARD_CELL)
                .color(t.text)
                .truncate(),
        )
        .child(
            text(hint.to_string())
                .font(TINY)
                .color(t.text_muted)
                .truncate(),
        )
}

pub(super) fn theme_button(t: Theme, dark: bool) -> El {
    el()
        .key("theme-toggle")
        .px(10.0)
        .py(6.0)
        .radius(8.0)
        .center()
        .focusable(true)
        .role("button")
        .label("Переключить тему")
        .fill(t.control_track)
        .hover_fill(t.hover)
        .press_fill(t.press)
        .on_press(move |s: &mut State| s.theme_override = Some(!dark))
        .child(
            text(if dark { "Светлая" } else { "Тёмная" }.to_string())
                .font(TINY)
                .color(t.text_secondary),
        )
}

pub(super) fn logo(t: Theme) -> El {
    el()
        .size(42.0, 42.0)
        .radius(12.0)
        .center()
        .linear_gradient(2.2, [(0.0, t.accent_hover), (1.0, t.accent_alt)])
        .box_shadow(Shadow {
            x: 0.0,
            y: 4.0,
            blur: 18.0,
            spread: 0.0,
            color: t.accent.alpha(if t.dark { 0.45 } else { 0.28 }),
            inset: false,
        })
        .child(
            text("N".to_string())
                .font(TextStyle::new(22.0, 750.0))
                .color(t.on_accent),
        )
}
