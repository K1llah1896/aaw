# 配置文件

## 位置

```
%LOCALAPPDATA%\aim-anywhere\config.json
```

`LOCALAPPDATA` 缺失时（极罕见的服务会话）程序不读也不写配置，全部使用内置默认值，并在日志里留下一条 `settings_unavailable` 事件。测试可通过环境变量 `AIM_ANYWHERE_DATA_DIR` 覆盖整个数据目录，程序优先读它。

配置文件是可选的：文件不存在就是"全部默认"，不是错误。文件损坏、不是 JSON、或某个键的值类型不对，都只影响那一个键，其余键照常生效，日志里记一条 `settings_parse_problem` 说明哪一项回落了。

## 键

| 键 | 类型 | 默认值 | 含义 |
|---|---|---|---|
| `overlay.blur` | 布尔 | `true` | 捕获期间是否在目标后面铺一层背景模糊 |
| `sensitivity.active` | 字符串 | 无 | 用哪个 sensitivity profile 训练；缺省时按内置尺度训练 |
| `sensitivity.profiles.<名字>.dpi` | 数字 | 无 | 鼠标 DPI |
| `sensitivity.profiles.<名字>.game_sensitivity` | 数字 | 无 | 游戏内的灵敏度数值 |
| `sensitivity.profiles.<名字>.yaw` | 数字 | 无 | 该游戏在灵敏度 1 时每计数转过的角度（度/计数） |
| `sensitivity.profiles.<名字>.fov` | 数字 | 无 | 水平视野角，仅用于报告"屏幕占视野比例" |
| `sensitivity.profiles.<名字>.cm_per_360` | 数字 | 无 | 直接给出转 360° 需要的鼠标物理距离（厘米），优先于推导 |
| `sensitivity.profiles.<名字>.ads_multiplier` | 数字 | 无 | 开镜灵敏度倍率，只影响报告的开镜 cm/360° |

## 示例

```json
{
  "overlay": {
    "blur": false
  }
}
```

## 灵敏度投影

训练层的几何按游戏的**角度**来算，而不是按桌面像素来算。游戏把鼠标计数换成视角角度：

```
角度 = 计数 x game_sensitivity x yaw
```

桌面指针一个计数走一个像素，所以只要声明一个像素对应 `game_sensitivity x yaw` 度，桌面上的距离就等于游戏里的角度距离。于是整条尺度只有一个派生量：

```
pixels_per_degree = 1 / (game_sensitivity x yaw)
```

DPI **不进入**这个量：DPI 是物理属性，只决定同样角度需要手走多远，也就是 cm/360°：

```
counts_per_360 = 360 / (game_sensitivity x yaw)
cm_per_360     = counts_per_360 / dpi x 2.54
```

给出 `cm_per_360` 时反过来算尺度，不再用 `game_sensitivity` 与 `yaw`：

```
pixels_per_degree = cm_per_360 x dpi / (2.54 x 360)
```

`fov` 只用于报告屏幕占视野的比例（`screen_degrees / fov`），不影响任何尺寸。

## 显示器 DPI 校正

上面的尺度是**按基准 DPI（96）表述的**，也就是配置文件里写的那份数字。真正画目标时用这个尺度乘显示器自身的缩放比：

```
effective_pixels_per_degree = pixels_per_degree x dpi / 96
```

系统把 150% 缩放报告为 `dpi = 144`，于是 144/96 = 1.5，同样的角度在屏幕上占 1.5 倍的像素。`cm_per_360`、`fov` 不受影响：它们是手走多远和视野角，不是像素计数。

日志里两个值都给：

```
profile_active name=cs2 cm_per_360=26.0 pixels_per_degree=45.45 …
session_start started_at_ms=… dpi=144 pixels_per_degree=45.45 effective_pixels_per_degree=68.18 …
```

`pixels_per_degree` 是 profile 级（基准 DPI）的值，`effective_pixels_per_degree` 是这一局实际用的值。两者不一致时，物理测量结果应当对齐后者。

### 手算示例

1600 DPI、游戏灵敏度 `1.0`、`yaw = 0.022`、视野 `106.26`：

- `pixels_per_degree = 1 / 0.022 = 45.45`
- `counts_per_360 = 360 / 0.022 = 16363.6`，`cm_per_360 = 16363.6 / 1600 x 2.54 = 26.0 cm`
- 2560 px 宽的工作区跨 `2560 / 45.45 = 56.3°`，占 `106.26°` 视野的 `0.53`

