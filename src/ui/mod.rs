//! The whole interface: setup checklist, service dashboard, speed readout and log viewer.

mod components;
mod dashboard;
mod setup;

use rune::{Color, Cx, El, col, el, row, text};

use crate::state::{Service, State};
use crate::theme::{H1, MONO_SMALL, SMALL, TINY, Theme};

use components::*;

#[cfg(target_os = "macos")]
const TITLEBAR_BAND: f32 = 28.0;
#[cfg(not(target_os = "macos"))]
const TITLEBAR_BAND: f32 = 0.0;

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = s.theme_override.unwrap_or_else(|| cx.system_dark());
    let t = Theme::current(dark);
    let content = if s.installed {
        dashboard::main_content(s, t)
    } else {
        setup::setup_content(s, t)
    };
    col()
        .key("window")
        .w_full()
        .h_full()
        .fill(t.bg)
        .child(titlebar_band(t))
        .child(header(s, t, dark))
        .child(content)
}

fn titlebar_band(t: Theme) -> El {
    el().w_full().h(TITLEBAR_BAND).fill(t.bg).window_drag()
}

// ---------------------------------------------------------------------------
// Header

fn status_pill(s: &State, t: Theme) -> (&'static str, Color) {
    if !s.installed {
        return match &s.service {
            Service::Failed(_) => ("Ошибка", t.danger),
            Service::Stopped if s.deps_installed => ("Приостановлено", t.warn),
            Service::Stopped => ("Не установлено", t.text_secondary),
            _ if s.setup_active => ("Установка…", t.accent),
            Service::Unknown => ("Подготовка…", t.accent),
            _ => ("Ожидание", t.text_secondary),
        };
    }
    match &s.service {
        Service::Running { .. } => ("Работает", t.good),
        Service::Starting { .. } => ("Запуск…", t.warn),
        Service::Stopping => ("Остановка…", t.warn),
        Service::Stopped => ("Остановлен", t.text_secondary),
        Service::Failed(_) => ("Ошибка", t.danger),
        Service::Unknown => ("Проверка…", t.accent),
    }
}

fn header(s: &State, t: Theme, dark: bool) -> El {
    let (label, color) = status_pill(s, t);
    row()
        .w_full()
        .px(24.0)
        .pt(6.0)
        .pb(14.0)
        .gap(14.0)
        .center_y()
        .child(logo(t))
        .child(
            col()
                .gap(1.0)
                .grow(1.0)
                .min_w(0.0)
                .shrink()
                .child(
                    row()
                        .gap(8.0)
                        .center_y()
                        .child(text("Neutrino").font(H1).color(t.text))
                        .child(
                            text(format!("v{}", env!("CARGO_PKG_VERSION")))
                                .font(TINY)
                                .color(t.text_muted)
                                .px(6.0)
                                .py(2.0)
                                .radius(6.0)
                                .fill(t.control_track),
                        ),
                )
                .child(
                    text("Локальный сервер Neutrino-2 · Fermion Research")
                        .font(SMALL)
                        .color(t.text_secondary)
                        .truncate(),
                ),
        )
        .child(pill(t, label, color))
        .child(theme_button(t, dark))
}

// ---------------------------------------------------------------------------
// Shared chrome

pub(super) fn toast_el(s: &State, t: Theme) -> Option<El> {
    let message = s.toast.as_ref()?;
    Some(
        row()
            .w_full()
            .justify_center()
            .child(
                row()
                    .key("toast")
                    .px(14.0)
                    .py(8.0)
                    .radius(999.0)
                    .gap(8.0)
                    .center_y()
                    .w_fit()
                    .fill(t.good.alpha(0.16))
                    .border(1.0, t.good.alpha(0.35))
                    .border_layout()
                    .child(el().size(6.0, 6.0).radius(3.0).fill(t.good))
                    .child(text(message.clone()).font(SMALL).color(t.text)),
            ),
    )
}

pub(super) fn footer(s: &State, t: Theme) -> El {
    row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            text("Данные приложения:".to_string())
                .font(TINY)
                .color(t.text_muted),
        )
        .child(
            text(s.paths.root.display().to_string())
                .font(MONO_SMALL)
                .color(t.text_muted)
                .truncate_middle()
                .shrink()
                .grow(1.0),
        )
        .child(
            text(format!("v{}", env!("CARGO_PKG_VERSION")))
                .font(TINY)
                .color(t.text_muted),
        )
}
