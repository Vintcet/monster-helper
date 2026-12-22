use crate::skills::SkillCatalog;
use std::collections::BTreeMap;

const BASE_SPIRIT_ENDURANCE: i64 = 1_000;
const MAX_SKILL_LEVEL: i64 = 13;
const LEVEL_SPIRIT_ENDURANCE_COEF: [i64; 14] = [
    0, 80, 80, 80, 80, 80, 160, 240, 400, 600, 900, 1_800, 1_900, 3_600,
];
const SAME_LEVEL_THRESHOLDS: [usize; 3] = [3, 10, 20];
const SAME_LEVEL_BONUS: [i64; 3] = [230, 460, 930];

const NO_SPIRIT_ENDURANCE_SKILLS: &[i64] = &[33602, 33601, 35136, 35137, 30619, 39307];
const NO_THREE_LEVEL_SKILLS: &[i64] = &[39292, 39293, 39294, 39295, 39296, 39297, 39298];

#[derive(Debug, Clone, Copy)]
struct BossRule {
    skill_alias: &'static str,
    female_coef: (f64, f64),
    male_coef: (f64, f64),
}

macro_rules! rule {
    ($name:literal, $alias:literal, $spirit:literal, $endurance:literal) => {
        BossRule {
            skill_alias: $alias,
            female_coef: ($spirit, $endurance),
            male_coef: ($spirit, $endurance),
        }
    };
}

macro_rules! gender_rule {
    ($name:literal, $alias:literal, $female_spirit:literal, $female_endurance:literal, $male_spirit:literal, $male_endurance:literal) => {
        BossRule {
            skill_alias: $alias,
            female_coef: ($female_spirit, $female_endurance),
            male_coef: ($male_spirit, $male_endurance),
        }
    };
}

const BOSS_RULES: &[BossRule] = &[
    rule!("卫栖梧", "卫栖梧", 0.3, 0.7),
    rule!("牡丹", "牡丹", 0.8, 0.2),
    rule!("谢云流", "谢云流", 0.5, 0.5),
    rule!("提多罗吒", "提多罗吒", 0.2, 0.8),
    rule!("武逸青", "武逸青、胡鞑、萧沙", 0.2, 0.8),
    rule!("阿基修斯", "阿基修斯", 0.5, 0.5),
    rule!("悉达罗摩", "悉达罗摩", 0.7, 0.3),
    rule!("萧武宗", "萧武宗", 0.4, 0.6),
    rule!("武雪散", "武雪散", 0.4, 0.6),
    rule!("迟驻", "迟驻", 0.6, 0.4),
    rule!("韦柔丝", "韦柔丝", 0.4, 0.6),
    rule!("程沐华", "程沐华", 0.8, 0.2),
    rule!("鬼影小次郎", "鬼影小次郎", 0.7, 0.3),
    rule!("冯度", "冯度", 0.7, 0.3),
    rule!("华鹤炎", "华鹤炎", 0.3, 0.7),
    rule!("罗翼", "罗翼", 0.2, 0.8),
    gender_rule!("钱宗龙", "钱宗龙、杜姬欣", 0.7, 0.3, 0.3, 0.7),
    rule!("方宇谦", "方宇谦", 0.7, 0.3),
    rule!("陆寻", "陆寻", 0.1, 0.9),
    rule!("秦雷", "秦雷", 0.3, 0.7),
    rule!("上衫勇刀", "上衫勇刀", 0.2, 0.8),
    rule!("肖童", "肖童", 0.8, 0.2),
    rule!("源明雅", "源明雅", 1.0, 0.0),
    rule!("钱南撰", "钱南撰", 0.4, 0.6),
    rule!("司徒一一", "司徒一一", 0.7, 0.3),
    rule!("阿依努尔", "阿依努尔", 0.4, 0.6),
    rule!("拓跋思南", "拓跋思南", 0.2, 0.8),
    rule!("谢云流（青年）", "谢云流·青年", 0.5, 0.5),
    rule!("公孙二娘", "公孙二娘", 0.8, 0.2),
    rule!("程沐华（青年）", "程沐华·青年", 0.8, 0.2),
    rule!("韦柔丝（困境）", "韦柔丝·困境", 0.2, 0.8),
    rule!("肖红", "肖红", 0.8, 0.2),
    rule!("罗伊客", "罗伊客", 0.4, 0.6),
    rule!("哈桑", "哈桑", 0.3, 0.7),
    rule!("雨卓承", "雨卓承", 0.6, 0.4),
    rule!("雨卓承·隐居", "雨卓承·隐居", 0.6, 0.4),
];

