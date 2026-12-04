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

## 示例

```json
{
  "overlay": {
    "blur": false
  }
}
```

## 回落规则

- 文件不存在 → 全部默认值，不记事件。
- 文件不可读（权限、被占用）→ 全部默认值，记 `settings_read_failed`。
- `overlay` 不是对象 → `overlay.blur` 用默认值。
- `overlay.blur` 不是布尔（`"true"`、`1`、`null` 都算）→ 用默认值。
- 未知键 → 忽略，不报错，读取时也不回写。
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

SQLite（内置编译的 `rusqlite`，不依赖系统安装的库），目录不存在时自动创建。数据库的 `user_version` 与每行的 `schema_version` 都写当前版本号，目前是 `1`。

表 `sessions`，一条记录是一局已结束的训练：

| 列 | 类型 | 含义 |
|---|---|---|
| `id` | INTEGER PRIMARY KEY AUTOINCREMENT | 行号，按写入顺序递增 |
| `schema_version` | INTEGER NOT NULL | 写入时的表结构版本，当前为 `1` |
| `mode` | TEXT NOT NULL | 模式标识，Classic 为 `classic` |
| `started_at_ms` | INTEGER NOT NULL | 开局时刻，Unix 毫秒 |
| `duration_ms` | INTEGER NOT NULL | 捕获时长，不含暂停期 |
| `hits` | INTEGER NOT NULL | 命中数 |
| `misses` | INTEGER NOT NULL | 未命中数 |
| `accuracy` | REAL NULL | `hits / (hits + misses)`；无尝试时为 `NULL` |
| `mean_reaction_ms` | INTEGER NULL | 目标出现到命中的平均毫秒数；无命中时为 `NULL` |

没有命中也没有未命中的一局不写入：它不携带任何信息。写入失败不影响训练，程序记一条 `session_store_failed` 或 `storage_unavailable` 事件后继续。
