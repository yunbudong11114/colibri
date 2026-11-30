# colibri · Cardputer Zero

用于 Cardputer Zero 的独立应用。C++/LVGL 图形界面和 REPL 共用 Rust AgentSession、本机设置、MCP 和历史策略。

## 安装和使用

Debian 包名、终端命令均为 `colibri`，显示名为 **Colibri**。程序安装到 `/usr/bin/colibri`，私有 worker 和语音模型位于 `/usr/lib/colibri/`，字体与词库位于 `/usr/share/colibri/`，启动器入口为 `colibri.desktop`。配置仍使用 `~/.colibri/`。

运行 `colibri version`（或 `colibri --version`）查看编译版本；`colibri help`（或 `colibri --help`）查看命令用法。这些命令无需有效配置，也不会启动 Agent。

App、REPL、gateway 启动时共用 Rust memory 初始化：开启记忆后，在当前 `memory.root` 下补齐默认文件，已有内容不覆盖，不依赖 API Key 或首条消息。关闭记忆以及运行版本、帮助、状态查询时，不创建 memory。初始化失败会明确提示；可在设置里修正目录。

微信登录使用 `colibri auth weixin`：普通终端显示紧凑半块二维码；掌机原生 CLI 会临时打开小屏扫码页，扫码完成或按 Esc 取消后回到 CLI。无需添加配置。原始登录链接不再默认输出，二维码仍是临时登录凭据，请勿公开分享。


在 Cardputer Zero 的 Debian 13（ARM64）上安装 release 包：

```sh
sudo apt install ./Colibri_1.1.11_m5stack1_arm64.deb
```

从 APPLaunch 打开 **Colibri**。首次使用进入 **Esc → 设置 → 配置 → 模型**，选择「服务商预设」或「自定义连接」。预设包含 OpenAI、DeepSeek、OpenRouter 和 Ollama。表单集中填写 Base URL、API Key 和模型 ID，选「保存连接」才生效。自定义支持兼容 Chat Completions 的服务，无鉴权的本地服务可以留空 API Key。Ollama 跑在另一台机器时，把 Base URL 换成设备可达的地址。REPL 可用 `/set model.provider fake` 做离线输入检查。

| 按键 | 操作 |
| --- | --- |
| Enter | 发送草稿，或打开当前菜单项 |
| Esc | 短按松开打开设置或返回，长按 1.5 秒退出 |
| Page Up（Fn+L） / Page Down（Fn+M） | 跳到第一条 / 最后一条可见消息 |
| Home（Fn+K） / End（Fn+N） | 草稿光标跳到行首 / 行尾 |
| Fn+空格 | 在聊天中开始或结束语音录音。Esc 取消录音 |
| Tab | 切换英语和拼音。在设置编辑页清空当前字段 |
| ↑ / ↓ | 滚动聊天或选择菜单项 |
| F / X / Z / C | 菜单和设置列表可直接用 F/X 选择、Z 返回、C 打开 |
| ← / →，1–6 | 翻页或选择拼音候选。Space、Enter 选当前页第一项 |

**在聊天页按 Fn+空格**直接开始录音，按第二次结束并转写，Esc 取消。单段最多 60 秒，转写进入草稿后可编辑，再按 Enter 发送。设备默认通过系统 PipeWire 使用板载 ES8389 麦克风。用 `COLIBRI_CAPTURE_DEVICE` 可以切换 ALSA 输入。录音和转写均在掌机本地完成。

当前发行仅提供离线语音，使用 Sherpa-NCNN 小型中英双语 Zipformer，无需网络或密钥。API 转写入口及配置暂不释出，旧的语音服务配置不会触发在线回退。模型缺失时会明确提示。转写时输入框显示三个依次跳动的圆点，中英混说与字母缩写可能需要在草稿里修正。

**终端 REPL**使用 `colibri --repl`。支持 `/new`、`/voice`（状态）、`/voice record`（录音）、`/set KEY VALUE`、`/mcp` 和 `/quit`。图形界面的聊天和配置编辑支持离线连续全拼，例如输入 `nihao` 后选「你好」，终端由终端输入法提供中文输入。

## 自动熄屏

应用沿用系统 `Settings → Screen → DarkTime`，未设置时默认 30 秒，0 表示关闭自动熄屏。Colibri 不提供额外配置项。首次按键只唤醒屏幕，松开后再操作；熄屏期间 Agent、网关和转写继续运行。唤醒或正常退出恢复原亮度，不修改系统亮度设置。

## 图片理解

在 **Esc → 设置 → 配置 → 图片理解** 可以编辑视觉模型、API 地址、密钥、超时和图片大小上限。已有 `config.toml` 的 `[vision]` 配置会显示在菜单中，密钥以掩码显示。菜单保存的字段优先。清空模型、地址或密钥可沿用对应的聊天设置。

