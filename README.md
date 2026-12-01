# Colibri

Lightweight Python agent runtime for CardputerZero-class Linux devices.

Colibri is designed to run as a small, headless agent on a Linux card server. It can be used from a local CLI, an SSH session, or a long-running gateway process that connects external chat channels such as Weixin.

[中文文档](README.zh-CN.md)

## Highlights

- Headless runtime: no browser, GUI, system tray, audio device, or TUI framework required.
- Standard-library runtime: third-party packages are only needed for development tests.
- OpenAI-compatible model adapter plus a deterministic fake model for tests.
- Bounded tool loop with dynamic permissions.
- Built-in tools for files, shell, memory, local skills, and opt-in read-only hardware discovery.
- Markdown-backed persistent memory with bounded recall injection.
- Local skills with progressive disclosure.
- Context compacting with model summaries and deterministic fallback.
- Shared JSONL transcripts for CLI, REPL, gateway, and Cardputer App sessions.
- Weixin gateway channel through Tencent iLink.
- Gateway process management: `run`, `start`, `stop`, `restart`, `status`.

## Architecture

```mermaid
flowchart TD
    User["User / Channel"] --> CLI["colibri.cli"]
    CLI --> Commands["ask / repl / diagnostics / hardware / auth / gateway"]
    Commands --> Session["AgentSession"]
    Commands --> GatewayProc["GatewayProcessManager"]
    GatewayProc --> GatewayRun["gateway run"]
    GatewayRun --> Gateway["GatewayRunner"]
    Gateway --> Channels["Channel workers"]
    Channels --> Weixin["Weixin iLink"]
    Gateway --> Session
    Session --> Model["ModelClient"]
    Model --> Fake["Fake model"]
    Model --> OpenAI["OpenAI-compatible API"]
    Session --> Registry["ToolRegistry"]
    Registry --> Tools["files / shell / memory / skill"]
    Session --> Permissions["PermissionPolicy"]
    Permissions --> UserPerms["~/.colibri/permissions.toml"]
    Session --> Memory["MemoryContext"]
    Memory --> MemoryFiles["~/.colibri/memory"]
    Session --> Skills["SkillIndex"]
    Skills --> SkillFiles["~/.colibri/skills"]
    Session --> Transcript["TranscriptWriter"]
    Transcript --> TranscriptFiles["~/.colibri/transcripts/*.jsonl"]
```

## Install And Test

```bash
uv run python -m pytest
uv run python -m colibri.cli ask "hello"
uv run python -m colibri.cli repl
uv run python -m colibri.cli diagnostics
```

The runtime itself is standard-library only. `pytest` is used for development tests.

## Rust Runtime

The shared Rust core in `colibri-rust/` powers CLI, REPL, gateway and the Cardputer worker. It uses a blocking HTTP client and focused crates without a large async runtime.

```bash
cargo test --manifest-path colibri-rust/Cargo.toml
cargo build --release --manifest-path colibri-rust/Cargo.toml
./colibri-rust/target/release/colibri configure
./colibri-rust/target/release/colibri repl
./colibri-rust/target/release/colibri diagnostics
./colibri-rust/target/release/colibri gateway status
```

User configuration is `~/.colibri/config.toml` (or `$COLIBRI_HOME/config.toml`); `--config PATH` selects another file. Missing model configuration produces setup guidance rather than silently selecting a fake model. Run `colibri configure`, or `colibri --config PATH configure`, for step-by-step setup. Secret input is hidden; changes are saved only after confirmation. An explicitly configured `model.provider="fake"` remains available for tests.

The core includes OpenAI-compatible models, memory, transcript recovery and compaction, persistent task evidence, managed background shell jobs, bounded file reads/search/patches, skills, general MCP discovery and calls, vision, file/media sending, and Weixin authentication and gateway channels. Runtime access is unrestricted at the application layer; the system prompt asks the agent to confirm dangerous operations. There is no tool grant or permission approval layer. Operating-system and service credentials still apply.

Rust tests cover shared behavior and entry-point workflows. The Python reference suite supplies coverage mappings and deterministic comparisons; new requirements such as model setup and full application access are validated directly in Rust.

## Configuration

If `--config` is omitted, Colibri loads:

```text
~/.colibri/config.toml
```

If the file does not exist, built-in defaults are used. An explicit `--config` path always wins.

Example configs live in:

```text
configs/agent.example.toml
configs/openai.example.toml
configs/glm.example.toml
```

API keys should stay in private config files or environment variables. Do not commit private config files.

## Model Providers

The default provider is deterministic and local:

```bash
uv run python -m colibri.cli ask "hello"
```

For an OpenAI-compatible chat completions endpoint:

