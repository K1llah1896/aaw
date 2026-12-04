# Proposal

## Why

`aim-anywhere` 的核心体验依赖于在普通桌面应用之上显示训练层，同时不抢夺前台焦点，并让目标区域和底层窗口保持预期的鼠标交互。仓库目前没有实现或验证这些 Windows 行为；先以 Windows 11 x64 实机完成范围受限的 PoC，可在投入 Classic 训练和数据功能之前确认技术可行性与兼容边界。

## What Changes

- 定义普通桌面窗口场景下 Overlay 的可验证行为与明确不支持边界。
- 规划 Windows 11 x64 实机验收，检查透明置顶、非激活显示、全局快捷键、目标区域输入、非交互区域穿透，以及隐藏/暂停/退出后的输入恢复。
- 区分实机交互验收与 CI 可承担的构建、逻辑自动化检查；CI 结果不作为窗口行为的实机证明。
- 将 PoC 结论作为后续 Classic 训练阶段的决策门；本变更不实现完整产品或训练模式。

## Capabilities

### New Capabilities
- `desktop-overlay`: 定义普通桌面场景中 Overlay 的显示、控制和鼠标交互行为，作为后续训练功能的基础能力。

### Modified Capabilities

无。

## Impact

- OpenSpec：新增 `desktop-overlay` 能力的 PoC 范围规格、设计决策和验收任务。
- 后续可能涉及 Rust/Win32 窗口、输入与快捷键集成；本变更只规划和验证 PoC，不预先锁定具体 API 或依赖。
- 验收基线：Windows 11 x64 实机、普通桌面应用窗口；Windows 10、独占全屏、安全桌面及受保护显示表面不属于本轮通过条件。
