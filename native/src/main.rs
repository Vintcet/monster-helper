mod fengying;
mod jx3api;
mod skills;
mod spirit;

use fengying::{detect_game_dirs, read_snapshots, FengyingSnapshot};
use gpui::{
    div, prelude::*, px, rgb, size, App, Application, Bounds, Context, Render, SharedString,
    Window, WindowBounds, WindowOptions,
};
use skills::{fetch_catalog, SkillCatalog, SkillMapping, SkillMatch};
use spirit::SpiritEnduranceResult;
use std::collections::BTreeMap;
use std::path::PathBuf;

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
    api_result: Option<ApiResult>,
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

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.game_dirs = detect_game_dirs();
        let (snapshots, errors) = load_snapshots(&self.game_dirs);
        self.snapshots = snapshots;
        self.api_result = None;
        self.status = status_text(self.game_dirs.len(), self.snapshots.len(), &errors);
        cx.notify();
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
        let calculated = result.calculated;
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
        if let Some(calculated) = calculated {
            snapshot.spirit = calculated.spirit;
            snapshot.endurance = calculated.endurance;
        }
        if let Some(result) = self.api_result.as_mut() {
            result.snapshot = snapshot.clone();
        }
        self.api_status = format!(
            "已将 {} 条已匹配技能重数应用到当前窗口；未匹配 {} 条、歧义 {} 条保持不变。",
            applied, mapping.missing, mapping.ambiguous
        )
        .into();
        cx.notify();
    }
}

fn load_snapshots(game_dirs: &[PathBuf]) -> (Vec<FengyingSnapshot>, Vec<String>) {
    let mut snapshots = Vec::new();
    let mut errors = Vec::new();
    for dir in game_dirs {
        if let Some(path) = fengying::find_db(dir) {
            match read_snapshots(&path) {
                Ok(items) => snapshots.extend(items),
                Err(error) => errors.push(format!("{}：{error}", path.display())),
            }
        }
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
        let mut grouped = BTreeMap::<String, Vec<(usize, &FengyingSnapshot)>>::new();
        for (index, snapshot) in self.snapshots.iter().enumerate() {
            grouped
                .entry(if snapshot.region.is_empty() {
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
                                            snapshot.spirit,
                                            snapshot.endurance,
                                            snapshot.force
                                        ),
                                    )),
                            )
                            .child(div().text_sm().text_color(rgb(0x8a93a3)).child(format!(
                                "{} 技能 · {}",
                                snapshot.levels.len(),
                                snapshot.guid
                            )))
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
                    .w(px(330.0))
                    .flex_shrink_0()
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
                                    .px_3()
                                    .py_2()
                                    .rounded_md()
                                    .bg(rgb(0xffffff))
                                    .border_1()
                                    .border_color(rgb(0xe3e7ee))
                                    .text_color(rgb(0x7b8494))
                                    .child("搜索角色"),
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
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .bg(rgb(0xe9efff))
                            .text_color(rgb(0x2449ad))
                            .child("+ 创建角色"),
                    ),
            )
            .child(div().flex().flex_wrap().gap_4().children(account_cards));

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
                    .when_some(result.calculated, |this, calculated| {
                        this.child(div().text_sm().text_color(rgb(0x667085)).child(format!(
                            "Rust 规则计算：精神 {} · 耐力 {} · 同重收集后 {} · 参与 {} 个首领",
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
                Page::Home => "欢迎回来。这里保留原版首页的信息区和快捷入口位置。",
                Page::Stat => "统计表格的列配置、筛选栏和角色汇总区已经预留，后续接入数据。",
                Page::Boss => "首领页保留角色选择、筛选条件和首领收集进度区，后续接入数据。",
                Page::Map => "地图页保留地图信息卡和首领入口位置，后续接入数据。",
                Page::Planning => "规划页保留技能需求、角色筛选和计划结果区，后续接入数据。",
                Page::Role => "",
                Page::Setting => "设置页保留数据管理、显示偏好和更新检查区。",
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
                        .child(
                            div()
                                .px_3()
                                .py_2()
                                .rounded_md()
                                .bg(rgb(0xffffff))
                                .border_1()
                                .border_color(rgb(0xe3e7ee))
                                .text_color(rgb(0x7b8494))
                                .child("页面设置"),
                        ),
                )
                .child(div().text_sm().text_color(rgb(0x7b8494)).child(hint))
                .child(div().flex().gap_4().children(vec![
                            div()
                                .flex_1()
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
                                        .child("筛选与操作"),
                                )
                                .child(
                                    div()
                                        .h(px(36.0))
                                        .rounded_md()
                                        .bg(rgb(0xf5f6f8))
                                        .text_color(rgb(0xa0a8b5))
                                        .flex()
                                        .items_center()
                                        .px_3()
                                        .child("搜索、角色选择或筛选条件"),
                                ),
                            div()
                                .flex_1()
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
                                        .child("内容区域"),
                                )
                                .child(
                                    div()
                                        .h(px(120.0))
                                        .rounded_md()
                                        .bg(rgb(0xf8fafc))
                                        .text_color(rgb(0xa0a8b5))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child("数据接入后显示在这里"),
                                ),
                        ]));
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
        let (snapshots, errors) = load_snapshots(&game_dirs);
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
            api_result: None,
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
                view
            },
        )
        .unwrap();
        cx.activate(true);
    });
}
