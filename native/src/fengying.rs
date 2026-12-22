use encoding_rs::GB18030;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
    process::Command,
};

const DB_NAME: &str = "monster_skills.db";
const DB_SUFFIXES: &[&str] = &[
    "Game/JX3/bin/zhcn_hd/interface/LM#data/!all-users@zhcn_hd/userdata/monster_skills.db",
    "JX3/bin/zhcn_hd/interface/LM#data/!all-users@zhcn_hd/userdata/monster_skills.db",
    "bin/zhcn_hd/interface/LM#data/!all-users@zhcn_hd/userdata/monster_skills.db",
    "zhcn_hd/interface/LM#data/!all-users@zhcn_hd/userdata/monster_skills.db",
    "interface/LM#data/!all-users@zhcn_hd/userdata/monster_skills.db",
    "LM#data/!all-users@zhcn_hd/userdata/monster_skills.db",
    "!all-users@zhcn_hd/userdata/monster_skills.db",
    "userdata/monster_skills.db",
    DB_NAME,
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FengyingSnapshot {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub account: String,
    pub guid: String,
    pub name: String,
    pub region: String,
    pub server: String,
    pub force: i64,
    pub sex: i64,
    pub spirit: i64,
    pub endurance: i64,
    pub time: i64,
    pub levels: BTreeMap<i64, i64>,
    #[serde(default)]
    pub api_role_id: String,
    #[serde(default)]
    pub api_global_id: String,
    #[serde(default)]
    pub api_update_time: i64,
    #[serde(default)]
    pub api_skill_count: i64,
    #[serde(default)]
    pub api_spirit: i64,
    #[serde(default)]
    pub api_endurance: i64,
    #[serde(default)]
    pub remark: String,
    #[serde(default)]
    pub cd: bool,
    #[serde(default)]
    pub cd_remark: String,
    #[serde(default = "default_teach_count")]
    pub teach_count: i64,
    #[serde(default)]
    pub taught_count: i64,
    #[serde(default)]
    pub school_id: String,
    #[serde(default)]
    pub can_treat: bool,
    #[serde(default)]
    pub inventory: Vec<SnapshotSkill>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotSkill {
    pub id: i64,
    #[serde(default)]
    pub level: i64,
}

fn default_teach_count() -> i64 {
    20
}

#[derive(Debug, Clone)]
enum LuaValue {
    String(String),
    Number(f64),
    Bool(bool),
    Table(HashMap<String, LuaValue>),
}

pub fn find_db(root: &Path) -> Option<PathBuf> {
    if root.is_file() && root.file_name().is_some_and(|name| name == DB_NAME) {
        return Some(root.to_path_buf());
    }
    DB_SUFFIXES
        .iter()
        .map(|suffix| root.join(suffix))
        .find(|path| path.is_file())
}

pub fn detect_game_dirs() -> Vec<PathBuf> {
    let mut roots = Vec::new();

    #[cfg(target_os = "windows")]
    {
        for letter in b'C'..=b'Z' {
            let drive = format!("{}:\\", letter as char);
            roots.push(PathBuf::from(&drive).join("SeasunGame"));
            roots.push(
                PathBuf::from(&drive)
                    .join("SeasunGame")
                    .join("Game")
                    .join("JX3"),
            );
            roots.push(PathBuf::from(&drive).join("JX3"));
        }
        for key in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Ok(base) = std::env::var(key) {
                roots.push(PathBuf::from(base).join("SeasunGame"));
            }
        }
        if let Ok(base) = std::env::var("LOCALAPPDATA") {
            roots.push(
                PathBuf::from(base)
                    .join("SeasunGame")
                    .join("Game")
                    .join("JX3"),
            );
        }
        if let Ok(output) = Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                "Get-Process JX3ClientX64 -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty Path",
            ])
            .output()
        {
            let exe = String::from_utf8_lossy(&output.stdout).trim().to_string();
            let mut cursor = Path::new(&exe);
            while !exe.is_empty() {
                if find_db(cursor).is_some() {
                    roots.push(cursor.to_path_buf());
                    break;
                }
                let Some(parent) = cursor.parent() else { break };
                cursor = parent;
            }
        }
    }

    let mut seen = HashSet::new();
    roots
        .into_iter()
        .filter_map(|root| {
            let db_path = find_db(&root)?;
            let identity = db_path.canonicalize().unwrap_or(db_path);
            seen.insert(identity).then_some(root)
        })
        .collect()
}

pub fn read_snapshots(path: &Path) -> Result<Vec<FengyingSnapshot>, String> {
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|error| format!("打开数据库失败：{error}"))?;
    let mut statement = connection
        .prepare("SELECT key, value FROM data")
        .map_err(|error| format!("读取 data 表失败：{error}"))?;
    let rows = statement
        .query_map([], |row| {
            let key: String = row.get(0)?;
            let value: Vec<u8> = row.get(1)?;
            Ok((key, value))
        })
        .map_err(|error| format!("遍历角色快照失败：{error}"))?;

    let mut snapshots = Vec::new();
    for row in rows {
        let (key, bytes) = row.map_err(|error| format!("读取角色记录失败：{error}"))?;
        let Ok((value, _)) = read_lua_value(&bytes, 0) else {
            continue;
        };
        let Some(table) = value.as_table() else {
            continue;
        };
        let record = table.get("d").and_then(LuaValue::as_table).unwrap_or(table);
        if record.get("levels").and_then(LuaValue::as_table).is_none()
            || record.get("spirit").and_then(LuaValue::as_i64).is_none()
        {
            continue;
        }
        snapshots.push(normalize_snapshot(&key, record));
    }
    snapshots.sort_by_key(|snapshot| snapshot.time);
    Ok(snapshots)
}

