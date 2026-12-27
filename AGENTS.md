# AGENTS.md

## О проекте

Neutrino — десктопное приложение на Rust + Rune для локального запуска LLM Neutrino-2
(рантайм `fermion-research`, сервер `fermion serve neutrino-2`). Интерфейс и тексты — на русском.

- `src/` — исходники приложения: `main.rs` (окно, жизненный цикл), `scenes.rs` (демо-сцены),
  `ui/` (интерфейс: `mod.rs`, `components.rs`, `dashboard.rs`, `setup.rs`), `tests.rs` (UI-тесты),
  `state.rs`, `backend.rs` (воркер: установка, сервер, замер скорости), `theme.rs`, `config.rs`,
  `paths.rs`, `protocol.rs`, `http.rs`.
- `INFO/` — справочные материалы по оригинальной установке Fermion/Neutrino-2 (не изменять без нужды).
- `assets/icon.png` — иконка приложения; `docs/` — скриншоты для README; `dist/` — готовый DMG.
- `rune.toml` — настройки `rune bundle`; `scripts/make-dmg.sh` — сборка DMG с ярлыком Applications.
- Данные установленного приложения: `~/Library/Application Support/Neutrino`
  (переопределяется `NEUTRINO_DATA_DIR`).

## Команды

- `cargo run --release` — запуск приложения.
- `cargo test` — модульные и headless UI-тесты.
- `cargo clippy --all-targets` — линтер (держим без предупреждений).
- `rune bundle --format app` — собрать `target/bundle/Neutrino.app`.
- `scripts/make-dmg.sh` — собрать `dist/Neutrino-<версия>-macos-aarch64.dmg` из готового `.app`;
  `scripts/make-dmg.sh --rebuild` — сначала пересобрать бинарник и `.app`.
- `./target/debug/neutrino --scene running --snap out.png --scale 2` — headless-снимок сцены
  (сцены: `stopped`, `stopped-light`, `running`, `running-light`, `starting`, `stopping`,
  `failed`, `setup`, `installing`, `setup-error`).

## Обязательные требования после выполнения задачи

1. **Поднять версию приложения.** В `Cargo.toml` (`[package] version`) увеличить версию:
   патч-инкремент (`0.1.0` → `0.1.1`) для обычных правок и исправлений, минорный — для заметных
   новых возможностей. Версия показывается в шапке приложения (`env!("CARGO_PKG_VERSION")`) и
   попадает в `.app`/DMG, поэтому после изменения версии пересобрать release и дистрибутив
   (`rune bundle --format app && scripts/make-dmg.sh`, при необходимости обновить
   `dist/*.bundle.json` и упоминания версии в `README.md`). `target/` в git не коммитится.
2. **Добавить изменения в git.** Все изменения задачи (`git add -A`), включая исходники,
   документацию и обновлённые артефакты.
3. **Создать коммит.** Осмысленное сообщение в стиле `feat: …`, `fix: …`, `docs: …`, `chore: …`
   (по-русски, коротко о сути изменения).

Задача считается выполненной только после того, как версия поднята, изменения добавлены в git и
создан коммит.
