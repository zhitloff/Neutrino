# Neutrino-2 (Fermion Research) — локальный запуск на MacBook Air M5

## Что это

**Neutrino-2** — локальная reasoning-модель от Fermion Research: 26.4 млрд параметров (архитектура
на базе Inkling-2-Mini от Thinking Machines Lab), сжатая в **4.80 ГБ** (в 10.87× относительно
16-битных весов). Сохраняет ~98.8% точности официального релиза, отвечает на 11 языках, поддерживает
контекст до **131K токенов**. На таком же fanless MacBook Air M5 выдаёт **~100 tok/s** со
спекулятивным декодированием (131 МБ draft-голова).

Запускается только официальным рантаймом `fermion` (Python-пакет `fermion-research`): формат весов
`neutrino-2-mac.weights` — проприетарный контейнер, поэтому Ollama / LM Studio / llama.cpp / MLX
напрямую его не загружают.

- Страница модели: https://huggingface.co/FermionResearch/Neutrino-2
- Документация: https://www.fermionresearch.com/docs/quickstart/
- Лицензия весов: Fermion Community License 1.1 — личное, учебное и исследовательское использование
  бесплатно; организациям с оборотом/финансированием от $1M нужна коммерческая лицензия.
  Рантайм `fermion` — Apache-2.0.

## Зачем этот каталог

Изолированная установка, которая не трогает системный Python (Homebrew 3.15) и ничего не пишет
в `~/.local/bin`, `/Applications`, `/opt/homebrew`:

```
/Users/paul/DEV/AI/fermion/
├── .venv/          # Python 3.12 + fermion-research 0.3.36 + torch 2.16 и зависимости (~0.85 ГБ)
├── fermion         # обёртка: запускает CLI из .venv с FERMION_HOME=./.fermion
├── start-server.sh # запуск сервера на порту 8003 с контекстом 131K (для OpenCode и клиентов)
├── .fermion/       # данные рантайма (вместо ~/.fermion)
│   ├── models/     # ВЕСА МОДЕЛИ (см. раздел «Где лежит модель»)
│   └── studio/     # состояние сервера: server.pid, server.json, server.log, prefix_cache
└── README.md       # этот файл
```

Обёртка `./fermion` нужна, чтобы веса и состояние сервера лежали внутри проекта (`.fermion/`), а не
в домашнем каталоге `~/.fermion`. Если запускать `.venv/bin/fermion` напрямую, он будет искать
модель в `~/.fermion/models`.

Окружение подходит под требования: Apple silicon (M5), macOS 26.5.1 (нужно 26+), 24 ГБ ОЗУ (нужно 16+),
~10 ГБ свободного диска (5 ГБ на окружение + 5 ГБ на веса).

## Запуск: локальный сервер + десктоп-клиент (вариант 2)

### 1. Сервер

```bash
cd /Users/paul/DEV/AI/fermion
./start-server.sh
```

Скрипт запускает `./fermion serve neutrino-2 --port 8003 --ctx 131k`. Сервер поднимается на
`http://127.0.0.1:8003/v1` (OpenAI-совместимый API: `/v1/chat/completions`, `/v1/responses`,
`/v1/completions`, streaming, tools, JSON). Остановить — `Ctrl-C` в его окне.

> **Почему порт 8003, а не 8000.** В `~/.config/opencode/opencode.json` порт 8000 уже занят
> провайдером `Splash`, 8001 — `BigMoeOnEdge`, 8002 — `MiniCPM`. Чтобы серверы не конфликтовали,
> Neutrino-2 закреплён за портом 8003 — и в `start-server.sh`, и в конфиге OpenCode.

Ручной запуск с другими параметрами (порт указывайте тот же, что в клиенте/OpenCode):

```bash
./fermion serve neutrino-2 --port 8003 --ctx 131k
```

Полезные опции:

