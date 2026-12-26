//! The whole interface: setup checklist, service dashboard, speed readout and log viewer.

use rune::tok::motion;
use rune::{
    Color, Cx, El, LineCap, ScrollSpec, Shadow, Shape, TextStyle, Tx, canvas, col, el, row, text,
    text_input,
};

use crate::config::{Ctx, Effort};
use crate::protocol::{Stage, StageStatus, clip_line, format_bytes, format_gb, format_rate};
use crate::state::{Service, State};
use crate::theme::{
    BODY, H1, H2, HERO, MONO, MONO_SMALL, SMALL, SPEED, TINY, Theme,
};

#[cfg(target_os = "macos")]
const TITLEBAR_BAND: f32 = 28.0;
#[cfg(not(target_os = "macos"))]
const TITLEBAR_BAND: f32 = 0.0;

const CARD_CELL: TextStyle = TextStyle::new(17.0, 680.0).tracking(-0.1);

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = s.theme_override.unwrap_or_else(|| cx.system_dark());
    let t = Theme::current(dark);
    let content = if s.installed {
        main_content(s, t)
    } else {
        setup_content(s, t)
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
// Shared components

#[derive(Clone, Copy, PartialEq, Eq)]
enum ButtonKind {
    Primary,
    Secondary,
    Ghost,
    Danger,
    Subtle,
}

fn button<S: 'static>(
    t: Theme,
    kind: ButtonKind,
    label: impl Into<String>,
    enabled: bool,
    on_press: impl Fn(&mut S) + 'static,
) -> El {
    let el = button_element(t, kind, label.into(), enabled);
    if enabled { el.on_press(on_press) } else { el }
}

fn button_tx<S: 'static>(
    t: Theme,
    kind: ButtonKind,
    label: impl Into<String>,
    enabled: bool,
    on_press: impl Fn(&mut S, &mut Tx) + 'static,
) -> El {
    let el = button_element(t, kind, label.into(), enabled);
    if enabled { el.on_press(on_press) } else { el }
}

