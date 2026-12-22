use crate::fengying::{FengyingSnapshot, SnapshotSkill};
use lz_str::{compress_to_base64, decompress_from_base64};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::BTreeMap, fs, path::PathBuf};

const FILE_NAME: &str = "roles.json";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct StorageFile {
    version: u32,
    #[serde(default)]
    snapshots: Vec<FengyingSnapshot>,
}

pub fn path() -> PathBuf {
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(local_app_data)
            .join("MonsterHelper")
            .join(FILE_NAME);
    }
    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join(FILE_NAME)
}

pub fn load() -> Result<Vec<FengyingSnapshot>, String> {
    let file = path();
    if !file.is_file() {
        return Ok(Vec::new());
    }
    let bytes = fs::read(&file).map_err(|error| format!("读取角色库失败：{error}"))?;
    let data: StorageFile = serde_json::from_slice(&bytes)
        .map_err(|error| format!("解析角色库失败：{}：{error}", file.display()))?;
    Ok(deduplicate(data.snapshots))
}

pub fn save(snapshots: &[FengyingSnapshot]) -> Result<(), String> {
    let file = path();
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("创建角色库目录失败：{error}"))?;
    }
    let data = StorageFile {
        version: 1,
        snapshots: deduplicate(snapshots.to_vec()),
    };
    let bytes =
        serde_json::to_vec_pretty(&data).map_err(|error| format!("编码角色库失败：{error}"))?;
    let temp = file.with_extension("json.tmp");
    fs::write(&temp, bytes).map_err(|error| format!("写入角色库失败：{error}"))?;
    fs::rename(&temp, &file).map_err(|error| format!("替换角色库失败：{error}"))?;
    Ok(())
}

/// Produces the same compressed Base64 format as the Vue application and a role shape it can read.
pub fn export_json(snapshots: &[FengyingSnapshot]) -> Result<String, String> {
    let roles = deduplicate(snapshots.to_vec())
        .iter()
        .map(to_legacy_role)
        .collect::<Vec<_>>();
    let data = json!({
        "roles": {
            "roles": roles,
            "accountOrder": account_order(snapshots),
        }
    });
    let json = serde_json::to_string(&data).map_err(|error| format!("导出角色库失败：{error}"))?;
    Ok(compress_to_base64(&json))
}

/// Accepts both legacy lz-string Base64 exports and readable JSON snapshots.
pub fn import_json(input: &str) -> Result<Vec<FengyingSnapshot>, String> {
    let trimmed = input.trim();
    let json_text = if trimmed.starts_with('{') || trimmed.starts_with('[') {
        trimmed.to_owned()
    } else {
        let decoded = decompress_from_base64(trimmed)
            .ok_or_else(|| "无法解压导入内容，请粘贴旧版导出码或角色 JSON。".to_owned())?;
        String::from_utf16(&decoded).map_err(|error| format!("导入内容不是有效文本：{error}"))?
    };
    let data: Value =
        serde_json::from_str(&json_text).map_err(|error| format!("导入角色库失败：{error}"))?;

    if let Some(snapshots) = data.get("snapshots").and_then(Value::as_array) {
        let decoded: Vec<FengyingSnapshot> =
            serde_json::from_value(Value::Array(snapshots.clone()))
                .map_err(|error| format!("快照 JSON 格式不匹配：{error}"))?;
        return Ok(deduplicate(decoded));
    }

    let roles = data
        .get("roles")
        .and_then(|roles| roles.get("roles"))
        .and_then(Value::as_array)
        .ok_or_else(|| "导入文件里没有角色数据。".to_owned())?;
    let converted = roles.iter().filter_map(from_legacy_role).collect();
    Ok(deduplicate(converted))
}

pub fn merge(
    mut existing: Vec<FengyingSnapshot>,
    incoming: Vec<FengyingSnapshot>,
) -> Vec<FengyingSnapshot> {
    existing.extend(incoming);
    deduplicate(existing)
}

