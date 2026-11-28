# 执行状态风格本地对比

只制作本地预览，不修改正式样式、不编译部署安装包。使用生产 C++/LVGL View、现有字体/配色/320×170 布局生成预览，截图内容为固定演示数据，无用户记录或凭据。辅助 harness 放在忽略的 build 目录，输出截图和可切换对比页在 outputs。

参考 Carbon Inline loading（次级正文、与被替换内容同位置）、Fluent Spinner（简短具体文字、局部等待不阻塞其他区域）、Material Progress indicators（未知耗时使用不定进度、同类任务保持一致）、Primer Spinner（不能只靠动效表达状态）。参考不意味着照搬网页尺寸：保持 Colibri 独立发送者标签、无嵌套卡片、输入区可用；状态文字与正式白色正文形成对比且保持可读。

A：次级灰绿状态文字、尾部三点，最轻。B：前置小型圆环、次级文字，强调工具活动。C：短竖线、次级文字、尾部三点，依靠形状进一步区分。D：状态文字下方短细轨道，使用不定进度片段而非虚构百分比。每版预览思考、执行、压缩和正式回复对比，允许本地切换与缩放。仅适配原生元素，不引入组件库到应用。

资料：
- https://www.carbondesignsystem.com/building-blocks/core/components/inline-loading/specifications
- https://github.com/carbon-design-system/carbon-website/blob/main/src/pages/components/inline-loading/usage.mdx
- https://fluent2.microsoft.design/components/web/react/core/spinner/usage
- https://m2.material.io/components/progress-indicators
- https://primer.style/product/components/spinner/

## 本地交付

已用实际 View/LVGL 桌面库渲染 A/B/C/D 四版；每版提供思考、执行、压缩的 GIF/静态帧及正式回复 PNG。只在本地 build 目录创建 renderer，未改正式应用样式、未打包、未安装掌机。对比页在 outputs/2026-11-26-status-style-preview/index.html，支持正式回复/上下对照、状态切换、1×/2×/3×与动效开关。

浏览器验证四版素材均加载成功（320px 原始宽度），正式回复、压缩状态、上下对照、1×和关闭动效切换有效。截图比较图为 comparison.png。建议优先评估 A 的克制程度与 C 的形状区分；B/D 保留为不同加载指示语言的对照，不在未知耗时时虚构百分比。
