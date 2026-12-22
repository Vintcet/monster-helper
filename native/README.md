# GPUI 原生移植

这是从主项目提交 `15ac671` 创建的纯 Rust + GPUI 桌面版工作目录。

当前垂直切片：

- 扫描常见的剑网3安装目录；
- 直接用 Rust 的 SQLite 读取 `monster_skills.db`；
- 解码枫影的 Lua 表序列化数据；
- 在 GPUI 窗口里展示角色快照；
- 可选调用当前 JX3API 的 `GET /monster/records`，按快照里的区服和角色名查询单角色百战记录。

JX3API 查询需要可调用该接口的 LV.2 token。运行程序后，把 token 复制到剪贴板，点击“从剪贴板保存令牌”；token 只通过 GPUI 的系统凭据库接口保存，不落普通配置文件。角色行上的“查询 JX3API”会展示 API 返回的 `skill_energy`、`skill_stamina`、技能重数列表和更新时间。

技能目录会从原项目使用的 `https://node.jx3box.com/monster/skills` 加载，用于建立“技能名 → 本地技能 ID”映射。查询结果会逐条标记已匹配、未匹配和名称歧义；点击“应用已匹配技能到当前窗口”只会更新内存中的当前快照，未匹配项保持不变，程序不会写回枫影数据库。

已迁移基础精耐计算：应用 JX3API 技能重数后，界面会同时显示 Rust 规则计算值，便于和 API 的 `skill_energy` / `skill_stamina` 对照。当前计算覆盖基础值、同重数收集和首领全收集系数；传功分档和背包技能书还未迁移。

运行：

```powershell
cargo run --manifest-path native/Cargo.toml
```

