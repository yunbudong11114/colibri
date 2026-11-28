# 斜杠命令与录音入口收口

版本保持 1.1.11。先完成核心识别，再由入口处理设备能力，禁止命令落入 steering 或模型普通消息。新增 Rust slash 模块统一解析命令及参数，未知命令、错误参数本地返回提示；绝对文件路径等包含多级 / 的输入仍可作为正常消息。

MCP 用户命令只保留 /mcp、/mcp tools NAME、/mcp reconnect NAME。删除旧 list_tools/list_resources/list_prompts/call_tool/read_resource/get_prompt 语法及无人使用的资源/提示操作分支。Agent 仍使用固定 mcp.search/call。

/voice 各端统一为 status，支持 status/install/uninstall/record。record 只由本地 App 或有兼容引擎的本地 REPL 执行，App 快捷键与命令复用录音处理；微信/远程会话返回不支持远程录音，Mac 无引擎明确不可用。录音和转写只是草稿，未经用户发送不得进入上下文或聊天日志。掌机终端改用 /voice record，保留录音交互中的 /cancel，Enter 完成；/voice help 可展示本地说明。

核心 steering 拒绝除 /stop 外的任何斜杠命令。App 的 /time、MCP、语音管理和未知命令走本地响应；/compact 在忙碌时排队执行，告知已排队，不能作为补充消息。gateway 的所有斜杠命令回到正常请求队列，核心本地执行而不变成 steering。终端执行中的 /stop 立即取消，其他命令明确提示待任务结束重输，不静默吞掉或发给模型。/clear 仍是 App 显示操作，/new /set /quit /exit 仍按终端支持范围处理；其他入口明确拒绝，不发给模型。

日志规则保持：时间、MCP、语音管理和非法命令只显示临时本地响应；compact 记录真实压缩检查点，stop 记录阶段性结论；原有聊天持久化不变。查询/状态不改变工具定义及缓存前缀。App 增加命令录音入口时仍需进行录音可用性、忙碌与安装状态检查；复用既有语音键方法，不复制录音逻辑。

验证统一解析、所有入口运行时拒绝命令 steering、compact 排队后真实执行、未知命令不调用模型/不记聊天、MCP旧语法拒绝及新语法可用、/voice含义统一与record草稿/远端拒绝、快捷键等价。完整 Rust 回归和两端编译；本轮不自动部署。

用户追加要求检查旧代码与旧依赖：本轮清理范围为当前 Rust 核心和掌机前端的有效构建路径。删除旧 MCP 用户操作分支、旧直接工具名 mcp.SERVER.TOOL 的执行兼容分支，以及被统一入口替代的解析/录音交互重复代码。历史文件不删除，旧工具调用如果再次出现返回明确 unknown_tool，模型需重新搜索后通过 mcp.call 调用。检查 Cargo 直接依赖与实际引用，不盲删协议实现、第三方许可证、测试基准或仍参与构建的依赖；有证据的未使用依赖才移除。

## 实施结果

新增 slash.rs 集中识别，核心 steering 拒绝非 stop 命令，App 本地查询/错误即时返回、compact 排队，gateway 命令通过原会话队列执行，终端忙碌命令明确告知未执行。MCP 用户入口仅三种，删除旧操作分支和旧直接工具名执行兼容。voice bare/status 含义统一，record 复用 App 语音键及终端共享确认流程；平台无引擎优先明确提示不可用，保留显式兼容模型覆盖目录。

删除旧 MCP 资源/提示操作、旧 RPC 斜杠语法、旧工具名分发分支、终端重复录音交互、未使用 ClearCommand 常量及过时提示；更新帮助和 README。14 个 Cargo 直接依赖均查到实际 Rust 引用，没有新增或删除依赖；不对全局系统包作卸载操作。

317 项 Rust 测试通过，包含运行中 compact 实际排队压缩、命令不进入 steering/模型消息、原有 stop/steering 行为和旧 MCP 语法拒绝。SDL 原生 UI 检查通过：命令录音、语音键共用交互，无模型配置时本地命令可用，既有编辑/语音安装流程保持正确。macOS 和 ARM64 Rust release、两端 C++ 界面编译通过，git diff --check 通过。版本仍为 1.1.11；本轮未重新打包、部署或修改掌机用户文件。

## 部署前帮助补全

用户要求确认帮助完整性：App 帮助补充 /voice help；终端专属 /new、/set、/quit、/exit 及录音交互 /cancel 单独标注适用范围，不能让用户误以为可在 App 聊天框执行。仅改现有帮助文本，不增加菜单页或主题色。重新编译掌机界面并纳入本次部署。

## /help 统一入口

用户追加 /help：核心提供静态命令说明，App/微信/REPL 统一支持，不调用模型、不写入模型上下文或聊天历史。App 通过现有 local_reply 即时显示；gateway 按已有命令队列返回；终端任务执行中也可直接查看帮助，不作为 steering。内容列明 App/终端/本地录音的适用范围。App 帮助页加入 /help，终端启动提示列出 /help。纳入本次部署，版本不变。

## 最终掌机部署与天气 MCP

2026-11-28 已部署包含 /help 的最终 1.1.11-m5stack1 包，6569198 字节（约 6.57 MB），SHA-256 `858b7129b8b632790619b130489fc279d0106356e14021f9834d12375e2e3282`。下载目录和 cardputer-zero/dist 均更新。包内、设备 worker SHA-256 均为 `9021e819169851baf2a0a8c832a8e36ff8fc5fa37bea01190b5e84b74fd28ffe`。安装路径/文件模式/desktop 检查通过，317 项测试通过，两端 release 编译通过。

原 mcp.json 为无服务的空数组，已在设备本次配置操作中备份并一次性改为新 mcpServers 文档，添加 weather（https://mcp.pianam.cn/weather-mcp/mcp），0600、colibri 所有；没有给程序加兼容或迁移逻辑。使用设备当前 Colibri 原生客户端实际执行 /help 和 /mcp reconnect weather 成功，发现 query_weather 一个工具；本轮未运行天气查询，留给用户手动测试。App 帮助已补齐 /help、/voice help 与标注作用范围的终端专属命令。

22:09:14 UTC+08:00 gateway 重启，PID 35478，healthy、Weixin online、轮询成功无错误。主配置、memory 和 workspace 共 152 文件安装前后 SHA-256 一致（用户授权修改的 mcp.json 除外）；离线语音继续就绪并复用 legacy 模型。设备临时安装包已删除。
