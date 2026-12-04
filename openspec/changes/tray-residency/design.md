# Design

## Context

当前形态（参见 `openspec/specs/desktop-overlay/spec.md` 与 `classic-training` 归档）：

- `src/main.rs` 是控制台程序：`aim-anywhere.exe` 启动后阻塞在一个 Win32 消息循环里，日志通过 `src/win/log.rs` 的 `EventLog` 写到 `AIM_ANYWHERE_POC_LOG` 指定的文件；环境变量没设时写 stderr。
- 叠加窗口（`src/win/overlay.rs` 的 `App`）自己就是热键的接收者，隐藏状态复用一个 `WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED` 的窗口，隐藏时窗口仍在、只是不可见。
- 全局状态是一个 `OnceLock<Mutex<App>>`；窗口过程对 `WM_HOTKEY` / `WM_CLOSE` / `WM_DESTROY` 在锁外处理，其余分支用 `try_lock`。
- `src/settings.rs` 只有读路径（`load`、`from_document`），没有写路径。
- 探针 `src/bin/poc_verify.rs` 通过 `ChildGuard::spawn` 启动 overlay 并给它 `AIM_ANYWHERE_POC_LOG`，然后读那个文件断言；`WM_CLOSE` 被当作"用户退出"的触发器。

约束：不新增第三方 crate（README 的依赖清单是 Rust + windows-rs + SQLite + serde），所以托盘、菜单、单实例、消息框都用 `windows` 已有 API。

## Goals / Non-Goals

**Goals:**

- 一个进程既能当"无窗口常驻"也能当"被探针驱动的被测对象"，两种模式共用同一条代码路径，不需要编译两个变体。
- 托盘菜单与热键触发同一个动作集合，避免两条入口各自漂移（历史上 `Ctrl+Alt+Shift+A` 无反应就是因为只有一条入口且它失败了还静默）。
- 退出只有一条收尾路径，被 `WM_CLOSE`、托盘退出、以及系统结束会话共同使用。

**Non-Goals:**

- 开机自启（注册表 `Run` 项）。它需要卸载路径与"用户没同意就别写注册表"的产品决策，单独一个 change 更干净。
- 托盘右键的完整设置界面、灵敏度配置、历史浏览。托盘只做本 change 声明的五项动作。
- 托盘图标的视觉设计（先用系统标准图标资源 `IDI_APPLICATION` 或内嵌单色位图），品牌化留给发布阶段。

## Decisions

### 1. 托盘回调用一个专用隐藏顶层窗口，不借用叠加窗口

`Shell_NotifyIconW` 需要一个 `HWND` 接收回调消息。三个候选：复用叠加窗口、用 `HWND_MESSAGE` 消息窗口、新建 `WS_POPUP` 隐藏顶层窗口。

选隐藏顶层窗口。理由是 `TrackPopupMenu` 要求调用前 `SetForegroundWindow` 才能可靠地"点外面关闭菜单"，而 message-only 窗口不能成为前台窗口，菜单会点不掉（这是 Win32 上的老问题）。复用叠加窗口则会把"菜单正在跟踪"与"窗口正在捕获点击"这两个状态混在同一个窗口过程里，托盘菜单弹出时叠加层可能正在捕获输入。

窗口 `WS_POPUP`、不带 `WS_VISIBLE`、`WS_EX_TOOLWINDOW`，类名 `aim-anywhere-tray`，与叠加窗口同一个线程，所以 `App` 的 `OnceLock<Mutex<App>>` 仍然只有一把锁。

### 2. 菜单在每次弹出前重建，而不是长期持有 `HMENU`

状态只有三处会变（热键、菜单、会话自身），重建 5 个菜单项的代价可以忽略，而长期持有的 `HMENU` 要在每个状态变化点记得 `CheckMenuItem`/`EnableMenuItem`，迟早漏一处。菜单项状态从 `App` 现场读取：

