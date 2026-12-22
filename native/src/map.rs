use reqwest::blocking::Client;
use serde::Deserialize;
use std::{
    collections::HashMap,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const BOSS_URL: &str = "https://node.jx3box.com/monster/boss";
const EFFECT_URL: &str = "https://node.jx3box.com/monster/effects";
const MAP_URL: &str = "https://cms.jx3box.com/api/cms/app/monster/map";

#[derive(Debug, Clone)]
pub struct WeeklyMap {
    pub id: i64,
    pub start: String,
    pub updated_at: String,
    pub enabled: bool,
    pub floors: Vec<MapFloor>,
}

#[derive(Debug, Clone)]
pub struct MapFloor {
    pub floor: usize,
    pub boss_id: i64,
    pub boss_name: String,
    pub skills: Vec<i64>,
    pub effect_id: i64,
    pub effect_name: String,
    pub effect_description: String,
    pub can_get_buff: bool,
    pub level_state: i64,
}

#[derive(Debug, Deserialize)]
struct DataEnvelope<T> {
    #[serde(default)]
    code: i64,
    #[serde(default)]
    msg: String,
    #[serde(default)]
    data: Vec<T>,
}

#[derive(Debug, Default, Deserialize)]
struct BossRaw {
    #[serde(rename = "dwNpcID", default)]
    id: i64,
    #[serde(rename = "szName", default)]
    name: Option<String>,
    #[serde(rename = "szSkill", default)]
    skills: Option<Vec<i64>>,
}

#[derive(Debug, Default, Deserialize)]
struct EffectRaw {
    #[serde(rename = "nID", default)]
    id: i64,
    #[serde(rename = "szName", default)]
    name: String,
    #[serde(rename = "szDescription", default)]
    description: String,
}

#[derive(Debug, Deserialize)]
struct WeeklyEnvelope {
    #[serde(default)]
    code: i64,
    #[serde(default)]
    msg: String,
    data: WeeklyRaw,
}

#[derive(Debug, Deserialize)]
struct WeeklyRaw {
    #[serde(default)]
    id: i64,
    #[serde(default)]
    start: String,
    #[serde(default, rename = "updated_at")]
    updated_at: String,
    #[serde(default)]
    enable: bool,
    #[serde(default)]
    data: Vec<FloorRaw>,
}

#[derive(Debug, Deserialize)]
struct FloorRaw {
    #[serde(rename = "dwBossID", default)]
    boss_id: i64,
    #[serde(rename = "nEffectID", default)]
    effect_id: i64,
    #[serde(rename = "bCanGetBuff", default)]
    can_get_buff: bool,
    #[serde(rename = "nLevelState", default)]
    level_state: i64,
}

pub fn fetch_weekly_map() -> Result<WeeklyMap, String> {
    let client = Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|error| format!("无法创建地图客户端：{error}"))?;
    let bosses: DataEnvelope<BossRaw> = get_json(&client, BOSS_URL)?;
    if bosses.code != 0 {
        return Err(format!("读取首领目录失败 {}：{}", bosses.code, bosses.msg));
    }
    let effects: DataEnvelope<EffectRaw> = get_json(&client, EFFECT_URL)?;
    if effects.code != 0 {
        return Err(format!(
            "读取效果目录失败 {}：{}",
            effects.code, effects.msg
        ));
    }
    let response: WeeklyEnvelope = get_json(&client, MAP_URL)?;
    if response.code != 0 {
        return Err(format!(
            "读取本周地图失败 {}：{}",
            response.code, response.msg
        ));
    }
    let boss_map = bosses
        .data
        .into_iter()
        .filter_map(|boss| {
            boss.name
                .map(|name| (boss.id, (name, boss.skills.unwrap_or_default())))
        })
        .collect::<HashMap<_, _>>();
    let effect_map = effects
        .data
        .into_iter()
        .map(|effect| (effect.id, (effect.name, effect.description)))
        .collect::<HashMap<_, _>>();
    let floors = response
        .data
        .data
        .into_iter()
        .enumerate()
        .map(|(index, floor)| {
            let (boss_name, skills) = boss_map
                .get(&floor.boss_id)
                .cloned()
                .unwrap_or_else(|| (format!("未知首领 {}", floor.boss_id), Vec::new()));
            let (effect_name, effect_description) = effect_map
                .get(&floor.effect_id)
                .cloned()
                .unwrap_or_default();
            MapFloor {
                floor: index + 1,
                boss_id: floor.boss_id,
                boss_name,
                skills,
                effect_id: floor.effect_id,
                effect_name,
                effect_description,
                can_get_buff: floor.can_get_buff,
                level_state: floor.level_state,
            }
        })
        .collect();
    Ok(WeeklyMap {
        id: response.data.id,
        start: response.data.start,
        updated_at: response.data.updated_at,
        enabled: response.data.enable,
        floors,
    })
}