```json
{
  "overlay": { "blur": true },
  "sensitivity": {
    "active": "cs2",
    "profiles": {
      "cs2": {
        "dpi": 1600,
        "game_sensitivity": 1.0,
        "yaw": 0.022,
        "fov": 106.26
      }
    }
  }
}
```

启动日志里应当出现与上面一致的一行：

```
profile_active name=cs2 cm_per_360=26.0 pixels_per_degree=45.45 screen_degrees=56.3 view_fraction=0.53
```

### 前提与边界

- **一个计数等于一个像素**，前提是 Windows 指针速度保持默认档位、且"提高指针精确度"关闭。指针速度被调到别的档位时，系统会在中间乘一个系数，这套换算就整体差那个倍数；程序读不到也不需要读这个值，需要用户自己保持默认档。
- 程序**不改变**指针增益、不隐藏系统指针、不注入任何输入。它只是把"一个像素 = 多少度"这个换算用在目标尺寸和目标间距上。
- 目标半径 = `target_degrees x pixels_per_degree`，其中 Classic 的 `target_degrees` 是 0.6°；半径被夹在 `[MIN_TARGET_RADIUS, 工作区高度 / 6]` 之间，夹到边界时日志记一条 `scale_limited reason=…`。
- 没有 profile 时的内置尺度是 `70` px/度，Classic 的 0.6° 正好还原成 42 px 半径，与加入灵敏度投影之前完全一致。
- 目标之间的最小间距同样按尺度放大（两倍半径），所以放大灵敏度投影不会让目标叠在一起。

## 回落规则

- 文件不存在 → 全部默认值，不记事件。
- 文件不可读（权限、被占用）→ 全部默认值，记 `settings_read_failed`。
- `overlay` 不是对象 → `overlay.blur` 用默认值。
- `overlay.blur` 不是布尔（`"true"`、`1`、`null` 都算）→ 用默认值。
- 未知键 → 忽略，不报错，读取时也不回写。
- `sensitivity.active` 指向一个不存在的 profile → 全部按内置尺度训练，记 `profile_inactive reason=missing parameter=active`，不会悄悄换用另一个 profile。
- 某个 profile 缺少所选换算需要的参数（`dpi` 加 `game_sensitivity` 与 `yaw`，或 `dpi` 加 `cm_per_360`）→ 记 `profile_inactive reason=missing parameter=<名字>`，按内置尺度训练。
- 某个 profile 的数值不是有限正数（`0`、负数、`NaN`、超过 `180` 的 `fov`）→ 记 `profile_inactive reason=unusable parameter=<名字>`，按内置尺度训练。程序不会把值夹到合法区间再假装那是用户设的数。
- profile 里某个字段不是数字（`"1600"`、`null`）→ 只有那个字段被丢掉，记 `settings_value_ignored key=sensitivity.profiles.<名字>.<字段>`，其余字段照常生效，随后缺哪个参数就报哪个。
- 程序只有在用户主动改设置时才写这个文件（目前唯一的入口是托盘菜单里的「模糊背景」开关），启动和训练都不会凭空写入。

对应的日志事件名：`settings_read_failed`（读失败）、`settings_parse_problem`（整份文档不是合法 JSON）、`settings_value_ignored key=<键>`（单个值类型不对）、`settings_unavailable`（拿不到数据目录，读写都不做）。

## 什么时候写

写只发生在用户改设置的那一刻，不在退出时批量落盘：

1. 读现有文件 → 解析成 JSON 对象（读不到、解析失败、顶层不是对象都当作空对象）→ 保留所有它不认识的键（包括 `overlay` 下别的子键，以及未来版本写的键）→ 只改被管理的那个键。这样旧版本不会把新版本写的偏好抹掉。
2. 写到同目录的 `config.json.tmp`，成功后 `rename` 覆盖 `config.json`。目标目录不存在时先创建。
3. 改名是原子的：进程在写一半时被杀，用户看到的仍是上一份完整文件，不会出现半截 JSON。

写失败时不会打断用户操作：内存里的新值立即生效（本次运行照新设置走），只是没落到磁盘，日志记一条

```
settings_write_failed path=… error=…
```

下次启动读到的是旧值。拿不到数据目录时（`LOCALAPPDATA` 缺失且没设 `AIM_ANYWHERE_DATA_DIR`）不做写入，记 `settings_write_skipped reason=no_data_dir`。成功时记 `settings_written blur=<true|false> path=…`。

## 成绩数据库

```
%LOCALAPPDATA%\aim-anywhere\sessions.db
```