#[derive(Debug, Clone, Copy, Default)]
pub struct SpiritEnduranceResult {
    pub spirit: i64,
    pub endurance: i64,
    pub same_level_spirit_endurance: i64,
    pub boss_count: usize,
}

pub fn calculate(
    levels: &BTreeMap<i64, i64>,
    sex: i64,
    catalog: &SkillCatalog,
) -> SpiritEnduranceResult {
    let mut spirit = BASE_SPIRIT_ENDURANCE;
    let mut endurance = BASE_SPIRIT_ENDURANCE;
    let mut skill_level_count = [0usize; (MAX_SKILL_LEVEL + 1) as usize];

    for definition in catalog.definitions() {
        let level = levels.get(&definition.id).copied().unwrap_or_default();
        if level <= 0 || level > MAX_SKILL_LEVEL || NO_THREE_LEVEL_SKILLS.contains(&definition.id) {
            continue;
        }
        skill_level_count[level as usize] += 1;
    }
    for level in 1..=MAX_SKILL_LEVEL as usize {
        let count: usize = skill_level_count[level..].iter().sum();
        for (index, threshold) in SAME_LEVEL_THRESHOLDS.iter().enumerate() {
            if count >= *threshold {
                spirit += SAME_LEVEL_BONUS[index];
                endurance += SAME_LEVEL_BONUS[index];
            }
        }
    }
    let same_level_spirit_endurance = spirit;
    let mut boss_count = 0;

    for boss in BOSS_RULES {
        let boss_skills = catalog
            .definitions()
            .iter()
            .filter(|skill| {
                skill
                    .boss_alias
                    .split(';')
                    .any(|alias| alias == boss.skill_alias)
                    && !NO_SPIRIT_ENDURANCE_SKILLS.contains(&skill.id)
                    && !NO_THREE_LEVEL_SKILLS.contains(&skill.id)
                    && (skill.gender == 0 || skill.gender == sex)
            })
            .collect::<Vec<_>>();
        if boss_skills.is_empty() {
            continue;
        }
        let (spirit_coef, endurance_coef) = if sex == 2 {
            boss.female_coef
        } else {
            boss.male_coef
        };
        let mut boss_spirit = 0.0;
        let mut boss_endurance = 0.0;
        for (level, level_coef) in LEVEL_SPIRIT_ENDURANCE_COEF.iter().enumerate() {
            if boss_skills
                .iter()
                .all(|skill| levels.get(&skill.id).copied().unwrap_or_default() >= level as i64)
            {
                boss_spirit += *level_coef as f64 * spirit_coef;
                boss_endurance += *level_coef as f64 * endurance_coef;
            } else {
                break;
            }
        }
        spirit += boss_spirit.round() as i64;
        endurance += boss_endurance.round() as i64;
        boss_count += 1;
    }

    SpiritEnduranceResult {
        spirit,
        endurance,
        same_level_spirit_endurance,
        boss_count,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skills::{SkillCatalog, SkillDefinition};

    #[test]
    fn calculates_base_and_same_level_bonus() {
        let catalog = SkillCatalog::from_definitions(vec![
            SkillDefinition {
                id: 1,
                name: "一".to_owned(),
                boss_alias: "".to_owned(),
                gender: 0,
            },
            SkillDefinition {
                id: 2,
                name: "二".to_owned(),
                boss_alias: "".to_owned(),
                gender: 0,
            },
            SkillDefinition {
                id: 3,
                name: "三".to_owned(),
                boss_alias: "".to_owned(),
                gender: 0,
            },
        ]);
        let levels = BTreeMap::from([(1, 1), (2, 1), (3, 1)]);
        let result = calculate(&levels, 1, &catalog);
        assert_eq!(result.same_level_spirit_endurance, 1_230);
        assert_eq!(result.spirit, 1_230);
        assert_eq!(result.endurance, 1_230);
    }
}