| Опция | Значение |
|---|---|
| `--ctx 32k\|65k\|131k` | длина контекста (по умолчанию 32K; 131K помещается в ~6.3 ГБ RAM) |
| `--effort none\|low\|medium\|high` | глубина «размышления» (по умолчанию medium) |
| `--kv auto\|compact\|balanced\|fp16` | режим KV-кэша (по умолчанию auto) |
| `--port 8003` | порт сервера (по умолчанию у `fermion serve` — 8000, здесь используем 8003) |
| `--no-spec` | отключить спекулятивное декодирование (медленнее, ~44 tok/s) |

Скрипт `start-server.sh` принимает дополнительные аргументы, например `./start-server.sh --ctx 32k`
(позже указанный `--ctx` перекрывает значение по умолчанию).

Запуск в фоне (сервер продолжит работать после закрытия терминала) и остановка:

```bash
cd /Users/paul/DEV/AI/fermion
nohup ./start-server.sh > .fermion/studio/server.out 2>&1 < /dev/null &   # старт в фоне
# лог:  tail -f .fermion/studio/server.out
kill "$(cat .fermion/studio/server_8003.pid)"                             # остановить
```

### 2. Десктоп-клиент

Подойдёт любой нативный клиент с кастомным OpenAI-совместимым провайдером. Установка через Homebrew:

```bash
brew install --cask chatbox        # или: cherry-studio, jan
```

В настройках клиента создайте провайдер «OpenAI API совместимый» / «Custom OpenAI»:

| Поле | Значение |
|---|---|
| Base URL / API Host | `http://127.0.0.1:8003/v1` |
| API Key | `fermion-local` (сервер локальный; подойдёт любая непустая строка, например `local`) |
| Model / Model ID | `neutrino-2` |

Если клиент умеет запрашивать список моделей — он увидит `neutrino-2`; если нет — впишите ID вручную.
Сервер должен быть уже запущен (шаг 1), иначе клиент покажет ошибку соединения.

### 3. Проверка из терминала

```bash
curl -s http://127.0.0.1:8003/v1/chat/completions \
  -H "Content-Type: application/json" \
  -d '{"model":"neutrino-2","messages":[{"role":"user","content":"Сколько будет 17*23? Ответь кратко."}],"reasoning_effort":"low","max_tokens":512}'
```

`reasoning_effort` (`none`/`low`/`medium`/`high`) уменьшает или отключает «размышление» — удобно для
быстрых проверок. Ответ модели лежит в `choices[0].message.content`, размышления — в `reasoning_content`.

Диагностика окружения:

```bash
./fermion doctor
```

## Подключение к OpenCode

Провайдер `Neutrino-2` добавлен в глобальный конфиг `~/.config/opencode/opencode.json` (бэкап
прежней версии — `~/.config/opencode/opencode.json.bak.20261225`):

- provider id: `Neutrino-2`, model id: `neutrino-2` → ссылка на модель **`Neutrino-2/neutrino-2`**;
- `settings.baseURL`: `http://127.0.0.1:8003/v1`, `settings.apiKey`: `fermion-local`;
- пакет `@opencode/ai/providers/openai-compatible`;
- `capabilities.tools: true`, вход/выход — только текст, `reasoning.supported: true`;
- `compatibility.reasoningField: "reasoning_content"` — OpenCode показывает «размышления» модели;
- варианты (`#variant`) через поле тела запроса `reasoning_effort`:
  `Neutrino-2/neutrino-2#none`, `#low`, `#medium`, `#high`;
- лимиты: контекст 131072, ответ 16384 токена (сервер должен быть запущен с `--ctx 131k`, как в
  `start-server.sh`).

Использование:

```bash
cd /Users/paul/DEV/AI/fermion && ./start-server.sh     # 1. поднять сервер на 8003
# 2. в OpenCode выбрать модель Neutrino-2/neutrino-2 (/models или Ctrl+... выбор модели)
#    либо из CLI:
/Applications/OpenCode.app/Contents/Resources/opencode-cli run \
  -m 'Neutrino-2/neutrino-2#none' "Ответь одним словом: OK"
```

- Сервер должен быть запущен до запроса; иначе OpenCode покажет ошибку соединения.
- Конфиг подхватывается на лету; если модель не появилась — выполнить `/reload` (или
  `opencode-cli reload`).
