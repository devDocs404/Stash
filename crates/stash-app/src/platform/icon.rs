//! Application and tray icons.
//!
//! The primary icons are embedded resources (`stash.ico` and `stash-tray.ico`,
//! generated from the SVG masters in `assets/icon/`). The procedural icon is
//! kept only as a fallback if a resource cannot be loaded.

use std::ffi::c_void;
use std::mem::size_of;

use windows::core::{BOOL, PCWSTR};
use windows::Win32::Foundation::HINSTANCE;
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, GetSystemMetrics, LoadImageW, HICON, ICONINFO, IMAGE_ICON, LR_DEFAULTCOLOR,
    SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON,
};

pub const ICON_SIZE: u32 = 32;
/// Resource IDs from `stash.rc`.
pub const IDI_APP_ICON: usize = 1;
pub const IDI_TRAY_ICON: usize = 2;

unsafe fn load_resource_icon(instance: HINSTANCE, id: usize, small: bool) -> Option<HICON> {
    let (cx, cy) = if small {
        (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON))
    } else {
        (GetSystemMetrics(SM_CXICON), GetSystemMetrics(SM_CYICON))
    };
    let handle = LoadImageW(
        Some(instance),
        PCWSTR(id as *const u16),
        IMAGE_ICON,
        cx,
        cy,
        LR_DEFAULTCOLOR,
    )
    .ok()?;
    if handle.0.is_null() {
        None
    } else {
        Some(HICON(handle.0))
    }
}

/// Loads the embedded application icon at the system large or small size.
pub unsafe fn load_app_icon(instance: HINSTANCE, small: bool) -> HICON {
    load_resource_icon(instance, IDI_APP_ICON, small)
        .or_else(|| unsafe { create_app_icon() })
        .unwrap_or_default()
}

/// Loads the embedded tray icon at the system small-icon size.
pub unsafe fn load_tray_icon(instance: HINSTANCE) -> HICON {
    load_resource_icon(instance, IDI_TRAY_ICON, true)
        .or_else(|| unsafe { create_app_icon() })
        .unwrap_or_default()
}

fn sdf(px: f32, py: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - (hw - r);
    let qy = (py - cy).abs() - (hh - r);
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

fn coverage(px: f32, py: f32, x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> f32 {
    let cx = (x0 + x1) * 0.5;
    let cy = (y0 + y1) * 0.5;
    let hw = (x1 - x0) * 0.5;
    let hh = (y1 - y0) * 0.5;
    (0.5 - sdf(px, py, cx, cy, hw, hh, r)).clamp(0.0, 1.0)
}

/// Builds a premultiplied BGRA 32x32 icon and wraps it in an HICON.
pub unsafe fn create_app_icon() -> Option<HICON> {
    let size = ICON_SIZE;
    let s = size as f32;
    let mut pixels = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let gx = (x as f32 + 0.5) * 32.0 / s;
            let gy = (y as f32 + 0.5) * 32.0 / s;
            let tile = coverage(gx, gy, 1.0, 1.0, 31.0, 31.0, 7.5);
            let t = ((gy - 1.0) / 30.0).clamp(0.0, 1.0);
            let top = [0.99, 0.80, 0.43];
            let bottom = [0.92, 0.64, 0.18];
            let amber = [
                top[0] + (bottom[0] - top[0]) * t,
                top[1] + (bottom[1] - top[1]) * t,
                top[2] + (bottom[2] - top[2]) * t,
            ];
            let mut color = [amber[0] * tile, amber[1] * tile, amber[2] * tile, tile];
            let bars = [
                (8.0, 8.5, 24.0, 11.5, 1.5),
                (8.0, 14.5, 20.8, 17.5, 1.5),
                (8.0, 20.5, 17.6, 23.5, 1.5),
            ];
            for (bx0, by0, bx1, by1, br) in bars {
                let ink = coverage(gx, gy, bx0, by0, bx1, by1, br) * tile;
                color[0] = color[0] * (1.0 - ink) + 0.10 * ink;
                color[1] = color[1] * (1.0 - ink) + 0.08 * ink;
                color[2] = color[2] * (1.0 - ink) + 0.03 * ink;
            }
            let idx = ((y * size + x) * 4) as usize;
            pixels[idx] = (color[2].clamp(0.0, 1.0) * 255.0).round() as u8;
            pixels[idx + 1] = (color[1].clamp(0.0, 1.0) * 255.0).round() as u8;
            pixels[idx + 2] = (color[0].clamp(0.0, 1.0) * 255.0).round() as u8;
            pixels[idx + 3] = (color[3].clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }

    let mem_dc = CreateCompatibleDC(None);
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size as i32,
            biHeight: -(size as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut raw: *mut c_void = std::ptr::null_mut();
    let color = CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut raw, None, 0).ok()?;
    if !raw.is_null() {
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), raw as *mut u8, pixels.len());
    }
    let mask = CreateBitmap(size as i32, size as i32, 1, 1, None);
    let info = ICONINFO {
        fIcon: BOOL(1),
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: mask,
        hbmColor: color,
    };
    let icon = CreateIconIndirect(&info).ok();
    let _ = DeleteObject(HGDIOBJ(mask.0));
    let _ = DeleteObject(HGDIOBJ(color.0));
    let _ = DeleteDC(mem_dc);
    icon
}
