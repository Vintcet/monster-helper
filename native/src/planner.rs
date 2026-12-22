use crate::{fengying::FengyingSnapshot, map::WeeklyMap, skills::SkillCatalog};
use std::collections::{BTreeMap, BTreeSet};

const TARGET_MIN_FLOOR: usize = 81;
const TARGET_MAX_FLOOR: usize = 100;
const TOP_RECOMMENDATIONS: usize = 20;
const EXTRA_DROPS: &[(&str, &[&str])] = &[
    ("程沐华（青年）", &["程沐华"]),
    ("韦柔丝（困境）", &["韦柔丝"]),
    ("肖红", &["肖童"]),
];
const GENDER_REPLACEMENTS: &[(i64, i64)] = &[
    (30604, 30676),
    (30676, 30604),
    (30687, 30765),
    (30765, 30687),
    (35136, 35137),
];
const SKILL_WEIGHTS: &[(i64, i64)] = &[
    (30592, 20),
    (30787, 20),
    (30536, 5),
    (30131, 2),
    (30782, 5),
    (30670, 5),
    (30676, 3),
    (30947, 3),
    (30741, 8),
    (30606, 8),
    (30582, 4),
    (30608, 5),
    (30822, 3),
    (30793, 20),
    (30620, 6),
    (30815, 5),
    (30696, 8),
    (35133, 5),
    (35135, 5),
    (35136, 5),
    (36713, 15),
    (37672, 5),
    (39215, 20),
    (39305, 5),
    (39306, 8),
    (39307, 8),
    (39310, 5),
    (41013, 8),
    (41015, 5),
    (41017, 3),
];

#[derive(Debug, Clone)]
pub struct RecommendationNeed {
    pub skill_name: String,
    pub target_level: i64,
    pub current_level: i64,
    pub effective_level: i64,
    pub floors: Vec<usize>,
}

#[derive(Debug, Clone)]
pub struct RoleSummary {
    pub name: String,
    pub is_healer: bool,
    pub need_count: usize,
    pub benefit_score: i64,
    pub top_needs: Vec<RecommendationNeed>,
}

#[derive(Debug, Clone)]
pub struct TeamRecommendation {
    team_key: String,
    pub healer: String,
    pub dps: [String; 2],
    pub roles: [RoleSummary; 3],
    pub benefit_score: i64,
    pub conflict_score: i64,
    pub wasted_drop_count: usize,
    pub wasted_drop_score: i64,
    pub need_count: usize,
    pub unique_boss_count: usize,
}

#[derive(Debug, Clone)]
struct RoleNeed {
    skill_id: i64,
    skill_name: String,
    target_level: i64,
    current_level: i64,
    effective_level: i64,
    score: i64,
    floors: Vec<usize>,
}

#[derive(Debug, Clone)]
struct RolePlan {
    id: String,
    name: String,
    account: String,
    is_healer: bool,
    needs: Vec<RoleNeed>,
}

pub fn recommend_teams(
    roles: &[FengyingSnapshot],
    weekly_map: &WeeklyMap,
    catalog: &SkillCatalog,
) -> Vec<TeamRecommendation> {
    if !super::map::is_usable_current_week(weekly_map) {
        return Vec::new();
    }
    recommend_for_current_map(roles, weekly_map, catalog)
}

fn recommend_for_current_map(
    roles: &[FengyingSnapshot],
    weekly_map: &WeeklyMap,
    catalog: &SkillCatalog,
) -> Vec<TeamRecommendation> {
    let plans = roles
        .iter()
        .filter(|role| !role.cd && !role.name.trim().is_empty())
        .map(|role| build_role_plan(role, weekly_map, catalog))
        .collect::<Vec<_>>();
    let healers = plans
        .iter()
        .enumerate()
        .filter(|(_, role)| role.is_healer)
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    let mut recommendations = Vec::new();

    for healer_index in healers {
        let healer = &plans[healer_index];
        for first_index in 0..plans.len() {
            let first = &plans[first_index];
            if first_index == healer_index || first.account == healer.account {
                continue;
            }
            for second_index in first_index + 1..plans.len() {
                let second = &plans[second_index];
                if second_index == healer_index
                    || second.account == healer.account
                    || second.account == first.account
                {
                    continue;
                }
                let team = [first, second, healer];
                recommendations.push(build_recommendation(team, weekly_map, catalog));
            }
        }
    }

    recommendations.sort_by(compare_recommendations);
    let mut seen_team_keys = BTreeSet::new();
    recommendations.retain(|team| seen_team_keys.insert(team.team_key.clone()));
    recommendations.truncate(TOP_RECOMMENDATIONS);
    recommendations
}

