mod fengying;
mod jx3api;

use fengying::{detect_game_dirs, read_snapshots, FengyingSnapshot};
use gpui::{
    div, prelude::*, px, rgb, size, App, Application, Bounds, Context, Render, SharedString,
    Window, WindowBounds, WindowOptions,
};
use std::path::PathBuf;

const JX3API_CREDENTIAL_KEY: &str = "https://www.jx3api.com/monster-helper";

struct MonsterHelper {
    game_dirs: Vec<PathBuf>,
    snapshots: Vec<FengyingSnapshot>,
    status: SharedString,
    api_token: Option<String>,
    api_status: SharedString,
    api_busy: bool,
    api_result: Option<(FengyingSnapshot, jx3api::Jx3MonsterRecord)>,
}

impl MonsterHelper {
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.game_dirs = detect_game_dirs();
        let (snapshots, errors) = load_snapshots(&self.game_dirs);
        self.snapshots = snapshots;
        self.status = status_text(self.game_dirs.len(), self.snapshots.len(), &errors);
        cx.notify();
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
                        this.api_status = format!(
                            "查询成功：{} / {}，API 返回 {} 个技能重数记录。",
                            record.server, record.role_name, record.skill_count
                        )
                        .into();
                        this.api_result = Some((snapshot, record));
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
        let directories = self
            .game_dirs
            .iter()
            .map(|path| {
                div()
                    .text_sm()
                    .text_color(rgb(0x5f6368))
                    .child(path.to_string_lossy().to_string())
            })
            .collect::<Vec<_>>();
        let snapshot_rows = self
            .snapshots
            .iter()
            .enumerate()
            .map(|(index, snapshot)| {
                div()
                    .id(("snapshot", index))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .child(snapshot.name.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .child(format!("{} / {}", snapshot.region, snapshot.server))
                            .child(format!(
                                "势力 {} · {}号",
                                snapshot.force,
                                if snapshot.sex == 2 { "女" } else { "男" }
                            ))
                            .child(format!("精神 {}", snapshot.spirit))
                            .child(format!("耐力 {}", snapshot.endurance))
                            .child(format!(
                                "技能 {} · 本地 GUID {}",
                                snapshot.levels.len(),
                                snapshot.guid
                            )),
                    )
                    .child(
                        div()
                            .id(("query-api", index))
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .bg(rgb(0xe9efff))
                            .text_color(rgb(0x2449ad))
                            .child(if self.api_busy {
                                "查询中……"
                            } else {
                                "查询 JX3API"
                            })
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.query_api_role(index, cx)),
                            ),
                    )
            })
            .collect::<Vec<_>>();

        let mut root = div()
            .id("main-content")
            .overflow_y_scroll()
            .size_full()
            .bg(rgb(0xf7f8fa))
            .text_color(rgb(0x202124))
            .flex()
            .flex_col()
            .gap_4()
            .p_6()
            .child(
                div()
                    .text_2xl()
                    .font_weight(gpui::FontWeight::BOLD)
                    .child("百战小助手 · GPUI 移植版"),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(0x5f6368))
                    .child("枫影本地快照 + JX3API 单角色在线查询。"),
            )
            .child(
                div()
                    .id("refresh")
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .bg(rgb(0x3761e8))
                    .text_color(rgb(0xffffff))
                    .child("重新扫描游戏目录")
                    .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
            )
            .child(div().text_sm().child(self.status.clone()))
            .child(
                div()
                    .p_4()
                    .rounded_lg()
                    .bg(rgb(0xffffff))
                    .border_1()
                    .border_color(rgb(0xe5e7eb))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("JX3API 单角色查询"),
                    )
                    .child("令牌只保存在系统凭据库；复制 LV.2 令牌后点击保存。")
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
                                        .child("清除令牌")
                                        .on_click(
                                            cx.listener(|this, _, _, cx| this.clear_api_token(cx)),
                                        ),
                                )
                            }),
                    )
                    .child(div().text_sm().child(self.api_status.clone())),
            )
            .child(
                div()
                    .p_4()
                    .rounded_lg()
                    .bg(rgb(0xffffff))
                    .border_1()
                    .border_color(rgb(0xe5e7eb))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("检测到的游戏目录"),
                    )
                    .children(directories),
            )
            .child(
                div()
                    .p_4()
                    .rounded_lg()
                    .bg(rgb(0xffffff))
                    .border_1()
                    .border_color(rgb(0xe5e7eb))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("枫影角色快照"),
                    )
                    .children(snapshot_rows),
            );

        if let Some((snapshot, record)) = &self.api_result {
            let skills = record
                .skill_list
                .iter()
                .enumerate()
                .map(|(index, skill)| {
                    div()
                        .id(("api-skill", index))
                        .flex()
                        .justify_between()
                        .gap_3()
                        .child(format!("{} · {}", skill.leader_name, skill.skill_name))
                        .child(format!("{}重", skill.skill_level))
                })
                .collect::<Vec<_>>();
            let role_name = if record.role_name.is_empty() {
                snapshot.name.clone()
            } else {
                record.role_name.clone()
            };
            root = root.child(
                div()
                    .p_4()
                    .rounded_lg()
                    .bg(rgb(0xffffff))
                    .border_1()
                    .border_color(rgb(0xe5e7eb))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(format!(
                        "线上百战记录：{} / {} / {}",
                        record.zone, record.server, role_name
                    )))
                    .child(format!(
                        "API skill_energy {} · API skill_stamina {}；本地快照 精神 {} · 耐力 {}",
                        record.skill_energy,
                        record.skill_stamina,
                        snapshot.spirit,
                        snapshot.endurance
                    ))
                    .child(format!(
                        "技能重数 {} 条 · 角色 ID {} · 更新时间戳 {}",
                        record.skill_count,
                        if record.global_id.is_empty() {
                            record.role_id.as_str()
                        } else {
                            record.global_id.as_str()
                        },
                        record.update_time
                    ))
                    .children(skills),
            );
        }

        root
    }
}

fn main() {
    Application::new().run(|cx: &mut App| {
        let game_dirs = detect_game_dirs();
        let (snapshots, errors) = load_snapshots(&game_dirs);
        let status = status_text(game_dirs.len(), snapshots.len(), &errors);
        let state = MonsterHelper {
            game_dirs,
            snapshots,
            status,
            api_token: None,
            api_status: "正在读取系统凭据库……".into(),
            api_busy: false,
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
                view
            },
        )
        .unwrap();
        cx.activate(true);
    });
}
