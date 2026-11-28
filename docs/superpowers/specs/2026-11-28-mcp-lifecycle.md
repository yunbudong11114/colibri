# MCP 连接与命令收口

版本保持 1.1.11。每个 Colibri 进程独立管理 MCP，同进程的会话共享连接；App、REPL、gateway 不跨进程共享。

## 生命周期

以服务配置完整内容标识连接，逐服务互斥串行操作，服务之间不共用操作锁。首次普通对话发现工具并缓存；工具调用复用连接。空闲 120 秒由维护线程释放连接，保留工具目录；后续调用重新初始化。单次操作独立 30 秒超时。断开后清理连接，下次操作可重连，绝不自动重放工具调用。发现失败采用 5 到 60 秒退避，后续对话重试。配置更新移除或变更的服务释放旧连接，未变更服务保留。进程正常退出清理子进程；Linux 本地 MCP 子进程设置父进程退出信号；正常退出通过进程级清理释放全部连接。App 查询在单独工作线程执行，最多同时一个，避免阻塞界面协议循环。

## 命令

Rust 核心统一解析 /mcp（列表与状态）、/mcp tools NAME、/mcp reconnect NAME，用户命令仅保留上述三种；旧 list_tools/list_resources/list_prompts/call_tool/read_resource/get_prompt 语法已在斜杠命令收口中删除。新版 tools 命令输出工具名与简短说明，避免在小屏铺满 JSON schema；reconnect 返回连接结果和工具数量。旧语法保留原始 JSON 输出。本地处理，不进入模型历史；App、REPL、gateway 共用。列表不发起连接，状态区分未连接、已连接、连接失败。App 菜单显示同一状态。命令执行期间不注入 steering。

## 工具发现

保留 8 服务限制。固定 mcp.search / mcp.call 两个模型入口，共享工具目录，失败可重试，手动重连后下一轮对话使用新目录；不再按工具数量动态暴露 schema。

## 验证

覆盖连接复用、空闲释放、失败退避、配置变化、命令解析、无自动重放及工具目录刷新；运行 Rust 测试及编译检查。

## 实施结果

已实现进程内连接池、120 秒空闲回收（5 秒扫描）、配置变更清理、5–60 秒发现退避和手动重连。App 协议查询使用独立线程，目录读取不等待执行中的调用。Linux 子进程由常驻启动线程创建，设置父进程退出信号。命令与状态复用 Rust 实现，无新增配置项和主题色，版本仍为 1.1.11。

验证：309 项 Rust 测试通过；包含 HTTP 复用、空闲回收、失败不重放、失败退避、目录刷新、stdio 跨线程复用、未配置模型查询且不创建聊天历史。LVGL 回归验证带参数 MCP 命令绕过模型引导，并保持已有输入、编辑、录音安装行为。macOS / ARM64 Rust release 与两端 C++ 界面编译通过，git diff --check 通过。本次未重新打包、部署或重启网关。

## 固定工具入口与缓存前缀（后续修订）

取消按工具数量切换及动态 schema 暴露机制。无论未配置、连接失败或发现了多少 MCP 工具，模型的顶层工具集合始终固定为 mcp.search 和 mcp.call；具体 MCP 名称、状态、schema 不放入这两个入口的描述。目录以完整工具名排序，搜索按相关度和完整名稳定排序，返回 server、tool、description、inputSchema。搜索结果作为普通工具消息追加，由既有归档与压缩流程管理。

mcp.call 参数为 server、tool、arguments；Rust 检查服务和工具存在，依据发现的 inputSchema 校验 arguments，未通过不得向 MCP 发送调用。使用独立 JSON Schema 校验库而非手写部分标准实现，关闭 HTTP 和本地文件引用解析，支持文档内引用；无法解析或无效 schema 明确报错，不降级为无校验。错误只输出字段路径和校验规则，不回显可能包含凭据的输入值。旧模型历史仍可读取，但旧 mcp.SERVER.TOOL 调用不再执行，返回 unknown_tool 并要求通过 mcp.search/call 重新调用。

连接池、空闲释放、重试、查询斜杠命令保持不变。无额外发现专用模型调用，模型可将搜索与其他工具放在同批；首次使用未知工具通常需要一次搜索再调用，已有上下文中有准确 schema 时可直接调用。新增 schema 校验依赖需实测二进制体积变化。版本保持 1.1.11，先测试与本机编译，不自动部署。

验证覆盖：0/少量/大量/失败/重连后的顶层工具定义完全相同，搜索前后及目录排序变化不改变定义，搜索排序稳定，合法和非法参数、必填、枚举、嵌套、数组、组合及本地引用，未知服务/工具和无效 schema，失败调用不发送远端请求，以及原有连接生命周期回归。

## 固定入口实施结果

已完成固定入口、稳定搜索排序、参数校验缓存及旧调用分发兼容。校验代码独立在 `colibri-rust/src/mcp/schema.rs`，使用 jsonschema 0.33（关闭默认网络/文件解析并显式拒绝外部引用），不回显参数值。搜索结果使用通用工具结果归档，保留完整 schema 按需读取。