```toml
[model]
provider = "openai_compatible"
base_url = "https://your-openai-compatible-api.example/v1"
model = "your-model"
api_key = ""
```

`model.api_key` takes precedence. If it is empty, Colibri reads `COLIBRI_API_KEY`.

掌机「模型 → 服务商预设」支持 Qwen、GLM、MiMo，表单第一项「接入方式」按 Enter 切换普通 API 与订阅套餐，自动填写对应地址。切换清空表单密钥，填写对应入口的 Key 后保存；不会自动回退到按量付费。

| 服务商 | 普通 API | 订阅套餐 |
| --- | --- | --- |
| Qwen | `https://dashscope.aliyuncs.com/compatible-mode/v1` | Token Plan：`https://token-plan.cn-beijing.maas.aliyuncs.com/compatible-mode/v1` |
| GLM | `https://open.bigmodel.cn/api/paas/v4` | Coding Plan：`https://open.bigmodel.cn/api/coding/paas/v4` |
| MiMo | `https://api.xiaomimimo.com/v1` | Token Plan：`https://token-plan-cn.xiaomimimo.com/v1` |

Mac `colibri configure` 先选服务商，再选接入方式，确认地址、模型和 Key，最后确认保存；`:cancel` 或 EOF 取消。已有 Plan 连接再次进入时保持当前选择。默认模型：Qwen API 为 `qwen-plus`、Token Plan 为 `auto`；GLM 为 `glm-4.7`；MiMo 为 `mimo-v2.6-pro`。地址与模型均可编辑，其他地区以控制台给出的地址为准。阿里云新 Token Plan 和旧 Coding Plan 是不同入口，不能混用。

配置文件 `provider` 仍为 `openai_compatible`，接入方式由实际 Base URL 决定，不增加重复配置项。默认 Qwen Plus、GLM-4.7、MiMo-v2.6-pro/flash 使用非思考调用；协议参数、鉴权头自动按服务商适配。上下文窗口沿用独立 `models.json` 配置；Qwen `auto` 动态路由不声明固定窗口，使用用户窗口配置或现有兜底值。现有连接不会自动切换。

## Web Search

Web search can be added through a separately installed local skill.

## CLI

```bash
uv run python -m colibri.cli ask "hello"
uv run python -m colibri.cli repl
uv run python -m colibri.cli diagnostics
uv run python -m colibri.cli hardware probe
uv run python -m colibri.cli hardware simulate
uv run python -m colibri.cli auth weixin
```

`ask` runs one request and exits. `repl` keeps a multi-turn local session. `diagnostics` prints environment, paths, RSS, and context limits. `hardware probe` lists standard host device nodes without opening them or starting a watcher. `hardware simulate` runs the GPIO/I2C/SPI NDJSON protocol simulator on stdin/stdout for development without a device. `auth weixin` starts iLink QR login and writes the Weixin token to the active config file.

To expose hardware tools to the model, enable both gates and configure an explicit device allowlist:

```toml
[tools]
enabled = ["shell", "files", "image", "memory", "skills", "hardware"]

[hardware]
enabled = true
discovery = "on_demand"
operation_timeout_seconds = 2.0
max_transfer_bytes = 4096

[[hardware.devices]]
name = "controller"
path = "/dev/ttyACM0"
transport = "serial_json"
baud_rate = 115200
capabilities = ["serial", "gpio", "i2c", "spi"]
allow_write = false
```

The model can use only the configured `name` alias, never an arbitrary device path. Tools include `hardware.probe`, `hardware.devices`, `serial.read/write`, `gpio.read/write`, `i2c.scan/read/write`, and `spi.transfer`. GPIO, I2C, and SPI currently use a bounded newline-delimited JSON serial controller protocol; native Linux bus backends remain deferred until the real device interfaces are confirmed.

Side effects require both `allow_write = true` and normal permission approval. Hardware prompts offer `once`, `session-device`, `user-device`, and `deny`; persistent grants are stored in `[hardware].devices` inside `permissions.toml`. Grants cannot override the configured device, capability, timeout, or transfer-size boundaries. Devices are opened per operation and immediately closed, with no resident discovery loop or device handle.

During a long `repl` turn on a TTY, you can type a new line while tools are still running to **steer** the session (skip remaining tools and inject your text). No full-screen TUI — just type and press Enter. Steering is disabled while a permission prompt is active.

## Gateway

Gateway is the process entry for external chat channels.

```bash
uv run python -m colibri.cli gateway run
uv run python -m colibri.cli gateway start
uv run python -m colibri.cli gateway stop
uv run python -m colibri.cli gateway restart
uv run python -m colibri.cli gateway status
```