fn to_legacy_role(snapshot: &FengyingSnapshot) -> Value {
    let skills = snapshot
        .levels
        .iter()
        .map(|(id, level)| json!({ "id": id, "level": level }))
        .collect::<Vec<_>>();
    let inventory = snapshot
        .inventory
        .iter()
        .map(|skill| json!({ "id": skill.id, "level": skill.level }))
        .collect::<Vec<_>>();
    let id = if snapshot.id.is_empty() {
        format!("fengying-{}", snapshot.guid)
    } else {
        snapshot.id.clone()
    };
    json!({
        "id": id,
        "account": account_name(snapshot),
        "server": snapshot.server,
        "name": snapshot.name,
        "schoolId": if snapshot.school_id.is_empty() { Value::Null } else { Value::String(snapshot.school_id.clone()) },
        "gender": if snapshot.sex == 2 { "female" } else { "male" },
        "canTreat": snapshot.can_treat,
        "skills": skills,
        "inventory": inventory,
        "remark": snapshot.remark,
        "cd": snapshot.cd,
        "cdRemark": snapshot.cd_remark,
        "teachCount": snapshot.teach_count,
        "taughtCount": snapshot.taught_count,
        "fengyingGuid": snapshot.guid,
        "snapshotTime": snapshot.time * 1000,
        "snapshotSource": "fengying",
    })
}

fn from_legacy_role(role: &Value) -> Option<FengyingSnapshot> {
    let name = string(role, "name");
    let server = string(role, "server");
    if name.is_empty() || server.is_empty() {
        return None;
    }
    let mut levels = BTreeMap::new();
    for skill in role
        .get("skills")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let id = integer(skill, "id");
        let level = integer(skill, "level");
        if id > 0 {
            levels.insert(id, level);
        }
    }
    let inventory = role
        .get("inventory")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let id = integer(item, "id");
            (id > 0).then_some(SnapshotSkill {
                id,
                level: integer(item, "level"),
            })
        })
        .collect();
    let id = string(role, "id");
    let guid = string(role, "fengyingGuid");
    let gender = string(role, "gender");
    Some(FengyingSnapshot {
        id,
        account: string(role, "account"),
        guid,
        name,
        region: String::new(),
        server,
        force: 0,
        sex: if gender == "female" { 2 } else { 1 },
        spirit: 0,
        endurance: 0,
        time: integer(role, "snapshotTime") / 1000,
        levels,
        api_role_id: String::new(),
        api_global_id: String::new(),
        api_update_time: 0,
        api_skill_count: 0,
        api_spirit: 0,
        api_endurance: 0,
        remark: string(role, "remark"),
        cd: boolean(role, "cd"),
        cd_remark: string(role, "cdRemark"),
        teach_count: role.get("teachCount").and_then(Value::as_i64).unwrap_or(20),
        taught_count: integer(role, "taughtCount"),
        school_id: role
            .get("schoolId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        can_treat: boolean(role, "canTreat"),
        inventory,
    })
}