SQLite（内置编译的 `rusqlite`，不依赖系统安装的库），目录不存在时自动创建。数据库的 `user_version` 与每行的 `schema_version` 都写当前版本号，目前是 `3`。

表 `sessions`，一条记录是一局已结束的训练：

| 列 | 类型 | 含义 |
|---|---|---|
| `id` | INTEGER PRIMARY KEY AUTOINCREMENT | 行号，按写入顺序递增 |
| `schema_version` | INTEGER NOT NULL | 写入时的表结构版本，当前为 `3` |
| `mode` | TEXT NOT NULL | 模式标识，Classic 为 `classic` |
| `started_at_ms` | INTEGER NOT NULL | 开局时刻，Unix 毫秒 |
| `duration_ms` | INTEGER NOT NULL | 捕获时长，不含暂停期 |
| `hits` | INTEGER NOT NULL | 命中数 |
| `misses` | INTEGER NOT NULL | 未命中数 |
| `accuracy` | REAL NULL | `hits / (hits + misses)`；无尝试时为 `NULL` |
| `mean_reaction_ms` | INTEGER NULL | 目标出现到命中的平均毫秒数；无命中时为 `NULL` |
| `sensitivity_scale` | REAL NULL | 这一局用的训练尺度（基准 DPI 下的像素/度）；`NULL` 表示写入时还没有灵敏度投影 |
| `monitor_dpi` | INTEGER NULL | 这一局训练所在显示器的 DPI；`NULL` 表示写入时还没有记录它 |

没有命中也没有未命中的一局不写入：它不携带任何信息。写入失败不影响训练，程序记一条 `session_store_failed` 或 `storage_unavailable` 事件后继续。

### 迁移

打开数据库时先读 `user_version`，按它决定做什么：

| 文件里的 `user_version` | 程序的行为 |
|---|---|
| `0` 或 `1` | 建表（已存在则跳过）→ 缺 `sensitivity_scale`、`monitor_dpi` 就 `ALTER TABLE` 补上 → 把 `user_version` 写成 `3`。旧行原样保留。 |
| `2` | 补上 `monitor_dpi` → 把 `user_version` 写成 `3`。旧行原样保留。 |
| `3` | 什么都不改。 |
| 大于 `3` | 什么都不写，日志记 `store_version_unsupported found=<文件里的> supported=3`，本次运行不落库但训练照常。 |

补列这一步不只看版本号，还会实际查一次表结构：版本号已经被写成 `3`、但列没补上的文件也能被修好。

`sensitivity_scale` 为 `NULL` 的行来自更早的版本：那时还没有灵敏度投影，这些局的几何不可比，程序不会替它们编一个尺度。`monitor_dpi` 为 `NULL` 的行同理：写入时还没记录显示器，程序不会替它们猜一个。

## 导出文件

托盘菜单的「导出训练记录」把上表的内容写成 CSV，放在数据库旁边：

```
%LOCALAPPDATA%\aim-anywhere\sessions.csv
```

表头固定，列顺序与 `sessions` 表一致：

| 列 | 来源 | 未知时 |
|---|---|---|
| `started_at` | `started_at_ms` 按当前时区偏移格式化成 `YYYY-MM-DD HH:MM` | 不会未知 |
| `mode` | `mode` | 不会未知 |
| `hits` | `hits` | 不会未知 |
| `misses` | `misses` | 不会未知 |
| `accuracy` | `accuracy`，六位有效数字 | 空字段 |
| `mean_reaction_ms` | `mean_reaction_ms` | 空字段 |
| `duration_ms` | `duration_ms` | 不会未知 |
| `sensitivity_scale` | `sensitivity_scale` | 空字段 |
| `monitor_dpi` | `monitor_dpi` | 空字段 |

未知值写空字段而不是 `-`，这样表格软件会把它们当成缺失数据，而不是一个字符串。`mode` 里如果出现逗号、引号或换行，整个字段会加双引号，内部的双引号写两遍。

写入方式和配置文件一样：先写 `sessions.csv.tmp`，成功后 `rename` 覆盖 `sessions.csv`。所以上一次导出的内容会整份被替换，不会残留旧行；中途被杀就只剩下那份 `.tmp`，`sessions.csv` 还是上一次的完整文件。导出成功后程序会打开这个文件（`ShellExecuteW` 的 `open` 动词）；无头模式下跳过这一步，日志记 `history_export_reveal_skipped reason=headless`。

导出只读数据库，不改它：同一份数据导出多少次，`sessions.db` 的字节都不变。
