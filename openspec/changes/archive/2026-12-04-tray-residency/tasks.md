# Tasks

## 1. 日志与无控制台启动

- [x] 1.1 `src/win/log.rs`：默认路径落到 `paths::data_dir()/aim-anywhere.log`，`AIM_ANYWHERE_POC_LOG` 仍可覆盖；每行保留 `t=<毫秒>` 前缀；超过 1 MiB 时在启动阶段截断；写入同时镜像到 stderr
- [x] 1.2 `src/main.rs` 加 `#![windows_subsystem = "windows"]`，确认 `src/bin/poc_verify.rs` 仍有控制台输出
- [x] 1.3 启动失败路径：热键注册失败时写 `startup_failed reason=… shortcut=…`，并用消息框指名不可用的快捷键；消息框由 `AIM_ANYWHERE_HEADLESS=1` 抑制
- [x] 1.4 `cargo test` 与既有 49 项探针在无控制台的新形态下全过

## 2. 单实例

- [x] 2.1 `src/main.rs`：`CreateMutexW(None, false, "Local\\aim-anywhere.single-instance")`，`ERROR_ALREADY_EXISTS` 时提示并退出码 0；句柄不关闭，随进程释放
- [x] 2.2 探针新增 `second-instance-exits`：已有实例在跑时再启动一个，断言退出码 0、日志无第二条 `session_start`、原实例热键仍可用

## 3. 托盘图标与菜单

- [x] 3.1 新增 `src/win/tray.rs`：`WS_POPUP` 隐藏顶层窗口（类名 `aim-anywhere-tray`）、`NOTIFYICONDATAW` 注册、`Shell_NotifyIconW(NIM_ADD/NIM_DELETE/NIM_MODIFY)`，失败写 `tray_failed error=…`
- [x] 3.2 定义菜单命令 id 常量（显示/隐藏、暂停/继续、模糊、打开数据文件夹、退出）与 `WM_COMMAND` 分发
- [x] 3.3 `track_popup_menu`：每次弹出前按当前状态重建菜单（含 `MF_GRAYED`、`MF_CHECKED`），`SetForegroundWindow` 后 `TrackPopupMenu`，结束后 `PostMessageW(WM_NULL)`；弹菜单前 `drop(app)`，回来再取锁
- [x] 3.4 处理 `RegisterWindowMessageW("TaskbarCreated")` 并重新 `NIM_ADD`（Explorer 重启后图标恢复）
- [x] 3.5 打开数据文件夹用 `ShellExecuteW(open, paths::data_dir())`，目录不存在时先创建

## 4. 命令收敛与退出路径

- [x] 4.1 新增 `enum Command { ToggleShow, TogglePause, ToggleBlur, OpenDataFolder, Exit }` 与 `fn apply(app: &mut App, command: Command)`；`WM_HOTKEY` 两个分支改为产出命令，行为不变
- [x] 4.2 退出收尾合并成一条路径：结束进行中的一局并落库 → 注销热键 → 移除托盘图标 → `PostMessageW(WM_QUIT)`；`WM_CLOSE` 与托盘退出都走它
- [x] 4.3 日志增加 `command source=hotkey|tray name=…`、`tray_installed`、`tray_removed`、`exit reason=close|tray`

## 5. 偏好写入

- [x] 5.1 `src/settings.rs` 新增 `save(path, &Settings) -> io::Result<()>`：读现有 JSON → 只改被管理的键 → 写 `config.json.tmp` → `rename` 覆盖
- [x] 5.2 写失败时保持内存值生效、写 `settings_write_failed path=… error=…`、不打断训练
- [x] 5.3 单元测试：写入后重新 `load` 得到新值；未管理键与不可解析值原样保留；目标目录不可写时返回 `Err` 且不留下半个文件

## 6. 探针与验收

- [x] 6.1 探针新增 `tray-icon-installed`、`tray-menu-actions-logged`、`tray-toggle-hides-overlay`、`exit-finalizes-session`；注入方式为向托盘窗口 `PostMessageW(WM_COMMAND, ...)`
- [x] 6.2 更新 `docs/poc/build.md`：无控制台启动、日志位置与格式、`AIM_ANYWHERE_HEADLESS` 的含义、托盘动作清单
- [x] 6.3 更新 `docs/config.md`：配置文件何时被写入、写失败的行为
- [x] 6.4 `docs/poc/windows-11-acceptance-record.md` 增加手工检查项：托盘图标存在、菜单五项可用、暂停项在隐藏时置灰、切换模糊后重启仍生效、退出后快捷键可被其他程序占用、重启 Explorer 后图标恢复
- [x] 6.5 `cargo fmt` + `cargo clippy --all-targets -- -D warnings` + `cargo test` 全绿，探针全过，CI 首跑绿
  - 本地 `cargo test` 42 passed、clippy 与 fmt 干净；Windows 实机探针 `probe summary passed=58 failed=0`；CI run 47283053274 两个 job 全 success
