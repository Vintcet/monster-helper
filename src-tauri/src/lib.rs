// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;

#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

const FENGYING_DB_SUFFIXES: &[&str] = &[
    "Game/JX3/bin/zhcn_hd/interface/LM#data/!all-users@zhcn_hd/userdata/monster_skills.db",
    "JX3/bin/zhcn_hd/interface/LM#data/!all-users@zhcn_hd/userdata/monster_skills.db",
    "bin/zhcn_hd/interface/LM#data/!all-users@zhcn_hd/userdata/monster_skills.db",
    "zhcn_hd/interface/LM#data/!all-users@zhcn_hd/userdata/monster_skills.db",
    "interface/LM#data/!all-users@zhcn_hd/userdata/monster_skills.db",
    "LM#data/!all-users@zhcn_hd/userdata/monster_skills.db",
    "!all-users@zhcn_hd/userdata/monster_skills.db",
    "userdata/monster_skills.db",
    "monster_skills.db",
];

/// 给一个用户选的“游戏安装位置”，尝试它下面所有常见的相对路径，返回枫影数据文件。
fn find_fengying_db(root: &Path) -> Option<PathBuf> {
    if root.is_file() && root.file_name()?.to_string_lossy() == "monster_skills.db" {
        return Some(root.to_path_buf());
    }
    for suffix in FENGYING_DB_SUFFIXES {
        let candidate = root.join(suffix);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

#[derive(serde::Serialize)]
struct FengyingDbFile {
    path: String,
    bytes: Vec<u8>,
}

#[tauri::command]
fn read_fengying_db(game_dir: String) -> Result<FengyingDbFile, String> {
    let root = PathBuf::from(&game_dir);
    let path = find_fengying_db(&root)
        .ok_or_else(|| "没有在所选目录下找到枫影百战数据 monster_skills.db，请确认选择的是游戏安装目录".to_string())?;
    let bytes = std::fs::read(&path).map_err(|error| format!("读取枫影数据失败：{error}"))?;
    Ok(FengyingDbFile {
        path: path.to_string_lossy().into_owned(),
        bytes,
    })
}

/// 自动检测游戏安装位置：扫各盘符常见 SeasunGame 目录、常见环境变量，以及当前运行的 JX3 客户端路径。
#[tauri::command]
fn detect_game_dirs() -> Vec<String> {
    let mut roots: Vec<PathBuf> = Vec::new();
    for letter in b'C'..=b'Z' {
        let drive = format!("{}:\\", letter as char);
        roots.push(PathBuf::from(&drive).join("SeasunGame"));
        roots.push(PathBuf::from(&drive).join("SeasunGame").join("Game").join("JX3"));
        roots.push(PathBuf::from(&drive).join("JX3"));
    }
    for key in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Ok(base) = std::env::var(key) {
            roots.push(PathBuf::from(base).join("SeasunGame"));
        }
    }
    if let Ok(base) = std::env::var("LOCALAPPDATA") {
        roots.push(PathBuf::from(base).join("SeasunGame").join("Game").join("JX3"));
    }

    // 正在运行的游戏进程最可靠；取不到也不影响其它候选。
    let output = Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            "Get-Process JX3ClientX64 -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty Path",
        ])
        .output();
    if let Ok(output) = output {
        let exe = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if !exe.is_empty() {
            let mut cursor: Option<&Path> = Some(Path::new(&exe));
            while let Some(path) = cursor {
                if find_fengying_db(path).is_some() {
                    roots.push(path.to_path_buf());
                    break;
                }
                cursor = path.parent();
            }
        }
    }

    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for root in roots {
        if find_fengying_db(&root).is_some() {
            let text = root.to_string_lossy().into_owned();
            if seen.insert(text.clone()) {
                result.push(text);
            }
        }
    }
    result
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_window_state::Builder::new().build())
        .plugin(tauri_plugin_http::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![greet, read_fengying_db, detect_game_dirs])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