fn build_role_plan(
    role: &FengyingSnapshot,
    weekly_map: &WeeklyMap,
    catalog: &SkillCatalog,
) -> RolePlan {
    let gender = role_gender(role.sex);
    let mut needs = BTreeMap::<(i64, i64), RoleNeed>::new();
    for floor in weekly_map
        .floors
        .iter()
        .filter(|floor| (TARGET_MIN_FLOOR..=TARGET_MAX_FLOOR).contains(&floor.floor))
    {
        let target_level = if floor.floor >= 91 { 10 } else { 9 };
        for (dropped_skill, _) in dropped_skills(floor, catalog) {
            let Some(target_skill) = skill_for_role(dropped_skill, gender, catalog) else {
                continue;
            };
            let current_level = role
                .levels
                .get(&target_skill.id)
                .copied()
                .unwrap_or_default();
            if current_level >= target_level
                || has_book(role, target_skill.id, target_level, gender, catalog)
            {
                continue;
            }
            let effective_level = effective_skill_level(role, target_skill.id, gender, catalog);
            if effective_level >= target_level {
                continue;
            }
            let base_score = skill_weight(target_skill.id, target_level);
            let score = if target_level == 9
                && effective_level < 9
                && has_book(role, target_skill.id, 10, gender, catalog)
            {
                base_score * 2
            } else {
                base_score
            };
            let need = needs
                .entry((target_skill.id, target_level))
                .or_insert_with(|| RoleNeed {
                    skill_id: target_skill.id,
                    skill_name: target_skill.name.clone(),
                    target_level,
                    current_level,
                    effective_level,
                    score,
                    floors: Vec::new(),
                });
            if !need.floors.contains(&floor.floor) {
                need.floors.push(floor.floor);
            }
        }
    }
    let mut needs = needs.into_values().collect::<Vec<_>>();
    needs.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then(b.target_level.cmp(&a.target_level))
    });
    let id = if !role.id.is_empty() {
        role.id.clone()
    } else if !role.guid.is_empty() {
        format!("fengying-{}", role.guid)
    } else {
        format!("{}:{}", role.server, role.name)
    };
    let account = if !role.account.is_empty() {
        role.account.clone()
    } else if !role.region.is_empty() {
        role.region.clone()
    } else {
        format!("role:{id}")
    };
    RolePlan {
        id,
        name: role.name.clone(),
        account,
        is_healer: role.can_treat,
        needs,
    }
}

fn dropped_skills<'a>(
    floor: &crate::map::MapFloor,
    catalog: &'a SkillCatalog,
) -> Vec<(&'a crate::skills::SkillDefinition, bool)> {
    let mut skills = BTreeMap::<i64, (&crate::skills::SkillDefinition, bool)>::new();
    for id in &floor.skills {
        if let Some(skill) = catalog.get_by_id(*id) {
            skills.insert(skill.id, (skill, false));
        }
    }
    for skill in catalog.definitions().iter().filter(|skill| {
        skill
            .boss_alias
            .split(';')
            .any(|alias| alias == floor.boss_name)
    }) {
        skills.entry(skill.id).or_insert((skill, false));
    }
    if let Some((_, extra_names)) = EXTRA_DROPS
        .iter()
        .find(|(boss_name, _)| *boss_name == floor.boss_name)
    {
        for source_name in *extra_names {
            for skill in catalog.definitions().iter().filter(|skill| {
                skill
                    .boss_alias
                    .split(';')
                    .any(|alias| alias == *source_name)
            }) {
                skills.entry(skill.id).or_insert((skill, true));
            }
        }
    }
    skills.into_values().collect()
}

fn skill_for_role<'a>(
    dropped_skill: &'a crate::skills::SkillDefinition,
    gender: i64,
    catalog: &'a SkillCatalog,
) -> Option<&'a crate::skills::SkillDefinition> {
    if gender_matches(dropped_skill.gender, gender) {
        return Some(dropped_skill);
    }
    let replacement_id = GENDER_REPLACEMENTS
        .iter()
        .find_map(|(skill_id, replacement)| {
            (*skill_id == dropped_skill.id).then_some(*replacement)
        })?;
    let replacement = catalog.get_by_id(replacement_id)?;
    gender_matches(replacement.gender, gender).then_some(replacement)
}

fn gender_matches(skill_gender: i64, role_gender: i64) -> bool {
    skill_gender == 0 || skill_gender == role_gender
}

fn role_gender(sex: i64) -> i64 {
    if sex == 2 {
        2
    } else {
        1
    }
}

