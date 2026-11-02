//! icons.rs —— 系统注册的文件类型图标（2026-10-31）。
//!
//! 解决"不同类型的文件都一个图标看不出区别"：按扩展名读 Windows 注册的类型
//! 图标（SHGetFileInfoW + SHGFI_USEFILETYPES，只查注册表不碰磁盘），转成 PNG
//! data URL 随目录列表下发前端；无注册类型的扩展名回落前端 XP 手绘图标。
//!
//! 缓存按扩展名（注册表查询一次 ~0.1ms，但大目录不该重复查）；
//! 现状边界：按扩展名取"类图标"，.exe 之间不区分各自内嵌的图标
//!（那需要逐文件读 PE 资源，网络目录会拖慢列目录，暂不做）。

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// ext(小写) → PNG data URL；值 None = 查过且无注册类型图标（负缓存）
fn cache() -> &'static Mutex<HashMap<String, Option<String>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 批量取扩展名 → 图标 data URL（只含有图标的项）。dir_list 每次列目录调用。
pub fn icons_for_exts(exts: &[String]) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for ext in exts {
        if let Some(url) = class_icon(ext) {
            out.insert(ext.clone(), url);
        }
    }
    out
}

fn class_icon(ext: &str) -> Option<String> {
    let ext = ext.to_ascii_lowercase();
    // 卫生门槛：空/超长扩展名不查（防脏数据塞爆缓存）
    if ext.is_empty() || ext.len() > 64 {
        return None;
    }
    if let Ok(map) = cache().lock() {
        if let Some(hit) = map.get(&ext) {
            return hit.clone();
        }
    }
    let produced = unsafe { class_icon_uncached(&ext) };
    if let Ok(mut map) = cache().lock() {
        map.insert(ext, produced.clone());
    }
    produced
}

// ============================ 实现（Windows） ============================

/// 按扩展名查注册的类型图标（SHGFI_USEFILETYPES：不需要文件真实存在，
/// 传 "x.ext" 即按扩展名查注册表；SHGFI_ICON 直接拿 HICON，免去 COM/图像列表）
#[cfg(target_os = "windows")]
unsafe fn class_icon_uncached(ext: &str) -> Option<String> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
    use windows::Win32::UI::Shell::{
        SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_SMALLICON, SHGFI_USEFILEATTRIBUTES,
    };

    use crate::fileops::to_wide;

    let fake = format!("x.{ext}");
    let wide = to_wide(&fake);
    let mut shfi = SHFILEINFOW::default();
    let ok = SHGetFileInfoW(
        PCWSTR(wide.as_ptr()),
        FILE_ATTRIBUTE_NORMAL,
        Some(&mut shfi),
        std::mem::size_of::<SHFILEINFOW>() as u32,
        SHGFI_ICON | SHGFI_SMALLICON | SHGFI_USEFILEATTRIBUTES,
    );
    if ok == 0 || shfi.hIcon.is_invalid() {
        return None; // 无注册类型（或查失败）→ 前端回落 XP 手绘
    }
    let png = hicon_to_png(shfi.hIcon);
    let _ = windows::Win32::UI::WindowsAndMessaging::DestroyIcon(shfi.hIcon);
    png.map(|bytes| {
        use base64::Engine;
        let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
        format!("data:image/png;base64,{b64}")
    })
}

