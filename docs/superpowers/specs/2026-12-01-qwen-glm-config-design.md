# Qwen / GLM / MiMo 与接入方式选择

## 范围与预设

Rust核心和掌机C++界面增加三家预设，复用openai_compatible，版本1.1.11。实际Base URL是接入方式唯一依据，不增加重复配置项、不迁移配置或自动切换连接。

| 服务商 | API地址 / 模型 | 订阅地址 / 模型 |
| --- | --- | --- |
| Qwen | https://dashscope.aliyuncs.com/compatible-mode/v1 / qwen-plus | https://token-plan.cn-beijing.maas.aliyuncs.com/compatible-mode/v1 / auto |
| GLM | https://open.bigmodel.cn/api/paas/v4 / glm-4.7 | https://open.bigmodel.cn/api/coding/paas/v4 / glm-4.7 |
| MiMo | https://api.xiaomimimo.com/v1 / mimo-v2.6-pro | https://token-plan-cn.xiaomimimo.com/v1 / mimo-v2.6-pro |

Qwen/MiMo套餐名Token Plan，GLM为Coding Plan。阿里云新Token Plan与旧Coding Plan不是同一入口。MiMo-v2.5已退役，不作为默认模型。

## App与CLI

App双入口服务商表单首行“接入方式 · API / Token Plan”（GLM为Coding Plan），Enter切换并自动填URL。其他服务商不显示开关。切换清空当前表单Key，不缓存两套凭据、不自动失败回退按量付费，沿用保存/回退确认。模型ID保留用户选择，仅当是另一模式默认值时切换对应默认模型。

已保存连接根据URL恢复模式。已知Qwen按量地区/工作空间和MiMo三个套餐地区地址会保留，不擅自换地区；未知手填地址标自定义。表单状态抽到无图形依赖model_connection.hpp，独立C++测试使用同一逻辑。optional Key区分未修改与主动清空，不增加磁盘字段。

CLI configure先选服务商，再为三家选择1普通API/2订阅Plan。默认服务商和模式从当前官方域名/路径识别，同模式保留已有官方地区/工作空间URL。之后确认完整Base URL、模型ID、对应Key，最后摘要确认保存。切换端点不沿用旧Key；COLIBRI_API_KEY环境变量规则不变。:cancel/EOF不落盘，非法选择重新提示。

## 协议与上下文

官方主机必须填Key；域名精确识别，不将伪装后缀识别为官方服务。Qwen/GLM使用max_tokens；MiMo保留max_completion_tokens并用api-key鉴权头。其他接口保留既有行为。图像请求同样适配，实际视觉能力取决于用户配置的模型。

默认Qwen Plus发送enable_thinking:false；GLM-4.7和MiMo-v2.6-pro/flash发送thinking.type:disabled，避免思考工具轮次缺少reasoning_content。其他模型不强行覆盖思考策略。

目录增加qwen-plus（1,000,000上下文/32,768输出）、glm-4.7（200,000/128,000）、MiMo-v2.6-pro/flash（保守按1,000,000上下文/131,072输出）。端点和模型精确匹配，用户models.json覆盖规则不变。Qwen auto动态路由不声明固定窗口，使用用户窗口配置或现有65,536兜底。

## 依据

- https://www.alibabacloud.com/help/en/model-studio/compatibility-of-openai-with-dashscope
- https://help.aliyun.com/zh/model-studio/qwen-plus
- https://docs.bailian.console.aliyun.com/en/model-studio/more-tools
- https://docs.bailian.console.aliyun.com/en/model-studio/token-plan-personal-overview
- https://docs.bigmodel.cn/cn/guide/develop/openai/introduction
- https://docs.bigmodel.cn/cn/guide/models/text/glm-4.7
- https://docs.bigmodel.cn/cn/coding-plan/tool/others
- https://mimo.mi.com/docs/zh-CN/tokenplan/integration/tools-overview
- https://mimo.mi.com/docs/zh-CN/quick-start/summary/model
- https://mimo.mi.com/docs/zh-CN/quick-start/usage-guide/text-generation/deep-thinking

## 验证结果

2026-12-01：207项相关Rust测试通过（模型协议4、configure12、窗口6、目录配置3、runtime154、掌机worker28）。独立C++测试覆盖模式恢复、模型ID、Key清空、手改URL和地区/工作空间识别。Mac Release CLI/worker与C++模拟器编译通过。模拟器连接隔离临时home的worker，实际操作三家API/Plan表单及URL编辑，截图确认切换项与字段映射正确。未注入掌机按键、未改用户配置。尚未打包部署掌机，未用真实Key验证服务商响应。

## 掌机部署

用户已授权部署。继续在Mac既有ARM64 Docker容器编译，不在掌机编译。复制当前工作树到容器独立源码目录，复用已有编译依赖/离线引擎，生成同版本deb并审计清单。安装前确认App未运行，校验配置/模型目录摘要；不重启APPLaunch。安装后核对ARM64可执行文件、版本、依赖和新预设，原有gateway若运行则正常重启加载新worker。用户配置和离线模型不改。

部署完成：Mac现有ARM64容器使用Rust1.94.1（与本机一致）编译CLI/worker，并生成Colibri_1.1.11_m5stack1_arm64.deb。已安装掌机，包含离线语音引擎、不含模型；worker动态依赖无缺失。配置config.toml与用户models.json摘要部署前后一致。原运行gateway已重启，新进程工作目录保留/home/colibri；未重启APPLaunch。安装包同步Downloads/Colibri-1.1.11。
