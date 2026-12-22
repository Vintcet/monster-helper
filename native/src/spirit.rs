use crate::skills::SkillCatalog;
use std::collections::BTreeMap;

const BASE_SPIRIT_ENDURANCE: i64 = 1_000;
const MAX_SKILL_LEVEL: i64 = 13;
const LEVEL_SPIRIT_ENDURANCE_COEF: [i64; 14] = [
    0, 80, 80, 80, 80, 80, 160, 240, 400, 600, 900, 1_800, 1_900, 3_600,
];
const SAME_LEVEL_THRESHOLDS: [usize; 3] = [3, 10, 20];
// 官方未公布 3/10/20 分档数值。5 份快照的残留分别是 16200、10760、100，
// 不是固定分档，不能用单一数组；在确认规则前这里不计入，避免拿假数值冒充计算结果。
const SAME_LEVEL_BONUS: [i64; 3] = [0, 0, 0];
const TEACH_SPIRIT_ENDURANCE_REQUIRE: [Option<i64>; 8] = [
    None,
    Some(15_000),
    Some(22_000),
    Some(33_000),
    Some(45_000),
    Some(80_000),
    Some(110_000),
    Some(180_000),
];

const NO_SPIRIT_ENDURANCE_SKILLS: &[i64] = &[33602, 33601, 35136, 35137, 30619, 39307];
const NO_THREE_LEVEL_SKILLS: &[i64] = &[39292, 39293, 39294, 39295, 39296, 39297, 39298];

#[derive(Debug, Clone, Copy)]
struct BossRule {
    name: &'static str,
    skill_alias: &'static str,
    female_coef: Option<(f64, f64)>,
    male_coef: Option<(f64, f64)>,
}

macro_rules! rule {
    ($name:literal, $alias:literal, $spirit:literal, $endurance:literal) => {
        BossRule {
            name: $name,
            skill_alias: $alias,
            female_coef: Some(($spirit, $endurance)),
            male_coef: Some(($spirit, $endurance)),
        }
    };
}

macro_rules! gender_rule {
    ($name:literal, $alias:literal, $female_spirit:literal, $female_endurance:literal, $male_spirit:literal, $male_endurance:literal) => {
        BossRule {
            name: $name,
            skill_alias: $alias,
            female_coef: Some(($female_spirit, $female_endurance)),
            male_coef: Some(($male_spirit, $male_endurance)),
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
pub struct BossProgress {
    pub spirit: i64,
    pub endurance: i64,
    pub collect_level: i64,
    pub collect_count: usize,
    pub collect_total: usize,
    pub teach_level: usize,
}

#[derive(Debug, Clone, Default)]
pub struct SpiritEnduranceResult {
    pub spirit: i64,
    pub endurance: i64,
    pub same_level_spirit_endurance: i64,
    pub boss_count: usize,
    pub teach: [usize; (MAX_SKILL_LEVEL + 1) as usize],
    pub bosses: Vec<(String, BossProgress)>,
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
        if !(1..=MAX_SKILL_LEVEL).contains(&level) || NO_THREE_LEVEL_SKILLS.contains(&definition.id)
        {
            continue;
        }
        skill_level_count[level as usize] += 1;
    }
    // 按“达到该重数及以上的技能本数”逐重判断，沿用原项目旧口径；
    // SAME_LEVEL_BONUS 尚未确认，当前三档都是 0，不会凭空增加精耐。
    for level in 1..=MAX_SKILL_LEVEL as usize {
        let count = skill_level_count[level..].iter().sum::<usize>();
        for (index, threshold) in SAME_LEVEL_THRESHOLDS.iter().enumerate() {
            if count >= *threshold {
                spirit += SAME_LEVEL_BONUS[index];
                endurance += SAME_LEVEL_BONUS[index];
            }
        }
    }
    let same_level_spirit_endurance = spirit;
    let mut boss_count = 0;
    let mut teach = [0; (MAX_SKILL_LEVEL + 1) as usize];
    let mut bosses = Vec::new();

    for boss in BOSS_RULES {
        let Some((spirit_coef, endurance_coef)) = (if sex == 2 {
            boss.female_coef
        } else {
            boss.male_coef
        }) else {
            continue;
        };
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
                    && skill_gender_matches(skill.gender, sex)
            })
            .collect::<Vec<_>>();
        if boss_skills.is_empty() {
            continue;
        }
        let mut boss_spirit = 0.0;
        let mut boss_endurance = 0.0;
        let mut collect_level = 0;
        let mut highest_teach_level = 0;
        for (level, level_coef) in LEVEL_SPIRIT_ENDURANCE_COEF.iter().enumerate() {
            if boss_skills
                .iter()
                .all(|skill| levels.get(&skill.id).copied().unwrap_or_default() >= level as i64)
            {
                boss_spirit += *level_coef as f64 * spirit_coef;
                boss_endurance += *level_coef as f64 * endurance_coef;
                collect_level = level as i64;
                if level > 3 {
                    highest_teach_level = level - 2;
                }
            } else {
                break;
            }
        }
        spirit += boss_spirit.round() as i64;
        endurance += boss_endurance.round() as i64;
        if collect_level > 3 {
            teach[highest_teach_level] += 1;
        }
        let next_collect_level = collect_level + 1;
        let collect_count = if next_collect_level > MAX_SKILL_LEVEL {
            boss_skills.len()
        } else {
            boss_skills
                .iter()
                .filter(|skill| {
                    levels.get(&skill.id).copied().unwrap_or_default() >= next_collect_level
                })
                .count()
        };
        bosses.push((
            boss.name.to_owned(),
            BossProgress {
                spirit: boss_spirit.round() as i64,
                endurance: boss_endurance.round() as i64,
                collect_level: next_collect_level,
                collect_count,
                collect_total: boss_skills.len(),
                teach_level: highest_teach_level,
            },
        ));
        boss_count += 1;
    }

    apply_teach_thresholds(&mut teach, spirit.max(endurance));

    SpiritEnduranceResult {
        spirit,
        endurance,
        same_level_spirit_endurance,
        boss_count,
        teach,
        bosses,
    }
}