## 长期记忆

在 **Esc → 设置 → 配置 → 长期记忆** 可以启用长期记忆或修改目录。一级 **设置 → 记忆** 用于查看文件。它默认开启，从设备用户的 `~/.colibri/memory/` 加载 `SOUL.md`、`USER.md`、`MEMORY.md`。界面与设备 REPL 共用这些文件和设置。记忆菜单只读展示上述三个文件、`INDEX.md` 和 `topics/` 下已有的主题文件。F/X 滚动，C 或 Enter 刷新，Esc 返回。文件内容更新交给 Agent 的 `memory.write` 或通用文件工具，菜单没有编辑或保存入口。记忆开关和目录配置仍可修改。

在聊天输入 `/compact` 可压缩上下文，执行和压缩状态在消息区的同一条临时 Colibri 消息中更新，输入框保持可用；录音/转写保留输入区动效。执行时可以继续发送文字或语音补充（steering）、查看设置。发送 `/stop` 会停止后续执行并保存阶段性结论；退出 App 使用相同停止流程，不影响独立 gateway。`/clear` 用于清理屏幕，只隐藏旧消息，不删除历史，也不清除 Agent 上下文。可选上下文内存预算位于设置的“历史与上下文”，0 表示未设置。

“设置 → 插件”中的 **MCP / 技能** 可查看名称和说明。MCP 服务的说明取配置中的 `description`；技能说明来自 `SKILL.md` 的 `description`。两类列表都可离线查看。

启用长期记忆后，可以在聊天或 REPL 里请 Colibri 记住一条信息。Agent 可以直接追加或覆盖记忆。

## 配置和 MCP

默认数据目录为 `~/.colibri/`，与原版共用 `COLIBRI_HOME`。设备设置存放在仅当前用户可读写的 `config.toml`，历史与 CLI、REPL、gateway 共用 `transcripts/YYYY-MM-DD.jsonl`，按北京时间跨天轮转，不再生成 App 专属时间戳文件。旧日志仍可恢复；`/clear` 仅隐藏此前消息。不再迁移旧设备目录或 settings.json；需要覆盖目录时使用 `COLIBRI_HOME` 或 worker 的 `--home`。技能目录为数据根目录下的 `skills/`，技能声明的命令直接执行。历史策略支持保存开关、启动恢复、保留天数和目录容量，天数或容量设为 `0` 表示关闭该项限制。

网络搜索通过独立安装的本地技能提供。

MCP 配置默认写在 `~/.colibri/mcp.json`，只接受 `mcpServers` 对象格式。可在 `config.toml` 用 `[mcp]` 下的 `config_path` 指定其他文件，相对路径以主配置所在目录为基准。旧数组、内嵌 `mcp.servers` 和旧 `token` 字段不再读取或迁移；遇到这些输入明确报错，不自动重写用户文件。凭据文件应使用 `chmod 600`。

```json
{
  "mcpServers": {
    "catalog": {"url":"https://mcp.example.org/mcp","headers":{"Authorization":"Bearer YOUR_TOKEN"}},
    "local": {"command":"/absolute/path/server","args":[],"env":{}}
  }
}
```

服务项支持 `description`、`url`、`headers`、`command`、`args`、`env` 和可选 `type`（`http` / `streamable-http` / `streamable_http` / `stdio`）。不支持 OAuth、旧 SSE 传输或变量占位符展开。服务名由对象键指定，最多 8 个；文件最多 1 MiB。`headers` 不允许覆盖客户端管理的 MCP/传输头。

Agent 可用固定工具 `config.describe(section="mcp")` 查询实际路径及说明，`config.validate` 校验候选文档或已保存文件，`config.check(section="mcp",server="catalog")` 重新读取文件并检查连接和工具列表。文件编辑使用现有工具，优先局部 patch 以保留其他服务和凭据；对当前 MCP 配置的写入会先校验再原子保存。具体路径和凭据不进入工具定义，不随用户配置改变顶层工具前缀。

App 的 **设置 → 插件 → MCP** 可查看服务及连接状态。App、REPL、微信统一支持 `/mcp` 查看列表、`/mcp tools 服务名` 查看工具、`/mcp reconnect 服务名` 重新连接并刷新工具。只保留上述三种 MCP 用户命令；旧的 list_tools/list_resources/list_prompts/call_tool/read_resource/get_prompt 命令不再支持，实际工具调用交给 Agent 的 mcp.search/call。命令由 Rust 核心本地处理，不调用模型、不写入模型上下文。

