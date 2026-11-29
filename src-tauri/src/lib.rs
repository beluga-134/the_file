//! the_file 文件管理器（原 TE Host PoC，2026-10-30 去嵌入定稿）。
//!
//! 架构：Tauri 壳 + WebView 自绘文件列表（src/fileview.ts，类比 xterm.js 打法）
//! + Rust fileops（fileops.rs，目录数据与文件操作）。
//! Tablacus Explorer 软嵌入通道已整体移除；原 TE64 运行时归档于仓库根
//! te64-runtime.tar.zst（恢复即解包，main 分支历史里亦有完整源文件）。
//!
//! 宿主侧仅剩一个非 fileops 命令：read_bookmarks——读取 config/bookmarks.json
//! （书签面板数据源）。路径定位规则：从 exe（打包形态，位于仓库根）或
//! crate manifest（dev 形态，src-tauri/target/…）逐级上溯找 config/ 下的配置
//! （bookmarks.json 书签、open_with.json 打开方式规则——后者见 open_with.rs）。

mod dragdrop;
mod fileops;
mod icons;
mod open_with;

use std::path::PathBuf;

use tauri::{Emitter, Manager};

/// 单实例转发事件：第二实例携带的目录路径（前端 listen 后同窗口打开 + 累计临时书签）
const EXTERNAL_OPEN_EVENT: &str = "external-open";

// ============================ config/ 文件定位 ============================

/// 逐级上溯（最多 8 跳）找 config/<file>（bookmarks.json 书签、open_with.json 打开方式规则共用）；
/// exe 与 manifest 两个起点取先命中。
/// 部署形态：the_file.exe 与 config/ 同级，一跳即中；
/// dev 形态：src-tauri/target/{release,debug} → src-tauri → 仓库根。
pub(crate) fn config_path(file: &str) -> Option<PathBuf> {
    let mut starts: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            starts.push(dir.to_path_buf());
        }
    }
    starts.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")));

    for start in starts {
        let mut cur = Some(start.as_path());
        let mut hops = 0;
        while let Some(dir) = cur {
            let p = dir.join("config").join(file);
            if p.is_file() {
                return Some(p);
            }
            hops += 1;
            if hops > 8 {
                break;
            }
            cur = dir.parent();
        }
    }
    None
}

fn bookmarks_path() -> Option<PathBuf> {
    config_path("bookmarks.json")
}

// ============================ Tauri commands ============================

/// 启动参数解析：目录（第一个非 --skin= 的非空参数）+ 皮肤（--skin=xp|glass）
fn parse_startup_args() -> (Option<String>, Option<String>) {
    let mut dir = None;
    let mut skin = None;
    for arg in std::env::args_os().skip(1) {
        let arg = arg.to_string_lossy().trim().to_string();
        if arg.is_empty() {
            continue;
        }
        if let Some(value) = arg.strip_prefix("--skin=") {
            skin = Some(value.to_string());
        } else if dir.is_none() {
            dir = Some(arg);
        }
    }
    (dir, skin)
}

/// 启动参数传入的初始目录：第一个非空参数（跳过 exe 自身路径与 --skin= 开关）。
/// qq_codex 双击项目标签即以 `the_file.exe <路径>` 启动；无参数返回 None。
#[tauri::command]
fn startup_dir() -> Option<String> {
    parse_startup_args().0
}

/// 启动参数指定的皮肤（--skin=xp|glass；无则 None，前端回落 localStorage 记忆）
#[tauri::command]
fn startup_skin() -> Option<String> {
    parse_startup_args().1
}

/// 黑色玻璃皮肤：纯 alpha 透明（无系统模糊）。
/// 为什么不用系统特效：window-vibrancy 两条路均实测不可用——
/// 1) apply_acrylic 在 Win11 22H2+ 走 DWMSBT_TRANSIENTWINDOW 系统背景板，
///    对透明 WebView2 窗渲染成实色；
/// 2) apply_blur（SWCA ACCENT_ENABLE_BLURBEHIND）与逐像素 alpha 透明窗冲突，同样实色。
/// Windows 未给 WebView2 逐像素透明窗提供受支持的系统模糊；真毛玻璃需 WinUI/Composition 壳。
/// 因此本命令保留为接口兼容（前端仍在调用），实际不再挂任何系统特效。
#[tauri::command]
fn set_glass(app: tauri::AppHandle, enabled: bool) -> Result<(), String> {
    let _ = (app, enabled);
    Ok(())
}

/// 书签 JSON 原文（config/bookmarks.json；找不到/读不了返回 None，前端 toast）
#[tauri::command]
fn read_bookmarks() -> Option<String> {
    bookmarks_path().and_then(|p| std::fs::read_to_string(p).ok())
}

/// 书签写回（tmp + rename 原子替换，避免读到半截 JSON）
#[tauri::command]
fn write_bookmarks(content: String) -> Result<(), String> {
    let path = bookmarks_path().ok_or_else(|| "无法定位 config/bookmarks.json".to_string())?;
    // 先验一下是合法 JSON，防止前端 bug 把书签文件写坏
    serde_json::from_str::<serde_json::Value>(&content)
        .map_err(|e| format!("书签内容不是合法 JSON：{e}"))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, &content).map_err(|e| format!("写入 {} 失败：{e}", tmp.display()))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("rename 失败：{e}"))?;
    Ok(())
}

// ============================ 应用入口 ============================

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // 必须第一个注册：二次启动直接退出，把 argv 里的目录/皮肤转发给已运行实例
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            let mut dir = None;
            let mut skin = None;
            for arg in argv
                .into_iter()
                .skip(1)
                .map(|arg| arg.trim().to_string())
                .filter(|arg| !arg.is_empty())
            {
                if let Some(value) = arg.strip_prefix("--skin=") {
                    skin = Some(value.to_string());
                } else if dir.is_none() {
                    dir = Some(arg);
                }
            }
            if dir.is_some() || skin.is_some() {
                let _ = app.emit(
                    EXTERNAL_OPEN_EVENT,
                    serde_json::json!({ "dir": dir, "skin": skin }),
                );
            }
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .invoke_handler(tauri::generate_handler![
            startup_dir,
            startup_skin,
            set_glass,
            read_bookmarks,
            write_bookmarks,
            fileops::dir_list,
            fileops::shell_open,
            fileops::open_with_dialog,
            fileops::file_paste,
            fileops::file_delete,
            fileops::file_rename,
            fileops::dir_create,
            fileops::path_exists,
            dragdrop::drag_out,
        ])
        .run(tauri::generate_context!())
        .expect("error while running the_file");
}
