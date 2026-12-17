//! Visual identity: warm dark/light palettes and system fonts.

use std::ffi::c_void;
use std::mem::size_of;

use windows::core::{w, PCWSTR};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, DeleteObject, ANTIALIASED_QUALITY, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
    DEFAULT_CHARSET, DEFAULT_PITCH, FF_DONTCARE, FONT_QUALITY, HFONT, HGDIOBJ, OUT_DEFAULT_PRECIS,
};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub const fn hex(v: u32) -> Self {
        Self(
            ((v >> 16) & 0xFF) as u8,
            ((v >> 8) & 0xFF) as u8,
            (v & 0xFF) as u8,
        )
    }

    pub fn mix(self, other: Rgb, t: f32) -> Rgb {
        let t = t.clamp(0.0, 1.0);
        Rgb(
            (self.0 as f32 + (other.0 as f32 - self.0 as f32) * t).round() as u8,
            (self.1 as f32 + (other.1 as f32 - self.1 as f32) * t).round() as u8,
            (self.2 as f32 + (other.2 as f32 - self.2 as f32) * t).round() as u8,
        )
    }

    pub fn colorref(self) -> windows::Win32::Foundation::COLORREF {
        windows::Win32::Foundation::COLORREF(
            self.0 as u32 | ((self.1 as u32) << 8) | ((self.2 as u32) << 16),
        )
    }

    pub fn packed(self) -> u32 {
        ((self.0 as u32) << 16) | ((self.1 as u32) << 8) | self.2 as u32
    }
}

#[derive(Clone)]
pub struct Theme {
    pub dark: bool,
    pub bg: Rgb,
    pub panel: Rgb,
    pub surface: Rgb,
    pub surface_hover: Rgb,
    pub selected: Rgb,
    pub border: Rgb,
    pub border_strong: Rgb,
    pub divider: Rgb,
    pub text: Rgb,
    pub text_muted: Rgb,
    pub text_faint: Rgb,
    pub accent: Rgb,
    pub accent_top: Rgb,
    pub accent_hover: Rgb,
    pub accent_soft: Rgb,
    pub accent_border: Rgb,
    pub on_accent: Rgb,
    pub error: Rgb,
    pub success: Rgb,
}

impl Theme {
    pub fn dark() -> Self {
        Self {
            dark: true,
            bg: Rgb::hex(0x121316),
            panel: Rgb::hex(0x17181C),
            surface: Rgb::hex(0x1D1F24),
            surface_hover: Rgb::hex(0x252830),
            selected: Rgb::hex(0x28241C),
            border: Rgb::hex(0x2A2D35),
            border_strong: Rgb::hex(0x3B404B),
            divider: Rgb::hex(0x22252C),
            text: Rgb::hex(0xF2F3F5),
            text_muted: Rgb::hex(0xA7ADB9),
            text_faint: Rgb::hex(0x7C8392),
            accent: Rgb::hex(0xF2B84B),
            accent_top: Rgb::hex(0xF8C96A),
            accent_hover: Rgb::hex(0xF8C45C),
            accent_soft: Rgb::hex(0x332A1A),
            accent_border: Rgb::hex(0x6E5524),
            on_accent: Rgb::hex(0x1A1304),
            error: Rgb::hex(0xFF7B72),
            success: Rgb::hex(0x6FD08C),
        }
    }

    pub fn light() -> Self {
        Self {
            dark: false,
            bg: Rgb::hex(0xF4F3F1),
            panel: Rgb::hex(0xFCFCFB),
            surface: Rgb::hex(0xFFFFFF),
            surface_hover: Rgb::hex(0xF0EFEC),
            selected: Rgb::hex(0xF8EEDC),
            border: Rgb::hex(0xE2E0DB),
            border_strong: Rgb::hex(0xCBC8C1),
            divider: Rgb::hex(0xE8E6E1),
            text: Rgb::hex(0x1F2125),
            text_muted: Rgb::hex(0x5C626D),
            text_faint: Rgb::hex(0x6F7580),
            accent: Rgb::hex(0xA96107),
            accent_top: Rgb::hex(0xBE7719),
            accent_hover: Rgb::hex(0x9C5A06),
            accent_soft: Rgb::hex(0xFAEED8),
            accent_border: Rgb::hex(0xDDB673),
            on_accent: Rgb::hex(0xFFFFFF),
            error: Rgb::hex(0xC0392B),
            success: Rgb::hex(0x1D8A4A),
        }
    }

    pub fn edit_bg(&self) -> Rgb {
        self.panel
    }
}

pub fn detect_theme() -> Theme {
    let mut light: u32 = 1;
    let mut cb = size_of::<u32>() as u32;
    let res = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut light as *mut u32 as *mut c_void),
            Some(&mut cb),
        )
    };
    if res.0 == 0 && light != 0 {
        Theme::light()
    } else {
        Theme::dark()
    }
}

pub struct Fonts {
    pub body: HFONT,
    pub body_semi: HFONT,
    pub title: HFONT,
    pub display: HFONT,
    pub small: HFONT,
    pub small_semi: HFONT,
    pub search: HFONT,
    pub editor: HFONT,
    pub icon16: HFONT,
    pub icon14: HFONT,
    pub icon12: HFONT,
    pub eyebrow: HFONT,
    pub button: HFONT,
}

unsafe fn make_font(face: &str, px: f32, weight: i32, quality: FONT_QUALITY) -> HFONT {
    let wide: Vec<u16> = face.encode_utf16().chain(std::iter::once(0)).collect();
    CreateFontW(
        -(px.round() as i32),
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET,
        OUT_DEFAULT_PRECIS,
        CLIP_DEFAULT_PRECIS,
        quality,
        (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
        PCWSTR(wide.as_ptr()),
    )
}

impl Fonts {
    pub fn load() -> Self {
        let ui = "Segoe UI Variable Text";
        let semi = "Segoe UI Semibold";
        let display = "Segoe UI Variable Display";
        let smallf = "Segoe UI Variable Small";
        let icons = "Segoe Fluent Icons";
        unsafe {
            Self {
                body: make_font(ui, 14.0, 400, CLEARTYPE_QUALITY),
                body_semi: make_font(semi, 14.0, 600, CLEARTYPE_QUALITY),
                title: make_font(display, 17.0, 600, CLEARTYPE_QUALITY),
                display: make_font(display, 21.0, 600, CLEARTYPE_QUALITY),
                small: make_font(smallf, 12.5, 400, CLEARTYPE_QUALITY),
                small_semi: make_font(semi, 10.5, 600, CLEARTYPE_QUALITY),
                search: make_font(ui, 18.0, 400, CLEARTYPE_QUALITY),
                editor: make_font(ui, 15.0, 400, CLEARTYPE_QUALITY),
                icon16: make_font(icons, 16.0, 400, ANTIALIASED_QUALITY),
                icon14: make_font(icons, 14.0, 400, ANTIALIASED_QUALITY),
                icon12: make_font(icons, 12.0, 400, ANTIALIASED_QUALITY),
                eyebrow: make_font(semi, 10.0, 600, CLEARTYPE_QUALITY),
                button: make_font(semi, 13.5, 600, CLEARTYPE_QUALITY),
            }
        }
    }

    pub fn destroy(&self) {
        let all = [
            self.body,
            self.body_semi,
            self.title,
            self.display,
            self.small,
            self.small_semi,
            self.search,
            self.editor,
            self.icon16,
            self.icon14,
            self.icon12,
            self.eyebrow,
            self.button,
        ];
        unsafe {
            for font in all {
                let _ = DeleteObject(HGDIOBJ(font.0));
            }
        }
    }
}
