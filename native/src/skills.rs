use crate::jx3api::Jx3MonsterRecord;
use reqwest::blocking::Client;
use serde::Deserialize;
use std::{collections::HashMap, time::Duration};

const SKILLS_URL: &str = "https://node.jx3box.com/monster/skills";

#[derive(Debug, Clone)]
pub struct SkillDefinition {
    pub id: i64,
    pub input_id: i64,
    pub name: String,
    pub boss_alias: String,
    pub gender: i64,
}

#[derive(Debug, Clone)]
pub struct SkillCatalog {
    definitions: Vec<SkillDefinition>,
    by_name: HashMap<String, Vec<i64>>,
    by_compact_name: HashMap<String, Vec<i64>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkillMatch {
    Matched(i64),
    Missing,
    Ambiguous(Vec<i64>),
}

#[derive(Debug, Clone)]
pub struct MappedSkill {
    pub level: i64,
    pub skill_match: SkillMatch,
}

#[derive(Debug, Clone)]
pub struct SkillMapping {
    pub skills: Vec<MappedSkill>,
    pub matched: usize,
    pub missing: usize,
    pub ambiguous: usize,
}

#[derive(Debug, Deserialize)]
struct SkillsEnvelope {
    code: i64,
    #[serde(default)]
    msg: String,
    data: SkillsData,
}

#[derive(Debug, Deserialize)]
struct SkillsData {
    #[serde(default)]
    list: Vec<RawSkill>,
}

#[derive(Debug, Deserialize)]
struct RawSkill {
    #[serde(rename = "dwInSkillID", default)]
    input_id: i64,
    #[serde(rename = "dwOutSkillID")]
    output_id: i64,
    #[serde(rename = "szSkillName")]
    name: String,
    #[serde(rename = "szBossName", default)]
    boss_alias: String,
    #[serde(rename = "nSex", default)]
    gender: i64,
    #[serde(rename = "bDeprecated", default)]
    deprecated: i64,
}

pub fn fetch_catalog() -> Result<SkillCatalog, String> {
    let client = Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|error| format!("无法创建技能目录客户端：{error}"))?;
    let response = client
        .get(SKILLS_URL)
        .send()
        .map_err(|error| format!("请求技能目录失败：{error}"))?;
    let envelope: SkillsEnvelope = response
        .json()
        .map_err(|error| format!("解析技能目录失败：{error}"))?;
    if envelope.code != 0 {
        return Err(format!(
            "技能目录返回错误 {}：{}",
            envelope.code, envelope.msg
        ));
    }
    Ok(SkillCatalog::from_raw(envelope.data.list))
}

impl SkillCatalog {
    pub fn from_definitions(definitions: Vec<SkillDefinition>) -> Self {
        let mut by_name: HashMap<String, Vec<i64>> = HashMap::new();
        let mut by_compact_name: HashMap<String, Vec<i64>> = HashMap::new();
        for definition in &definitions {
            push_unique(
                by_name.entry(definition.name.clone()).or_default(),
                definition.id,
            );
            let compact = compact_name(&definition.name);
            if !compact.is_empty() {
                push_unique(by_compact_name.entry(compact).or_default(), definition.id);
            }
        }
        Self {
            definitions,
            by_name,
            by_compact_name,
        }
    }

    pub fn get_by_id(&self, id: i64) -> Option<&SkillDefinition> {
        self.definitions
            .iter()
            .find(|definition| definition.id == id || definition.input_id == id)
    }

    fn from_raw(raw_skills: Vec<RawSkill>) -> Self {
        let definitions = raw_skills
            .into_iter()
            .filter(|skill| {
                skill.deprecated != 1 && skill.output_id > 0 && !skill.name.trim().is_empty()
            })
            .map(|skill| SkillDefinition {
                id: skill.output_id,
                input_id: skill.input_id,
                name: skill.name.trim().to_owned(),
                boss_alias: skill.boss_alias.trim().to_owned(),
                gender: skill.gender,
            })
            .collect::<Vec<_>>();
        Self::from_definitions(definitions)
    }

    pub fn len(&self) -> usize {
        self.definitions.len()
    }

    pub fn definitions(&self) -> &[SkillDefinition] {
        &self.definitions
    }

    pub fn match_name(&self, name: &str) -> SkillMatch {
        let trimmed = name.trim();
        let candidates = self
            .by_name
            .get(trimmed)
            .or_else(|| self.by_compact_name.get(&compact_name(trimmed)));
        match candidates {
            None => SkillMatch::Missing,
            Some(ids) if ids.len() == 1 => SkillMatch::Matched(ids[0]),
            Some(ids) => SkillMatch::Ambiguous(ids.clone()),
        }
    }

    pub fn map_record(&self, record: &Jx3MonsterRecord) -> SkillMapping {
        let skills = record
            .skill_list
            .iter()
            .map(|skill| MappedSkill {
                level: skill.skill_level,
                skill_match: self.match_name(&skill.skill_name),
            })
            .collect::<Vec<_>>();
        let matched = skills
            .iter()
            .filter(|skill| matches!(skill.skill_match, SkillMatch::Matched(_)))
            .count();
        let missing = skills
            .iter()
            .filter(|skill| skill.skill_match == SkillMatch::Missing)
            .count();
        let ambiguous = skills
            .iter()
            .filter(|skill| matches!(skill.skill_match, SkillMatch::Ambiguous(_)))
            .count();
        SkillMapping {
            skills,
            matched,
            missing,
            ambiguous,
        }
    }
}

fn compact_name(name: &str) -> String {
    name.chars()
        .filter(|character| !character.is_whitespace() && *character != '_' && *character != '-')
        .collect()
}

fn push_unique(values: &mut Vec<i64>, value: i64) {
    if !values.contains(&value) {
        values.push(value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog() -> SkillCatalog {
        SkillCatalog::from_raw(vec![
            RawSkill {
                input_id: 30534,
                output_id: 30535,
                name: "空穴来风".to_owned(),
                boss_alias: "冯度".to_owned(),
                gender: 0,
                deprecated: 0,
            },
            RawSkill {
                input_id: 30598,
                output_id: 30599,
                name: "一刀柄锤".to_owned(),
                boss_alias: "上衫勇刀".to_owned(),
                gender: 0,
                deprecated: 0,
            },
            RawSkill {
                input_id: 99998,
                output_id: 99999,
                name: "已废弃".to_owned(),
                boss_alias: "".to_owned(),
                gender: 0,
                deprecated: 1,
            },
        ])
    }

    #[test]
    fn maps_exact_and_compact_names() {
        let catalog = catalog();
        assert_eq!(catalog.match_name("空穴来风"), SkillMatch::Matched(30535));
        assert_eq!(catalog.match_name("一刀-柄锤"), SkillMatch::Matched(30599));
        assert_eq!(catalog.match_name("不存在"), SkillMatch::Missing);
        assert_eq!(catalog.len(), 2);
    }
}
