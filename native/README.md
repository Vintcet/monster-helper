# GPUI 原生移植

这是从主项目提交 `15ac671` 创建的纯 Rust + GPUI 桌面版工作目录。

当前垂直切片：

- 扫描常见的剑网3安装目录；
- 直接用 Rust 的 SQLite 读取 `monster_skills.db`；
- 解码枫影的 Lua 表序列化数据；
- 在 GPUI 窗口里展示角色快照；
- 可选调用当前 JX3API 的 `GET /monster/records`，按快照里的区服和角色名查询单角色百战记录。

JX3API 查询需要可调用该接口的 LV.2 token。运行程序后，把 token 复制到剪贴板，点击“从剪贴板保存令牌”；token 只通过 GPUI 的系统凭据库接口保存，不落普通配置文件。角色行上的“查询 JX3API”会展示 API 返回的 `skill_energy`、`skill_stamina`、技能重数列表和更新时间。

当前 API 返回的是技能名称，枫影快照保存的是技能 ID；因此这一步先做在线核对和展示，后续要导入本地技能等级还需要补一层“技能名 → 本地技能 ID”的映射。

运行：

```powershell
cargo run --manifest-path native/Cargo.toml
```