pub fn is_usable_current_week(weekly_map: &WeeklyMap) -> bool {
    weekly_map.enabled && !weekly_map.floors.is_empty() && is_current_week(&weekly_map.start)
}

pub fn is_current_week(start: &str) -> bool {
    is_current_week_at(start, SystemTime::now())
}

fn is_current_week_at(start: &str, now: SystemTime) -> bool {
    let Some(start_day) = start.get(0..10).and_then(parse_day) else {
        return false;
    };
    let Ok(elapsed) = now.duration_since(UNIX_EPOCH) else {
        return false;
    };
    // The game week turns over at 06:00 China Standard Time (UTC+8) on Monday.
    let local_seconds = elapsed.as_secs().saturating_add(8 * 60 * 60);
    let today = (local_seconds / 86_400) as i64;
    let seconds_today = local_seconds % 86_400;
    let weekday_from_monday = (today + 3).rem_euclid(7);
    let mut expected_start = today - weekday_from_monday;
    if weekday_from_monday == 0 && seconds_today < 6 * 60 * 60 {
        expected_start -= 7;
    }
    start_day == expected_start
}

fn parse_day(value: &str) -> Option<i64> {
    let mut parts = value.split('-');
    let year = parts.next()?.parse::<i64>().ok()?;
    let month = parts.next()?.parse::<i64>().ok()?;
    let day = parts.next()?.parse::<i64>().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let adjusted_year = year - i64::from(month <= 2);
    let era = adjusted_year.div_euclid(400);
    let year_of_era = adjusted_year - era * 400;
    let shifted_month = month + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * shifted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    Some(era * 146_097 + day_of_era - 719_468)
}

fn get_json<T: for<'de> Deserialize<'de>>(client: &Client, url: &str) -> Result<T, String> {
    client
        .get(url)
        .send()
        .map_err(|error| format!("请求 {url} 失败：{error}"))?
        .error_for_status()
        .map_err(|error| format!("地图接口 HTTP 错误：{error}"))?
        .json()
        .map_err(|error| format!("解析地图接口响应失败：{error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_weekly_map_floor_fields() {
        let raw: WeeklyEnvelope = serde_json::from_value(serde_json::json!({
            "code": 0,
            "msg": "ok",
            "data": {
                "id": 7,
                "start": "2026-12-21",
                "updated_at": "2026-12-22 12:00:00",
                "enable": true,
                "data": [{"dwBossID": 12, "nEffectID": 3, "bCanGetBuff": true, "nLevelState": 2}]
            }
        }))
        .unwrap();
        assert_eq!(raw.data.id, 7);
        assert_eq!(raw.data.data[0].boss_id, 12);
        assert!(raw.data.data[0].can_get_buff);
        assert_eq!(raw.data.data[0].level_state, 2);
        assert!(raw.data.enable);
    }

    #[test]
    fn rejects_old_map_and_accepts_current_week() {
        let current = UNIX_EPOCH + Duration::from_secs(1_797_818_400); // 2026-12-21 02:00 UTC
        assert!(is_current_week_at("2026-12-21T00:00:00Z", current));
        assert!(!is_current_week_at("2026-10-26T00:00:00Z", current));
    }

    #[test]
    fn keeps_previous_week_until_monday_six_am_china_time() {
        let monday_before_reset = UNIX_EPOCH + Duration::from_secs(1_797_800_400); // 05:10 CST
        assert!(is_current_week_at(
            "2026-12-14T00:00:00Z",
            monday_before_reset
        ));
        assert!(!is_current_week_at(
            "2026-12-21T00:00:00Z",
            monday_before_reset
        ));
    }
}