每个 Colibri 进程各自管理 MCP，同进程多个会话复用连接；App、REPL、gateway 之间不共享本地子进程。首次普通对话发现工具，之后复用；空闲 120 秒释放连接，工具目录保留。发现失败在后续对话中按 5–60 秒退避重试，工具调用失败不会自动重放。修改配置后下一轮加载，只释放变更或移除的服务。最多 8 个服务。模型始终只接收固定的 `mcp.search` 和 `mcp.call` 两个 MCP 入口：前者按需返回工具名称、说明与参数 schema，后者校验参数后转发调用。目录变化不会增删顶层工具定义；具体搜索结果仍受历史压缩和结果归档管理。

## 构建

桌面模拟器需要 Rust/Cargo、CMake ≥3.31、C++17 工具链、SDL2 和 FreeType。Linux 建议安装 Noto CJK 字体，也可用 `COLIBRI_FONT` 指定字体文件。桌面使用 Alt+空格测试录音。

```sh
cmake -S cardputer-zero -B cardputer-zero/build/desktop -DCMAKE_BUILD_TYPE=Release
cmake --build cardputer-zero/build/desktop --parallel
cardputer-zero/build/desktop/colibri
cargo test --manifest-path colibri-rust/Cargo.toml
```

Debian 13 ARM64 构建使用 Rust/Cargo、CMake、Ninja、C++ 编译器和 FreeType。运行 `./cardputer-zero/package.sh`。可用 `COLIBRI_RUST_WORKER` 指定事先构建的 ARM64 Rust worker。离线语音使用原有 `COLIBRI_OFFLINE_SPEECH_PAYLOAD` 模型目录。安装包生成在 `cardputer-zero/dist/`。

## 微信通道

在掌机终端用 `colibri auth weixin` 登录，用 `colibri gateway run` 或 `colibri gateway start` 启动，用 `colibri gateway status` 查看状态。可在子命令前传 `--config PATH`。掌机菜单、REPL、Rust CLI 与微信网关都使用同一份 `~/.colibri/config.toml`。菜单修改会写入该文件。旧 `settings.json` 首次启动自动迁移；`settings.json.legacy` 和 `config.toml.pre-cardputer-unification` 是迁移备份。Rust 应用入口统一使用完全访问，危险操作由系统提示要求先询问用户。安装后按原方式启动网关。 `colibri gateway status` 的 `channel.weixin` 显示连接状态。短暂断网会显示 `reconnecting` 并自动恢复；`auth_required` 时需要重新登录微信。各通道共用网关的退避机制。

聊天正文支持 Markdown 标题、强调、列表、引用、代码及表格。表格在窄屏上按行展开成纵向条目，链接显示文字。消息原文仍保存在历史记录中。

聊天正文使用 Noto Emoji 单色字形补充常见符号，国旗以地区代码显示。

启动器和商店采用 M3「振翅」薄荷绿像素蜂鸟图标。商店显示名为 **Colibri**，清单位于 `app-builder.json`。