fn button_element(t: Theme, kind: ButtonKind, label: String, enabled: bool) -> El {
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

fn pill(_t: Theme, label: &str, color: Color) -> El {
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

fn card(t: Theme) -> El {
    col()
        .w_full()
        .gap(14.0)
        .padding(18.0)
        .radius(14.0)
        .fill(t.card)
        .border(1.0, t.card_border)
        .border_layout()
}

fn spinner(color: Color, size: f32, angle: f32) -> El {
    let shape = Shape::new()
        .view_box(20.0, 20.0)
        .stroke_svg("M10 2.2 A7.8 7.8 0 1 1 2.2 10", 2.4, LineCap::Round, color);
    canvas(shape).size(size, size).rotate(angle)
}

fn callout(t: Theme, color: Color, message: &str) -> El {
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

fn switch<S: 'static>(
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

fn chip<S: 'static>(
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

fn segmented(t: Theme, children: impl IntoIterator<Item = El>) -> El {
    row()
        .w_fit()
        .gap(2.0)
        .padding(3.0)
        .radius(9.0)
        .fill(t.control_track)
        .children(children)
}

fn stat_tile(t: Theme, label: &str, value: &str, hint: &str) -> El {
    col()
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

fn theme_button(t: Theme, dark: bool) -> El {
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

fn logo(t: Theme) -> El {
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
// Main dashboard

fn main_content(s: &State, t: Theme) -> El {
    let mut content = col()
        .key("content")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .scroll(ScrollSpec::default())
        .px(24.0)
        .pb(22.0)
        .gap(14.0)
        .child(hero(s, t))
        .child(
            row()
                .w_full()
                .gap(14.0)
                .items_start()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .shrink()
                        .child(speed_card(s, t)),
                )
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .shrink()
                        .child(settings_card(s, t)),
                ),
        )
        .child(logs_card(s, t));
    if let Some(toast) = toast_el(s, t) {
        content = content.child(toast);
    }
    content.child(footer(s, t))
}

fn hero(s: &State, t: Theme) -> El {
    let (badge, tint, title, subtitle) = match &s.service {
        Service::Running { .. } => (
            "Работает",
            t.good,
            "Сервер Neutrino-2 работает",
            "Модель загружена и отвечает на запросы по локальному адресу.",
        ),
        Service::Starting {
            downloading: false,
        } => (
            "Запуск",
            t.warn,
            "Запускаем сервер…",
            "Загружаем модель в память — обычно это занимает несколько секунд.",
        ),
        Service::Starting {
            downloading: true,
        } => (
            "Загрузка",
            t.accent,
            "Догружаем веса модели…",
            "Недостающие файлы скачиваются с Hugging Face; после загрузки нажмите «Запустить сервис».",
        ),
        Service::Stopping => (
            "Остановка",
            t.warn,
            "Останавливаем сервер…",
            "Завершаем процесс fermion и освобождаем память.",
        ),
        Service::Stopped => (
            "Остановлен",
            t.text_secondary,
            "Сервер остановлен",
            "Нажмите «Запустить сервис» — Neutrino-2 загрузится в память и станет доступна через OpenAI-совместимый API.",
        ),
        Service::Failed(_) => (
            "Ошибка",
            t.danger,
            "Сервер недоступен",
            "Проверьте сообщение об ошибке и попробуйте запустить сервер снова.",
        ),
        Service::Unknown => (
            "Проверка",
            t.accent,
            "Проверяем окружение…",
            "Ищем установленные компоненты и запущенный сервер.",
        ),
    };

    let mut body = col()
        .w_full()
        .gap(14.0)
        .child(
            row()
                .key("hero-top")
                .w_full()
                .gap(18.0)
                .justify_between()
                .center_y()
                .child(
                    col()
                        .gap(7.0)
                        .grow(1.0)
                        .min_w(0.0)
                        .shrink()
                        .child(pill(t, badge, tint))
                        .child(text(title.to_string()).font(HERO).color(t.text))
                        .child(
                            text(subtitle.to_string())
                                .font(SMALL)
                                .color(t.text_secondary)
                                .wrap(),
                        ),
                )
                .child(hero_actions(s, t)),
        );

    if let Service::Failed(message) = &s.service {
        body = body.child(callout(t, t.danger, message).key("hero-error"));
    } else if s.downloading() && s.installed {
        body = body.child(download_progress(s, t));
    } else if matches!(
        s.service,
        Service::Starting {
            downloading: false
        }
    ) {
        let detail = if s.stages[Stage::Launch.index()].detail.is_empty() {
            "Загрузка модели в память…".to_string()
        } else {
            s.stages[Stage::Launch.index()].detail.clone()
        };
        body = body.child(
            row()
                .key("hero-loading")
                .w_full()
                .gap(10.0)
                .center_y()
                .child(spinner(t.accent, 18.0, s.spinner))
                .child(
                    text(detail)
                        .font(SMALL)
                        .color(t.text_secondary)
                        .truncate()
                        .shrink(),
                ),
        );
    } else if matches!(s.service, Service::Stopping) {
        body = body.child(
            row()
                .key("hero-stopping")
                .w_full()
                .gap(10.0)
                .center_y()
                .child(spinner(t.warn, 18.0, s.spinner))
                .child(
                    text("Завершаем процесс fermion…".to_string())
                        .font(SMALL)
                        .color(t.text_secondary),
                ),
        );
    }

    let active = s.service.is_running();
    body = body
        .child(el().key("hero-separator").w_full().h(1.0).fill(t.separator))
        .child(endpoint_row(s, t, active).key("hero-endpoint"))
        .child(
            row()
                .key("hero-tiles")
                .w_full()
                .gap(10.0)
                .child(stat_tile(
                    t,
                    "IP-адрес",
                    "127.0.0.1",
                    "только этот компьютер",
                ))
                .child(stat_tile(
                    t,
                    "Порт",
                    &s.config.port.to_string(),
                    "API и Studio UI",
                ))
                .child(stat_tile(
                    t,
                    "Модель",
                    "neutrino-2",
                    &format!("контекст {}", s.config.ctx.label()),
                )),
        );

    col()
        .key("hero")
        .w_full()
        .padding(20.0)
        .radius(16.0)
        .fill(tint.alpha(if t.dark { 0.09 } else { 0.06 }))
        .border(1.0, tint.alpha(0.28))
        .border_layout()
        .child(body)
}

fn hero_actions(s: &State, t: Theme) -> El {
    match &s.service {
        Service::Running { .. } => button_tx(
            t,
            ButtonKind::Danger,
            "Остановить сервер",
            true,
            |s: &mut State, tx: &mut Tx| s.request_stop(tx),
        )
        .key("stop-button"),
        Service::Stopped => button_tx(
            t,
            ButtonKind::Primary,
            "Запустить сервис",
            s.installed,
            |s: &mut State, tx: &mut Tx| s.request_start(tx),
        )
        .key("start-button"),
        Service::Failed(_) => button_tx(
            t,
            ButtonKind::Primary,
            "Запустить снова",
            s.installed,
            |s: &mut State, tx: &mut Tx| s.request_start(tx),
        )
        .key("start-button"),
        Service::Starting { .. } => row()
            .gap(8.0)
            .center_y()
            .child(button_element(t, ButtonKind::Primary, "Запуск…".into(), false))
            .child(
                button_tx(
                    t,
                    ButtonKind::Secondary,
                    "Отменить",
                    true,
                    |s: &mut State, tx: &mut Tx| s.request_stop(tx),
                )
                .key("cancel-button"),
            ),
        Service::Stopping => button_element(t, ButtonKind::Primary, "Остановка…".into(), false),
        Service::Unknown => button_element(t, ButtonKind::Primary, "Подождите…".into(), false),
    }
}

fn endpoint_row(s: &State, t: Theme, active: bool) -> El {
    let address = s.config.address();
    row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            col()
                .gap(3.0)
                .grow(1.0)
                .min_w(0.0)
                .shrink()
                .child(
                    text("OpenAI-совместимый API".to_string())
                        .font(TINY)
                        .color(t.text_secondary),
                )
                .child(
                    text(address.clone())
                        .key("address")
                        .font(MONO)
                        .color(if active { t.text } else { t.text_secondary })
                        .truncate_middle(),
                ),
        )
        .child(
            button_tx(
                t,
                ButtonKind::Subtle,
                "Копировать",
                true,
                move |s: &mut State, tx: &mut Tx| {
                    tx.copy(s.config.address());
                    let now = tx.clock();
                    s.show_toast("Адрес скопирован", now, tx);
                },
            )
            .key("copy-button"),
        )
        .child(
            button_tx(
                t,
                ButtonKind::Secondary,
                "Открыть Studio",
                active,
                |s: &mut State, tx: &mut Tx| {
                    let _ = tx.open_url(&s.config.studio_url());
                },
            )
            .key("studio-button"),
        )
}

fn download_progress(s: &State, t: Theme) -> El {
    let frac = s.weights_fraction();
    let fill = if frac >= 0.999 { t.good } else { t.accent };
    let bar = row()
        .w_full()
        .h(8.0)
        .gap(0.0)
        .radius(4.0)
        .fill(t.control_off)
        .child(
            el()
                .grow(frac.max(0.0001))
                .h(8.0)
                .radius(4.0)
                .fill(fill),
        )
        .child(el().grow((1.0 - frac).max(0.0001)).h(8.0));
    let left = match s.model_total {
        Some(total) => format!(
            "{} из {} ГБ",
            format_gb(s.model_bytes.min(total)),
            format_gb(total)
        ),
        None => format_bytes(s.model_bytes),
    };
    let mut right = format!("{:.0}%", frac * 100.0);
    if s.model_speed_bps > 1.0 {
        right.push_str(" · ");
        right.push_str(&format_rate(s.model_speed_bps));
    }
    if let Some(eta) = s.eta_seconds() {
        right.push_str(&format!(" · осталось ~{}", format_eta(eta)));
    }
    col()
        .key("download-progress")
        .w_full()
        .gap(7.0)
        .child(bar)
        .child(
            row()
                .w_full()
                .justify_between()
                .gap(10.0)
                .child(text(left).font(TINY).color(t.text_secondary))
                .child(
                    text(right)
                        .font(TINY)
                        .color(t.text_muted)
                        .shrink()
                        .truncate(),
                ),
        )
}

fn format_eta(seconds: f64) -> String {
    let total = seconds.max(0.0).round() as u64;
    if total >= 60 {
        format!("{}:{:02}", total / 60, total % 60)
    } else {
        format!("{total} с")
    }
}

fn speed_card(s: &State, t: Theme) -> El {
    let running = s.service.is_running();
    let title = row()
        .w_full()
        .justify_between()
        .center_y()
        .child(text("Скорость генерации".to_string()).font(H2).color(t.text))
        .child(
            text(format!("запросов: {}", s.requests))
                .font(TINY)
                .color(t.text_muted),
        );

    let (big, has_speed) = match &s.speed {
        Some(sample) => (format!("{:.1}", sample.tps).replace('.', ","), true),
        None => ("—".to_string(), false),
    };
    let value_row = row()
        .w_full()
        .gap(8.0)
        .items_end()
        .child(
            text(big)
                .key("speed-value")
                .font(SPEED)
                .color(if has_speed { t.text } else { t.text_muted }),
        )
        .child(
            text("ток/с".to_string())
                .font(BODY)
                .color(t.text_secondary)
                .pb(10.0),
        );

    let caption = match &s.speed {
        Some(sample) => {
            let mut line = format!(
                "Последний ответ: {} ток · {} с",
                sample.out_tokens,
                format!("{:.2}", sample.duration_s).replace('.', ",")
            );
            if sample.cached_tokens > 0 {
                line.push_str(&format!(" · из кэша {}", sample.cached_tokens));
            }
            line
        }
        None if running => {
            "Запросов пока не было. Нажмите «Замерить скорость» или обратитесь к API из своего клиента."
                .to_string()
        }
        None => "Запустите сервер, чтобы видеть скорость ответов в токенах в секунду.".to_string(),
    };

    let mut body = col()
        .w_full()
        .gap(14.0)
        .child(title)
        .child(value_row)
        .child(sparkline(s, t))
        .child(
            text(caption)
                .font(SMALL)
                .color(t.text_secondary)
                .wrap(),
        )
        .child(
            row()
                .w_full()
                .gap(10.0)
                .center_y()
                .child(
                    button_tx(
                        t,
                        ButtonKind::Secondary,
                        if s.benchmarking {
                            "Замер…"
                        } else {
                            "Замерить скорость"
                        },
                        running && !s.benchmarking,
                        |s: &mut State, tx: &mut Tx| s.request_benchmark(tx),
                    )
                    .key("benchmark-button"),
                )
                .children(s.benchmarking.then(|| {
                    row()
                        .gap(8.0)
                        .center_y()
                        .child(spinner(t.accent, 16.0, s.spinner))
                        .child(
                            text("Отправляем тестовый запрос…".to_string())
                                .font(TINY)
                                .color(t.text_secondary)
                                .shrink()
                                .truncate(),
                        )
                })),
        );
    if let Some(error) = &s.bench_error {
        body = body.child(
            text(error.clone())
                .font(TINY)
                .color(t.danger)
                .wrap(),
        );
    }
    col()
        .key("speed-card")
        .w_full()
        .child(card(t).child(body))
}

fn sparkline(s: &State, t: Theme) -> El {
    let max = s.history.iter().cloned().fold(12.0_f64, f64::max);
    let mut bars = row().w_full().h(64.0).gap(4.0).items_end();
    let pad = 24usize.saturating_sub(s.history.len());
    for _ in 0..pad {
        bars = bars.child(el().grow(1.0).h(4.0).radius(2.0).fill(t.control_track));
    }
    for (i, tps) in s.history.iter().enumerate() {
        let frac = (tps / max).clamp(0.0, 1.0) as f32;
        let height = 6.0 + frac * 56.0;
        let last = i + 1 == s.history.len();
        bars = bars.child(
            el()
                .grow(1.0)
                .h(height)
                .radius(3.0)
                .fill(if last { t.accent } else { t.accent.alpha(0.55) }),
        );
    }
    bars
}

fn settings_card(s: &State, t: Theme) -> El {
    let locked = s.is_locked();
    let title = col()
        .w_full()
        .gap(3.0)
        .child(text("Параметры запуска".to_string()).font(H2).color(t.text))
        .child(
            text(
                if locked {
                    "Остановите сервер, чтобы изменить параметры."
                } else {
                    "Применяются при следующем запуске и сохраняются автоматически."
                }
                .to_string(),
            )
            .font(TINY)
            .color(t.text_muted)
            .wrap(),
        );

    let ctx_row = col()
        .w_full()
        .gap(5.0)
        .child(text("Контекст".to_string()).font(TINY).color(t.text_secondary))
        .child(segmented(
            t,
            Ctx::ALL.into_iter().map(|ctx| {
                chip(
                    t,
                    ctx.label(),
                    s.config.ctx == ctx,
                    !locked,
                    move |s: &mut State| s.set_ctx(ctx),
                )
            }),
        ));

    let effort_row = col()
        .w_full()
        .gap(5.0)
        .child(
            text("Глубина рассуждений".to_string())
                .font(TINY)
                .color(t.text_secondary),
        )
        .child(segmented(
            t,
            Effort::ALL.into_iter().map(|effort| {
                chip(
                    t,
                    effort.label(),
                    s.config.effort == effort,
                    !locked,
                    move |s: &mut State| s.set_effort(effort),
                )
            }),
        ));

    let port_input = text_input(&s.port_edit, MONO)
        .key("port-input")
        .single_line()
        .label("Порт сервера")
        .w(76.0)
        .h(32.0)
        .px(9.0)
        .py(7.0)
        .radius(8.0)
        .fill(t.bg)
        .border(
            1.0,
            if s.port_invalid {
                t.danger
            } else {
                t.card_border_strong
            },
        )
        .border_layout()
        .color(t.text)
        .caret_color(t.accent)
        .read_only(locked)
        .on_edit(|s: &mut State| &mut s.port_edit)
        .on_input_change(|s: &mut State, _tx| s.commit_port());

    let port_col = col()
        .w_full()
        .gap(5.0)
        .child(
            text("Порт сервера".to_string())
                .font(TINY)
                .color(t.text_secondary),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(port_input.opacity(if locked { 0.65 } else { 1.0 }))
                .child(
                    text(if s.port_invalid {
                        "Число от 1024 до 65535".to_string()
                    } else {
                        "рекомендуется 8008".to_string()
                    })
                    .font(TINY)
                    .color(if s.port_invalid {
                        t.danger
                    } else {
                        t.text_muted
                    }),
                ),
        );

    let spec_row = row()
        .w_full()
        .gap(10.0)
        .justify_between()
        .center_y()
        .child(
            col()
                .gap(2.0)
                .grow(1.0)
                .min_w(0.0)
                .shrink()
                .child(
                    text("Спекулятивное декодирование".to_string())
                        .font(SMALL)
                        .color(t.text)
                        .truncate(),
                )
                .child(
                    text("draft-голова ускоряет ответы".to_string())
                        .font(TINY)
                        .color(t.text_muted)
                        .truncate(),
                ),
        )
        .child(switch(
            t,
            "spec-switch",
            "Спекулятивное декодирование",
            s.config.speculative,
            !locked,
            |s: &mut State| s.toggle_speculative(),
        ));

    col().key("settings-card").w_full().child(
        card(t)
            .child(title)
            .child(ctx_row)
            .child(effort_row)
            .child(el().w_full().h(1.0).fill(t.separator))
            .child(port_col)
            .child(spec_row),
    )
}

fn logs_card(s: &State, t: Theme) -> El {
    let preview = s
        .logs
        .last()
        .map(|line| clip_line(line, 120))
        .unwrap_or_else(|| "Пока пусто".into());
    let head = row()
        .w_full()
        .gap(12.0)
        .justify_between()
        .center_y()
        .child(
            col()
                .gap(2.0)
                .grow(1.0)
                .min_w(0.0)
                .shrink()
                .child(text("Журнал".to_string()).font(H2).color(t.text))
                .child(
                    text(if s.logs_open {
                        "Вывод fermion serve и установки".to_string()
                    } else {
                        preview
                    })
                    .font(TINY)
                    .color(t.text_muted)
                    .truncate_middle(),
                ),
        )
        .child(
            button(
                t,
                ButtonKind::Ghost,
                if s.logs_open { "Скрыть" } else { "Показать" },
                true,
                |s: &mut State| s.logs_open = !s.logs_open,
            )
            .key("logs-toggle"),
        );

    let mut panel = col()
        .key("log-view")
        .w_full()
        .h(190.0)
        .padding(12.0)
        .gap(2.0)
        .radius(10.0)
        .fill(t.bg_deep)
        .border(1.0, t.card_border)
        .border_layout()
        .scroll(ScrollSpec::stick_bottom());
    if s.logs.is_empty() {
        panel = panel.child(
            text("Журнал появится после запуска сервера.".to_string())
                .font(MONO_SMALL)
                .color(t.text_muted),
        );
    } else {
        for line in s.logs.iter().rev().take(220).rev() {
            panel = panel.child(
                text(line.clone())
                    .font(MONO_SMALL)
                    .color(log_color(line, t))
                    .wrap(),
            );
        }
    }

    let mut c = card(t).child(head);
    if s.logs_open {
        c = c.child(panel);
    }
    col().key("logs-card").w_full().child(c)
}

fn log_color(line: &str, t: Theme) -> Color {
    let lower = line.to_ascii_lowercase();
    if lower.contains("ошибка")
        || lower.contains("error")
        || lower.contains("traceback")
        || lower.contains("could not")
    {
        t.danger
    } else if line.contains(" tok/s") {
        t.accent_text
    } else if lower.contains("ready") || lower.contains("openai api") || lower.contains("сервер готов")
    {
        t.good
    } else {
        t.text_secondary
    }
}

fn toast_el(s: &State, t: Theme) -> Option<El> {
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

fn footer(s: &State, t: Theme) -> El {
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

// ---------------------------------------------------------------------------
// First-run setup

fn setup_content(s: &State, t: Theme) -> El {
    let mut stages = col()
        .w_full()
        .padding(6.0)
        .radius(13.0)
        .fill(t.control_track)
        .border(1.0, t.card_border)
        .border_layout();
    for (index, stage) in Stage::ALL
        .into_iter()
        .filter(|stage| *stage != Stage::Launch)
        .enumerate()
    {
        if index > 0 {
            stages = stages.child(el().w_full().h(1.0).fill(t.separator));
        }
        stages = stages.child(stage_row(s, t, stage, index));
    }

    let mut body = col()
        .w_full()
        .gap(16.0)
        .padding(22.0)
        .radius(16.0)
        .fill(t.accent.alpha(if t.dark { 0.08 } else { 0.05 }))
        .border(1.0, t.accent.alpha(0.26))
        .border_layout()
        .child(pill(t, "Первый запуск", t.accent))
        .child(text("Подготовка Neutrino-2".to_string()).font(HERO).color(t.text))
        .child(
            text(
                "Вот что нужно скачать для локальной работы модели: среду Python, пакет fermion-research и веса Neutrino-2. Понадобится около 6 ГБ на диске. Сервер запустится только после нажатия «Запустить сервис»."
                    .to_string(),
            )
            .font(SMALL)
            .color(t.text_secondary)
            .wrap(),
        )
        .child(stages);

    if let Service::Failed(message) = &s.service {
        body = body.child(callout(t, t.danger, message));
    }

    let running = s.setup_active;
    let downloading = matches!(s.service, Service::Starting { downloading: true });
    let (hint, action) = if running && downloading {
        (
            "Загрузку можно приостановить и продолжить позже кнопкой «Скачать».",
            button_tx(
                t,
                ButtonKind::Secondary,
                "Приостановить загрузку",
                true,
                |s: &mut State, tx: &mut Tx| s.request_stop(tx),
            )
            .key("pause-button"),
        )
    } else if running {
        (
            if matches!(s.service, Service::Stopping) {
                "Останавливаем загрузку…"
            } else {
                "Устанавливаем компоненты — это может занять минуту. Не закрывайте приложение."
            },
            button_element(
                t,
                ButtonKind::Primary,
                if matches!(s.service, Service::Stopping) {
                    "Остановка…".into()
                } else {
                    "Установка…".into()
                },
                false,
            ),
        )
    } else if matches!(s.service, Service::Failed(_)) {
        (
            "Загрузка прервалась. Проверьте подключение к интернету и попробуйте ещё раз.",
            button_tx(
                t,
                ButtonKind::Primary,
                "Повторить",
                true,
                |s: &mut State, tx: &mut Tx| s.request_setup(tx),
            )
            .key("setup-button"),
        )
    } else {
        (
            if s.weights_ready && !s.deps_installed {
                "Осталось установить окружение — сервер запустится только по кнопке «Запустить сервис»."
            } else if s.deps_installed {
                "Осталось скачать веса модели — сервер запустится только по кнопке «Запустить сервис»."
            } else {
                "Всё хранится в папке приложения и не меняет системный Python. Сервер запустится только по кнопке «Запустить сервис»."
            },
            button_tx(
                t,
                ButtonKind::Primary,
                "Скачать",
                true,
                |s: &mut State, tx: &mut Tx| s.request_setup(tx),
            )
            .key("setup-button"),
        )
    };

    body = body.child(
        row()
            .w_full()
            .gap(14.0)
            .center_y()
            .justify_between()
            .child(
                text(hint.to_string())
                    .font(TINY)
                    .color(t.text_muted)
                    .wrap()
                    .grow(1.0)
                    .shrink(),
            )
            .child(action),
    );

    let mut scroller = col()
        .key("setup-scroll")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .scroll(ScrollSpec::default())
        .px(24.0)
        .pb(6.0)
        .gap(14.0)
        .child(body);
    if let Some(toast) = toast_el(s, t) {
        scroller = scroller.child(toast);
    }
    col()
        .key("setup-content")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .child(scroller)
        .child(
            col()
                .w_full()
                .px(24.0)
                .pt(6.0)
                .pb(16.0)
                .child(footer(s, t)),
        )
}

fn stage_row(s: &State, t: Theme, stage: Stage, index: usize) -> El {
    let info = &s.stages[index];
    let icon = match info.status {
        StageStatus::Pending => el()
            .size(30.0, 30.0)
            .radius(15.0)
            .center()
            .fill(t.control_off)
            .child(
                text((index + 1).to_string())
                    .font(TINY)
                    .color(t.text_secondary),
            ),
        StageStatus::Running => el()
            .size(30.0, 30.0)
            .center()
            .child(spinner(t.accent, 26.0, s.spinner)),
        StageStatus::Done => el()
            .size(30.0, 30.0)
            .radius(15.0)
            .center()
            .fill(t.good.alpha(0.16))
            .child(
                text("✓".to_string())
                    .font(TextStyle::new(14.0, 700.0))
                    .color(t.good),
            ),
        StageStatus::Failed => el()
            .size(30.0, 30.0)
            .radius(15.0)
            .center()
            .fill(t.danger.alpha(0.16))
            .child(
                text("!".to_string())
                    .font(TextStyle::new(14.0, 750.0))
                    .color(t.danger),
            ),
    };

    let subtitle = if info.status == StageStatus::Done && !info.detail.is_empty() {
        info.detail.clone()
    } else {
        stage.subtitle().to_string()
    };
    let mut text_col = col()
        .grow(1.0)
        .min_w(0.0)
        .shrink()
        .gap(3.0)
        .child(
            text(stage.title().to_string())
                .font(H2)
                .color(if info.status == StageStatus::Pending {
                    t.text_secondary
                } else {
                    t.text
                }),
        )
        .child(
            text(subtitle)
                .font(TINY)
                .color(t.text_muted)
                .wrap(),
        );

    let show_progress = stage == Stage::Weights
        && info.status == StageStatus::Running
        && s.model_total.is_some()
        && s.setup_active;
    if show_progress {
        text_col = text_col.child(download_progress(s, t));
    } else if (matches!(info.status, StageStatus::Running | StageStatus::Failed)
        || (info.status == StageStatus::Pending && !info.detail.is_empty()))
        && !info.detail.is_empty()
    {
        text_col = text_col.child(
            text(clip_line(&info.detail, 150))
                .font(TINY)
                .color(match info.status {
                    StageStatus::Failed => t.danger,
                    StageStatus::Pending => t.warn,
                    _ => t.text_secondary,
                })
                .wrap(),
        );
    }

    let (status_label, status_color) = match info.status {
        StageStatus::Pending => ("Ожидает", t.text_muted),
        StageStatus::Running => ("Выполняется", t.accent_text),
        StageStatus::Done => ("Готово", t.good),
        StageStatus::Failed => ("Ошибка", t.danger),
    };
    let right = if show_progress {
        format!("{:.0}%", s.weights_fraction() * 100.0)
    } else {
        status_label.to_string()
    };

    row()
        .key(format!("stage-{index}"))
        .w_full()
        .gap(12.0)
        .padding(12.0)
        .items_start()
        .child(icon)
        .child(text_col)
        .child(
            text(right)
                .font(TINY)
                .color(if show_progress { t.accent_text } else { status_color })
                .pt(3.0),
        )
}
