mod fengying;
mod jx3api;
mod map;
mod planner;
mod skills;
mod spirit;
mod storage;

use fengying::{detect_game_dirs, read_snapshots, FengyingSnapshot};
use gpui::{
    div, prelude::*, px, rgb, size, App, Application, Bounds, ClipboardItem, Context,
    PathPromptOptions, Render, SharedString, Window, WindowBounds, WindowOptions,
};
use skills::{fetch_catalog, SkillCatalog, SkillMapping, SkillMatch};
use spirit::SpiritEnduranceResult;
use std::collections::BTreeMap;
use std::{fs, path::PathBuf};

const JX3API_CREDENTIAL_KEY: &str = "https://www.jx3api.com/monster-helper";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Home,
    Stat,
    Boss,
    Map,
    Planning,
    Role,
    Setting,
}

impl Page {
    fn label(self) -> &'static str {
        match self {
            Self::Home => "首页",
            Self::Stat => "统计",
            Self::Boss => "首领",
            Self::Map => "地图",
            Self::Planning => "规划",
            Self::Role => "角色",
            Self::Setting => "设置",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RoleFilter {
    All,
    Pending,
    Done,
}

impl RoleFilter {
    fn label(self) -> &'static str {
        match self {
            Self::All => "全部",
            Self::Pending => "未完成",
            Self::Done => "已完成",
        }
    }

    fn next(self) -> Self {
        match self {
            Self::All => Self::Pending,
            Self::Pending => Self::Done,
            Self::Done => Self::All,
        }
    }

    fn matches(self, snapshot: &FengyingSnapshot) -> bool {
        match self {
            Self::All => true,
            Self::Pending => !snapshot.cd,
            Self::Done => snapshot.cd,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RoleSort {
    Default,
    Spirit,
    Endurance,
}

impl RoleSort {
    fn label(self) -> &'static str {
        match self {
            Self::Default => "默认",
            Self::Spirit => "按精神",
            Self::Endurance => "按耐力",
        }
    }

    fn next(self) -> Self {
        match self {
            Self::Default => Self::Spirit,
            Self::Spirit => Self::Endurance,
            Self::Endurance => Self::Default,
        }
    }
}

struct MonsterHelper {
    active_page: Page,
    game_dirs: Vec<PathBuf>,
    snapshots: Vec<FengyingSnapshot>,
    status: SharedString,
    api_token: Option<String>,
    api_status: SharedString,
    api_busy: bool,
    skill_catalog: Option<SkillCatalog>,
    skill_catalog_status: SharedString,
    weekly_map: Option<map::WeeklyMap>,
    map_status: SharedString,
    map_busy: bool,
    api_result: Option<ApiResult>,
    selected_role_key: Option<String>,
    role_filter: RoleFilter,
    role_sort: RoleSort,
    role_search: String,
}

struct ApiResult {
    snapshot_index: usize,
    snapshot: FengyingSnapshot,
    record: jx3api::Jx3MonsterRecord,
    mapping: SkillMapping,
    calculated: Option<SpiritEnduranceResult>,
}

impl MonsterHelper {
    fn set_page(&mut self, page: Page, cx: &mut Context<Self>) {
        self.active_page = page;
        if page != Page::Role {
            self.api_result = None;
        }
        cx.notify();
    }

    fn load_role_search_from_clipboard(&mut self, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            self.status = "剪贴板里没有搜索词。".into();
            cx.notify();
            return;
        };
        self.role_search = text.trim().to_owned();
        self.status = format!("角色搜索：{}", self.role_search).into();
        cx.notify();
    }

    fn clear_role_search(&mut self, cx: &mut Context<Self>) {
        self.role_search.clear();
        cx.notify();
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.game_dirs = detect_game_dirs();
        let (snapshots, errors) = load_all_snapshots(&self.game_dirs);
        self.snapshots = snapshots;
        self.api_result = None;
        self.status = status_text(self.game_dirs.len(), self.snapshots.len(), &errors);
        cx.notify();
    }

    fn toggle_role_cd(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(snapshot) = self.snapshots.get_mut(index) else {
            return;
        };
        snapshot.cd = !snapshot.cd;
        let name = snapshot.name.clone();
        let cd = snapshot.cd;
        let _ = snapshot;
        match storage::save(&self.snapshots) {
            Ok(()) => {
                self.status = format!(
                    "{}：本周进度已{}。",
                    name,
                    if cd { "标记完成" } else { "取消标记" }
                )
                .into();
            }
            Err(error) => self.status = error.into(),
        }
        cx.notify();
    }

    fn show_role_details(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(snapshot) = self.snapshots.get(index) {
            self.selected_role_key = Some(snapshot_key(snapshot));
            self.api_result = None;
            cx.notify();
        }
    }

    fn reset_week(&mut self, cx: &mut Context<Self>) {
        for snapshot in &mut self.snapshots {
            snapshot.cd = false;
            snapshot.cd_remark.clear();
            snapshot.teach_count = 20;
            snapshot.taught_count = 0;
        }
        match storage::save(&self.snapshots) {
            Ok(()) => self.status = "已重置所有角色的本周进度与传功计数。".into(),
            Err(error) => self.status = error.into(),
        }
        cx.notify();
    }

    fn export_roles_to_clipboard(&mut self, cx: &mut Context<Self>) {
        match storage::export_json(&self.snapshots) {
            Ok(json) => {
                cx.write_to_clipboard(ClipboardItem::new_string(json));
                self.status =
                    format!("已将 {} 个角色快照复制到剪贴板。", self.snapshots.len()).into();
            }
            Err(error) => self.status = error.into(),
        }
        cx.notify();
    }

    fn import_roles_from_clipboard(&mut self, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            self.status = "剪贴板里没有可导入的角色 JSON。".into();
            cx.notify();
            return;
        };
        match storage::import_json(&text) {
            Ok(imported) => {
                self.snapshots = storage::merge(self.snapshots.clone(), imported);
                match storage::save(&self.snapshots) {
                    Ok(()) => {
                        self.status =
                            format!("已导入并保存 {} 个角色快照。", self.snapshots.len()).into();
                    }
                    Err(error) => self.status = error.into(),
                }
            }
            Err(error) => self.status = error.into(),
        }
        cx.notify();
    }

    fn import_roles_from_file(&mut self, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择百战助手导出文件或角色 JSON".into()),
        });
        self.status = "正在打开角色导入文件……".into();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = receiver.await;
            let outcome = match result {
                Ok(Ok(Some(paths))) => match paths.first() {
                    Some(path) => fs::read_to_string(path)
                        .map_err(|error| format!("读取导入文件失败：{error}"))
                        .and_then(|text| storage::import_json(&text)),
                    None => Err("没有选择文件。".to_owned()),
                },
                Ok(Ok(None)) => return,
                Ok(Err(error)) => Err(format!("打开导入文件失败：{error}")),
                Err(error) => Err(format!("导入文件选择已取消：{error}")),
            };
            let _ = this.update(cx, |this, cx| {
                match outcome {
                    Ok(imported) => {
                        let imported_count = imported.len();
                        this.snapshots = storage::merge(this.snapshots.clone(), imported);
                        match storage::save(&this.snapshots) {
                            Ok(()) => {
                                this.status = format!(
                                    "导入 {} 个角色，角色库现有 {} 个。",
                                    imported_count,
                                    this.snapshots.len()
                                )
                                .into();
                            }
                            Err(error) => this.status = error.into(),
                        }
                    }
                    Err(error) => this.status = error.into(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn export_roles_to_file(&mut self, cx: &mut Context<Self>) {
        let Some(directory) = storage::path().parent().map(PathBuf::from) else {
            self.status = "无法确定角色库目录。".into();
            cx.notify();
            return;
        };
        let receiver = cx.prompt_for_new_path(&directory, Some("百战助手角色导出.txt"));
        self.status = "正在选择角色导出位置……".into();
        cx.notify();
        let result = storage::export_json(&self.snapshots);
        cx.spawn(async move |this, cx| {
            let outcome = match result {
                Err(error) => Err(error),
                Ok(export) => match receiver.await {
                    Ok(Ok(Some(path))) => fs::write(&path, export)
                        .map(|_| path)
                        .map_err(|error| format!("写出导出文件失败：{error}")),
                    Ok(Ok(None)) => return,
                    Ok(Err(error)) => Err(format!("打开导出位置失败：{error}")),
                    Err(error) => Err(format!("导出位置选择已取消：{error}")),
                },
            };
            let _ = this.update(cx, |this, cx| {
                this.status = match outcome {
                    Ok(path) => format!("角色数据已导出到 {}。", path.display()).into(),
                    Err(error) => error.into(),
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn load_skill_catalog(&mut self, cx: &mut Context<Self>) {
        self.skill_catalog_status = "正在加载技能目录……".into();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let result = executor.spawn(async move { fetch_catalog() }).await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(catalog) => {
                        this.skill_catalog_status =
                            format!("已加载 {} 个技能，可映射 JX3API 技能重数。", catalog.len())
                                .into();
                        this.skill_catalog = Some(catalog);
                    }
                    Err(error) => {
                        this.skill_catalog = None;
                        this.skill_catalog_status = error.into();
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn load_weekly_map(&mut self, cx: &mut Context<Self>) {
        if self.map_busy {
            return;
        }
        self.map_busy = true;
        self.map_status = "正在加载本周地图……".into();
        cx.notify();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let result = executor.spawn(async move { map::fetch_weekly_map() }).await;
            let _ = this.update(cx, |this, cx| {
                this.map_busy = false;
                match result {
                    Ok(weekly_map) => {
                        this.map_status = weekly_map_status(&weekly_map);
                        this.weekly_map = Some(weekly_map);
                    }
                    Err(error) => this.map_status = error.into(),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn load_api_token(&mut self, cx: &mut Context<Self>) {
        let read = cx.read_credentials(JX3API_CREDENTIAL_KEY);
        cx.spawn(async move |this, cx| {
            let result = read.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(Some((_, bytes))) => match String::from_utf8(bytes) {
                        Ok(token) if !token.trim().is_empty() => {
                            this.api_token = Some(token.trim().to_owned());
                            this.api_status = "已从系统凭据库读取 JX3API 令牌。".into();
                        }
                        _ => {
                            this.api_token = None;
                            this.api_status = "请复制 LV.2 令牌后点击“从剪贴板保存令牌”。".into();
                        }
                    },
                    Ok(None) => {
                        this.api_token = None;
                        this.api_status = "请复制 LV.2 令牌后点击“从剪贴板保存令牌”。".into();
                    }
                    Err(error) => {
                        this.api_token = None;
                        this.api_status = format!("读取系统凭据库失败：{error}").into();
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn save_api_token_from_clipboard(&mut self, cx: &mut Context<Self>) {
        let Some(token) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            self.api_status = "剪贴板里没有文本令牌。".into();
            cx.notify();
            return;
        };
        let token = token.trim().to_owned();
        if token.is_empty() {
            self.api_status = "剪贴板里的令牌为空。".into();
            cx.notify();
            return;
        }

        self.api_status = "正在保存令牌到系统凭据库……".into();
        let write = cx.write_credentials(JX3API_CREDENTIAL_KEY, "jx3api", token.as_bytes());
        cx.spawn(async move |this, cx| {
            let result = write.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(()) => {
                        this.api_token = Some(token);
                        this.api_status = "令牌已安全保存，可查询角色。".into();
                    }
                    Err(error) => {
                        this.api_status = format!("保存令牌失败：{error}").into();
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn clear_api_token(&mut self, cx: &mut Context<Self>) {
        self.api_status = "正在从系统凭据库删除令牌……".into();
        let delete = cx.delete_credentials(JX3API_CREDENTIAL_KEY);
        cx.spawn(async move |this, cx| {
            let result = delete.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(()) => {
                        this.api_token = None;
                        this.api_result = None;
                        this.api_status = "已清除本地保存的 JX3API 令牌。".into();
                    }
                    Err(error) => {
                        this.api_status = format!("删除令牌失败：{error}").into();
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn query_api_role(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.api_busy {
            return;
        }
        let Some(token) = self.api_token.clone() else {
            self.api_status = "先保存可调用 LV.2 接口的 JX3API 令牌。".into();
            cx.notify();
            return;
        };
        let Some(snapshot) = self.snapshots.get(index).cloned() else {
            return;
        };

        self.api_busy = true;
        self.api_result = None;
        self.api_status = format!("正在查询 {} / {}……", snapshot.server, snapshot.name).into();
        cx.notify();

        let requested_snapshot = snapshot.clone();
        let snapshot_index = index;
        let skill_catalog = self.skill_catalog.clone();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let result = executor
                .spawn(async move {
                    jx3api::query_role(&token, &requested_snapshot.server, &requested_snapshot.name)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.api_busy = false;
                match result {
                    Ok(record) => {
                        let mapping = skill_catalog
                            .as_ref()
                            .map(|catalog| catalog.map_record(&record))
                            .unwrap_or_else(|| SkillMapping {
                                skills: Vec::new(),
                                matched: 0,
                                missing: record.skill_list.len(),
                                ambiguous: 0,
                            });
                        let calculated = skill_catalog.as_ref().map(|catalog| {
                            spirit::calculate(&mapped_levels(&mapping), snapshot.sex, catalog)
                        });
                        this.api_status = format!(
                            "查询成功：{} / {}，API 返回 {} 个技能重数记录；已匹配 {} 条。",
                            record.server, record.role_name, record.skill_count, mapping.matched
                        )
                        .into();
                        this.api_result = Some(ApiResult {
                            snapshot_index,
                            snapshot,
                            record,
                            mapping,
                            calculated,
                        });
                    }
                    Err(error) => {
                        this.api_status = error.into();
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn apply_api_result(&mut self, cx: &mut Context<Self>) {
        let Some(result) = self.api_result.as_ref() else {
            return;
        };
        let snapshot_index = result.snapshot_index;
        let mapping = result.mapping.clone();
        let Some(snapshot) = self.snapshots.get_mut(snapshot_index) else {
            self.api_status = "当前快照已经不存在，无法应用。".into();
            cx.notify();
            return;
        };
        let mut applied = 0;
        for skill in &mapping.skills {
            let SkillMatch::Matched(id) = skill.skill_match else {
                continue;
            };
            snapshot.levels.insert(id, skill.level);
            applied += 1;
        }
        snapshot.api_spirit = result.record.skill_energy;
        snapshot.api_endurance = result.record.skill_stamina;
        snapshot.api_role_id = result.record.role_id.clone();
        snapshot.api_global_id = result.record.global_id.clone();
        snapshot.api_update_time = result.record.update_time;
        snapshot.api_skill_count = result.record.skill_count;
        if let Some(result) = self.api_result.as_mut() {
            result.snapshot = snapshot.clone();
        }
        if let Err(error) = storage::save(&self.snapshots) {
            self.api_status = format!("技能已应用，但保存角色库失败：{error}").into();
            cx.notify();
            return;
        }
        self.api_status = format!(
            "已将 {} 条已匹配技能重数应用到当前窗口；未匹配 {} 条、歧义 {} 条保持不变。",
            applied, mapping.missing, mapping.ambiguous
        )
        .into();
        cx.notify();
    }
}

fn load_all_snapshots(game_dirs: &[PathBuf]) -> (Vec<FengyingSnapshot>, Vec<String>) {
    let mut snapshots = Vec::new();
    let mut errors = Vec::new();
    match storage::load() {
        Ok(saved) => snapshots.extend(saved),
        Err(error) => errors.push(error),
    }
    for dir in game_dirs {
        if let Some(path) = fengying::find_db(dir) {
            match read_snapshots(&path) {
                Ok(items) => snapshots.extend(items),
                Err(error) => errors.push(format!("{}：{error}", path.display())),
            }
        }
    }
    let snapshots = storage::merge(Vec::new(), snapshots);
    if let Err(error) = storage::save(&snapshots) {
        errors.push(error);
    }
    (snapshots, errors)
}

fn mapped_levels(mapping: &SkillMapping) -> BTreeMap<i64, i64> {
    mapping
        .skills
        .iter()
        .filter_map(|skill| match &skill.skill_match {
            SkillMatch::Matched(id) => Some((*id, skill.level)),
            SkillMatch::Missing | SkillMatch::Ambiguous(_) => None,
        })
        .collect()
}

fn snapshot_key(snapshot: &FengyingSnapshot) -> String {
    if !snapshot.id.is_empty() {
        format!("id:{}", snapshot.id)
    } else if !snapshot.guid.is_empty() {
        format!("guid:{}", snapshot.guid)
    } else {
        format!("role:{}:{}", snapshot.server, snapshot.name)
    }
}

fn role_matches_search(snapshot: &FengyingSnapshot, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return true;
    }
    [
        &snapshot.name,
        &snapshot.server,
        &snapshot.account,
        &snapshot.region,
    ]
    .iter()
    .any(|value| value.to_lowercase().contains(&query))
}

fn displayed_energy(
    snapshot: &FengyingSnapshot,
    calculated: Option<&SpiritEnduranceResult>,
) -> (i64, i64) {
    let calculated = calculated.map(|result| (result.spirit, result.endurance));
    if snapshot.api_update_time > 0 || snapshot.api_spirit > 0 || snapshot.api_endurance > 0 {
        return (
            if snapshot.api_spirit > 0 {
                snapshot.api_spirit
            } else {
                calculated.map(|value| value.0).unwrap_or(snapshot.spirit)
            },
            if snapshot.api_endurance > 0 {
                snapshot.api_endurance
            } else {
                calculated
                    .map(|value| value.1)
                    .unwrap_or(snapshot.endurance)
            },
        );
    }
    // 重数收集分档还没确认，规则计算值不完整；未调用 JX3API 时以枫影快照原值为准。
    if snapshot.spirit > 0 || snapshot.endurance > 0 {
        return (snapshot.spirit, snapshot.endurance);
    }
    calculated.unwrap_or((snapshot.spirit, snapshot.endurance))
}

struct PlanningNeed {
    role_name: String,
    floor: usize,
    boss_name: String,
    skill_name: String,
    current_level: i64,
    target_level: i64,
}

fn weekly_map_status(weekly_map: &map::WeeklyMap) -> SharedString {
    let missing_bosses = weekly_map
        .floors
        .iter()
        .filter(|floor| floor.boss_name.starts_with("未知首领"))
        .count();
    let missing_suffix = if missing_bosses > 0 {
        format!("；{} 个首领 ID 未匹配", missing_bosses)
    } else {
        String::new()
    };
    if !weekly_map.enabled {
        return format!(
            "地图数据已停用：第 {} 周（开始 {}）{}",
            weekly_map.id, weekly_map.start, missing_suffix
        )
        .into();
    }
    if weekly_map.floors.is_empty() {
        return "地图接口返回了空楼层列表，不能用于本周规划。".into();
    }
    if !map::is_current_week(&weekly_map.start) {
        return format!(
            "地图接口数据已过期：第 {} 周（开始 {}），不能用于本周规划{}",
            weekly_map.id, weekly_map.start, missing_suffix
        )
        .into();
    }
    format!(
        "第 {} 周 · {} 层 · 开始 {} · 更新于 {}{}",
        weekly_map.id,
        weekly_map.floors.len(),
        weekly_map.start,
        weekly_map.updated_at,
        if missing_bosses > 0 {
            format!(" · {} 个首领未匹配", missing_bosses)
        } else {
            String::new()
        }
    )
    .into()
}

fn planning_needs(
    snapshots: &[FengyingSnapshot],
    weekly_map: &map::WeeklyMap,
    catalog: &SkillCatalog,
) -> Vec<PlanningNeed> {
    if !map::is_usable_current_week(weekly_map) {
        return Vec::new();
    }
    let mut needs = Vec::new();
    for snapshot in snapshots {
        let role_gender = if snapshot.sex == 2 { 2 } else { 1 };
        for floor in weekly_map
            .floors
            .iter()
            .filter(|floor| (81..=100).contains(&floor.floor))
        {
            let target_level = if floor.floor >= 91 { 10 } else { 9 };
            for dropped_id in &floor.skills {
                let Some(dropped_skill) = catalog.get_by_id(*dropped_id) else {
                    continue;
                };
                let mut target_skill = dropped_skill;
                if dropped_skill.gender != 0 && dropped_skill.gender != role_gender {
                    let replacement_id = match dropped_skill.id {
                        30604 => 30676,
                        30676 => 30604,
                        30687 => 30765,
                        30765 => 30687,
                        35136 => 35137,
                        _ => continue,
                    };
                    let Some(replacement) = catalog.get_by_id(replacement_id) else {
                        continue;
                    };
                    if replacement.gender != 0 && replacement.gender != role_gender {
                        continue;
                    }
                    target_skill = replacement;
                }
                let current_level = snapshot
                    .levels
                    .get(&target_skill.id)
                    .copied()
                    .unwrap_or_default();
                if current_level >= target_level {
                    continue;
                }
                if snapshot
                    .inventory
                    .iter()
                    .any(|book| book.id == target_skill.id && book.level == target_level)
                {
                    continue;
                }
                needs.push(PlanningNeed {
                    role_name: snapshot.name.clone(),
                    floor: floor.floor,
                    boss_name: floor.boss_name.clone(),
                    skill_name: target_skill.name.clone(),
                    current_level,
                    target_level,
                });
            }
        }
    }
    needs.sort_by(|a, b| {
        a.floor
            .cmp(&b.floor)
            .then(a.role_name.cmp(&b.role_name))
            .then(a.skill_name.cmp(&b.skill_name))
    });
    needs
}

fn status_text(directories: usize, snapshots: usize, errors: &[String]) -> SharedString {
    if directories == 0 {
        return "没有自动找到枫影数据库，请确认剑网3已安装或后续添加手动选择。".into();
    }
    if errors.is_empty() {
        format!("检测到 {directories} 个游戏目录，读取 {snapshots} 个枫影角色快照。").into()
    } else {
        format!(
            "检测到 {directories} 个游戏目录，读取 {snapshots} 个快照；读取失败：{}",
            errors.join("；")
        )
        .into()
    }
}

impl Render for MonsterHelper {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut visible_roles = self
            .snapshots
            .iter()
            .enumerate()
            .filter(|(_, snapshot)| {
                self.role_filter.matches(snapshot)
                    && role_matches_search(snapshot, &self.role_search)
            })
            .collect::<Vec<_>>();
        match self.role_sort {
            RoleSort::Default => {}
            RoleSort::Spirit => visible_roles.sort_by(|a, b| {
                b.1.spirit
                    .cmp(&a.1.spirit)
                    .then_with(|| a.1.name.cmp(&b.1.name))
            }),
            RoleSort::Endurance => visible_roles.sort_by(|a, b| {
                b.1.endurance
                    .cmp(&a.1.endurance)
                    .then_with(|| a.1.name.cmp(&b.1.name))
            }),
        }
        let visible_role_count = visible_roles.len();
        let mut grouped = BTreeMap::<String, Vec<(usize, &FengyingSnapshot)>>::new();
        for (index, snapshot) in visible_roles {
            grouped
                .entry(if !snapshot.account.is_empty() {
                    snapshot.account.clone()
                } else if snapshot.region.is_empty() {
                    "未分组账号".to_owned()
                } else {
                    snapshot.region.clone()
                })
                .or_default()
                .push((index, snapshot));
        }

        let account_cards = grouped
            .into_iter()
            .map(|(account, roles)| {
                let role_rows = roles
                    .into_iter()
                    .map(|(index, snapshot)| {
                        let badge_color = if snapshot.sex == 2 {
                            0xe4b7d4
                        } else {
                            0xb9cbee
                        };
                        div()
                            .id(("role-card", index))
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_3()
                            .p_3()
                            .rounded_md()
                            .bg(rgb(0xf8fafc))
                            .border_1()
                            .border_color(rgb(0xe9edf3))
                            .child(
                                div()
                                    .w(px(36.0))
                                    .h(px(36.0))
                                    .rounded_full()
                                    .bg(rgb(badge_color))
                                    .text_color(rgb(0x4a5568))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(if snapshot.sex == 2 { "女" } else { "男" }),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .child(snapshot.name.clone()),
                                    )
                                    .child(div().text_sm().text_color(rgb(0x7b8494)).child(
                                        format!(
                                            "{} · 精神 {} · 耐力 {} · 势力 {}",
                                            snapshot.server,
                                            if snapshot.api_spirit > 0 {
                                                snapshot.api_spirit
                                            } else {
                                                snapshot.spirit
                                            },
                                            if snapshot.api_endurance > 0 {
                                                snapshot.api_endurance
                                            } else {
                                                snapshot.endurance
                                            },
                                            snapshot.force
                                        ),
                                    )),
                            )
                            .child(div().text_sm().text_color(rgb(0x8a93a3)).child(format!(
                                "{} 技能 · 传功 {} · 被传功 {}",
                                snapshot.levels.len(),
                                snapshot.teach_count,
                                snapshot.taught_count
                            )))
                            .child(
                                div()
                                    .id(("toggle-cd", index))
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .bg(if snapshot.cd {
                                        rgb(0xe8f7ee)
                                    } else {
                                        rgb(0xf3f4f6)
                                    })
                                    .text_color(if snapshot.cd {
                                        rgb(0x27844b)
                                    } else {
                                        rgb(0x5f6877)
                                    })
                                    .cursor_pointer()
                                    .child(if snapshot.cd {
                                        "本周完成"
                                    } else {
                                        "标记完成"
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.toggle_role_cd(index, cx)
                                    })),
                            )
                            .child(
                                div()
                                    .id(("role-details", index))
                                    .px_3()
                                    .py_2()
                                    .rounded_md()
                                    .bg(rgb(0xf3f4f6))
                                    .text_color(rgb(0x5f6877))
                                    .cursor_pointer()
                                    .child("技能详情")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.show_role_details(index, cx)
                                    })),
                            )
                            .child(
                                div()
                                    .id(("query-api", index))
                                    .px_3()
                                    .py_2()
                                    .rounded_md()
                                    .bg(rgb(0xe9efff))
                                    .text_color(rgb(0x2449ad))
                                    .cursor_pointer()
                                    .child(if self.api_busy { "查询中" } else { "查询" })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.query_api_role(index, cx)
                                    })),
                            )
                    })
                    .collect::<Vec<_>>();

                div()
                    .w_full()
                    .p_4()
                    .rounded_lg()
                    .bg(rgb(0xffffff))
                    .border_1()
                    .border_color(rgb(0xe3e7ee))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(account))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(0x9aa2b1))
                                    .child(format!("{} 个角色", role_rows.len())),
                            ),
                    )
                    .children(role_rows)
            })
            .collect::<Vec<_>>();

        let sidebar_item = |label: &'static str, icon: &'static str, page: Page| {
            div()
                .flex()
                .items_center()
                .gap_3()
                .px_4()
                .py_3()
                .rounded_md()
                .when(self.active_page == page, |this| {
                    this.bg(rgb(0xe9efff)).text_color(rgb(0x2449ad))
                })
                .when(self.active_page != page, |this| {
                    this.text_color(rgb(0x667085))
                })
                .child(
                    div()
                        .w(px(24.0))
                        .h(px(24.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_sm()
                        .child(icon),
                )
                .child(label)
                .id(label)
                .on_click(cx.listener(move |this, _, _, cx| this.set_page(page, cx)))
        };

        let sidebar = div()
            .w(px(232.0))
            .flex_shrink_0()
            .bg(rgb(0xffffff))
            .border_1()
            .border_color(rgb(0xe8ebf0))
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .child(
                div()
                    .px_2()
                    .py_3()
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_lg()
                    .child("百战小助手"),
            )
            .child(
                div()
                    .px_2()
                    .text_sm()
                    .text_color(rgb(0x9aa2b1))
                    .child("Monster Helper"),
            )
            .child(div().flex().flex_col().gap_1().mt_3().children(vec![
                sidebar_item("首页", "⌂", Page::Home),
                sidebar_item("统计", "▦", Page::Stat),
                sidebar_item("首领", "◈", Page::Boss),
                sidebar_item("地图", "⌖", Page::Map),
                sidebar_item("规划", "➜", Page::Planning),
                sidebar_item("角色", "♙", Page::Role),
                sidebar_item("设置", "⚙", Page::Setting),
            ]))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_end()
                    .justify_center()
                    .text_sm()
                    .text_color(rgb(0xa0a8b5))
                    .child("纯 Rust · GPUI"),
            );

        let mut content = div()
            .id("content")
            .flex_1()
            .overflow_y_scroll()
            .bg(rgb(0xf5f6f8))
            .flex()
            .flex_col()
            .gap_4()
            .p_7()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_2xl()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .child("角色"),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(0x7b8494))
                                    .child("管理枫影快照，并核对 JX3API 的角色数据"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                div()
                                    .id("role-filter")
                                    .px_3()
                                    .py_2()
                                    .rounded_md()
                                    .bg(rgb(0xf3f4f6))
                                    .text_color(rgb(0x5f6877))
                                    .cursor_pointer()
                                    .child(format!("筛选：{}", self.role_filter.label()))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.role_filter = this.role_filter.next();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                div()
                                    .id("role-sort")
                                    .px_3()
                                    .py_2()
                                    .rounded_md()
                                    .bg(rgb(0xf3f4f6))
                                    .text_color(rgb(0x5f6877))
                                    .cursor_pointer()
                                    .child(format!("排序：{}", self.role_sort.label()))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.role_sort = this.role_sort.next();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                div()
                                    .id("role-search-clipboard")
                                    .px_3()
                                    .py_2()
                                    .rounded_md()
                                    .bg(rgb(0xf3f4f6))
                                    .text_color(rgb(0x5f6877))
                                    .cursor_pointer()
                                    .child(if self.role_search.is_empty() {
                                        "搜索：从剪贴板".to_owned()
                                    } else {
                                        format!(
                                            "搜索：{}",
                                            self.role_search.chars().take(12).collect::<String>()
                                        )
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.load_role_search_from_clipboard(cx)
                                    })),
                            )
                            .when(!self.role_search.is_empty(), |this| {
                                this.child(
                                    div()
                                        .id("role-search-clear")
                                        .px_3()
                                        .py_2()
                                        .rounded_md()
                                        .bg(rgb(0xf3f4f6))
                                        .text_color(rgb(0x5f6877))
                                        .cursor_pointer()
                                        .child("清除搜索")
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.clear_role_search(cx)
                                            }),
                                        ),
                                )
                            })
                            .child(
                                div()
                                    .px_3()
                                    .py_2()
                                    .rounded_md()
                                    .bg(rgb(0xffffff))
                                    .border_1()
                                    .border_color(rgb(0xe3e7ee))
                                    .text_color(rgb(0x7b8494))
                                    .child(format!("{} 个角色", visible_role_count)),
                            )
                            .child(
                                div()
                                    .id("refresh")
                                    .px_3()
                                    .py_2()
                                    .rounded_md()
                                    .bg(rgb(0x3761e8))
                                    .text_color(rgb(0xffffff))
                                    .cursor_pointer()
                                    .child("重新扫描")
                                    .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .text_sm()
                    .text_color(rgb(0x7b8494))
                    .child(self.status.clone())
                    .child("·")
                    .child(self.skill_catalog_status.clone()),
            )
            .child(
                div()
                    .p_4()
                    .rounded_lg()
                    .bg(rgb(0xffffff))
                    .border_1()
                    .border_color(rgb(0xe3e7ee))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child("数据同步"),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(0x7b8494))
                                    .child("JX3API 令牌保存在系统凭据库"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                div()
                                    .id("save-api-token")
                                    .px_3()
                                    .py_2()
                                    .rounded_md()
                                    .bg(rgb(0x3761e8))
                                    .text_color(rgb(0xffffff))
                                    .cursor_pointer()
                                    .child("从剪贴板保存令牌")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.save_api_token_from_clipboard(cx)
                                    })),
                            )
                            .child(
                                div()
                                    .id("export-roles")
                                    .px_3()
                                    .py_2()
                                    .rounded_md()
                                    .bg(rgb(0xf3f4f6))
                                    .text_color(rgb(0x5f6877))
                                    .cursor_pointer()
                                    .child("导出角色")
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.export_roles_to_file(cx)),
                                    ),
                            )
                            .child(
                                div()
                                    .id("import-roles")
                                    .px_3()
                                    .py_2()
                                    .rounded_md()
                                    .bg(rgb(0xf3f4f6))
                                    .text_color(rgb(0x5f6877))
                                    .cursor_pointer()
                                    .child("从文件导入")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.import_roles_from_file(cx)
                                    })),
                            )
                            .when(self.api_token.is_some(), |this| {
                                this.child(
                                    div()
                                        .id("clear-api-token")
                                        .px_3()
                                        .py_2()
                                        .rounded_md()
                                        .bg(rgb(0xf3f4f6))
                                        .text_color(rgb(0x5f6877))
                                        .cursor_pointer()
                                        .child("清除令牌")
                                        .on_click(
                                            cx.listener(|this, _, _, cx| this.clear_api_token(cx)),
                                        ),
                                )
                            }),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(0x7b8494))
                            .child(self.api_status.clone()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("我的角色"),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                div()
                                    .id("reset-week")
                                    .px_3()
                                    .py_2()
                                    .rounded_md()
                                    .bg(rgb(0xfff4e5))
                                    .text_color(rgb(0x9a5c00))
                                    .cursor_pointer()
                                    .child("新的一周")
                                    .on_click(cx.listener(|this, _, _, cx| this.reset_week(cx))),
                            )
                            .child(
                                div()
                                    .id("create-role-from-file")
                                    .px_3()
                                    .py_2()
                                    .rounded_md()
                                    .bg(rgb(0xe9efff))
                                    .text_color(rgb(0x2449ad))
                                    .cursor_pointer()
                                    .child("导入角色文件")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.import_roles_from_file(cx)
                                    })),
                            ),
                    ),
            )
            .child(if account_cards.is_empty() {
                div()
                    .p_4()
                    .rounded_lg()
                    .bg(rgb(0xffffff))
                    .border_1()
                    .border_color(rgb(0xe3e7ee))
                    .text_sm()
                    .text_color(rgb(0x7b8494))
                    .child("没有符合搜索或筛选条件的角色。")
            } else {
                div().flex().flex_wrap().gap_4().children(account_cards)
            });

        if let Some(snapshot) = self.selected_role_key.as_ref().and_then(|key| {
            self.snapshots
                .iter()
                .find(|snapshot| snapshot_key(snapshot) == *key)
        }) {
            let skill_rows = snapshot
                .levels
                .iter()
                .filter(|(_, level)| **level > 0)
                .enumerate()
                .map(|(index, (id, level))| {
                    let name = self
                        .skill_catalog
                        .as_ref()
                        .and_then(|catalog| catalog.get_by_id(*id))
                        .map(|skill| skill.name.clone())
                        .unwrap_or_else(|| format!("未知技能 #{id}"));
                    div()
                        .id(("local-skill", index))
                        .flex()
                        .items_center()
                        .justify_between()
                        .py_1()
                        .border_b_1()
                        .border_color(rgb(0xf0f2f5))
                        .child(name)
                        .child(format!("{}重", level))
                })
                .collect::<Vec<_>>();
            let book_rows = snapshot
                .inventory
                .iter()
                .enumerate()
                .map(|(index, book)| {
                    let name = self
                        .skill_catalog
                        .as_ref()
                        .and_then(|catalog| catalog.get_by_id(book.id))
                        .map(|skill| skill.name.clone())
                        .unwrap_or_else(|| format!("未知技能 #{}", book.id));
                    div()
                        .id(("local-book", index))
                        .flex()
                        .items_center()
                        .justify_between()
                        .py_1()
                        .border_b_1()
                        .border_color(rgb(0xf0f2f5))
                        .child(name)
                        .child(format!("{}重技能书", book.level))
                })
                .collect::<Vec<_>>();
            content = content.child(
                div()
                    .p_5()
                    .rounded_lg()
                    .bg(rgb(0xffffff))
                    .border_1()
                    .border_color(rgb(0xe3e7ee))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(format!(
                                        "本地技能 · {} / {}",
                                        snapshot.server, snapshot.name
                                    )),
                            )
                            .child(
                                div()
                                    .id("close-local-role-details")
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .bg(rgb(0xf3f4f6))
                                    .text_color(rgb(0x5f6877))
                                    .cursor_pointer()
                                    .child("收起")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.selected_role_key = None;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(div().flex().gap_4().children(vec![
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .child(format!("技能收集 · {} 项", skill_rows.len()))
                            .children(skill_rows),
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .child(format!("背包技能书 · {} 本", book_rows.len()))
                            .children(book_rows),
                    ])),
            );
        }

        if let Some(result) = &self.api_result {
            let snapshot = &result.snapshot;
            let record = &result.record;
            let skills = record
                .skill_list
                .iter()
                .enumerate()
                .map(|(index, skill)| {
                    let match_text = match result
                        .mapping
                        .skills
                        .get(index)
                        .map(|item| &item.skill_match)
                    {
                        Some(SkillMatch::Matched(id)) => format!("已匹配 #{id}"),
                        Some(SkillMatch::Missing) => "未匹配本地技能目录".to_owned(),
                        Some(SkillMatch::Ambiguous(ids)) => {
                            format!("名称歧义：{} 个候选", ids.len())
                        }
                        None => "未加载技能目录".to_owned(),
                    };
                    div()
                        .id(("api-skill", index))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .py_2()
                        .border_1()
                        .border_color(rgb(0xf0f2f5))
                        .child(
                            div()
                                .flex_1()
                                .text_sm()
                                .child(format!("{} · {}", skill.leader_name, skill.skill_name)),
                        )
                        .child(div().text_sm().text_color(rgb(0x7b8494)).child(match_text))
                        .child(format!("{}重", skill.skill_level))
                })
                .collect::<Vec<_>>();
            let role_name = if record.role_name.is_empty() {
                snapshot.name.clone()
            } else {
                record.role_name.clone()
            };
            content = content.child(
                div()
                    .p_5()
                    .rounded_lg()
                    .bg(rgb(0xffffff))
                    .border_1()
                    .border_color(rgb(0xe3e7ee))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(format!("角色详情 · {} / {}", record.server, role_name)),
                            )
                            .child(
                                div()
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .bg(rgb(0xe8f7ee))
                                    .text_color(rgb(0x27844b))
                                    .child("在线数据"),
                            ),
                    )
                    .child(div().flex().gap_3().children(vec![
                            div()
                                .flex_1()
                                .p_3()
                                .rounded_md()
                                .bg(rgb(0xfff4f4))
                                .child(format!("API 精神\n{}", record.skill_energy)),
                            div()
                                .flex_1()
                                .p_3()
                                .rounded_md()
                                .bg(rgb(0xf1f6ff))
                                .child(format!("API 耐力\n{}", record.skill_stamina)),
                            div()
                                .flex_1()
                                .p_3()
                                .rounded_md()
                                .bg(rgb(0xf7f3ff))
                                .child(format!("技能重数\n{} 条", record.skill_count)),
                            div()
                                .flex_1()
                                .p_3()
                                .rounded_md()
                                .bg(rgb(0xf5f6f8))
                                .child(format!(
                                    "映射\n{}/{}",
                                    result.mapping.matched,
                                    record.skill_list.len()
                                )),
                        ]))
                    .child(div().text_sm().text_color(rgb(0x8a93a3)).child(format!(
                        "区服 {} · 角色 ID {} · 更新时间 {}",
                        record.zone,
                        if record.global_id.is_empty() {
                            record.role_id.as_str()
                        } else {
                            record.global_id.as_str()
                        },
                        record.update_time
                    )))
                    .when_some(result.calculated.clone(), |this, calculated| {
                        this.child(div().text_sm().text_color(rgb(0x667085)).child(format!(
                            "Rust 规则计算（未计重数收集）：精神 {} · 耐力 {} · 基础值 {} · 参与 {} 个首领",
                            calculated.spirit,
                            calculated.endurance,
                            calculated.same_level_spirit_endurance,
                            calculated.boss_count
                        )))
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child("技能重数"),
                            )
                            .child(
                                div()
                                    .id("apply-api-skills")
                                    .px_3()
                                    .py_2()
                                    .rounded_md()
                                    .bg(rgb(0xe9efff))
                                    .text_color(rgb(0x2449ad))
                                    .cursor_pointer()
                                    .child("应用已匹配技能")
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.apply_api_result(cx)),
                                    ),
                            ),
                    )
                    .children(skills),
            );
        }

        if self.active_page != Page::Role {
            let page = self.active_page;
            let hint = match page {
                Page::Home => "当前角色数据概况。",
                Page::Stat => "角色精耐、可传功首领与技能数量汇总。",
                Page::Boss => "按首领查看所有角色的收集进度。",
                Page::Map => "展示本周百战地图、首领与效果。",
                Page::Planning => {
                    "按本周 81–100 层掉落，列出各角色尚未达到目标重数且背包没有对应书的技能。"
                }
                Page::Role => "",
                Page::Setting => "本地数据管理与导入导出。",
            };
            let page_body = match page {
                Page::Home => div()
                    .p_5()
                    .rounded_lg()
                    .bg(rgb(0xffffff))
                    .border_1()
                    .border_color(rgb(0xe3e7ee))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("当前数据"),
                    )
                    .child(format!(
                        "已保存 {} 个角色 · {} 个游戏目录 · {}",
                        self.snapshots.len(),
                        self.game_dirs.len(),
                        storage::path().display()
                    ))
                    .child(div().text_sm().text_color(rgb(0x7b8494)).child(
                        "角色数据会自动保存到本地，扫描枫影数据库后与历史数据按 GUID 合并。",
                    )),
                Page::Stat => {
                    let rows = self
                        .snapshots
                        .iter()
                        .map(|snapshot| {
                            let calculated = self.skill_catalog.as_ref().map(|catalog| {
                                spirit::calculate(&snapshot.levels, snapshot.sex, catalog)
                            });
                            let (spirit, endurance) =
                                displayed_energy(snapshot, calculated.as_ref());
                            let teach = calculated
                                .as_ref()
                                .map(|result| result.teach.iter().skip(1).sum::<usize>())
                                .unwrap_or_default();
                            let rule_note = calculated
                                .as_ref()
                                .filter(|_| snapshot.spirit > 0 || snapshot.endurance > 0)
                                .map(|result| {
                                    let spirit_gap = snapshot.spirit - result.spirit;
                                    let endurance_gap = snapshot.endurance - result.endurance;
                                    if spirit_gap == 0 && endurance_gap == 0 {
                                        "规则一致".to_owned()
                                    } else {
                                        format!("规则未计 {spirit_gap}/{endurance_gap}")
                                    }
                                })
                                .unwrap_or_default();
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap_4()
                                .p_3()
                                .border_1()
                                .border_color(rgb(0xf0f2f5))
                                .child(
                                    div()
                                        .w(px(120.0))
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .child(snapshot.name.clone()),
                                )
                                .child(div().w(px(90.0)).text_sm().child(snapshot.server.clone()))
                                .child(
                                    div()
                                        .w(px(90.0))
                                        .text_sm()
                                        .child(format!("精神 {}", spirit)),
                                )
                                .child(
                                    div()
                                        .w(px(90.0))
                                        .text_sm()
                                        .child(format!("耐力 {}", endurance)),
                                )
                                .child(div().flex_1().text_sm().text_color(rgb(0x7b8494)).child(
                                    format!(
                                        "{} 个可传功首领 · {} 个技能{}",
                                        teach,
                                        snapshot.levels.len(),
                                        if rule_note.is_empty() {
                                            String::new()
                                        } else {
                                            format!(" · {rule_note}")
                                        }
                                    ),
                                ))
                        })
                        .collect::<Vec<_>>();
                    div()
                        .p_4()
                        .rounded_lg()
                        .bg(rgb(0xffffff))
                        .border_1()
                        .border_color(rgb(0xe3e7ee))
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child("角色统计"),
                        )
                        .children(rows)
                }
                Page::Boss => {
                    let rows = self
                        .snapshots
                        .iter()
                        .flat_map(|snapshot| {
                            let Some(catalog) = self.skill_catalog.as_ref() else {
                                return Vec::new();
                            };
                            let calculated =
                                spirit::calculate(&snapshot.levels, snapshot.sex, catalog);
                            calculated
                                .bosses
                                .into_iter()
                                .map(|(boss, progress)| {
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .items_center()
                                        .gap_3()
                                        .p_3()
                                        .border_1()
                                        .border_color(rgb(0xf0f2f5))
                                        .child(
                                            div()
                                                .w(px(120.0))
                                                .font_weight(gpui::FontWeight::MEDIUM)
                                                .child(boss),
                                        )
                                        .child(
                                            div()
                                                .w(px(110.0))
                                                .text_sm()
                                                .child(snapshot.name.clone()),
                                        )
                                        .child(div().w(px(90.0)).text_sm().child(format!(
                                            "收集 {}/{}",
                                            progress.collect_count, progress.collect_total
                                        )))
                                        .child(div().w(px(100.0)).text_sm().child(format!(
                                            "{}重 · 精耐 {}/{}",
                                            progress.collect_level,
                                            progress.spirit,
                                            progress.endurance
                                        )))
                                        .child(div().text_sm().text_color(rgb(0x7b8494)).child(
                                            if progress.teach_level > 0 {
                                                format!("可传功 {} 重", progress.teach_level)
                                            } else {
                                                "暂不可传功".to_owned()
                                            },
                                        ))
                                })
                                .collect::<Vec<_>>()
                        })
                        .collect::<Vec<_>>();
                    div()
                        .p_4()
                        .rounded_lg()
                        .bg(rgb(0xffffff))
                        .border_1()
                        .border_color(rgb(0xe3e7ee))
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child("首领收集进度"),
                        )
                        .children(rows)
                }
                Page::Map => {
                    let rows = self
                        .weekly_map
                        .as_ref()
                        .map(|weekly_map| {
                            weekly_map
                                .floors
                                .iter()
                                .map(|floor| {
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .items_center()
                                        .gap_3()
                                        .p_3()
                                        .border_1()
                                        .border_color(rgb(0xf0f2f5))
                                        .child(
                                            div()
                                                .w(px(70.0))
                                                .font_weight(gpui::FontWeight::MEDIUM)
                                                .child(format!("第 {} 层", floor.floor)),
                                        )
                                        .child(div().w(px(120.0)).child(floor.boss_name.clone()))
                                        .child(div().w(px(160.0)).text_sm().child(
                                            if floor.effect_name.is_empty() {
                                                "无特殊效果".to_owned()
                                            } else {
                                                floor.effect_name.clone()
                                            },
                                        ))
                                        .child(
                                            div()
                                                .flex_1()
                                                .text_sm()
                                                .text_color(rgb(0x7b8494))
                                                .child(floor.effect_description.clone()),
                                        )
                                        .child(div().text_sm().text_color(rgb(0x7b8494)).child(
                                            format!(
                                                "首领 #{} · 效果 #{} · {} 个技能 · {} · 状态 {}",
                                                floor.boss_id,
                                                floor.effect_id,
                                                floor.skills.len(),
                                                if floor.can_get_buff {
                                                    "可获得增益"
                                                } else if floor.floor % 10 == 0 {
                                                    "精英"
                                                } else {
                                                    "普通"
                                                },
                                                floor.level_state
                                            ),
                                        ))
                                })
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                    div()
                        .p_4()
                        .rounded_lg()
                        .bg(rgb(0xffffff))
                        .border_1()
                        .border_color(rgb(0xe3e7ee))
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(self.map_status.clone()),
                        )
                        .children(rows)
                }
                Page::Planning => {
                    let map_is_current = self
                        .weekly_map
                        .as_ref()
                        .is_some_and(map::is_usable_current_week);
                    let needs = match (&self.weekly_map, &self.skill_catalog) {
                        (Some(weekly_map), Some(catalog)) => {
                            planning_needs(&self.snapshots, weekly_map, catalog)
                        }
                        _ => Vec::new(),
                    };
                    let rows = needs
                        .iter()
                        .map(|need| {
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap_3()
                                .p_3()
                                .border_1()
                                .border_color(rgb(0xf0f2f5))
                                .child(div().w(px(130.0)).child(need.role_name.clone()))
                                .child(
                                    div()
                                        .w(px(70.0))
                                        .text_sm()
                                        .child(format!("{} 层", need.floor)),
                                )
                                .child(div().w(px(130.0)).child(need.boss_name.clone()))
                                .child(div().flex_1().child(need.skill_name.clone()))
                                .child(div().w(px(130.0)).text_sm().child(format!(
                                    "{} → {} 重",
                                    need.current_level, need.target_level
                                )))
                        })
                        .collect::<Vec<_>>();
                    let recommendations = match (&self.weekly_map, &self.skill_catalog) {
                        (Some(weekly_map), Some(catalog)) => {
                            planner::recommend_teams(&self.snapshots, weekly_map, catalog)
                        }
                        _ => Vec::new(),
                    };
                    let recommendation_rows = recommendations
                        .iter()
                        .enumerate()
                        .map(|(index, team)| {
                            let role_rows = team
                                .roles
                                .iter()
                                .map(|role| {
                                    let top_needs = role
                                        .top_needs
                                        .iter()
                                        .map(|need| {
                                            format!(
                                                "{} {}重（角色{}重、含书{}重；{}层）",
                                                need.skill_name,
                                                need.target_level,
                                                need.current_level,
                                                need.effective_level,
                                                need.floors
                                                    .iter()
                                                    .map(usize::to_string)
                                                    .collect::<Vec<_>>()
                                                    .join("、")
                                            )
                                        })
                                        .collect::<Vec<_>>()
                                        .join("、");
                                    div()
                                        .flex_1()
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .child(format!(
                                            "{}{} · {} 项需求 · 收益 {}",
                                            role.name,
                                            if role.is_healer { "（治疗）" } else { "" },
                                            role.need_count,
                                            role.benefit_score
                                        ))
                                        .child(div().text_sm().text_color(rgb(0x7b8494)).child(
                                            if top_needs.is_empty() {
                                                "本周没有待收集目标技能书。".to_owned()
                                            } else {
                                                top_needs
                                            },
                                        ))
                                })
                                .collect::<Vec<_>>();
                            div()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .p_3()
                                .border_1()
                                .border_color(rgb(0xf0f2f5))
                                .child(format!(
                                    "推荐 {} · 治疗 {} · 输出 {} / {}",
                                    index + 1,
                                    team.healer,
                                    team.dps[0],
                                    team.dps[1]
                                ))
                                .child(div().text_sm().text_color(rgb(0x7b8494)).child(format!(
                                    "{} 个需求 · {} 个首领 · 收益 {} · 冲突 {} · 无效掉落 {} 项（权重 {}）",
                                    team.need_count,
                                    team.unique_boss_count,
                                    team.benefit_score,
                                    team.conflict_score,
                                    team.wasted_drop_count,
                                    team.wasted_drop_score
                                )))
                                .children(role_rows)
                        })
                        .collect::<Vec<_>>();
                    let map_hint = if map_is_current {
                        self.map_status.clone()
                    } else if self.weekly_map.is_some() {
                        "本周地图不可用于规划（数据可能已过期、停用或为空）。点击刷新可重新检查数据源。"
                            .into()
                    } else {
                        "尚未加载地图数据，点击刷新地图后再查看推荐。".into()
                    };
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(
                            div()
                                .p_4()
                                .rounded_lg()
                                .bg(rgb(0xffffff))
                                .border_1()
                                .border_color(rgb(0xe3e7ee))
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(
                                    div().font_weight(gpui::FontWeight::SEMIBOLD).child(format!(
                                        "三人队伍推荐 · {} 组",
                                        recommendations.len()
                                    )),
                                )
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(rgb(0x7b8494))
                                        .child(map_hint.clone()),
                                )
                                .children(recommendation_rows),
                        )
                        .child(
                            div()
                                .p_4()
                                .rounded_lg()
                                .bg(rgb(0xffffff))
                                .border_1()
                                .border_color(rgb(0xe3e7ee))
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(
                                    div()
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .child(format!("待收集技能书需求 · {} 项", needs.len())),
                                )
                                .child(div().text_sm().text_color(rgb(0x7b8494)).child(map_hint))
                                .children(rows),
                        )
                }
                Page::Setting => {
                    div()
                        .p_5()
                        .rounded_lg()
                        .bg(rgb(0xffffff))
                        .border_1()
                        .border_color(rgb(0xe3e7ee))
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(
                            div()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child("本地数据"),
                        )
                        .child(format!("角色库文件：{}", storage::path().display()))
                        .child(div().text_sm().text_color(rgb(0x7b8494)).child(
                            "导出和导入使用剪贴板中的 JSON，适合在不同电脑之间迁移角色数据。",
                        ))
                        .child(
                            div()
                                .flex()
                                .gap_2()
                                .child(
                                    div()
                                        .id("setting-export-roles")
                                        .px_3()
                                        .py_2()
                                        .rounded_md()
                                        .bg(rgb(0xe9efff))
                                        .text_color(rgb(0x2449ad))
                                        .cursor_pointer()
                                        .child("复制兼容导出码")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.export_roles_to_clipboard(cx)
                                        })),
                                )
                                .child(
                                    div()
                                        .id("setting-import-roles")
                                        .px_3()
                                        .py_2()
                                        .rounded_md()
                                        .bg(rgb(0xf3f4f6))
                                        .text_color(rgb(0x5f6877))
                                        .cursor_pointer()
                                        .child("从剪贴板导入")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.import_roles_from_clipboard(cx)
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .gap_2()
                                .child(
                                    div()
                                        .id("setting-file-export")
                                        .px_3()
                                        .py_2()
                                        .rounded_md()
                                        .bg(rgb(0xf3f4f6))
                                        .text_color(rgb(0x5f6877))
                                        .cursor_pointer()
                                        .child("导出到文件")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.export_roles_to_file(cx)
                                        })),
                                )
                                .child(
                                    div()
                                        .id("setting-file-import")
                                        .px_3()
                                        .py_2()
                                        .rounded_md()
                                        .bg(rgb(0xf3f4f6))
                                        .text_color(rgb(0x5f6877))
                                        .cursor_pointer()
                                        .child("从文件导入")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.import_roles_from_file(cx)
                                        })),
                                ),
                        )
                }
                _ => div()
                    .p_5()
                    .rounded_lg()
                    .bg(rgb(0xffffff))
                    .border_1()
                    .border_color(rgb(0xe3e7ee))
                    .child("页面数据接入中"),
            };
            content = div()
                .id("content")
                .flex_1()
                .overflow_y_scroll()
                .bg(rgb(0xf5f6f8))
                .flex()
                .flex_col()
                .gap_4()
                .p_7()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_2xl()
                                .font_weight(gpui::FontWeight::BOLD)
                                .child(page.label()),
                        )
                        .child({
                            let label = match page {
                                Page::Map | Page::Planning => Some("刷新地图"),
                                _ => None,
                            };
                            div().id("page-action").when(label.is_some(), |button| {
                                button
                                    .px_3()
                                    .py_2()
                                    .rounded_md()
                                    .bg(rgb(0xffffff))
                                    .border_1()
                                    .border_color(rgb(0xe3e7ee))
                                    .text_color(rgb(0x7b8494))
                                    .child(label.unwrap_or_default())
                                    .cursor_pointer()
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.load_weekly_map(cx)),
                                    )
                            })
                        }),
                )
                .child(div().text_sm().text_color(rgb(0x7b8494)).child(hint))
                .child(page_body);
        }

        div()
            .id("main-content")
            .size_full()
            .flex()
            .bg(rgb(0xf5f6f8))
            .child(sidebar)
            .child(content)
    }
}
fn main() {
    Application::new().run(|cx: &mut App| {
        let game_dirs = detect_game_dirs();
        let (snapshots, errors) = load_all_snapshots(&game_dirs);
        let status = status_text(game_dirs.len(), snapshots.len(), &errors);
        let state = MonsterHelper {
            active_page: Page::Role,
            game_dirs,
            snapshots,
            status,
            api_token: None,
            api_status: "正在读取系统凭据库……".into(),
            api_busy: false,
            skill_catalog: None,
            skill_catalog_status: "正在读取技能目录……".into(),
            weekly_map: None,
            map_status: "正在读取本周地图……".into(),
            map_busy: false,
            api_result: None,
            selected_role_key: None,
            role_filter: RoleFilter::All,
            role_sort: RoleSort::Default,
            role_search: String::new(),
        };
        let bounds = Bounds::centered(None, size(px(900.0), px(640.0)), cx);
        cx.open_window(
            WindowOptions {
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some("百战小助手".into()),
                    ..Default::default()
                }),
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |_, cx| {
                let view = cx.new(|_| state);
                view.update(cx, |this, cx| this.load_api_token(cx));
                view.update(cx, |this, cx| this.load_skill_catalog(cx));
                view.update(cx, |this, cx| this.load_weekly_map(cx));
                view
            },
        )
        .unwrap();
        cx.activate(true);
    });
}
