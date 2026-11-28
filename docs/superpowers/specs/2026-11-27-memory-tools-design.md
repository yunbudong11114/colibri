# Memory 工具可靠性与续读优化

先设计后修改代码。本次仅 Memory 工具，不修改硬件、不改变 App 的 Memory 只读菜单，也不更改长期记忆自动加载策略。CLI、REPL、gateway、App 共用 Rust 实现。

## 读取与检索

- memory.read 复用 files.read 的流式脱敏、行范围、字符偏移与续读接口。小文件仍一次返回纯文本；有界大页返回内容、后续偏移与 memory.read 可直接使用的参数。可选 include_version 返回文件 SHA-256；未要求版本不额外扫描整文件。版本和内容需检测读取过程中变化，不能把两个版本当同一份文件。
- memory.list 保留 SOUL/USER/MEMORY/INDEX 固定顺序，再按 topic 名排序。默认最多 50 项，最多 200 项，after 使用上页标签；有界候选，不收集全部 topic。小列表保留纯文本；分页时返回明确后续标签。不存在的 topics 可为空，其他读取异常明确报错。
- memory.search 仍明确搜索 INDEX.md，不默默升级成全库搜索。流式读取，每行有限内存；缺失/不可读与无匹配分别返回。max_results 默认沿用 memory.max_search_results，最多 100；start_line 续查，命中附近片段。数量或结果窗口达到上限时明确 truncated/next_start_line；超长行等无法可靠继续时明确限制，不假装完整搜索。

## 写入

在共享 Memory 根目录加跨进程锁；append 和 replace 均通过同目录临时文件、sync、原子 rename，避免并发追加交错或写坏原文件。追加内容在已有尾部缺少换行时插入换行。允许 expected_sha256 检查旧版本；文件不存在时版本用 missing；不匹配则不写入。返回 applied、目标、前后版本、大小与建议长度，不重读整文件到内存。保留 SOUL/USER 1000、MEMORY 2000 字符的提示，不新增强制权限或长度规则。停止前检查取消；已提交修改不回滚。

Topic 可额外提供 index_description，在同一次工具调用内显式维护 INDEX.md 中 `- [topic](topics/topic.md): description` 条目，不依靠模型另发一次调用。描述必须单行、有界，非 topic 目标不能指定。Topic 与索引先分别准备，再依次原子替换；这不是跨文件事务。若 topic 已写入、索引失败或取消，返回明确 applied=true / index_updated=false，避免再次追加 topic；记录实际状态和下一步。expected_index_sha256 可选用于索引冲突检测。未提供描述不自动猜测、不修改索引。

锁与原子替换复用 Unix config_io 基础设施，覆盖当前 macOS/Linux 支持平台；不引入依赖或本地数据库。对非 Unix 平台明确报告写入功能不支持，不能退化为不安全替换。Memory 工具实现从 tools.rs 抽出为 memory_tools.rs，目标解析仍保持固定文件/topic 语义，不增加权限限制。

## 验证

中文长文件分页拼接、凭据跨页脱敏、版本冲突不修改原文、并发追加无丢失、错误与无结果区分、搜索续查无遗漏、列表顺序和多页完整、topic 与索引一起更新及索引提交失败的部分成功状态、取消不产生后续写入。使用隔离临时 Memory，不触碰用户真实记忆；不调用付费模型，不自动部署。

代码组织：查询与公共版本辅助放 memory_tools.rs；写入准备/提交放 memory_tools/edit.rs，按读写职责拆分，不为每个工具增加一层框架。索引搜索使用一个额外匹配的前瞻，确认还有结果才要求下一页，避免刚好达到上限时产生无意义的额外模型调用。

## 验收与发布

已完成。Memory 独立测试覆盖 6 个场景，另补索引部分成功/取消和锁等待取消单元测试；全套回归通过。已在掌机安装的 0.3.14 ARM worker 中用隔离 FakeModel 验证 topic/索引联合写入和版本读取，不触碰真实 Memory。App Memory 菜单仍只读，没有新增设置。原有个人配置、Memory、会话历史和显示边界 34 个文件在安装前后校验一致。
