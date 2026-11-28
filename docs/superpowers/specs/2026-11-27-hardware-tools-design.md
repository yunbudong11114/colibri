# 硬件工具结果与执行语义

先设计后修改。延续 Memory/文件工具优化，本次完成后检查代码结构并编译、测试、打包、部署掌机，重启 gateway。发行版 0.3.14；不 push，不修改个人配置或记忆。不改 App 外观和快捷键。

## 行为

- serial.read 增加 encoding=auto|text|hex（默认 auto）。UTF-8 可用时返回文本；非法 UTF-8 或明确指定 hex 时返回十六进制，不用替换字符破坏原始数据。返回 bytes_read、实际编码、请求编码、已知凭据脱敏标志和 data。读取后的数据消费不会通过“再次读串口”恢复，长结果完整保存为可回读 JSON。若含已知凭据则先对原始字节脱敏再编码，bytes_read 仍表示实际消费的字节数；不把脱敏后的数据冒充未修改原始字节。
- serial.write 增加文本/hex 输入（默认 text），所有参数在写设备前校验。成功仅表示 transport_written、bytes_written 和 execution_confirmed=false；不冒充远端执行成功。
- hardware.probe/devices 与 GPIO/I2C/SPI 结果复用合法 JSON 大结果投影，不直接截断 JSON。控制器响应明确 controller_acknowledged=true，不宣称实际物理效果已验证。
- 传输错误带阶段信息：已写入字节数、已消费的部分读取数据、outcome_unknown；已发送请求后的超时、取消、格式错误不得自动重试。明确控制器拒绝与结果未知的区别。保留真实 error_type，原始错误另附操作状态。
- 等待设备锁与 IO 使用短周期可取消等待，保持原超时预算。部分读出后失败也保留已消费字节。无后台自动重试、无新权限流程、无额外配置。

## 结构

hardware.rs 只负责设备/协议/有界 IO；hardware_tools.rs 负责参数、编码和模型结果投影；tools.rs 保留工具注册与分派。使用已有 tool_archive 与 StreamRedactor，不再复制归档或脱敏实现。Memory 的查询与提交已经分别在 memory_tools.rs 和 memory_tools/edit.rs，保留必要拆分，不引入通用插件框架或新解释器。

## 验证与部署

PTY 模拟串口验证二进制/中文、长结果回读、写入前拒绝非法 hex、控制器往返、已发请求后超时未知、取消与部分写入信息。测试只用模拟设备，不操作实际 GPIO 等接口。检查错误 JSON 可解析、无额外自动设备调用、cap/timeout 生效。执行完整 Rust 测试与 C++ App 构建、ARM release、包路径/权限/个人凭据检查，保留掌机配置/Memory/历史，安装后确认版本、gateway 和微信状态。真实外接硬件未连接时不得宣称全部物理设备验证通过。

结构复核补充：原设备锁仅进程内有效，App worker 与 gateway 可跨进程访问同一串口。改为在设备 FD 上获取可取消、带超时的 advisory lock，配置 termios 和收发均在锁内；不同设备不再被全局进程锁串行化。锁不新增权限校验，只有遵循相同 advisory lock 的访问者得到互斥，不能保证约束外部任意程序。

## 结构复核与发布结果

- 注册分派保留在 tools.rs；Memory 查询、Memory 提交、硬件参数/结果、硬件传输各自集中在明确模块。未按单个工具创建框架或多层适配器。
- StreamRedactor 供文件、前台命令与后台日志共享；tool_archive 供 Shell/skill、网络搜索、MCP、硬件大结果共享。协议边界保留：后台 job 日志不复制第二份归档，硬件状态不被文本裁剪掩盖。
- Rust 全套 301 项测试通过；后补硬件 IO 单元 3 项与硬件工具集成 4 项定向回归通过。C++ native build、ARM release 与 Debian 包检查通过，包不含个人配置或已配置凭据。
- 已安装 Colibri 0.3.14-m5stack1；ARM worker SHA-256 与构建产物一致。真机隔离 FakeModel 验证 Memory/索引/版本、编辑验证、二进制 PTY；原生 App 渲染与长按退出通过，测试后恢复启动器和亮度。未测试外接实物 GPIO/I2C/SPI，不把控制器模拟当成物理效果验证。
- gateway 已重启，保留原工作目录 /；最终 PID 333411、healthy、微信 online、poll successes=1/errors=0。本轮设备 QA、脚本和暂存包已清理。没有 push 或修改个人凭据。
- 安装包：cardputer-zero/dist/Colibri_0.3.14_m5stack1_arm64.deb，53,286,072 字节。
