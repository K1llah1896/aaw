# Proposal

## Why

应用目前只能从控制台启动，关掉控制台就等于关掉训练，而且没有任何可见的入口告诉用户它还在运行。验收时就吃过这个亏：用户按下 `Ctrl+Alt+Shift+A` 没反应，真实原因是进程早已不在，但没有任何界面能看出这一点。Classic 训练已经能把一局完整地跑完并落库，现在缺的是一个让进程可以长期留在后台的用户界面。

## What Changes

- 应用以无控制台进程启动，诊断日志写入用户数据目录，而不是标准输出；正常启动不再弹出一个随进程生死而消失的黑窗口。
- 常驻后台：隐藏叠加层后进程继续运行，托盘图标是它的可见标志。
- 托盘图标与菜单，菜单项反映当前状态：
  - 显示 / 隐藏叠加层（与 `Ctrl+Alt+Shift+A` 等价）
  - 暂停 / 继续训练（与 `Ctrl+Alt+Shift+P` 等价，隐藏时禁用）
  - 模糊背景开关（勾选状态即当前配置，切换后写回配置文件）
  - 打开数据文件夹
  - 退出
- 单实例：已有实例在运行时，第二次启动直接退出，不抢热键、不覆盖对方的日志。
- 退出路径统一：托盘退出与窗口关闭走同一段收尾代码，先结束进行中的一局（落库），再注销热键、移除托盘图标。
- **BREAKING** 启动方式：`aim-anywhere.exe` 不再向控制台打印任何东西。日志改为文件，`docs/poc/build.md` 与探针里读标准输出的地方都要跟着改。

## Capabilities

### New Capabilities

- `tray-residency`: 应用作为无窗口后台进程存活、以托盘图标提供入口、拒绝重复启动，以及从托盘退出时的收尾契约。

### Modified Capabilities

- `local-persistence`: 偏好目前只被读取，从不被写入。托盘切换模糊背景需要一个"改动即落盘、下次启动仍然生效"的写入路径。

## Impact

- 代码：`src/main.rs`（无控制台入口、单实例、托盘消息循环）、新增 `src/win/tray.rs`（`Shell_NotifyIconW` + 菜单）、`src/win/overlay.rs`（收尾路径合并、注入托盘动作）、`src/settings.rs`（新增写入）、`src/win/log.rs`（日志改为写文件并带时间戳）。
- 构建：`Cargo.toml` 增加 `windows_subsystem = "windows"`；`Win32_UI_Shell`、`Win32_UI_WindowsAndMessaging` 的 feature 补全。
- 依赖：不新增第三方 crate，托盘与菜单都用 `windows` crate 已有的 Win32 API。
- 探针：`src/bin/poc_verify.rs` 目前依赖 overlay 的 stdout 日志，改为读日志文件；退出检查改为观察托盘移除与进程终止。
- 文档：`docs/poc/build.md`（日志位置、无控制台启动）、`docs/config.md`（配置文件现在会被写入，说明何时写、写失败怎么办）。
- 不涉及：开机自启（留待后续 change）、设置界面、灵敏度配置。