参考 [Cardputer Zero 官方模板](https://github.com/CardputerZero/Template) 和 [AppBuilder](https://github.com/CardputerZero/AppBuilder)。

首次上架前需确认发布许可证，填写唯一的分享码，并按 AppBuilder 要求在首次提交中附上真机运行视频。当前清单已填写显示名、分类、截图及应用使用的系统权限。

### 上下文管理

在聊天输入框或 REPL 输入 `/compact` 可主动压缩旧上下文，完整聊天日志仍保留。
自动压缩按模型 token 预算触发。可在历史设置中填写可选的上下文 MiB 预算，默认不设置，0 表示清除额外限制。无需配置消息条数、近期保留数或摘要长度。
上下文容量默认自动识别，`input_context_tokens` 仅供自定义部署可选覆盖，`max_output_tokens` 控制输出预算。旧 session 压缩选项需要从 config.toml 删除。

模型容量在首次实际请求时联网获取，最多等待5秒。能力缓存有效期10分钟，过期后活动请求触发后台刷新；失败保留最近成功值。缓存位于 Colibri home 的 `cache/model-capabilities`，线上读取值不会写进 `config.toml` 或 App 配置页。启动界面和打开设置直接使用本地状态。

## 设置与首次模型配置

首页 Esc 打开“设置”，一级顺序为任务进度、记忆、配置、帮助、插件、退出 Colibri。配置包含模型、图片理解、历史与上下文和长期记忆；MCP 使用独立配置文件。帮助包含快捷键、斜杠命令两个只读文本页。应用只保留深色风格，不提供主题切换。

模型未配置或字段不完整时，各入口统一提示“未配置 AI 模型”。App 可按 Enter 进入模型配置，或走“设置 → 配置 → 模型”。终端运行 `colibri configure`，按步骤选择服务、填写 API 地址、模型 ID 和密钥；可用 `colibri --config PATH configure` 指定文件。密钥不回显，确认后才保存；输入 `:cancel`、EOF 或拒绝保存不会改变配置。切换端点不会携带原密钥。向导只检查配置格式，不发联网认证请求。REPL 和 gateway 的提示均给出配置命令，gateway 在启动子进程前预检，后台不会等待配置输入。

未显式指定模型的用户配置不再回落到模拟模型；只有明确设置 `model.provider="fake"` 才使用模拟模型。

无输入框或底部提示栏的设置、配置、帮助和插件页面统一使用完整正文高度；聊天、编辑和实际显示提示的表单才预留底部区域。插件分类统一显示为 MCP、技能。

## 离线语音模型

主安装包包含识别引擎，模型按需下载，不要求配置 AI 模型。
在聊天框发送 /voice install 安装，/voice status 查看，/voice uninstall 删除个人模型。
CLI 对应 colibri voice install、colibri voice status、colibri voice uninstall。
安装中 App 用 /stop 取消，退出 App 也会取消，草稿和菜单可继续使用。
首次下载约50.6 MiB，需要至少67 MiB可用空间，下载文件逐项校验后才启用。
个人模型仅从 ~/.colibri/voice/model-v1 读取。主包仅包含 NCNN 引擎，不包含模型权重。
没有旧包迁移、旧目录识别或模型复用回退；旧模型文件不会自动读取或删除。
用户通过 /voice install 安装模型，/voice uninstall 仅删除个人模型。
当前发布包的识别引擎仅适用于 Linux ARM64。

## 斜杠命令与录音

`/help` 在 App、微信和 REPL 返回命令说明，不调用模型、不写聊天日志或模型上下文。Rust 核心统一识别斜杠命令，未知命令和参数错误在本地提示，不作为普通聊天或 steering 交给模型。运行中 App 的 `/compact` 排队执行，`/time`、MCP 查询和语音管理走本地响应；微信命令回到会话请求队列。终端执行任务时除 `/stop` 外的命令会提示待任务结束重输。

`/voice` 各端均等同 `/voice status`。`/voice record` 在本地 App 或有兼容引擎的 REPL 开始录音，App 与 Fn+空格复用同一流程；录音后先进入草稿，发送后才成为聊天消息。微信不允许远程启动麦克风。没有兼容引擎的平台明确提示不可用，不会因此下载模型。

`/clear` 仅用于 App 清理显示；`/new`、`/set` 仅限掌机终端 REPL；`/quit`、`/exit` 按各终端支持范围退出。其他入口不执行这些终端操作。时间、MCP、语音状态/管理与错误命令的临时回复不恢复为聊天历史；压缩保存实际上下文检查点，停止保存阶段性结论。


### 上下文预算与模型容量
`config.toml` 的 `[session].input_context_tokens` 是通用 token 预算。0或省略时使用当前模型容量；无法识别时使用65,536。每次模型请求前，以上次API实际输入（含缓存）加输出检查80%阈值，不估算新增内容；已知模型的安全容量仍限制预算，上下文超限可压缩重试一次。
App“历史与上下文”编辑通用预算；“模型 → 当前模型窗口”编辑当前API地址、模型ID对应的窗口容量，0撤销人工覆盖。
同目录 `models.json` 格式：
```json
{"models":[{"base_url":"https://api.example/v1","model":"model-id","context_window":131072,"max_output_tokens":16384}]}
```
用户模型文件优先于API元数据，最后使用软件模板或65,536兜底。精确匹配API地址（仅忽略尾部斜杠和/chat/completions）与模型ID。App首次启动创建模板；后续安装升级不覆盖用户文件。未创建文件的CLI也可先调用config.describe，再用config.set创建。
Agent通过 `config.describe(section=context|models)` 查询，`config.validate(section=...,document=...)`校验，`config.set(section=...,document=...)`保存。context只接受`{"input_context_tokens":65536}`，models接受完整容量表并保留无关条目。旧内存字段及旧`[model].input_context_tokens`不兼容。

聊天输入框中/英右侧的绿色细圆环显示最近一次普通模型响应的实际输入+输出占通用上下文预算的比例。每次模型响应后更新，不估算输入中的文字；达到压缩阈值后在下一请求前压缩。没有有效usage或刚完成压缩时为暗色空心环，表示尚未测量，分母仍有容量/兜底预算。录音、转写、菜单及配置编辑时隐藏，回到聊天恢复。
`/clear`仅清理显示，不改变圆环；`/help`、`/time`、MCP查询、`/voice status`及`/stop`不重置用量。`/compact`成功后等待下一次普通模型响应重新测量；摘要请求的usage不是压缩后新上下文的占用。