```
track_popup_menu
  |-- 显示叠加层 / 隐藏叠加层     (phase == Idle ? "显示" : "隐藏")
  |-- 暂停训练 / 继续训练         (隐藏时 MF_GRAYED)
  |-- 模糊背景                   (MF_CHECKED 当 blur_enabled)
  |-- 打开数据文件夹
  |-- 退出
```

`TrackPopupMenu` 会进入自己的模态循环并重入窗口过程，所以必须先 `drop(app)` 再弹菜单，结果回来后再取锁执行命令——与现有 `WM_HOTKEY` 分支"锁外处理"的写法一致。

### 3. 动作收敛成 `enum Command`，热键与托盘都只产出命令

```rust
enum Command { ToggleShow, TogglePause, ToggleBlur, OpenDataFolder, Exit }
```

`WM_HOTKEY` 分支与托盘菜单分支折叠成 `fn apply(app: &mut App, command: Command)`。现在的 `HOTKEY_SHOW_HIDE` / `HOTKEY_PAUSE` 分支体直接搬进去，行为不变，但"热键能做的事"和"托盘能做的事"从此必然一致。

### 4. 单实例用 `Local\` 命名互斥量，重复启动给一次消息框

`CreateMutexW(None, false, "Local\\aim-anywhere.single-instance")`，返回时 `GetLastError() == ERROR_ALREADY_EXISTS` 即已有实例。选 `Local\` 而不是 `Global\`：`RegisterHotKey` 的作用域就是当前会话，跨会话的两个实例并不真的抢热键，用 `Global\` 会让"同一台机器另一个登录用户"被无理由拦住。

重复启动时弹一个 `MessageBoxW`（`MB_ICONINFORMATION`）说明"已有一个 aim-anywhere 在运行"，而不是静默退出。这是用户主动双击图标触发的，不是被动打断，所以不需要对"抢焦点"的顾虑让步。互斥量句柄不 `CloseHandle`，进程退出即释放——这样不存在"互斥量泄漏导致再也起不来"的失败模式。

### 5. 无控制台 + 日志同时写文件与 stderr

`src/main.rs` 顶部加 `#![windows_subsystem = "windows"]`。这是 per-crate-root 属性，所以 `src/bin/poc_verify.rs` 不受影响，探针仍然有控制台可以 `println!`。

`EventLog` 改为：路径来自 `AIM_ANYWHERE_POC_LOG`，否则 `%LOCALAPPDATA%\aim-anywhere\aim-anywhere.log`；每行带 `t=<毫秒>` 前缀（探针依赖这个格式，保持不动）；同时镜像一份到 stderr。没有控制台时 stderr 写入是空操作，成本可忽略，而调试器 / `cmd /c start` 里仍然看得见。文件超过 1 MiB 时在启动阶段截断一次，不在写入路径上判断。

### 6. `WM_CLOSE` 仍然是退出，不改成"隐藏"

叠加窗口没有标题栏、没有关闭按钮、不出现在 Alt-Tab，用户没有任何途径点它的关闭。把它保留为"退出"让探针与文档不用改语义，也让托盘退出与 `WM_CLOSE` 共用同一条收尾路径。真正给用户的隐藏入口是热键与托盘菜单。

### 7. 配置写入用"读-改-写 + 临时文件改名"

`settings::save(path, &Settings)`：读现有文档（读不到就当空对象）→ 只改 `overlay.blur` → 写到同目录的 `config.json.tmp` → `std::fs::rename` 覆盖。

选读-改-写而不是直接序列化整个 `Settings`：将来用户手写的键、以及我们解析不了的值，不会因为一次托盘点击被抹掉（对应 delta 里"Writing preserves unrelated preferences"那条）。选 `rename` 而不是就地写：就地写失败会留下半个文件，下次启动的逐项回落会把用户的全部偏好悄悄重置。

写失败时：内存里的值照常生效（本次运行有效），日志记 `settings_write_failed path=… error=…`，不弹窗。

