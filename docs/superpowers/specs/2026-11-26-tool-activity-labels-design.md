# 工具分类状态文字（0.3.9）

用户已选 A 视觉方案但要求暂不应用，本轮仅调整工具活动文字，不修改 App 的字体/颜色/动效/布局。

公共 Rust activity 映射按工具命名空间分类，内部稳定 stage ID 供回调使用，中文 label 集中定义，供设备协议及 stop 阶段性结论共用，避免两处状态文案不一致。文件：处理文件；命令运行/轮询/取消：执行命令/等待命令/停止命令；记忆：处理记忆；技能：使用技能；搜索：搜索信息；图片：理解图片；任务：整理任务；硬件（hardware/serial/gpio/i2c/spi）：访问硬件；MCP（含 discovery）：调用 MCP。未知扩展仍回退调用工具。思考、压缩状态不变。不增加工具权限、配置或模型请求。

从 session execute_tool_call 提取类别判定至小型公共 activity 模块，设备端仅转换展示，stop 使用同一标签。编译并运行现有 execution_control 测试验证取消结论/协议未退化；不为简单字符串映射编写重复实现的测试。发布版本 0.3.9，编译 Mac/ARM64，打包部署；A 方案保持预览待确认状态，不对用户数据做迁移。

## 验证

现有 execution_control 六项回归全部通过，C++ 检查及 Mac/ARM64 Release 编译、Debian 打包/路径检查通过；安装包未包含个人配置或当前凭据。已部署 Mac/掌机 0.3.9。真机临时 home 的实际 memory.list 调用发出“思考中 → 处理记忆 → 思考中”，验证从核心到设备协议的分类提示生效。个人配置、记忆、原 transcript 与清屏游标哈希保持不变；设备安装 worker 的哈希与 Release 产物相符。A 视觉样式未应用。

## 文案补充（0.3.10）

按用户要求，将 searching_web 的中文展示由“搜索信息”改为“网络搜索”，仅改公共 label，不改工具选择或视觉方案。等待命令仍严格对应 shell.poll：后台需要 shell.run 的 background=true，由模型显式选择；不会因前台命令执行时间长而自动变成等待。shell.poll 的 wait_ms 默认 0，最大 5000ms，提示可能瞬间被下一阶段覆盖。编译 Mac/ARM64、打包部署，做文案协议验证，不为单个可逆文案新增镜像单元测试。

0.3.10 文案补充已完成 Mac/ARM64 编译、Debian 打包/安装路径/凭据检查并部署。真机临时 home、fake 模型及无效搜索引擎的实际 web.search 调用返回“思考中 → 网络搜索 → 思考中”，没有调用外部搜索 API。个人配置、memory、transcript 和清屏游标哈希不变，安装 worker 与 Release 哈希相符。只读检查最近 2MiB 日志：52 次前台 shell.run，无 background=true 或 shell.poll；未修改后台机制。
