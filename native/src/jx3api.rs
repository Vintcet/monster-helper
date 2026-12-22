use reqwest::Url;
use serde::Deserialize;
use serde_json::Value;
use std::time::Duration;

const API_BASE: &str = "https://www.jx3api.com/monster/records";

#[derive(Debug, Clone, Deserialize)]
pub struct Jx3MonsterRecord {
    #[serde(default, alias = "roleName")]
    pub role_name: String,
    #[serde(default)]
    pub zone: String,
    #[serde(default)]
    pub server: String,
    #[serde(default)]
    pub role_id: String,
    #[serde(default)]
    pub global_id: String,
    #[serde(default)]
    pub skill_stamina: i64,
    #[serde(default)]
    pub skill_energy: i64,
    #[serde(default)]
    pub skill_count: i64,
    #[serde(default)]
    pub skill_list: Vec<Jx3MonsterSkill>,
    #[serde(default)]
    pub update_time: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Jx3MonsterSkill {
    #[serde(default)]
    pub skill_name: String,
    #[serde(default)]
    pub leader_name: String,
    #[serde(default)]
    pub skill_level: i64,
}

#[derive(Deserialize)]
struct ApiEnvelope {
    status: i64,
    detail: Value,
}

pub fn query_role(token: &str, server: &str, name: &str) -> Result<Jx3MonsterRecord, String> {
    let mut url = Url::parse(API_BASE).map_err(|error| error.to_string())?;
    url.query_pairs_mut()
        .append_pair("server", server)
        .append_pair("name", name);

    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|error| format!("无法创建 JX3API 客户端：{error}"))?;
    let response = client
        .get(url)
        .header("token", token)
        .send()
        .map_err(|error| format!("请求 JX3API 失败：{error}"))?;
    let envelope: ApiEnvelope = response
        .json()
        .map_err(|error| format!("解析 JX3API 响应失败：{error}"))?;

    if envelope.status != 200 {
        let detail = envelope
            .detail
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| envelope.detail.to_string());
        return Err(format!("JX3API 返回错误 {}：{}", envelope.status, detail));
    }

    serde_json::from_value(envelope.detail)
        .map_err(|error| format!("JX3API 角色数据格式不匹配：{error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_character_energy_and_skill_ranks() {
        let response = serde_json::json!({
            "status": 200,
            "detail": {
                "zone": "梦江南",
                "server": "长安城",
                "role_name": "测试角色",
                "role_id": "123",
                "global_id": "456",
                "skill_stamina": 12345,
                "skill_energy": 23456,
                "skill_count": 1,
                "skill_list": [{
                    "skill_name": "测试招式",
                    "leader_name": "测试首领",
                    "skill_level": 5,
                    "skill_color": 1,
                    "skill_cost": 100,
                    "is_deprecated": false
                }],
                "update_time": 1700000000
            }
        });
        let envelope: ApiEnvelope = serde_json::from_value(response).unwrap();
        let record: Jx3MonsterRecord = serde_json::from_value(envelope.detail).unwrap();

        assert_eq!(record.skill_energy, 23_456);
        assert_eq!(record.skill_stamina, 12_345);
        assert_eq!(record.skill_list[0].skill_level, 5);
        assert_eq!(record.skill_list[0].leader_name, "测试首领");
    }

    #[test]
    fn reports_business_error_from_http_200_envelope() {
        let response = serde_json::json!({"status": 401, "detail": "token 无效"});
        let envelope: ApiEnvelope = serde_json::from_value(response).unwrap();
        assert_eq!(envelope.status, 401);
        assert_eq!(envelope.detail.as_str(), Some("token 无效"));
    }
}