/// HICON → PNG 字节。GetIconInfo 拆出颜色位图与单色掩码：
/// 32bpp 位图自带 alpha；老式图标 alpha 全 0，用 AND 掩码补（bit=1 透明）。
#[cfg(target_os = "windows")]
unsafe fn hicon_to_png(hicon: windows::Win32::UI::WindowsAndMessaging::HICON) -> Option<Vec<u8>> {
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DeleteDC, DeleteObject,
        DIB_RGB_COLORS, GetDIBits, GetObjectW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetIconInfo, ICONINFO};

    unsafe fn cleanup(ii: &ICONINFO, dc: Option<windows::Win32::Graphics::Gdi::HDC>) {
        if let Some(dc) = dc {
            let _ = DeleteDC(dc);
        }
        // GetIconInfo 拿到的位图归调用者所有，必须删除防 GDI 句柄泄漏
        if !ii.hbmColor.is_invalid() {
            let _ = DeleteObject(ii.hbmColor.into());
        }
        if !ii.hbmMask.is_invalid() {
            let _ = DeleteObject(ii.hbmMask.into());
        }
    }

    let mut ii: ICONINFO = std::mem::zeroed();
    GetIconInfo(hicon, &mut ii).ok()?;
    let hdc = CreateCompatibleDC(None);
    if hdc.is_invalid() {
        cleanup(&ii, None);
        return None;
    }

    // 颜色位图尺寸（系统小图标：100% DPI 是 16×16，125% 是 20×20，CSS 统一压回 18px）
    let mut bm = BITMAP::default();
    if GetObjectW(
        ii.hbmColor.into(),
        std::mem::size_of::<BITMAP>() as i32,
        Some(&mut bm as *mut _ as *mut _),
    ) == 0
    {
        cleanup(&ii, Some(hdc));
        return None;
    }
    let (w, h) = (bm.bmWidth.max(0) as u32, bm.bmHeight.max(0) as u32);
    if w == 0 || h == 0 || w > 256 || h > 256 {
        cleanup(&ii, Some(hdc));
        return None;
    }

    // ---- 32bpp BGRA（负 biHeight = 自上而下行序，直接是屏幕所见顺序）----
    let mut bmi = BITMAPINFO::default();
    bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = w as i32;
    bmi.bmiHeader.biHeight = -(h as i32);
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB.0;
    let mut px = vec![0u8; (w as usize) * (h as usize) * 4];
    if GetDIBits(
        hdc,
        ii.hbmColor,
        0,
        h,
        Some(px.as_mut_ptr() as _),
        &mut bmi,
        DIB_RGB_COLORS,
    ) == 0
    {
        cleanup(&ii, Some(hdc));
        return None;
    }

    // 老式图标：alpha 全 0 → 用 AND 掩码合成（1bpp，行按 4 字节对齐，bit=1 透明）
    if !px.chunks_exact(4).any(|c| c[3] != 0) {
        let stride = ((w + 31) / 32 * 4) as usize;
        let mut mask = vec![0u8; stride * h as usize];
        let mut mbmi = BITMAPINFO::default();
        mbmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        mbmi.bmiHeader.biWidth = w as i32;
        mbmi.bmiHeader.biHeight = -(h as i32);
        mbmi.bmiHeader.biPlanes = 1;
        mbmi.bmiHeader.biBitCount = 1;
        mbmi.bmiHeader.biCompression = BI_RGB.0;
        if GetDIBits(
            hdc,
            ii.hbmMask,
            0,
            h,
            Some(mask.as_mut_ptr() as _),
            &mut mbmi,
            DIB_RGB_COLORS,
        ) != 0
        {
            for y in 0..h as usize {
                for x in 0..w as usize {
                    let opaque = (mask[y * stride + x / 8] >> (7 - x % 8)) & 1 == 0;
                    px[(y * w as usize + x) * 4 + 3] = if opaque { 255 } else { 0 };
                }
            }
        }
    }
    cleanup(&ii, Some(hdc));

    // BGRA → RGBA
    for c in px.chunks_exact_mut(4) {
        c.swap(0, 2);
    }

    // ---- PNG 编码（png 0.18 已在依赖树里，tauri 传递引入，零额外成本）----
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().ok()?;
        writer.write_image_data(&px).ok()?;
    }
    Some(out)
}

// ---- 非 Windows：无系统图标，前端全部回落 XP 手绘 ----

#[cfg(not(target_os = "windows"))]
unsafe fn class_icon_uncached(_ext: &str) -> Option<String> {
    None
}