fn normalize_snapshot(guid: &str, table: &HashMap<String, LuaValue>) -> FengyingSnapshot {
    let levels = table
        .get("levels")
        .and_then(LuaValue::as_table)
        .map(|levels| {
            levels
                .iter()
                .filter_map(|(skill_id, level)| Some((skill_id.parse().ok()?, level.as_i64()?)))
                .collect()
        })
        .unwrap_or_default();
    FengyingSnapshot {
        id: String::new(),
        account: table
            .get("region")
            .and_then(LuaValue::as_string)
            .unwrap_or_default()
            .to_string(),
        guid: table
            .get("guid")
            .and_then(LuaValue::as_string)
            .unwrap_or(guid)
            .to_string(),
        name: table
            .get("name")
            .and_then(LuaValue::as_string)
            .unwrap_or_default()
            .to_string(),
        region: table
            .get("region")
            .and_then(LuaValue::as_string)
            .unwrap_or_default()
            .to_string(),
        server: table
            .get("server")
            .and_then(LuaValue::as_string)
            .unwrap_or_default()
            .to_string(),
        force: table
            .get("force")
            .and_then(LuaValue::as_i64)
            .unwrap_or_default(),
        sex: table
            .get("sex")
            .and_then(LuaValue::as_i64)
            .unwrap_or_default(),
        spirit: table
            .get("spirit")
            .and_then(LuaValue::as_i64)
            .unwrap_or_default(),
        endurance: table
            .get("endurance")
            .and_then(LuaValue::as_i64)
            .unwrap_or_default(),
        time: table
            .get("time")
            .and_then(LuaValue::as_i64)
            .unwrap_or_default(),
        levels,
        api_role_id: String::new(),
        api_global_id: String::new(),
        api_update_time: 0,
        api_skill_count: 0,
        api_spirit: 0,
        api_endurance: 0,
        remark: String::new(),
        cd: false,
        cd_remark: String::new(),
        teach_count: 20,
        taught_count: 0,
        school_id: table
            .get("force")
            .and_then(LuaValue::as_i64)
            .map(|force| force.to_string())
            .unwrap_or_default(),
        can_treat: table
            .get("force")
            .and_then(LuaValue::as_i64)
            .is_some_and(default_can_treat),
        inventory: Vec::new(),
    }
}

fn default_can_treat(school_id: i64) -> bool {
    matches!(school_id, 2 | 4 | 9 | 19 | 24)
}

fn read_lua_value(bytes: &[u8], offset: usize) -> Result<(LuaValue, usize), String> {
    let tag = *bytes
        .get(offset)
        .ok_or_else(|| "Lua 数据不完整".to_string())? as char;
    let mut index = offset + 1;
    match tag {
        's' => {
            let length = u16::from_le_bytes([
                *bytes
                    .get(index)
                    .ok_or_else(|| "Lua 字符串长度缺失".to_string())?,
                *bytes
                    .get(index + 1)
                    .ok_or_else(|| "Lua 字符串长度缺失".to_string())?,
            ]) as usize;
            index += 2;
            let end = index + length;
            let value = decode_text(
                bytes
                    .get(index..end)
                    .ok_or_else(|| "Lua 字符串越界".to_string())?,
            );
            Ok((LuaValue::String(value), end))
        }
        'n' => {
            let end = index + 8;
            let raw = bytes
                .get(index..end)
                .ok_or_else(|| "Lua 数值越界".to_string())?;
            Ok((
                LuaValue::Number(f64::from_le_bytes(raw.try_into().unwrap())),
                end,
            ))
        }
        'b' => {
            let value = *bytes
                .get(index)
                .ok_or_else(|| "Lua 布尔值缺失".to_string())?
                == 1;
            Ok((LuaValue::Bool(value), index + 1))
        }
        't' => {
            let count = u16::from_le_bytes([
                *bytes
                    .get(index)
                    .ok_or_else(|| "Lua 表长度缺失".to_string())?,
                *bytes
                    .get(index + 1)
                    .ok_or_else(|| "Lua 表长度缺失".to_string())?,
            ]) as usize;
            index += 2;
            let mut table = HashMap::with_capacity(count);
            for _ in 0..count {
                let (key, next) = read_lua_value(bytes, index)?;
                index = next;
                let (value, next) = read_lua_value(bytes, index)?;
                index = next;
                table.insert(key.to_key(), value);
            }
            Ok((LuaValue::Table(table), index))
        }
        _ => Err(format!("未知 Lua 类型：{tag}")),
    }
}

fn decode_text(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(value) => value.to_string(),
        Err(_) => GB18030.decode(bytes).0.into_owned(),
    }
}

impl LuaValue {
    fn as_table(&self) -> Option<&HashMap<String, LuaValue>> {
        match self {
            Self::Table(table) => Some(table),
            _ => None,
        }
    }

    fn as_string(&self) -> Option<&str> {
        match self {
            Self::String(value) => Some(value),
            _ => None,
        }
    }

    fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Number(value) => Some(*value as i64),
            Self::String(value) => value.parse().ok(),
            Self::Bool(value) => Some(*value as i64),
            Self::Table(_) => None,
        }
    }

    fn to_key(&self) -> String {
        match self {
            Self::String(value) => value.clone(),
            Self::Number(value) => (*value as i64).to_string(),
            Self::Bool(value) => value.to_string(),
            Self::Table(_) => String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifies_healer_schools_for_planner() {
        assert!(default_can_treat(2));
        assert!(default_can_treat(4));
        assert!(default_can_treat(9));
        assert!(default_can_treat(19));
        assert!(default_can_treat(24));
        assert!(!default_can_treat(1));
        assert!(!default_can_treat(20));
    }
}