- `gateway run`: foreground runner for debugging or service managers.
- `gateway start`: background runner; returns immediately.
- `gateway stop`: stops the background gateway.
- `gateway restart`: stop then start.
- `gateway status`: prints process status, PID, RSS when available, config path, state path, and log path.
- `gateway status` also prints `agent_status=healthy|unhealthy`. Process state and Agent health are independent.
- Running Gateway and REPL processes reload `[model]` and `[vision]` from the active config before the next turn. Invalid edits are rejected and the last-known-good runtime remains active. Other sections require a restart.

Background state and logs:

```text
~/.colibri/run/gateway.json
~/.colibri/logs/gateway.log
```

The bare `colibri gateway` command is only a command group and prints usage instead of blocking the terminal.

## Weixin Channel

Configure Weixin in private config:

```toml
[gateway]
enabled_channels = ["weixin"]
max_sessions = 4
session_idle_seconds = 600
max_pending_inbound = 8
max_concurrent_turns = 1

[channels.weixin]
enabled = true
token = "..."
base_url = "https://ilinkai.weixin.qq.com/"
allow_from = []
```

Run QR auth:

```bash
uv run python -m colibri.cli auth weixin
```

Gateway keeps one bounded `AgentSession` per channel user, keyed like `weixin:<sender_id>`. Permission prompts are sent back through Weixin text and accept numeric replies.

While a turn is running tools, a new Weixin message from the same user **steers** the session: remaining tools are skipped and your text is injected. Colibri sends a short Chinese ack immediately (e.g. `已改方向，跳过剩余 N 个工具`). Steering is disabled during permission prompts.

## Built-In Tools

When the model returns tool calls, Colibri can execute:

- `files.list`: list direct children under allowed roots.
- `files.read`: read UTF-8 text files under allowed roots.
- `files.write`: write UTF-8 text files under allowed roots; generated artifacts should use this instead of shell redirection.
- `shell.run`: run commands after permission approval; do not use it to create or edit files.
- `memory.list`: list always-on memory files and topic files.
- `memory.read`: read `SOUL.md`, `USER.md`, `MEMORY.md`, `INDEX.md`, or a topic file.
- `memory.search`: search `INDEX.md` manifest lines; read matching topic files separately.
- `memory.write`: append to or replace a memory file after permission approval.
- `skill.read`: read full `SKILL.md` instructions for a catalog skill by name.
- `skill.run`: run a configured local skill command.

Tool output is capped by `tools.max_result_chars`. Agent turns continue until a final response, an error, or an existing user interruption.

## Permissions

The default permission mode is:

```toml
[tools]
default_permission = "allow_read_confirm_write"
```

Read-only non-shell tools are allowed inside their normal safe boundaries. Shell commands and writes ask for confirmation unless already granted.

Prompt choices:

- `1`: allow once.
- `2`: allow for the current session.
- `3`: shell only, allow the same executable for the current session.
- `4`: allow persistently for this user.
- `5`: shell only, allow the same executable persistently for this user.
- `0`: deny.

User grants are stored in:

```text
~/.colibri/permissions.toml
```

Shell user grants support exact commands and executable grants:

```toml
[shell]
commands = ["pwd", "git status"]
executables = ["cargo", "git"]
```

For compound commands, every unquoted segment must match an exact command or an executable grant. `shell.deny` is checked first.

## Memory

Persistent memory is Markdown-backed:

```text
~/.colibri/memory/
  SOUL.md
  USER.md
  MEMORY.md
  INDEX.md
  topics/
    system-info.md
    colibri-design.md
```

When `memory.enabled = true`, Colibri injects bounded always-on context from `SOUL.md`, `USER.md`, and `MEMORY.md`. Detailed memory lookup is model-driven: the model uses `memory.search` to search `INDEX.md`, then `memory.read` to inspect linked `topics/*.md` files when prior context is needed. Automatic injection is bounded by `memory.max_recall_chars`.

If the memory directory is missing or contains no files, Colibri bootstraps sample `SOUL.md`, `USER.md`, `MEMORY.md`, `INDEX.md`, and `topics/sample.md` files on first memory load. Existing memory files are never overwritten.

Keep `SOUL.md` under 1000 characters, `USER.md` under 1000 characters, and `MEMORY.md` under 2000 characters. If a `memory.write` call leaves any of them over its limit, the tool result asks the model to consolidate it and replace the file.

## Local Skills

Skills live under a single directory:

```text
~/.colibri/skills/<name>/SKILL.md
~/.colibri/skills/<name>/scripts/...  # optional
```

Every `SKILL.md` must start with YAML frontmatter. The frontmatter name must match the directory name:

```markdown
---
name: example
description: Use when the user needs the example workflow.
commands:
  - name: check
    description: Run the local check.
    command: python
    args: [scripts/check.py]
    read_only: true
---

# Example Skill
```

