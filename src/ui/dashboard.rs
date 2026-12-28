//! Main dashboard: service hero, endpoint, speed, launch settings and logs.

use rune::{Color, El, ScrollSpec, Tx, col, el, row, text};

use crate::config::{Ctx, Effort};
use crate::protocol::{
    Stage, clip_line, decimal_comma, format_bytes, format_gb, format_rate,
};
use crate::state::{Service, State};
use crate::theme::{BODY, H2, HERO, MONO, MONO_SMALL, SMALL, SPEED, TINY, Theme};

use super::components::*;
use super::{footer, toast_el};

pub(super) fn main_content(s: &State, t: Theme) -> El {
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

pub(super) fn download_progress(s: &State, t: Theme) -> El {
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
    let mut right = match s.model_total {
        Some(_) => format!("{:.0}%", frac * 100.0),
        None => String::new(),
    };
    if s.model_speed_bps > 1.0 {
        if !right.is_empty() {
            right.push_str(" · ");
        }
        right.push_str(&format_rate(s.model_speed_bps));
    }
    if let Some(eta) = s.eta_seconds() {
        if !right.is_empty() {
            right.push_str(" · ");
        }
        right.push_str(&format!("осталось ~{}", format_eta(eta)));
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
        Some(sample) => (decimal_comma(format!("{:.1}", sample.tps)), true),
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
                decimal_comma(format!("{:.2}", sample.duration_s))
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

    let port_input = rune::text_input(&s.port_edit, MONO)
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