fn skill_gender_matches(skill_gender: i64, role_sex: i64) -> bool {
    if skill_gender == 0 {
        return true;
    }
    let role_gender = match role_sex {
        2 => 2, // 枫影快照：2 为女性
        3 => 1, // 兼容 2/3 性别编码：3 为男性；技能目录使用 1/2
        _ => 1, // 1 以及未知值按男性处理，与原项目一致
    };
    skill_gender == role_gender
}

fn apply_teach_thresholds(teach: &mut [usize], effective_value: i64) {
    for (level, requirement) in TEACH_SPIRIT_ENDURANCE_REQUIRE.iter().enumerate() {
        let Some(requirement) = requirement else {
            continue;
        };
        if effective_value < *requirement && level > 0 && level < teach.len() {
            teach[level - 1] += std::mem::take(&mut teach[level]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skills::{SkillCatalog, SkillDefinition};

    #[test]
    fn uses_new_season_base_without_unconfirmed_same_level_bonus() {
        let catalog = SkillCatalog::from_definitions(vec![
            SkillDefinition {
                id: 1,
                input_id: 1,
                name: "一".to_owned(),
                boss_alias: "".to_owned(),
                gender: 0,
            },
            SkillDefinition {
                id: 2,
                input_id: 2,
                name: "二".to_owned(),
                boss_alias: "".to_owned(),
                gender: 0,
            },
            SkillDefinition {
                id: 3,
                input_id: 3,
                name: "三".to_owned(),
                boss_alias: "".to_owned(),
                gender: 0,
            },
        ]);
        let levels = BTreeMap::from([(1, 1), (2, 1), (3, 1)]);
        let result = calculate(&levels, 1, &catalog);
        assert_eq!(result.same_level_spirit_endurance, 1_000);
        assert_eq!(result.spirit, 1_000);
        assert_eq!(result.endurance, 1_000);
    }

    #[test]
    fn unconfirmed_same_level_bonus_is_not_applied() {
        let catalog = SkillCatalog::from_definitions(vec![
            SkillDefinition {
                id: 1,
                input_id: 1,
                name: "一".to_owned(),
                boss_alias: "".to_owned(),
                gender: 0,
            },
            SkillDefinition {
                id: 2,
                input_id: 2,
                name: "二".to_owned(),
                boss_alias: "".to_owned(),
                gender: 0,
            },
            SkillDefinition {
                id: 3,
                input_id: 3,
                name: "三".to_owned(),
                boss_alias: "".to_owned(),
                gender: 0,
            },
        ]);
        let levels = BTreeMap::from([(1, 1), (2, 2), (3, 3)]);
        let result = calculate(&levels, 1, &catalog);
        assert_eq!(result.same_level_spirit_endurance, 1_000);
    }

    #[test]
    fn maps_sex_three_to_male_skill_gender() {
        assert!(skill_gender_matches(1, 3));
        assert!(!skill_gender_matches(2, 3));
        assert!(skill_gender_matches(2, 2));
    }

    #[test]
    fn downgrades_unavailable_teach_levels() {
        let mut teach = [0; 14];
        teach[7] = 1;
        apply_teach_thresholds(&mut teach, 110_000);
        assert_eq!(teach[7], 0);
        assert_eq!(teach[6], 1);
    }

    #[test]
    fn boss_progress_counts_skills_for_the_next_rank() {
        let catalog = SkillCatalog::from_definitions(vec![
            SkillDefinition {
                id: 1,
                input_id: 1,
                name: "一".to_owned(),
                boss_alias: "卫栖梧".to_owned(),
                gender: 0,
            },
            SkillDefinition {
                id: 2,
                input_id: 2,
                name: "二".to_owned(),
                boss_alias: "卫栖梧".to_owned(),
                gender: 0,
            },
        ]);
        let result = calculate(&BTreeMap::from([(1, 5), (2, 3)]), 1, &catalog);
        let progress = result
            .bosses
            .iter()
            .find(|(name, _)| name == "卫栖梧")
            .map(|(_, progress)| progress)
            .unwrap();
        assert_eq!(progress.collect_level, 4);
        assert_eq!(progress.collect_count, 1);
        assert_eq!(progress.collect_total, 2);
    }

    #[test]
    fn new_season_boss_coefficients_are_applied() {
        let catalog = SkillCatalog::from_definitions(vec![SkillDefinition {
            id: 1,
            input_id: 1,
            name: "巨刃碾压".to_owned(),
            boss_alias: "哈桑".to_owned(),
            gender: 0,
        }]);
        let result = calculate(&BTreeMap::from([(1, 10)]), 1, &catalog);
        assert_eq!(result.boss_count, 1);
        assert_eq!(result.spirit, 1_000 + 810);
        assert_eq!(result.endurance, 1_000 + 1_890);
    }
}