fn effective_skill_level(
    role: &FengyingSnapshot,
    skill_id: i64,
    gender: i64,
    catalog: &SkillCatalog,
) -> i64 {
    let mut level = role.levels.get(&skill_id).copied().unwrap_or_default();
    let mut books = role
        .inventory
        .iter()
        .filter_map(|book| {
            let skill = catalog.get_by_id(book.id)?;
            let usable = skill_for_role(skill, gender, catalog)?;
            (usable.id == skill_id).then_some(book.level)
        })
        .collect::<Vec<_>>();
    books.sort_unstable();
    for book_level in books {
        if book_level == level + 1 {
            level = book_level;
        }
    }
    level
}

fn has_book(
    role: &FengyingSnapshot,
    skill_id: i64,
    level: i64,
    gender: i64,
    catalog: &SkillCatalog,
) -> bool {
    role.inventory.iter().any(|book| {
        book.level == level
            && catalog
                .get_by_id(book.id)
                .and_then(|skill| skill_for_role(skill, gender, catalog))
                .is_some_and(|skill| skill.id == skill_id)
    })
}

fn skill_weight(skill_id: i64, level: i64) -> i64 {
    let base = SKILL_WEIGHTS
        .iter()
        .find_map(|(id, weight)| (*id == skill_id).then_some(*weight))
        .unwrap_or(1);
    base * if level >= 10 { 2 } else { 1 }
}

fn build_recommendation(
    team: [&RolePlan; 3],
    weekly_map: &WeeklyMap,
    catalog: &SkillCatalog,
) -> TeamRecommendation {
    let [first, second, healer] = team;
    let mut role_ids = [first.id.as_str(), second.id.as_str(), healer.id.as_str()];
    role_ids.sort_unstable();
    let needs = team
        .iter()
        .flat_map(|role| role.needs.iter().map(move |need| (*role, need)))
        .collect::<Vec<_>>();
    let benefit_score = needs.iter().map(|(_, need)| need.score).sum::<i64>();
    let need_count = needs.len();
    let unique_boss_count = needs
        .iter()
        .flat_map(|(_, need)| need.floors.iter())
        .filter_map(|floor_number| {
            weekly_map
                .floors
                .iter()
                .find(|floor| floor.floor == *floor_number)
                .map(|floor| floor.boss_name.as_str())
        })
        .collect::<BTreeSet<_>>()
        .len();
    let mut conflicts = BTreeMap::<(i64, i64), BTreeMap<&str, i64>>::new();
    for (role, need) in &needs {
        conflicts
            .entry((need.skill_id, need.target_level))
            .or_default()
            .insert(&role.id, need.score);
    }
    let conflict_score = conflicts
        .values()
        .filter(|roles| roles.len() > 1)
        .map(|roles| (roles.len() as i64 - 1) * roles.values().copied().max().unwrap_or_default())
        .sum::<i64>();
    let involved_floors = needs
        .iter()
        .flat_map(|(_, need)| need.floors.iter().copied())
        .collect::<BTreeSet<_>>();
    let mut wasted_drop_count = 0;
    let mut wasted_drop_score = 0;
    for floor in weekly_map
        .floors
        .iter()
        .filter(|floor| involved_floors.contains(&floor.floor))
    {
        let target_level = if floor.floor >= 91 { 10 } else { 9 };
        for (skill, _) in dropped_skills(floor, catalog) {
            let is_useful = team.iter().any(|role| {
                role.needs
                    .iter()
                    .any(|need| need.skill_id == skill.id && need.target_level == target_level)
            });
            if !is_useful {
                wasted_drop_count += 1;
                wasted_drop_score += skill_weight(skill.id, target_level);
            }
        }
    }
    let role_summary = |role: &RolePlan| RoleSummary {
        name: role.name.clone(),
        is_healer: role.is_healer,
        need_count: role.needs.len(),
        benefit_score: role.needs.iter().map(|need| need.score).sum(),
        top_needs: role
            .needs
            .iter()
            .take(4)
            .map(|need| RecommendationNeed {
                skill_name: need.skill_name.clone(),
                target_level: need.target_level,
                current_level: need.current_level,
                effective_level: need.effective_level,
                floors: need.floors.clone(),
            })
            .collect(),
    };
    TeamRecommendation {
        team_key: role_ids.join("-"),
        healer: healer.name.clone(),
        dps: [first.name.clone(), second.name.clone()],
        roles: [
            role_summary(first),
            role_summary(second),
            role_summary(healer),
        ],
        benefit_score,
        conflict_score,
        wasted_drop_count,
        wasted_drop_score,
        need_count,
        unique_boss_count,
    }
}

