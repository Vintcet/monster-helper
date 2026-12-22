# GPUI 原生移植

这是从主项目提交 `15ac671` 创建的纯 Rust + GPUI 桌面版工作目录。

目前已实现：

- 扫描常见的剑网3安装目录，直接用 Rust 的 SQLite 读取 `monster_skills.db`，解码枫影的 Lua 表序列化数据并展示角色快照；
- 可选调用当前 JX3API 的 `GET /monster/records`，按快照里的区服和角色名查询单角色百战记录；
- 本地角色库（`%LOCALAPPDATA%\MonsterHelper\roles.json`）、旧版导出码/JSON 导入导出、统计、首领进度、地图和三人队伍规划；
- 角色详情可展开本地技能重数和背包技能书，JX3API 查询结果单独保存。

JX3API 查询需要可调用该接口的 LV.2 token。运行程序后，把 token 复制到剪贴板，点击“从剪贴板保存令牌”；token 只通过 GPUI 的系统凭据库接口保存，不落普通配置文件。角色行上的“查询 JX3API”会展示 API 返回的 `skill_energy`、`skill_stamina`、技能重数列表和更新时间。

技能目录会从原项目使用的 `https://node.jx3box.com/monster/skills` 加载，用于建立“技能名 → 本地技能 ID”映射。查询结果会逐条标记已匹配、未匹配和名称歧义；点击“应用已匹配技能到当前窗口”只会更新内存中的当前快照，未匹配项保持不变，程序不会写回枫影数据库。

已迁移精耐计算：应用 JX3API 技能重数后，界面会同时显示 Rust 规则计算值，便于和 API 的 `skill_energy` / `skill_stamina` 对照。当前计算覆盖新版基础值、首领全收集系数和传功分档。重数收集分档官方未公布，5 份快照反推的余量也不是一套固定分档，当前未计入该项。

尚未迁移：原版的搜索/排序、角色手动编辑、统计列配置和完整设置等界面交互；OCR 截图识别按此前约定不在范围内。地图接口过期时只展示历史地图，不参与本周规划。

运行：

```powershell
cargo run --manifest-path native/Cargo.toml
```
