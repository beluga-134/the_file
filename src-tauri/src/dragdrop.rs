//! dragdrop.rs —— 把文件拖出本窗口（OLE DoDragDrop，2026-10-31）。
//!
//! WebView 里的 HTML5 drag-and-drop 是浏览器内部协议，数据出不了 WebView 进程
//! 边界；Chromium 私有的 DownloadURL MIME 又依赖浏览器下载管理器，WebView2 里
//! 不可用。所以拖出只能走 Windows 原生 OLE 拖拽（Explorer 同款机制）：
//!   1. 每个路径 SHParseDisplayName 拿 pidl
//!   2. SHCreateShellItemArrayFromIDLists → BindToHandler(BHID_DataObject)
//!      直接得到 Explorer 同款 IDataObject（自带 CF_HDROP），不手写 20+ 方法
//!   3. 自写一个最小 IDropSource（松键=落放、Esc=取消、系统默认光标）
//!   4. DoDragDrop 阻塞跑模态拖拽循环——必须在 spawn_blocking 线程 + STA/OLE
//!      初始化之后（主线程跑会卡死整个应用）
//!   5. 返回 DropEffect：move 时前端刷新列表（真正的移动由目标窗口执行）
//!
//! 前端触发时机（fileview.ts）：按下行后指针拖到本窗口客户区边缘/之外才启动
//! ——此时鼠标左键仍按着，正好符合 OLE 拖拽的启动条件；窗口内部拖动不经过这里。
//!
//! 已知系统级限制（所有文件管理器共有，不处理）：拖不进提权窗口（UIPI）。

use serde::Serialize;

/// 拖出结果（effect 由落放目标决定并执行文件操作）
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DragOutReport {
    /// "copy" | "move" | "link" | "none"（取消/未落放）
    pub effect: String,
}

// ============================ Tauri commands ============================

/// 启动原生 OLE 拖拽。**同步命令**：Tauri v2 同步命令跑在主线程（本项目
/// open_with_dialog 的模态对话框已实证），这是拖拽能工作的关键——
/// ole32 的 QueryContinueDrag 键态取自调用线程的队列快照，主线程拥有
/// WebView2 子窗口、见过 mousedown，才能读到"左键按着"；此前在 tokio
/// worker 线程上无论 DoDragDrop 还是 SHDoDragDrop 都秒判"已松手"返回
/// none（实测确认）。DoDragDrop 的模态循环会泵消息，主线程短暂阻塞与
/// SHOpenWithDialog 同型，可接受。invoke 在拖拽结束后才返回。
#[cfg(target_os = "windows")]
#[tauri::command]
pub fn drag_out(window: tauri::WebviewWindow, paths: Vec<String>) -> Result<DragOutReport, String> {
    if paths.is_empty() {
        return Err("没有可拖动的项目".into());
    }
    let owner = window.hwnd().ok().map(|h| windows::Win32::Foundation::HWND(h.0));
    drag_out_impl(owner, &paths)
}

#[cfg(not(target_os = "windows"))]
#[tauri::command]
pub fn drag_out(window: tauri::WebviewWindow, paths: Vec<String>) -> Result<DragOutReport, String> {
    let _ = (window, paths);
    Err("拖出仅支持 Windows".into())
}

// ============================ 实现（Windows） ============================

#[cfg(target_os = "windows")]
fn drag_out_impl(owner: Option<windows::Win32::Foundation::HWND>, paths: &[String]) -> Result<DragOutReport, String> {
    use windows::core::{implement, BOOL, HRESULT};

    use windows::Win32::Foundation::{DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS};
    use windows::Win32::System::Com::{CoTaskMemFree, IBindCtx, IDataObject};
    use windows::Win32::System::Ole::{
        DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, IDropSource,
        IDropSource_Impl, OleInitialize, OleUninitialize,
    };
    use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS};
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{
        BHID_DataObject, SHCreateShellItemArrayFromIDLists, SHDoDragDrop, SHParseDisplayName,
    };

    use crate::fileops::{norm_win, to_wide};

    // ---- 最小 IDropSource：全部逻辑交给系统约定 ----
    #[implement(IDropSource)]
    struct DropSource;

    impl IDropSource_Impl for DropSource_Impl {
        /// Esc=取消；左键松开=落放（由 DoDragDrop 内部把 DRAGDROP_S_DROP
        /// 传播给落放目标，目标执行复制/移动）；其余继续拖。
        fn QueryContinueDrag(&self, fescapepressed: BOOL, grfkeystate: MODIFIERKEYS_FLAGS) -> HRESULT {
            if fescapepressed.as_bool() {
                DRAGDROP_S_CANCEL
            } else if grfkeystate.0 & MK_LBUTTON.0 == 0 {
                DRAGDROP_S_DROP
            } else {
                HRESULT(0) // S_OK，继续拖
            }
        }

        /// 返回"用系统默认拖拽光标"（复制 +/移动箭头/禁止圆杠，免费获得）
        fn GiveFeedback(&self, _dweffect: DROPEFFECT) -> HRESULT {
            DRAGDROP_S_USEDEFAULTCURSORS
        }
    }

    unsafe {
        // OLE 要求 STA：主线程大概率已被 wry/webview2 初始化过 STA，
        // OleInitialize 返回 S_FALSE 也是成功（windows-rs 映射为 Ok），
        // 仍需与 OleUninitialize 配对。
        OleInitialize(None).map_err(|e| format!("OleInitialize 失败：{e}"))?;

        let mut pidls: Vec<*const ITEMIDLIST> = Vec::with_capacity(paths.len());
        let data_obj: Result<IDataObject, windows::core::Error> = (|| {
            for p in paths {
                let wide = to_wide(&norm_win(p));
                let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
                SHParseDisplayName(
                    windows::core::PCWSTR(wide.as_ptr()),
                    None::<&IBindCtx>,
                    &mut pidl,
                    0,
                    None,
                )?;
                pidls.push(pidl);
            }
            let array = SHCreateShellItemArrayFromIDLists(&pidls)?;
            // Explorer 同款数据对象（CF_HDROP 等），目标窗口拿到的行为与
            // 从资源管理器拖出来完全一致
            Ok(array.BindToHandler(None::<&IBindCtx>, &BHID_DataObject)?)
        })();

        // pidl 是 CoTaskMem 分配的，无论成败都要释放（失败的项已在 push 前 ? 返回）
        for pidl in &pidls {
            CoTaskMemFree(Some(*pidl as *const core::ffi::c_void));
        }

        let effect = match data_obj {
            Ok(obj) => {
                let source: IDropSource = DropSource.into();
                // SHDoDragDrop（shell32，带宿主 hwnd）：主线程键态已正确，
                // 用它还能白拿 shell 拖拽图像助手（半透明文件预览图）。
                // 返回 Ok 内含最终 effect（DRAGDROP_S_DROP/CANCEL 是成功码）。
                let allowed = DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK;
                match SHDoDragDrop(owner, &obj, &source, allowed) {
                    Ok(effect) => effect,
                    Err(e) => {
                        OleUninitialize();
                        return Err(format!("SHDoDragDrop 失败：{e}"));
                    }
                }
            }
            Err(e) => {
                OleUninitialize();
                return Err(format!("构造拖拽数据失败：{e}"));
            }
        };
        OleUninitialize();

        let name = if effect.0 == DROPEFFECT_COPY.0 {
            "copy"
        } else if effect.0 == DROPEFFECT_MOVE.0 {
            "move"
        } else if effect.0 == DROPEFFECT_LINK.0 {
            "link"
        } else {
            "none"
        };
        Ok(DragOutReport { effect: name.into() })
    }
}