fn compare_recommendations(a: &TeamRecommendation, b: &TeamRecommendation) -> std::cmp::Ordering {
    (a.conflict_score + a.wasted_drop_score)
        .cmp(&(b.conflict_score + b.wasted_drop_score))
        .then(a.conflict_score.cmp(&b.conflict_score))
        .then(a.wasted_drop_score.cmp(&b.wasted_drop_score))
        .then(b.benefit_score.cmp(&a.benefit_score))
        .then(b.need_count.cmp(&a.need_count))
        .then(a.healer.cmp(&b.healer))
        .then(a.dps[0].cmp(&b.dps[0]))
        .then(a.dps[1].cmp(&b.dps[1]))
        .then(a.team_key.cmp(&b.team_key))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{map::MapFloor, skills::SkillDefinition};
    use std::collections::BTreeMap;

    fn role(id: &str, account: &str, name: &str, can_treat: bool) -> FengyingSnapshot {
        FengyingSnapshot {
            id: id.to_owned(),
            account: account.to_owned(),
            guid: id.to_owned(),
            name: name.to_owned(),
            region: account.to_owned(),
            server: "区服".to_owned(),
            force: 0,
            sex: 1,
            spirit: 10_000,
            endurance: 10_000,
            time: 0,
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
            can_treat,
            inventory: Vec::new(),
        }
    }

    fn map() -> WeeklyMap {
        WeeklyMap {
            id: 1,
            start: "2026-10-26T00:00:00Z".to_owned(),
            updated_at: String::new(),
            enabled: true,
            floors: vec![MapFloor {
                floor: 81,
                boss_id: 1,
                boss_name: "卫栖梧".to_owned(),
                skills: vec![10],
                effect_id: 0,
                effect_name: String::new(),
                effect_description: String::new(),
                can_get_buff: false,
                level_state: 0,
            }],
        }
    }

    fn catalog() -> SkillCatalog {
        SkillCatalog::from_definitions(vec![SkillDefinition {
            id: 10,
            input_id: 9,
            name: "测试技能".to_owned(),
            boss_alias: "卫栖梧".to_owned(),
            gender: 0,
        }])
    }

    #[test]
    fn recommends_only_distinct_accounts_with_a_healer() {
        let roles = vec![
            role("h", "account-1", "治疗", true),
            role("a", "account-2", "输出甲", false),
            role("b", "account-3", "输出乙", false),
            role("c", "account-2", "同账号角色", false),
        ];
        let recommendations = recommend_for_current_map(&roles, &map(), &catalog());
        assert_eq!(recommendations.len(), 2);
        assert_eq!(recommendations[0].healer, "治疗");
        assert_eq!(recommendations[0].need_count, 3);
        assert_eq!(recommendations[0].conflict_score, 2);
    }

    #[test]
    fn available_target_book_removes_role_need() {
        let mut role = role("a", "account-1", "角色", false);
        role.inventory
            .push(crate::fengying::SnapshotSkill { id: 10, level: 9 });
        let plan = build_role_plan(&role, &map(), &catalog());
        assert!(plan.needs.is_empty());
    }

    #[test]
    fn gender_replacement_uses_replacement_skill_and_ten_book_weight() {
        let mut female_role = role("female", "account-1", "女号", false);
        female_role.sex = 2;
        female_role.levels.insert(30676, 8);
        female_role.inventory.push(crate::fengying::SnapshotSkill {
            id: 30676,
            level: 10,
        });
        let catalog = SkillCatalog::from_definitions(vec![
            SkillDefinition {
                id: 30604,
                input_id: 30603,
                name: "巨猿劈山".to_owned(),
                boss_alias: "卫栖梧".to_owned(),
                gender: 1,
            },
            SkillDefinition {
                id: 30676,
                input_id: 30675,
                name: "剑心通明".to_owned(),
                boss_alias: "其他首领".to_owned(),
                gender: 2,
            },
        ]);
        let mut weekly_map = map();
        weekly_map.floors[0].skills = vec![30604];
        let plan = build_role_plan(&female_role, &weekly_map, &catalog);

        assert_eq!(plan.needs.len(), 1);
        assert_eq!(plan.needs[0].skill_id, 30676);
        assert_eq!(plan.needs[0].skill_name, "剑心通明");
        assert_eq!(plan.needs[0].current_level, 8);
        assert_eq!(plan.needs[0].effective_level, 8);
        assert_eq!(plan.needs[0].score, 6);
    }
}
