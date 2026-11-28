# 统一各入口的对话日志生命周期（0.3.6）

所有正式入口共用 Rust TranscriptWriter 的按天日志、跨天轮转、清理、追加锁和文件模式。目录为当前 runtime home 下 transcripts，文件为北京时间日期.jsonl；session_key/model_stream 继续隔离会话和模型流。掌机适配层只处理日志显示、恢复和 /clear 游标，不负责文件名、大小切片或轮转。

公共 writer 提供基于 home + SessionConfig 的创建接口，统一处理 transcript=false 和保留策略。CLI/REPL、gateway、App 均调用它；现有显式 TranscriptWriter::new(path, ...) 仍用于指定路径的测试/调用者，不自动换路径。每日 writer 在写事件前判断日期，跨天时打开新日文件，关闭旧句柄并按同一策略清理。事件时间与选用日期使用同一个时钟采样；关闭后的 writer 不因跨天重新打开。没有新增后台定时器、配置项或迁移脚本。

移除 App transcript_path、open_transcript、按 1MiB/日期事后轮转，以及仅供此用途的 AgentSession::replace_transcript。App 显式传自己的 runtime home，不能退回宿主默认目录。旧时间戳文件保持只读可恢复，不合并、不删除、不新增旧命名分支；统一的读取器继续处理 transcripts 下已有 JSONL。/clear 的按文件字节偏移仍适用，按天新文件从零读取。本次不改变渠道会话隔离或历史共享范围，也不改变权限模型。

按天保留策略仍为软总量预算：当前文件受保护，历史文件在创建/跨天时清理，不承诺当日日志严格限制在预算以内。网关运行日志 gateway.log 不属于对话 JSONL，此次保持原有用途。

验证跨北京时间午夜写入、关闭后不重开、多个独立 writer 同时写同一日文件不丢失/不交错且元数据保留；验证 App 多次进程启动仅使用每日文件、transcript=false 不生成日志、跨重启清屏规则保留。运行完整 Rust 测试、C++ 检查和 Release 构建，部署 Mac/掌机 0.3.6，原个人配置/记忆/已有聊天记录不做迁移或改写。安装包仍不包含用户数据。

## 验证结果

完整 Rust 测试 259 项通过，CMake 检查通过，Mac/ARM64 Release 编译及 0.3.6 打包部署完成。安装路径/文件模式检查通过，包中无个人配置或当前配置凭据。掌机隔离目录实测多次 App worker 进程启动共写每日文件、/clear 后新消息可恢复、旧消息仍在原日志，全部通过。Mac 和掌机个人配置、memory、清屏游标及既有 transcript 文件的完整摘要保持不变，安装后的 ARM64 worker 与构建产物摘要一致，dpkg audit 无异常。网关已重启。

删除未使用的 transcript_path_is_current 辅助函数；保留显式路径 writer 作为通用接口。所有正式入口均调用 for_session(home, SessionConfig)，不额外引入按设备区分的轮转策略。