312 项 Rust 测试全部通过，macOS / Linux ARM64 release 编译通过，git diff --check 通过。掌机 worker 5250656 字节，较改造前 3347736 字节增加 1.81 MiB；macOS worker 4746688 字节。依赖下载使用临时 Cargo home 和官方源，未更改用户全局 Cargo 配置。版本 1.1.11，本次未重新打包、部署或重启网关。

## 掌机打包部署

2026-11-28 已重新打包并通过 ADB 安装到 CardputerZero-cbb28b8d。版本 1.1.11-m5stack1，安装包 6558636 字节（6.25 MiB），SHA-256 `a69a343765df85561346e6907d5d8d2d65764cd63fbe393811373a2db29b11d6`。下载目录与 cardputer-zero/dist 已更新。商店安装路径、权限和 desktop 引用检查通过，未打包用户配置/记忆/日志及离线模型权重。包内与设备 worker SHA-256 均为 `e8503bb24f92e0f160cc0571b0b7cea165f6375cd00daa050d08e5fb989ba664`。

21:17:00（UTC+08:00）gateway 重启，PID 35313，随后状态 healthy、Weixin online，轮询成功且无错误。安装前后配置、memory 和 workspace 共 153 文件 SHA-256 一致。离线语音状态就绪，继续复用 /var/lib/colibri/voice/legacy。设备临时安装包已清理。

## 配置格式收口与 Agent 自助配置

用户明确要求不兼容旧方式：只接受独立 JSON 文档 `{"mcpServers":{"服务名":{...}}}`，不存在文件视为 `{"mcpServers":{}}`。删除旧数组、config.toml 内嵌 servers、settings.json 内嵌 servers 的读取与迁移；旧输入报错且不自动改写文件。config.toml 仅保留 mcp.config_path。默认目录不变，版本仍为 1.1.11。

每项支持 description、url 或 command、args、env、headers，以及可选 type（stdio/http/streamable-http/streamable_http）。HTTP 使用标准 headers 配置 Authorization 等鉴权，删除旧 token 字段。明确拒绝未知字段和旧 SSE 类型；不实现 OAuth 或变量占位符展开。禁止覆盖客户端管理的 MCP/传输头，校验头名和换行字符。配置解析统一为按名称排序的内部 Server 列表；不改连接池及固定 mcp.search/call。

新增稳定核心工具 config.describe(section=mcp)、config.validate(section=mcp, document可选)、config.check(section=mcp, server)。describe 返回当前实际绝对路径、格式字段、无凭据示例、当前服务名称，以及读取→保留原服务追加→候选校验→原子写入→连接验证流程。validate 可验证候选 JSON 或磁盘文件，不输出凭据；check 重新读取已保存配置并初始化目标服务、列出工具，复用 MCP 核心操作，不经 shell 或斜杠命令。工具定义不含用户路径或配置值，具体说明只在工具结果中追加；不提供自动增删改整套管理接口。已有文件工具负责编辑与原子保存。配置文件限制 1 MiB。

config 工具放在独立模块，App/REPL/gateway 共用；状态文字统一使用“读取配置 / 校验配置 / 检查 MCP”。配置读取错误不回显文件内容或凭据。MCP HTTP headers 的敏感值必须加入现有脱敏系统。

验证新格式、旧格式拒绝、未知字段/类型/冲突配置、headers 和凭据脱敏、磁盘重载及主配置不改写、三个配置工具的候选校验/实际路径/新文件读取与真实模拟服务检查。更新 README，运行完整 Rust 回归并编译两端；本轮不自动部署、不重写掌机用户文件。

实现补充：files.write 对当前 MCP 配置路径先校验再原子写入（0600），files.patch 在替换前校验最终文档、继续使用原有原子更新及冲突检查；不改变其他文件写入行为。Agent 被明确要求优先局部 patch 现有文件，避免将读取时脱敏的凭据覆盖回去。config 工具随 files 分类提供，不新增 tools.enabled 配置类别；已有显式工具列表无需修改。

## 新配置格式实施结果

已完成仅 mcpServers 格式、headers 鉴权、旧数组/内嵌配置/token 的拒绝及迁移代码删除。新增 config_tools.rs，按需描述当前绝对路径、校验候选/磁盘配置、读取已保存文件并连接检查。已更新 README、配置热重载测试和 stdio/HTTP 集成用例。MCP 文件的文件工具写入先校验再原子更新，失败保留原文件；鉴权头及 Bearer 内容参与脱敏。

314 项 Rust 测试通过，macOS 和 Linux ARM64 release 编译通过，git diff --check 通过。一次并行构建期间原有模型元数据后台刷新用例超时，构建结束后重跑完整回归通过，未修改该测试。版本仍为 1.1.11。本阶段未打包、部署或重写掌机用户配置；掌机目前仍运行上次已部署版本。
