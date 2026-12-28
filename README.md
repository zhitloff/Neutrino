# Neutrino

Десктопное приложение на **Rust + [Rune](https://github.com/anomalyco/rune)** для удобного
локального запуска LLM **Neutrino-2** от Fermion Research (рантайм `fermion-research`,
OpenAI-совместимый сервер `fermion serve neutrino-2`).

- Страница модели: https://huggingface.co/FermionResearch/Neutrino-2
- Документация: https://www.fermionresearch.com/docs/quickstart/
- Статья: [Neutrino-2 (PDF)](INFO/Neutrino-2_article.pdf)

![Интерфейс Neutrino](docs/preview.png)

Первая установка (загрузка компонентов и весов):

![Первый запуск](docs/setup.png)

## Что умеет

- **Первый запуск «под ключ».** При первом запуске показывает, что предстоит скачать
  (среда выполнения, пакет `fermion-research`, веса модели), и кнопку «Скачать» — без неё
  загрузка не начинается:
  1. менеджер пакетов `uv` (с GitHub) и Python 3.12;
  2. пакет `fermion-research` в изолированное окружение;
  3. веса модели (`neutrino-2-mac.weights`, 4,84 ГБ) и draft-голову (131 МБ) с Hugging Face;
  4. показывает прогресс загрузки (ГБ, %, МБ/с, оставшееся время).
  После загрузки сервер не запускается — его запуск только по кнопке «Запустить сервис».
  Загрузку можно приостановить; продолжить можно кнопкой «Скачать» — незавершённые части
  будут очищены.
- **Управление сервисом.** Кнопки «Запустить сервис» / «Остановить сервер». При выходе из
  приложения сервер аккуратно останавливается (SIGTERM). Если сервер остался висеть от прошлого
  запуска, приложение его находит и умеет остановить.
- **Статус и адрес.** Показывает состояние сервиса (остановлен, запуск, работает, ошибка),
  IP-адрес `127.0.0.1`, порт (по умолчанию `8008`), адрес OpenAI-совместимого API
  `http://127.0.0.1:8008/v1` с кнопкой копирования и ссылку на Fermion Studio UI.
- **Скорость в токенах в секунду.** Читает журнал `fermion serve` (`… · 47.3 tok/s · 1.36s`),
  показывает последнюю скорость, историю запросов и число запросов. Кнопка «Замерить скорость»
  отправляет короткий тестовый запрос, если с моделью сейчас никто не общается.
- **Параметры запуска** (меняются, пока сервер остановлен, и сохраняются в `config.txt`):
  контекст `32K / 65K / 131K`, глубина рассуждений `выкл / низко / средне / высоко`,
  порт, спекулятивное декодирование (`--no-spec`).
- **Журнал** вывода `fermion serve` и установки, тёмная и светлая темы (по системной теме).

## Требования

- macOS 26+ на Apple Silicon (Neutrino-2 в Fermion Runtime рассчитан на Apple Metal 4;
  на NVIDIA-машинах имена весов другие — приложение берёт их из того же рантайма).
- ~6 ГБ свободного места на диске (среда + веса) и интернет при первом запуске.
- Для сборки: Rust 1.85+ (edition 2024); на macOS — Xcode Command Line Tools, на Windows —
  MSVC Build Tools.

## Сборка и запуск

```sh
cd /Users/paul/DEV/AI/Neutrino
cargo run --release          # обычный запуск приложения
cargo test                   # модульные + UI-тесты (headless)
```

Первый запуск занимает несколько минут: по кнопке «Скачать» скачиваются `uv`, Python 3.12,
`fermion-research` и веса Neutrino-2. По завершении сервер сам не запускается — нажмите
«Запустить сервис».

### Дистрибутив Windows

Готовые сборки лежат в `dist/`:

- `Neutrino-0.2.5-windows-x86_64-setup.exe` — установщик (ставит приложение в
  `%LOCALAPPDATA%\Programs\Neutrino`, создаёт ярлык в меню «Пуск», поддерживает
  `--install-windows`, `--uninstall`);
- `Neutrino-0.2.5-windows-x86_64.zip` — портативная сборка (`neutrino.exe` с иконкой);
- `Neutrino-0.2.5-windows-x86_64.bundle.json` — контрольные суммы артефактов.

Пересобрать Windows-дистрибутив:

```powershell
rune bundle --format win-zip,win-setup
```

Все дочерние процессы (скачивание `uv`, Python 3.12, `fermion-research` и весов, запуск
`fermion serve`, `curl`, `tar`, `taskkill`) на Windows создаются с флагом
`CREATE_NO_WINDOW`, поэтому терминальные окна не открываются.

### Дистрибутив macOS (DMG)

Готовый образ лежит в `dist/Neutrino-0.2.4-macos-aarch64.dmg` (Apple Silicon, macOS 26+).
Внутри — `Neutrino.app` с иконкой, `Info.plist` и ad-hoc подписью, а рядом ярлык папки
**Applications** (`/Applications`): откройте DMG и перетащите `Neutrino.app` на этот ярлык.
Окно DMG уже размечено (приложение слева, Applications справа). Так как сертификат Developer ID
не настроен, на другом Mac при первом запуске может понадобиться правый клик по приложению →
«Открыть» (либо `xattr -dr com.apple.quarantine /Applications/Neutrino.app`).

Пересобрать `.app` и DMG с ярлыком Applications:

```sh
rune bundle --format app     # → target/bundle/Neutrino.app (настройки в rune.toml)
scripts/make-dmg.sh          # → dist/Neutrino-0.2.4-macos-aarch64.dmg
scripts/make-dmg.sh --rebuild  # то же самое, но сначала пересобрать бинарник и .app
```

Обычный `rune bundle --format dmg` кладёт в образ только `Neutrino.app` без ярлыка Applications,
поэтому для установочного образа используется `scripts/make-dmg.sh`.

### Где хранятся данные

Всё изолировано в каталоге приложения: `~/.neutrino` (на всех платформах).
Системный Python и глобальные каталоги не затрагиваются.

```
.neutrino/
├── bin/uv                 # скачанный менеджер пакетов uv
├── python/                # Python 3.12, установленный uv
├── venv/                  # виртуальное окружение с fermion-research
├── fermion/
│   ├── models/            # веса Neutrino-2 и draft-голова
│   └── studio/            # состояние сервера (pid, prefix_cache)
├── cache/                 # кэши uv и Hugging Face
└── config.txt             # port, ctx, effort, speculative
```

Каталог можно переопределить переменной `NEUTRINO_DATA_DIR` (удобно для тестов и переноса
готовой установки). Чтобы переиспользовать уже скачанную модель, достаточно указать
`NEUTRINO_DATA_DIR` на подготовленный каталог или положить веса в `fermion/models`.

Полностью удалить приложение вместе с моделью: `rm -rf ~/.neutrino`.

## Подключение клиентов

| Поле | Значение |
|---|---|
| Base URL | `http://127.0.0.1:8008/v1` |
| API Key | любая непустая строка (например `fermion-local`) |
| Model | `neutrino-2` |

Сервер слушает только `127.0.0.1` — не пробрасывайте порт наружу без `--api-key`.
Fermion Studio UI доступен в браузере по адресу `http://127.0.0.1:8008/` (кнопка «Открыть Studio»).

## Скриншоты без окна (headless)

Отладочная сборка включает инструменты Rune для проверки интерфейса без открытия окна:

```sh
# готовые сцены: stopped, stopped-light, running, running-light, starting, stopping,
#               failed, first-run, setup, installing, setup-error
NEUTRINO_DATA_DIR=/tmp/neutrino-demo ./target/debug/neutrino --scene running --snap running.png --scale 2
./target/debug/neutrino --list-scenes
```

## Как это устроено

- `src/main.rs` — окно Rune, сцены для headless-снимков, жизненный цикл (`on_ready`, `on_quit_request`).
- `src/ui.rs` — весь интерфейс на элементах Rune (`col`, `row`, `el`, `text`, `canvas`, `Shape`).
- `src/theme.rs` — палитра и типографика тёмной/светлой темы.
- `src/state.rs` — состояние экрана, действия пользователя, применение событий фонового потока.
- `src/backend.rs` — фоновый поток: установка (`curl`/`tar` → `uv venv` → `uv pip install`),
  запуск `fermion serve neutrino-2 …`, чтение stdout/stderr, прогресс весов по размеру файлов,
  остановка процесса, замер скорости.
- `src/protocol.rs` — сообщения UI ↔ воркер, разбор строки журнала `… tok/s …`, форматирование.
- `src/http.rs` — минимальный HTTP-клиент на `std::net` для проверки `/v1/models` и замера скорости.
- `src/config.rs` — `config.txt`; `src/paths.rs` — пути, проверка заголовков файлов весов, размеры.

Воркер запускается один раз и общается с UI через каналы; UI просыпается по `Waker` и
перерисовывается только при изменениях (в покое окно не рисует кадры).
