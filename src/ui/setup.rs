//! First-run setup checklist and stage rows.

use rune::{El, TextStyle, Tx, col, row, text};

use crate::protocol::{Stage, StageStatus, clip_line, format_bytes};
use crate::state::{Service, State};
use crate::theme::{HERO, H2, SMALL, TINY, Theme};

use super::components::*;
use super::dashboard::download_progress;
use super::{footer, toast_el};

pub(super) fn setup_content(s: &State, t: Theme) -> El {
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
            stages = stages.child(el_separator(t));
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
        .scroll(rune::ScrollSpec::default())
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

fn el_separator(t: Theme) -> El {
    rune::el().w_full().h(1.0).fill(t.separator)
}

fn stage_row(s: &State, t: Theme, stage: Stage, index: usize) -> El {
    let info = &s.stages[index];
    let icon = match info.status {
        StageStatus::Pending => rune::el()
            .size(30.0, 30.0)
            .radius(15.0)
            .center()
            .fill(t.control_off)
            .child(
                text((index + 1).to_string())
                    .font(TINY)
                    .color(t.text_secondary),
            ),
        StageStatus::Running => rune::el()
            .size(30.0, 30.0)
            .center()
            .child(spinner(t.accent, 26.0, s.spinner)),
        StageStatus::Done => rune::el()
            .size(30.0, 30.0)
            .radius(15.0)
            .center()
            .fill(t.good.alpha(0.16))
            .child(
                text("✓".to_string())
                    .font(TextStyle::new(14.0, 700.0))
                    .color(t.good),
            ),
        StageStatus::Failed => rune::el()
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
        match s.model_total {
            Some(_) => format!("{:.0}%", s.weights_fraction() * 100.0),
            None => format_bytes(s.model_bytes),
        }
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
