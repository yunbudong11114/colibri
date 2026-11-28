# 删除产品历史兼容分支

## 范围与原则
版本保持 1.1.11。删除不再使用的产品配置、数据布局和包名迁移，不修改消息展示、权限策略和用户数据。旧格式不自动转换；使用旧配置时明确拒绝，不能静默忽略。

仅处理实际编入 Rust worker 或进入 deb 的安装逻辑。未打包的 Python 参考实现、实验目录不清理；测试与说明仅作配套更新。

## 删除
- settings.json 自动合并、归档和配置备份分支。
- ~/.local/share/colibri-cardputer 搬迁、布局标记与 COLIBRI_CARDPUTER_HOME 环境变量。
- colibri-cardputer 包名冲突与替换声明。
- 已失效的 tools.default_permission、tools.execution、shell.deny、files.roots、memory.max_recall_topics 配置接纳。
- 编入 worker 但没有有效入口的 speech 配置字段。默认不编入发布包的 api-speech 特性与实验源码保留。

## 保留
- 首次运行的有效默认配置初始化及原子写入。
- 当前日志与压缩检查点的读取恢复：现有 stop、工具结果等仍依赖这些路径。
- MCP 协议版本协商、模型 API 互操作、网关重连及进程恢复。
- 对旧凭据文件的脱敏保护；不删除用户旧文件。

## 验证
覆盖旧设置不再迁移、废弃配置明确报错且不泄露秘密、当前全权限工具执行、有效设置保留注释。运行完整 Rust 测试，编译 Mac 与 ARM，检查新 deb 无维护脚本、无旧包名替换声明、无模型载荷。发布目录更新同名安装包。

## 完成验证
320 项 Rust 测试通过；Mac 与 Linux ARM release 编译成功。新 deb 安装路径及权限检查通过，control 仅有 control/md5sums，无维护脚本、旧包名 Conflicts/Replaces，也无模型权重。下载目录及 dist 已更新；未部署掌机，未修改用户配置、记忆和日志。