Colibri injects a bounded skill catalog containing each skill's name, description, command names, and path. The model calls `skill.read` when it needs full instructions. When a configured command matches the requested action, the model should use `skill.run` instead of invoking that command through `shell.run`.

Colibri also ships the built-in `create-colibri-skill` guidance skill (not scanned from disk).

## Model Network Recovery

Transient model failures (network/DNS errors, timeouts, HTTP 408/429, and 5xx)
are retried with bounded exponential backoff. The defaults are two retries at
500ms and 1000ms:

```toml
[model]
max_retries = 2
retry_backoff_ms = 500
```

After retries are exhausted, only the current turn fails. REPL returns to the
prompt and gateway sessions remain available for later messages. Channel
adapters remain transport-only and do not implement model retry policy.

## Context And Memory Limits

Important defaults:

```toml
[model]
max_output_tokens = 16384
timeout_seconds = 60
max_retries = 2
retry_backoff_ms = 500

[session]
input_context_tokens = 0 # model capacity, or 65536 when unknown; compact at 80%
transcript = true

[tools]
max_result_chars = 32000

[gateway]
max_sessions = 4
session_idle_seconds = 600
max_pending_inbound = 8
max_concurrent_turns = 1
```

The shared Rust runtime checks the last successful API response's actual input (including normalized cache tokens) plus output before every model request, including tool loops. It compacts at 80% of `session.input_context_tokens`; omitted or zero uses the resolved model capacity, with a 65,536-token fallback. Known model output reservations and safety headroom still cap the threshold. Newly appended messages are not estimated for this decision. Missing usage stays unmeasured; context-overflow errors have one compact-and-retry recovery attempt. Manual `/compact` remains available, and original transcripts remain on disk. The old memory budget and `[model].input_context_tokens` fields are rejected, without migration logic.

## Transcripts

Messages received during execution use shared steering at execution boundaries. Send `/stop` to cancel further execution and save a partial conclusion based on recorded steps and tool outcomes. Already sent remote operations and earlier side effects cannot be rolled back automatically. App exit uses the same stop path; menus, typing, and recording stay responsive while the agent runs.

When `session.transcript = true`, Colibri writes compact JSONL events to:

```text
~/.colibri/transcripts/YYYY-MM-DD.jsonl
```

CLI, REPL, gateway, and the Cardputer App share daily transcript files. The common writer rotates before the first event after Beijing midnight and applies the same retention policy. App `/clear` only hides earlier messages from display. Gateway transcript payloads include channel metadata such as `channel`, `sender_id`, and `session_key`.

## Console Status And Diagnostics

When `console.status = true`, concise status lines go to `stderr`:

```text
[colibri] ready model=fake-colibri-model
[colibri] thinking
[colibri] tool files.read ok chars=1284
```

Model answers stay on `stdout`.

Diagnostics:

```bash
uv run python -m colibri.cli diagnostics
```

## Systemd

Example service files:

```text
deploy/systemd/colibri-repl.service
deploy/systemd/colibri-gateway.service
```

For gateway boot autostart, use `colibri-gateway.service` with foreground `gateway run` (not `gateway start`).  
The Weixin channel does not listen on a local port; outbound HTTPS plus a configured `channels.weixin.token` is enough under systemd.

Model capacities can be edited without rebuilding in `models.json` next to `config.toml`. Entries match exact normalized API base URLs and model IDs, with `context_window` and optional `max_output_tokens`. User entries take priority over API metadata, followed by the bundled JSON template and the 65,536-token fallback. API metadata has a credential-scoped ten-minute cache and background refresh. App model settings edit the current model's capacity; App history/context settings edit the separate generic budget. `config.describe`, `config.validate`, and `config.set` support `section=context` and `section=models`, preserving unrelated configuration and credentials. Current capacities are reread for the next model request. Diagnostics reads cached metadata without a network request.

### Runtime context and model-history recovery

Memory and skill-catalog changes append bounded runtime-context snapshots at model-request boundaries. Unchanged context reuses the existing snapshot. Snapshot positions are retained alongside chat messages so later requests preserve the previous prefix. Snapshot bytes participate in context accounting.

Agent recovery restores recorded tool calls, results, original user-message timestamps, summaries, and runtime-context positions. It streams retained transcripts and restores the latest model stream for the conversation without display-history limits or restart-only trimming. The normal model context budget and optional context-memory budget control subsequent compaction. Missing tool results after interruption are marked as execution unknown for verification before retrying. Earlier logs retain the information they recorded. The App loads the latest page of conversation text and fetches overlapping windows at scroll boundaries. Fn+L/Fn+M jump to the earliest/latest messages; `/clear` remains a display boundary.