- Проверено: `Neutrino-2/neutrino-2` и `#none` отвечают, вызов инструментов (создание файла) через
  OpenCode работает.

## Как переустановить с нуля

```bash
cd /Users/paul/DEV/AI/fermion
rm -rf .venv
uv venv --python 3.12 --seed .venv
uv pip install --python .venv/bin/python fermion-research
```

Файл `./fermion` (обёртка):

```sh
#!/bin/sh
DIR="$(cd "$(dirname "$0")" && pwd)"
export FERMION_HOME="${FERMION_HOME:-$DIR/.fermion}"
exec "$DIR/.venv/bin/fermion" "$@"
```

Веса докачиваются автоматически при первом `./fermion serve neutrino-2` (или `chat`/`generate`) с
проверкой SHA-256. Альтернатива для людей с обычным `pip`: `python3.12 -m venv .venv && .venv/bin/pip install fermion-research`.

## Где лежит модель

Веса и служебные файлы модели — в каталоге **`/Users/paul/DEV/AI/fermion/.fermion/models/`**:

| Файл | Размер | Назначение |
|---|---|---|
| `neutrino-2-mac.weights` | ~4.84 ГБ | основные веса (Apple silicon) |
| `neutrino-2-draft-mac-v4.weights` | ~131 МБ | спекулятивная draft-голова (ускоряет до ~100 tok/s) |

Токенизатор, `chat_template.jinja` и конфиг встроены в сам пакет (`fermion`), в `models/` их нет.
Служебные файлы рядом с весами: `.hf/`, `.hf_config_fetched.json` (отметка о загрузке) и
`.cache/` (временные файлы загрузки, можно удалить).

- Состояние и логи сервера: `.fermion/studio/` (`server_8003.pid`, `server_8003.meta.json`,
  `server.out` — лог фонового запуска, `prefix_cache/` — кэш префиксов, ~100 МБ после первого запуска).
- Стандартный `~/.cache/huggingface` для весов **не используется** (там появляются только
  крошечные xet-логи скачивания).
- Переменные для смены пути: `FERMION_HOME` (весь каталог `.fermion`), `FERMION_MODEL_DIR` (только
  веса). Обёртка `./fermion` задаёт `FERMION_HOME` на `<каталог>/.fermion`, если он не задан извне.

## Обновление

```bash
cd /Users/paul/DEV/AI/fermion
uv pip install --python .venv/bin/python -U fermion-research
./fermion doctor
```

(`./fermion update` тоже умеет обновлять пакет, но `uv pip install -U` надёжнее для этого venv.)

## Деинсталляция

- **Полностью** (окружение + обёртка + модель + состояние):
  ```bash
  rm -rf /Users/paul/DEV/AI/fermion
  ```
- **Только модель** (окружение остаётся, веса скачаются заново при следующем запуске):
  ```bash
  rm -rf /Users/paul/DEV/AI/fermion/.fermion/models /Users/paul/DEV/AI/fermion/.fermion/studio
  ```
- **Кэш пакетов uv** (скачанные wheel-файлы, если нужно вернуть ~0.9 ГБ):
  ```bash
  uv cache clean
  ```
- Ничего другого установка не создавала: в `/opt/homebrew`, `/Applications`, `~/.local/bin`,
  `~/Library/LaunchAgents` и системных настройках изменений нет. Единственный след вне каталога —
  крошечный файл `~/.fermion/update_check.json` (66 байт, создан ранним запуском `doctor`), его можно
  удалить: `rm -rf ~/.fermion`. Десктоп-клиент (Chatbox / Cherry
  Studio / Jan), если ставили, удаляется отдельно: `brew uninstall --cask chatbox`.

## Заметки

- Клиенты, не умеющие передавать `reasoning_effort`, работают с уровнем по умолчанию `medium`
  (до 4096 токенов размышления); `reasoning_content` некоторые клиенты показывают как «Thought /
  Thinking».
- Сервер слушает только localhost — не пробрасывайте порт наружу без `--api-key`.
- Скорость проверки: `./fermion bench neutrino-2`.