fn string(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn integer(value: &Value, key: &str) -> i64 {
    value
        .get(key)
        .and_then(Value::as_i64)
        .or_else(|| value.get(key).and_then(Value::as_str)?.parse().ok())
        .unwrap_or_default()
}

fn boolean(value: &Value, key: &str) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn account_name(snapshot: &FengyingSnapshot) -> &str {
    if snapshot.account.is_empty() {
        &snapshot.region
    } else {
        &snapshot.account
    }
}

fn account_order(snapshots: &[FengyingSnapshot]) -> Vec<String> {
    let mut accounts = snapshots
        .iter()
        .map(account_name)
        .filter(|account| !account.is_empty())
        .map(str::to_owned)
        .collect::<Vec<_>>();
    accounts.sort();
    accounts.dedup();
    accounts
}

fn deduplicate(snapshots: Vec<FengyingSnapshot>) -> Vec<FengyingSnapshot> {
    let mut merged = BTreeMap::<String, FengyingSnapshot>::new();
    for snapshot in snapshots {
        let key = if !snapshot.guid.is_empty() {
            format!("guid:{}", snapshot.guid)
        } else {
            format!("role:{}:{}", snapshot.server, snapshot.name)
        };
        match merged.remove(&key) {
            Some(current) => merged.insert(key, combine(current, snapshot)),
            None => merged.insert(key, snapshot),
        };
    }
    let mut result: Vec<_> = merged.into_values().collect();
    result.sort_by(|a, b| {
        account_name(a)
            .cmp(account_name(b))
            .then(a.name.cmp(&b.name))
    });
    result
}

fn combine(current: FengyingSnapshot, incoming: FengyingSnapshot) -> FengyingSnapshot {
    let (mut winner, other) = if incoming.time >= current.time {
        (incoming, current)
    } else {
        (current, incoming)
    };
    if other.api_update_time > winner.api_update_time {
        winner.api_role_id = other.api_role_id.clone();
        winner.api_global_id = other.api_global_id.clone();
        winner.api_update_time = other.api_update_time;
        winner.api_skill_count = other.api_skill_count;
        winner.api_spirit = other.api_spirit;
        winner.api_endurance = other.api_endurance;
    }
    if winner.id.is_empty() {
        winner.id = other.id;
    }
    if winner.account.is_empty() {
        winner.account = other.account;
    }
    if winner.region.is_empty() {
        winner.region = other.region;
    }
    if winner.api_role_id.is_empty() {
        winner.api_role_id = other.api_role_id;
    }
    if winner.api_global_id.is_empty() {
        winner.api_global_id = other.api_global_id;
    }
    if winner.api_update_time == 0 {
        winner.api_update_time = other.api_update_time;
    }
    if winner.api_skill_count == 0 {
        winner.api_skill_count = other.api_skill_count;
    }
    if winner.api_spirit == 0 {
        winner.api_spirit = other.api_spirit;
    }
    if winner.api_endurance == 0 {
        winner.api_endurance = other.api_endurance;
    }
    if winner.remark.is_empty() {
        winner.remark = other.remark;
    }
    winner.cd |= other.cd;
    if winner.cd_remark.is_empty() {
        winner.cd_remark = other.cd_remark;
    }
    if winner.teach_count == 0 {
        winner.teach_count = other.teach_count;
    }
    if winner.taught_count == 0 {
        winner.taught_count = other.taught_count;
    }
    if winner.school_id.is_empty() {
        winner.school_id = other.school_id;
    }
    winner.can_treat |= other.can_treat;
    if winner.inventory.is_empty() {
        winner.inventory = other.inventory;
    }
    winner
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(guid: &str, time: i64, name: &str) -> FengyingSnapshot {
        FengyingSnapshot {
            id: String::new(),
            account: "账号".to_owned(),
            guid: guid.to_owned(),
            name: name.to_owned(),
            region: "账号".to_owned(),
            server: "区服".to_owned(),
            force: 0,
            sex: 1,
            spirit: time,
            endurance: time,
            time,
            levels: BTreeMap::new(),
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
            school_id: String::new(),
            can_treat: false,
            inventory: Vec::new(),
        }
    }

    #[test]
    fn merge_keeps_latest_snapshot_and_preserves_local_fields() {
        let mut old = snapshot("a", 1, "旧");
        old.remark = "本地备注".to_owned();
        let mut new = snapshot("a", 2, "新");
        new.levels.insert(123, 5);
        let result = merge(vec![old], vec![new]);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].name, "新");
        assert_eq!(result[0].remark, "本地备注");
        assert_eq!(result[0].levels.get(&123), Some(&5));
    }

    #[test]
    fn merge_keeps_newer_api_energy_when_fengying_snapshot_is_newer() {
        let mut api = snapshot("a", 10, "角色");
        api.api_role_id = "api-role".to_owned();
        api.api_update_time = 100;
        api.api_spirit = 23_456;
        api.api_endurance = 12_345;
        let fengying = snapshot("a", 20, "角色");

        let merged = merge(vec![api], vec![fengying]);
        assert_eq!(merged[0].time, 20);
        assert_eq!(merged[0].api_update_time, 100);
        assert_eq!(merged[0].api_role_id, "api-role");
        assert_eq!(merged[0].api_spirit, 23_456);
        assert_eq!(merged[0].api_endurance, 12_345);
    }

    #[test]
    fn round_trips_legacy_compressed_role_data() {
        let mut source = snapshot("a", 2, "角色");
        source.account = "主账号".to_owned();
        source.remark = "角色备注".to_owned();
        source.cd = true;
        source.levels.insert(30592, 10);
        source.inventory.push(SnapshotSkill {
            id: 30592,
            level: 11,
        });
        let exported = export_json(&[source]).unwrap();
        assert!(!exported.starts_with('{'));
        let decoded = import_json(&exported).unwrap();
        assert_eq!(decoded[0].guid, "a");
        assert_eq!(decoded[0].account, "主账号");
        assert_eq!(decoded[0].remark, "角色备注");
        assert!(decoded[0].cd);
        assert_eq!(decoded[0].levels.get(&30592), Some(&10));
        assert_eq!(decoded[0].inventory[0].level, 11);
    }

    #[test]
    fn imports_uncompressed_snapshot_json() {
        let source = vec![snapshot("a", 2, "角色")];
        let json = serde_json::to_string(&StorageFile {
            version: 1,
            snapshots: source,
        })
        .unwrap();
        assert_eq!(import_json(&json).unwrap()[0].guid, "a");
    }
}