### 8. 恢复托盘图标依赖 `TaskbarCreated` 消息

Explorer 重启后所有托盘图标消失，系统会广播 `RegisterWindowMessageW("TaskbarCreated")`。托盘窗口过程必须 `RegisterWindowMessageW` 一次并把该动态消息 `==` 判定后重新 `Shell_NotifyIconW(NIM_ADD)`，否则"重启 Explorer 后图标没了、只能去任务管理器杀进程"。

代价是这条路径无法在探针里自动化（要重启 Explorer），所以它会作为一个手工检查项进入验收记录，并附上"重启 Explorer 后图标回来"的说明。

### 9. 探针改为读日志文件，并新增托盘相关的确定性检查

`ChildGuard` 已经通过 `AIM_ANYWHERE_POC_LOG` 指定路径，所以读文件这件事本来就成立——取消控制台只是让 `stderr` 不再有内容。探针新增：

| 检查 | 判据 |
| --- | --- |
| `tray-icon-installed` | 日志有 `tray_installed` 且 `Shell_NotifyIconW` 返回真 |
| `tray-menu-actions-logged` | 通过 `WM_COMMAND` 注入菜单命令 id，日志出现 `command source=tray name=…` |
| `tray-toggle-hides-overlay` | 注入隐藏命令后 `paint_state visible=0` |
| `second-instance-exits` | 再启动一个 exe，退出码 0、日志无第二条 `session_start` |
| `exit-finalizes-session` | 捕获态退出，日志有 `session_end … stored=inserted` 再 `process_exit` |

消息框会阻塞自动化，所以"重复启动的提示框"由环境变量 `AIM_ANYWHERE_HEADLESS=1` 关闭，探针启动子进程时设置它；这是测试开关，不是产品行为。

## Risks / Trade-offs

| 风险 | 缓解 |
| --- | --- |
| 无控制台后，启动阶段崩溃（比如托盘注册失败）用户完全看不见 | 崩溃前把 `startup_failed reason=…` 写进日志；日志路径写进 `docs/poc/build.md` |
| `windows_subsystem = "windows"` 让 `println!` 在某天变成 panic 的来源 | 只允许 `EventLog` 写诊断；`println!` 限定在探针与 `#[cfg(test)]` |
| 托盘图标在某些外壳（第三方任务栏替换）下不出现 | `Shell_NotifyIconW` 失败时写 `tray_failed error=…`，并把菜单动作仍然暴露在热键上，功能不因此丢失 |
| 菜单模态循环期间持锁导致死锁（与早期 `WM_HOTKEY` 死锁同类） | 弹菜单前 `drop(app)`，回来后再取锁；与既有写法一致 |
| 配置写入与读取并发（两个实例、或用户编辑器同时改） | 单实例保证进程内唯一；`rename` 保证读到的永远是完整文件 |
| 探针从此依赖日志文件路径规则 | 路径统一由 `AIM_ANYWHERE_POC_LOG` 覆盖，探针不需要猜默认路径 |

## Migration Plan

1. 先落 `EventLog` 的文件默认路径与 `windows_subsystem`，此时行为等价（探针显式传路径，逐项通过）。
2. 再落单实例与退出收尾合并，跑一次既有 49 项探针，确认没有回归。
3. 最后落托盘图标与菜单，加新检查项；`docs/poc/build.md`、`docs/config.md`、验收记录同步更新。
4. 回滚：本 change 不改数据库 schema，也不改配置文件格式，回滚到上一提交即可，已存的 session 行不受影响。

## Open Questions

- 托盘图标用系统标准图标还是内嵌资源？前者零成本但没有辨识度，后者需要引入 `.rc`/`.ico` 与构建步骤。倾向先标准图标，发布阶段再换。
- 数据文件夹入口打开的是 `%LOCALAPPDATA%\aim-anywhere`（含 `sessions.db` 与 `aim-anywhere.log`），是否需要单独一个"打开历史记录"入口？等历史界面出现再定。
