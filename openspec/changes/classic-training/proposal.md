# Proposal

## Why

`windows-overlay-poc` 已归档，`desktop-overlay` 契约在 Windows 11 x64 实机上通过验收。但仓库里还没有"训练"这件事：overlay 只画两个圆、累加一个 `hits` 计数器，没有会话、没有计时、没有失手，也没有任何可回顾的单局结果。README 把 MVP 基础体验定义为「后台常驻 + Overlay + Classic 训练 + 训练计时 + 基础统计」，其中 Overlay 已交付，其余部分需要一个能产出可量化成绩的训练引擎。

PoC 同时暴露了一条契约层面的缺口：目标以外的区域全部穿透，因此"点了没中"在物理上不可观测，准确率没有分母。本变更一并修正该契约，使所有点击型训练模式的失手都可以被观测。

## What Changes

- **BREAKING** Overlay 指针契约从「只有目标区域归 overlay」改为「捕获状态决定归属」：overlay 可见（active）时整层接管指针，paused 和 hidden 时整层穿透。
- active 状态为下层桌面增加一层模糊背景，来源为进入 active 时的静态快照；paused 与 hidden 不呈现该背景。用户可通过本地配置关闭。
- 新增 Classic 训练会话：唤出即开局、暂停冻结、隐藏收局；目标在屏幕工作区（不含任务栏）内生成，命中后在该位置重生。
- 新增会话指标：命中、失手、准确率、逐目标反应时间、有效训练时长。
- 新增精简 HUD，呈现当前会话的核心状态，不引入独立训练主窗口。
- 新增本地持久化：配置文件保存偏好，SQLite 保存单局结果；空会话不落库。
- 明确非目标：其他训练模式、灵敏度模拟、系统托盘常驻、设置界面、历史浏览界面、多显示器与 DPI 完善、发布打包。

## Capabilities

### New Capabilities
- `classic-training`: Classic 训练会话的生命周期与计时、目标在工作区内的呈现与重生、按模式声明的命中与失手计分模型、会话指标与 HUD。
- `local-persistence`: 本地配置文件与训练结果的 SQLite 持久化，含空会话的落库策略。

### Modified Capabilities
- `desktop-overlay`: 指针交互归属从「仅交互目标区域」改为「按捕获状态分层」；新增捕获期背景模糊及其用户可关闭的设置项。

## Impact

- 代码：`src/win/overlay.rs`（`WM_NCHITTEST` 路由、`Surface` 增加模糊背景合成与 HUD 绘制）、`src/state.rs`（捕获谓词与会话状态）、`src/hotkeys.rs`（开局/暂停/收局的映射）、新增会话、配置与存储模块。
- 测试：`src/bin/poc_verify.rs` 中三条活跃态"间隙穿透"断言（`overlay-hittest-gap-is-transparent`、`overlay-windowfrompoint-gap-below-overlay`、`overlay-falls-through-gap-click`）在本契约下失效，需改为"活跃态捕获 + 暂停态穿透"的证据。
- 依赖：新增 `rusqlite`、`serde` / `serde_json`，均为 README 技术选型已列项，不引入新框架。
- 文档：`README.md` 中"目标以外的非交互区域尽可能保持鼠标穿透"的表述与新契约不一致，需同步；`docs/poc/windows-11-acceptance-record.md` 的指针结论需标注已被本变更取代。
- CI：不改变现有职责。Linux 逻辑检查与 Windows 构建可以覆盖计分、计时与持久化的确定性逻辑，但桌面指针捕获和模糊外观仍需实机验收。
