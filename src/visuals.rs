use crate::core::Rect;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::{Path, PathBuf},
    sync::OnceLock,
    time::Instant,
};
use windows::{
    Win32::{
        Foundation::{BOOL, COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::*,
        System::{
            LibraryLoader::{GetModuleHandleW, GetProcAddress},
            Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
        },
        UI::{
            Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
            Controls::{
                BP_PAINTPARAMS, BPBF_TOPDOWNDIB, BPPF_ERASE, BeginBufferedPaint, BufferedPaintInit,
                BufferedPaintSetAlpha, BufferedPaintUnInit, CloseThemeData, DRAWITEMSTRUCT,
                DTT_COMPOSITED, DTT_TEXTCOLOR, DTTOPTS, DrawThemeTextEx, EM_GETSEL,
                EndBufferedPaint, GetBufferedPaintBits, HTHEME, ODS_DISABLED, ODS_FOCUS,
                ODS_SELECTED, OpenThemeData,
            },
            HiDpi::GetDpiForWindow,
            Input::KeyboardAndMouse::{SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent},
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::*,
        },
    },
    core::{s, w},
};

#[link(name = "winmm")]
unsafe extern "system" {
    fn timeBeginPeriod(uPeriod: u32) -> u32;
    fn timeEndPeriod(uPeriod: u32) -> u32;
}

pub const TILE_BASE: usize = 400;
pub const PREVIEW: usize = 115;
pub const PREVIOUS: usize = 116;
pub const NEXT: usize = 117;
pub const AUDIO: usize = 118;
pub const REMOVE: usize = 119;
pub const PAGE: usize = 120;
pub const ADD_FOLDER: usize = 122;
pub const FOLDER_FILTER: usize = 123;
pub const FPS: usize = 124;
pub const SELECT_ALL: usize = 125;
pub const CHECK_UPDATES: usize = 126;
pub const VERSION: usize = 127;
pub const CACHE_INFO: usize = 128;
pub const CLEAR_CACHE: usize = 129;
pub const TAB_LIBRARY: usize = 114;
pub const TAB_SETTINGS: usize = 132;
pub const SEARCH: usize = 133;
pub const SORT: usize = 134;
pub const FIND_WALLPAPERS: usize = 135;
pub const PRODUCT_WEBSITE: usize = 136;
pub const SOURCES_BACK: usize = 137;
pub const SITE_BASE: usize = 140;
pub const SOURCES_NOTE: usize = 144;
pub const SETTINGS_NOTE: usize = 145;
pub const SETTINGS_INFO: usize = 146;
pub const SUPPORT: usize = 147;
pub const SAWERIA: usize = 148;
pub const ACRYLIC: usize = 149;
pub const AUTO_UPDATES: usize = 150;
pub const UPDATE_NOW: usize = 151;
pub const UPDATE_WHATS_NEW: usize = 152;
pub const UPDATE_DISABLE: usize = 153;
pub const UPDATE_DISMISS: usize = 154;
pub const TAB_CLOCK: usize = 155;
pub const CLOCK_ENABLE: usize = 156;
pub const CLOCK_LOCK: usize = 157;
pub const CLOCK_BEHIND_ICONS: usize = 158;
pub const CLOCK_24H: usize = 159;
pub const CLOCK_REPOSITION: usize = 160;
pub const CLOCK_RESET_POS: usize = 161;
pub const CLOCK_CTX_POS_SAVED: usize = 162;
pub const CLOCK_CTX_SIZE_DELTA: usize = 163;
pub const CLOCK_CTX_24H: usize = 164;
pub const CLOCK_CTX_LOCK: usize = 165;
pub const CLOCK_CTX_BEHIND_ICONS: usize = 166;
pub const CLOCK_CTX_OPEN_SETTINGS: usize = 167;
pub const CLOCK_CTX_REMOVE: usize = 168;
pub const CLOCK_STYLE_CHANGED: usize = 169;
pub const CLOCK_STYLE_COMMIT: usize = 170;
pub const CLOCK_PICK_COLOR: usize = 171;
pub const CLOCK_CTX_PICK_COLOR: usize = 172;
pub const TRANSPARENT_BAR: usize = 173;
pub const CLOCK_HEX_EDIT: usize = 174;
pub const CLOCK_HEX_CONFIRM: usize = 175;
pub const DECODER_NOW: usize = 176;
pub const DECODER_DISMISS: usize = 177;
pub const QUALITY: usize = 178;
pub const GPU_PREF: usize = 179;
pub const SLIDESHOW: usize = 180;
pub const BATTERY_MODE: usize = 181;
pub const MIN_CLIENT_WIDTH: i32 = 920;
pub const MIN_CLIENT_HEIGHT: i32 = 640;
pub const HEADER_HEIGHT: i32 = 72;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Library,
    Settings,
    Clock,
    Sources,
}

pub fn visible_on(tab: Tab, id: usize) -> bool {
    match id {
        TAB_LIBRARY | TAB_SETTINGS | TAB_CLOCK | 110 | 113 => true,
        101 | ADD_FOLDER => matches!(tab, Tab::Library | Tab::Sources),
        SOURCES_BACK | SOURCES_NOTE => tab == Tab::Sources,
        id if (SITE_BASE..SITE_BASE + 4).contains(&id) => tab == Tab::Sources,
        107 | 108 | 121 | ACRYLIC | AUTO_UPDATES | BATTERY_MODE | SLIDESHOW | CHECK_UPDATES
        | VERSION | CACHE_INFO | CLEAR_CACHE | PRODUCT_WEBSITE | TRANSPARENT_BAR
        | SETTINGS_NOTE | SETTINGS_INFO | SUPPORT | SAWERIA => tab == Tab::Settings,
        CLOCK_ENABLE | CLOCK_LOCK | CLOCK_BEHIND_ICONS | CLOCK_24H | CLOCK_REPOSITION
        | CLOCK_RESET_POS | CLOCK_PICK_COLOR | CLOCK_HEX_EDIT | CLOCK_HEX_CONFIRM => {
            tab == Tab::Clock
        }
        PREVIEW | 112 | 105 | 106 | FPS | QUALITY | GPU_PREF | AUDIO | REMOVE | 102 | 103 | 104
        | SEARCH | SORT | FOLDER_FILTER | SELECT_ALL | FIND_WALLPAPERS | PREVIOUS | NEXT | PAGE => {
            tab == Tab::Library
        }
        id if (TILE_BASE..TILE_BASE + 9).contains(&id) => tab == Tab::Library,
        _ => false,
    }
}

pub fn is_body_control(id: usize) -> bool {
    !matches!(
        id,
        TAB_LIBRARY | TAB_SETTINGS | TAB_CLOCK | 101 | ADD_FOLDER | 110 | 113
    )
}

#[inline]
fn caption_buttons_for_dp(width: i32) -> [(CaptionButton, Rect); 3] {
    let r = |x, y, w, h| Rect {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    };
    [
        (CaptionButton::Minimize, r(width - 134, 18, 36, 36)),
        (CaptionButton::Maximize, r(width - 94, 18, 36, 36)),
        (CaptionButton::Close, r(width - 54, 18, 36, 36)),
    ]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptionButton {
    Minimize,
    Maximize,
    Close,
}

pub struct Layout {
    pub client: Rect,
    pub header: Rect,
    pub footer: Rect,
    pub library: Rect,
    #[cfg_attr(not(test), allow(dead_code))]
    pub pager: Rect,
    pub sidebar: Rect,
    pub title: Rect,
    pub library_title: Rect,
    pub library_note: Rect,
    pub preview_title: Rect,
    pub display_label: Rect,
    pub fit_label: Rect,
    pub settings_title: Rect,
    pub settings_subtitle: Rect,
    pub preferences_title: Rect,
    pub resources_title: Rect,
    pub settings_preferences_panel: Rect,
    pub settings_resources_panel: Rect,
    pub sources_panel: Rect,
    pub sources_title: Rect,
    pub sources_subtitle: Rect,
    pub sidebar_divider: Option<Rect>,
    pub settings_dividers: [Option<Rect>; 2],
    pub sources_divider: Option<Rect>,
    pub caption_divider: Rect,
    pub caption_buttons: [(CaptionButton, Rect); 3],
    pub tile_rects: [Rect; 9],
    controls: [(usize, Rect); 59],
}
impl Layout {
    pub fn new(width: i32, height: i32) -> Self {
        let r = |x, y, w, h| Rect {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        let split = width - 344;
        let footer = r(0, height - 76, width, 76);
        let pause_y = footer.top - 52;
        let pager = r(24, pause_y, split - 48, 36);
        let library = r(24, 248, split - 48, pager.top - 264);
        let tile_col_w = (library.right - library.left - 24) / 3;
        let tile_row_h = (library.bottom - library.top - 24) / 3;
        let tile_rects = std::array::from_fn(|i| {
            r(
                library.left + (i % 3) as i32 * (tile_col_w + 12),
                library.top + (i / 3) as i32 * (tile_row_h + 12),
                tile_col_w,
                tile_row_h,
            )
        });
        let side_x = split + 24;
        let side_width = 296;
        let apply_y = pause_y - 52;
        let audio_y = apply_y - 44;
        let preview_height = (audio_y - 358).clamp(58, side_width * 9 / 16);
        let preview = r(side_x, 128, side_width, preview_height);
        let file = r(side_x, preview.bottom + 6, side_width, 20);
        let display_label = r(side_x, file.bottom + 4, side_width, 16);
        let display = r(side_x, display_label.bottom + 4, side_width, 32);
        let fit_label = r(side_x, display.bottom + 4, side_width, 16);
        let fit = r(side_x, fit_label.bottom + 4, side_width, 32);
        let fps_y = fit.bottom + 8;
        let gpu_y = fps_y + 40;
        let gpu_bottom = gpu_y + 32;
        let content_width = (width - 48).min(1040);
        let content_x = (width - content_width) / 2;
        let column_width = (content_width - 32) / 2;
        let half_column = (column_width - 12) / 2;
        let resources_x = content_x + column_width + 32;
        let settings_note = r(content_x, 212, column_width, 40);
        let source_width = (width - 48).min(840);
        let source_x = (width - source_width) / 2;
        let settings_preferences_panel =
            r(content_x - 12, 172, column_width + 24, footer.top - 188);
        let settings_resources_panel =
            r(resources_x - 12, 172, column_width + 24, footer.top - 188);
        let sources_panel = r(source_x - 12, 168, source_width + 24, footer.top - 188);
        let sidebar_divider = (audio_y - gpu_bottom >= 8)
            .then(|| r(side_x, (gpu_bottom + audio_y) / 2, side_width, 1));
        let settings_dividers = [
            (settings_preferences_panel.bottom > 442).then(|| r(content_x, 438, column_width, 1)),
            (settings_resources_panel.bottom > 442).then(|| r(resources_x, 438, column_width, 1)),
        ];
        let sources_divider =
            (sources_panel.bottom > 408).then(|| r(source_x, 404, source_width, 1));
        let clock_panel_bottom = footer.top - 16;
        let clock_avail_h = (clock_panel_bottom - 320).max(170);
        let clock_wheel_r = ((clock_avail_h - 48) / 2).clamp(44, 62);
        let clock_val_top = 326 + clock_wheel_r * 2 + 14;
        Self {
            client: r(0, 0, width, height),
            header: r(0, 0, width, HEADER_HEIGHT),
            footer,
            library,
            pager,
            sidebar: r(split, 72, width - split, footer.top - 72),
            title: r(24, 18, 140, 36),
            library_title: r(24, 96, split - 264, 32),
            library_note: r(24, 136, split - 48, 20),
            preview_title: r(side_x, 96, side_width, 24),
            display_label,
            fit_label,
            settings_title: r(content_x, 96, content_width, 32),
            settings_subtitle: r(content_x, 136, content_width, 20),
            preferences_title: r(content_x, 184, column_width, 24),
            resources_title: r(resources_x, 184, column_width, 24),
            settings_preferences_panel,
            settings_resources_panel,
            sources_panel,
            sources_title: r(source_x, 96, source_width - 196, 32),
            sources_subtitle: r(source_x, 136, source_width, 24),
            sidebar_divider,
            settings_dividers,
            sources_divider,
            caption_divider: r(width - 146, 22, 1, 28),
            caption_buttons: caption_buttons_for_dp(width),
            tile_rects,
            controls: [
                (101, r(width - 406, 18, 118, 36)),
                (ADD_FOLDER, r(width - 280, 18, 122, 36)),
                (TAB_LIBRARY, r(176, 18, 96, 36)),
                (TAB_SETTINGS, r(280, 18, 96, 36)),
                (TAB_CLOCK, r(384, 18, 96, 36)),
                (SEARCH, r(24, 164, split - 336, 32)),
                (SORT, r(split - 300, 164, 160, 32)),
                (FOLDER_FILTER, r(24, 204, split - 48, 32)),
                (FIND_WALLPAPERS, r(split - 228, 96, 204, 32)),
                (PRODUCT_WEBSITE, r(content_x, 448, half_column, 36)),
                (
                    TRANSPARENT_BAR,
                    r(
                        content_x + half_column + 12,
                        448,
                        column_width - half_column - 12,
                        36,
                    ),
                ),
                (SUPPORT, r(resources_x, 448, column_width, 36)),
                (SAWERIA, r(resources_x, 496, column_width, 36)),
                (PREVIEW, preview),
                (112, file),
                (105, display),
                (106, fit),
                (AUDIO, r(side_x, audio_y, 142, 32)),
                (REMOVE, r(side_x + 154, audio_y, 142, 32)),
                (102, r(side_x, apply_y, side_width, 40)),
                (103, r(side_x, pause_y, 142, 36)),
                (104, r(side_x + 154, pause_y, 142, 36)),
                (107, r(content_x, 260, column_width - 148, 38)),
                (
                    BATTERY_MODE,
                    r(content_x + column_width - 140, 263, 140, 32),
                ),
                (121, r(content_x, 304, column_width, 38)),
                (108, r(content_x, 348, column_width, 38)),
                (ACRYLIC, r(content_x, 392, column_width, 38)),
                (AUTO_UPDATES, r(content_x, 496, column_width, 38)),
                (CLOCK_ENABLE, r(content_x, 260, column_width, 38)),
                (CLOCK_LOCK, r(content_x, 304, column_width, 38)),
                (CLOCK_BEHIND_ICONS, r(content_x, 348, column_width, 38)),
                (CLOCK_24H, r(content_x, 392, column_width, 38)),
                (CLOCK_REPOSITION, r(content_x, 448, column_width, 36)),
                (CLOCK_RESET_POS, r(content_x, 496, column_width, 36)),
                (CLOCK_PICK_COLOR, r(resources_x, 496, column_width, 36)),
                (
                    CLOCK_HEX_EDIT,
                    r(resources_x + 6, clock_val_top - 1, 84, 20),
                ),
                (
                    CLOCK_HEX_CONFIRM,
                    r(resources_x + 102, clock_val_top - 4, 68, 26),
                ),
                (VERSION, r(resources_x, 214, column_width - 188, 24)),
                (
                    CHECK_UPDATES,
                    r(resources_x + column_width - 176, 210, 176, 32),
                ),
                (CACHE_INFO, r(resources_x, 256, column_width, 24)),
                (CLEAR_CACHE, r(resources_x, 292, column_width, 36)),
                (SLIDESHOW, r(resources_x, 340, column_width, 32)),
                (GPU_PREF, r(side_x, gpu_y, side_width, 32)),
                (FPS, r(side_x, fps_y, 142, 32)),
                (QUALITY, r(side_x + 154, fps_y, 142, 32)),
                (SELECT_ALL, r(split - 128, 164, 104, 32)),
                (PREVIOUS, r(pager.left, pager.top, 88, 36)),
                (NEXT, r(pager.left + 100, pager.top, 88, 36)),
                (
                    PAGE,
                    r(
                        pager.left + 200,
                        pager.top,
                        pager.right - pager.left - 200,
                        36,
                    ),
                ),
                (110, r(width - 104, footer.top + 20, 80, 36)),
                (113, r(24, footer.top + 12, width - 152, 52)),
                (SOURCES_BACK, r(source_x + source_width - 180, 96, 180, 32)),
                (SITE_BASE, r(source_x, 184, source_width, 44)),
                (SITE_BASE + 1, r(source_x, 240, source_width, 44)),
                (SITE_BASE + 2, r(source_x, 296, source_width, 44)),
                (SITE_BASE + 3, r(source_x, 352, source_width, 44)),
                (SOURCES_NOTE, r(source_x, 412, source_width, 112)),
                (SETTINGS_NOTE, settings_note),
                (SETTINGS_INFO, r(resources_x, 382, column_width, 50)),
            ],
        }
    }
    pub fn control(&self, id: usize) -> Option<Rect> {
        if (TILE_BASE..TILE_BASE + 9).contains(&id) {
            return Some(self.tile_rects[id - TILE_BASE]);
        }
        self.controls
            .iter()
            .find(|(key, _)| *key == id)
            .map(|(_, area)| *area)
    }
}

// The three identity colours. Every other shade is mixed from these, so the
// palette cannot drift and no fourth hue can creep in.
pub const INK: u32 = 0x111111;
pub const CREAM: u32 = 0xf3eee3;
pub const ORANGE: u32 = 0xd9541e;

const fn mix_channel(a: u32, b: u32, shift: u32, num: u32, den: u32) -> u32 {
    let x = ((a >> shift) & 255) as i32;
    let y = ((b >> shift) & 255) as i32;
    ((x + (y - x) * num as i32 / den as i32) as u32) << shift
}

/// Round-to-nearest premultiplication matching float SDF `.round()`.
const fn premul_channel(channel: u8, alpha: u8) -> u8 {
    ((channel as u16 * alpha as u16 + 127) / 255) as u8
}

/// Linear blend `num/den` of the way from `a` towards `b`.
const fn mix(a: u32, b: u32, num: u32, den: u32) -> u32 {
    mix_channel(a, b, 16, num, den)
        | mix_channel(a, b, 8, num, den)
        | mix_channel(a, b, 0, num, den)
}

pub const TEXT: u32 = CREAM;
pub const TEXT_ON_DARK: u32 = CREAM;
pub const TEXT_ON_ACCENT: u32 = INK;
pub const MUTED: u32 = mix(CREAM, INK, 6, 100);
pub const MUTED_ON_DARK: u32 = MUTED;
pub const ACCENT: u32 = ORANGE;
pub const BODY: u32 = INK;
pub const CANVAS: u32 = INK;
pub const FOOTER: u32 = INK;
pub const PANEL: u32 = mix(INK, CREAM, 3, 100);
pub const CARD: u32 = mix(INK, CREAM, 5, 100);
pub const CARD_LIT: u32 = mix(INK, CREAM, 10, 100);
pub const LINE: u32 = mix(INK, CREAM, 18, 100);
pub const HIGHLIGHT: u32 = mix(INK, CREAM, 30, 100);
pub const DISABLED_TEXT: u32 = mix(CREAM, INK, 26, 100);
const DISABLED_FILL: u32 = mix(INK, CREAM, 4, 100);
const DISABLED_BORDER: u32 = mix(INK, CREAM, 12, 100);
pub const ACTIVE_SURFACE: u32 = mix(INK, ORANGE, 26, 100);
pub const ACCENT_DARK: u32 = mix(ORANGE, INK, 22, 100);
pub const ACCENT_DEEP: u32 = mix(ORANGE, INK, 38, 100);
pub const ACCENT_SOFT: u32 = mix(ORANGE, CREAM, 16, 100);
pub const ACCENT_HOVER: u32 = mix(ORANGE, CREAM, 12, 100);
pub const GLASS_RIM: u32 = mix(INK, CREAM, 48, 100);
pub const PANEL_ALPHA: u8 = 0;
pub const CARD_ALPHA: u8 = 16;
const CONTROL_ALPHA: u8 = 32;
const HOVER_ALPHA: u8 = 64;
const ACTIVE_TILE_ALPHA: u8 = 96;
pub const BORDER_ALPHA: u8 = 200;
const DIVIDER_ALPHA: u8 = 136;
const SEARCH_ALPHA: u8 = 228;
pub const DROPDOWN_ALPHA: u8 = 56;
// Clear smoked Ink Black Acrylic tint (ABGR: AA=0x0c, #111111) avoids grey cast while letting wallpaper patterns show through.
const ACRYLIC_TINT_COLOR: u32 = 0x0c11_1111;
const ODS_NOFOCUSRECT_FLAG: u32 = 0x0200;
const UISF_HIDEFOCUS_FLAG: isize = 0x0001;

pub(crate) fn ease_out_cubic(t: f32) -> f32 {
    let clamped = t.clamp(0.0, 1.0);
    1.0 - (1.0 - clamped).powi(3)
}

fn ease_out_quart(t: f32) -> f32 {
    let inv = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inv * inv * inv * inv
}

fn smoothstep(t: f32) -> f32 {
    let clamped = t.clamp(0.0, 1.0);
    clamped * clamped * (3.0 - 2.0 * clamped)
}

fn backdrop_fade_weight(fading: bool, elapsed_ms: f32, duration_ms: u32) -> u32 {
    if !fading {
        return 255;
    }
    if duration_ms == 0 {
        return 0;
    }
    let raw = (elapsed_ms / duration_ms as f32).clamp(0.0, 1.0);
    ((1.0 - smoothstep(raw)) * 255.0).round().clamp(0.0, 255.0) as u32
}

fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    let t = t.clamp(0.0, 1.0);
    (f32::from(a) + (f32::from(b) - f32::from(a)) * t)
        .round()
        .clamp(0.0, 255.0) as u8
}

fn lerp_rgb(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let mix_c = |shift: u32| -> u32 {
        let ca = ((a >> shift) & 255) as f32;
        let cb = ((b >> shift) & 255) as f32;
        ((ca + (cb - ca) * t).round().clamp(0.0, 255.0) as u32) << shift
    };
    mix_c(16) | mix_c(8) | mix_c(0)
}

fn control_corner_ellipse(id: usize, dpi: i32) -> i32 {
    let base = if matches!(id, TAB_LIBRARY | TAB_SETTINGS | TAB_CLOCK) {
        18
    } else if id == PREVIEW || (TILE_BASE..TILE_BASE + 9).contains(&id) {
        12
    } else {
        10
    };
    base * dpi.max(96) / 96
}

fn control_surface(id: usize) -> (u32, u8) {
    if matches!(
        id,
        PREVIEW
            | 112
            | 105
            | 106
            | FPS
            | AUDIO
            | REMOVE
            | 102
            | 103
            | 104
            | 107
            | 108
            | 121
            | ACRYLIC
            | AUTO_UPDATES
            | BATTERY_MODE
            | SLIDESHOW
            | CLOCK_ENABLE
            | CLOCK_LOCK
            | CLOCK_BEHIND_ICONS
            | CLOCK_24H
            | CLOCK_REPOSITION
            | CLOCK_RESET_POS
            | CLOCK_PICK_COLOR
            | CLOCK_HEX_CONFIRM
            | PRODUCT_WEBSITE
            | TRANSPARENT_BAR
            | CLEAR_CACHE
            | GPU_PREF
            | QUALITY
            | CHECK_UPDATES
            | SUPPORT
            | SAWERIA
            | VERSION
            | CACHE_INFO
            | SETTINGS_NOTE
            | SETTINGS_INFO
            | SOURCES_NOTE
    ) || (SITE_BASE..SITE_BASE + 4).contains(&id)
    {
        (CARD, CARD_ALPHA)
    } else {
        (CANVAS, PANEL_ALPHA)
    }
}
const GLASS_PROPERTY: windows::core::PCWSTR = w!("WallpaperLive.Glass");

pub fn rgb(hex: u32) -> COLORREF {
    COLORREF(((hex >> 16) & 255) | (hex & 0xff00) | ((hex & 255) << 16))
}
fn rect(l: i32, t: i32, r: i32, b: i32) -> RECT {
    RECT {
        left: l,
        top: t,
        right: r,
        bottom: b,
    }
}
struct Bitmap(HBITMAP);
impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.0);
        }
    }
}
pub const MAX_CACHED_THUMBNAILS: usize = 36;

struct ThumbEntry {
    bitmap: Bitmap,
    stamp: u64,
}

struct Skin {
    selected: Option<PathBuf>,
    marked: Vec<PathBuf>,
    playing: Vec<PathBuf>,
    playing_badges: HashMap<PathBuf, String>,
    library_empty: bool,
    tiles: HashMap<usize, PathBuf>,
    thumbnails: HashMap<PathBuf, ThumbEntry>,
    thumb_seq: u64,
    tab: Tab,
}
thread_local! {static SKIN:RefCell<Skin>=RefCell::new(Skin{selected:None,marked:Vec::new(),playing:Vec::new(),playing_badges:HashMap::new(),library_empty:true,tiles:HashMap::new(),thumbnails:HashMap::new(),thumb_seq:0,tab:Tab::Library});}
pub fn library_empty(value: bool) {
    SKIN.with(|s| s.borrow_mut().library_empty = value);
}
pub fn marked(paths: &[PathBuf]) {
    SKIN.with(|skin| skin.borrow_mut().marked = paths.to_vec());
}
pub fn playing(path: Option<PathBuf>) {
    SKIN.with(|s| {
        let mut skin = s.borrow_mut();
        skin.playing = path.into_iter().collect();
        skin.playing_badges.clear();
    });
}
#[cfg_attr(not(test), allow(dead_code))]
pub fn playing_all(paths: &[PathBuf]) {
    SKIN.with(|s| {
        let mut skin = s.borrow_mut();
        if skin.playing.as_slice() != paths {
            skin.playing.clear();
            skin.playing.extend_from_slice(paths);
        }
        skin.playing_badges.clear();
    });
}
pub fn playing_displays(entries: &[(PathBuf, String)]) -> bool {
    SKIN.with(|s| {
        let mut skin = s.borrow_mut();
        let same_paths = skin.playing.len() == entries.len()
            && skin
                .playing
                .iter()
                .zip(entries.iter())
                .all(|(cur, (path, _))| cur == path);
        let same_badges = skin.playing_badges.len() == entries.len()
            && entries
                .iter()
                .all(|(path, badge)| skin.playing_badges.get(path) == Some(badge));
        if same_paths && same_badges {
            return false;
        }
        skin.playing.clear();
        skin.playing_badges.clear();
        for (path, badge) in entries {
            skin.playing.push(path.clone());
            skin.playing_badges.insert(path.clone(), badge.clone());
        }
        true
    })
}
pub fn selected(path: Option<PathBuf>) {
    SKIN.with(|s| {
        let skin = &mut *s.borrow_mut();
        if let Some(ref p) = path {
            let next = skin.thumb_seq.wrapping_add(1);
            if let Some(entry) = skin.thumbnails.get_mut(p) {
                skin.thumb_seq = next;
                entry.stamp = next;
            }
        }
        skin.selected = path;
    });
}
pub fn tiles(paths: &[PathBuf]) {
    SKIN.with(|s| {
        let skin = &mut *s.borrow_mut();
        skin.tiles = paths
            .iter()
            .enumerate()
            .map(|(i, p)| (TILE_BASE + i, p.clone()))
            .collect();
        for p in paths {
            let next = skin.thumb_seq.wrapping_add(1);
            if let Some(entry) = skin.thumbnails.get_mut(p) {
                skin.thumb_seq = next;
                entry.stamp = next;
            }
        }
    });
}
pub fn has_thumbnail(path: &Path) -> bool {
    SKIN.with(|s| s.borrow().thumbnails.contains_key(path))
}
pub fn retain_thumbnails(paths: &[PathBuf]) {
    SKIN.with(|s| {
        let mut skin = s.borrow_mut();
        skin.thumbnails.retain(|path, _| paths.contains(path));
        if (skin.thumbnails.is_empty() && skin.thumbnails.capacity() > 0)
            || skin.thumbnails.capacity() > skin.thumbnails.len().saturating_mul(2) + 8
        {
            skin.thumbnails.shrink_to_fit();
        }
    });
}
pub fn remove_thumbnail(path: &Path) {
    SKIN.with(|s| {
        s.borrow_mut().thumbnails.remove(path);
    });
}
pub fn thumbnail(path: PathBuf, image: HBITMAP) {
    let image = Bitmap(image);
    if image.0.0.is_null() {
        return;
    }
    SKIN.with(|s| {
        let mut skin = s.borrow_mut();
        if skin.thumbnails.len() >= MAX_CACHED_THUMBNAILS && !skin.thumbnails.contains_key(&path) {
            let victim = skin
                .thumbnails
                .iter()
                .filter(|(p, _)| {
                    Some(*p) != skin.selected.as_ref()
                        && !skin.tiles.values().any(|tile| tile == *p)
                })
                .min_by_key(|(_, entry)| entry.stamp)
                .map(|(p, _)| p)
                .or_else(|| {
                    skin.thumbnails
                        .iter()
                        .min_by_key(|(_, entry)| entry.stamp)
                        .map(|(p, _)| p)
                })
                .cloned();
            if let Some(victim) = victim {
                skin.thumbnails.remove(&victim);
            }
        }
        skin.thumb_seq = skin.thumb_seq.wrapping_add(1);
        let stamp = skin.thumb_seq;
        skin.thumbnails.insert(
            path,
            ThumbEntry {
                bitmap: image,
                stamp,
            },
        );
    });
}
pub const ANIM_TIMER_ID: usize = 3;
const BACKDROP_FADE_MS: u32 = 220;
const TAB_ANIM_MS: u32 = 210;
const TOGGLE_ANIM_MS: u32 = 150;
pub const PAGE_ANIM_MS: u32 = 250;
pub const TAB_TRANSITION_MS: u32 = 260;

struct ToggleAnim {
    from: f32,
    pos: f32,
    target: bool,
    start: Instant,
    settled: bool,
}
struct TabSlideAnim {
    from_settings: f32,
    to_settings: f32,
    start: Instant,
}
pub struct CapturedLayer {
    pixels: Vec<u32>,
    width: i32,
    height: i32,
}
struct TransitionAnim {
    clip: RECT,
    direction: i32,
    start: Instant,
    duration_ms: u32,
    old_layer: CapturedLayer,
    new_layer: CapturedLayer,
    hidden: Vec<HWND>,
    restore_focus: Option<HWND>,
    covers_body: bool,
}
#[derive(Default)]
struct AnimState {
    hot: isize,
    caption_hot: Option<CaptionButton>,
    caption_down: Option<CaptionButton>,
    toggles: HashMap<usize, ToggleAnim>,
    tab_slide: Option<TabSlideAnim>,
    transition: Option<TransitionAnim>,
    timer_period_active: bool,
}
impl AnimState {
    fn has_active(&self) -> bool {
        self.tab_slide.is_some()
            || self.transition.is_some()
            || self.toggles.values().any(|toggle| !toggle.settled)
    }
}
thread_local! {
    static ANIM: RefCell<AnimState> = RefCell::new(AnimState::default());
}

pub fn animations_enabled(window: HWND) -> bool {
    !window.0.is_null()
        && unsafe { IsWindowVisible(window).as_bool() && !IsIconic(window).as_bool() }
}

pub fn has_transition() -> bool {
    ANIM.with(|a| a.borrow().transition.is_some())
}

fn is_hot(window: HWND) -> bool {
    !window.0.is_null() && ANIM.with(|a| a.borrow().hot == window.0 as isize)
}

fn monitor_frame_interval_ms() -> u32 {
    use windows::Win32::Graphics::Dwm::{DWM_TIMING_INFO, DwmGetCompositionTimingInfo};
    let mut info = DWM_TIMING_INFO {
        cbSize: std::mem::size_of::<DWM_TIMING_INFO>() as u32,
        ..Default::default()
    };
    // Match the DWM composition refresh rate so transitions advance once per vsync instead of beating at 10ms vs 16.6ms.
    // SAFETY: sized DWM_TIMING_INFO out-parameter with null window queries the primary display cadence.
    if unsafe { DwmGetCompositionTimingInfo(HWND::default(), &mut info) }.is_ok()
        && info.rateRefresh.uiNumerator > 0
        && info.rateRefresh.uiDenominator > 0
    {
        return (info.rateRefresh.uiDenominator as f64 * 1000.0
            / info.rateRefresh.uiNumerator as f64)
            .floor() as u32;
    }
    16
}

fn anim_interval_ms() -> u32 {
    monitor_frame_interval_ms().clamp(8, 16)
}

fn arm_anim_timer(window: HWND) {
    if !window.0.is_null() {
        ANIM.with(|a| {
            let mut state = a.borrow_mut();
            if !state.timer_period_active {
                unsafe {
                    if timeBeginPeriod(1) == 0 {
                        state.timer_period_active = true;
                    }
                }
            }
        });
        let interval = anim_interval_ms();
        unsafe {
            let _ = SetTimer(window, ANIM_TIMER_ID, interval, None);
        }
    }
}

pub fn caption_cluster_rect(window: HWND) -> Option<RECT> {
    if window.0.is_null() {
        return None;
    }
    let mut client = RECT::default();
    // SAFETY: read-only geometry query on live window.
    if unsafe { GetClientRect(window, &mut client) }.is_err() || client.right <= 0 {
        return None;
    }
    let dpi = unsafe { GetDpiForWindow(window) }.max(96) as i32;
    let buttons = caption_buttons_for_dp(client.right * 96 / dpi);
    let first = buttons[0].1;
    let last = buttons[2].1;
    Some(rect(
        first.left * dpi / 96 - 2,
        first.top * dpi / 96 - 2,
        last.right * dpi / 96 + 2,
        last.bottom * dpi / 96 + 2,
    ))
}

pub fn caption_button_hit(window: HWND, x: i32, y: i32) -> Option<CaptionButton> {
    if window.0.is_null() {
        return None;
    }
    let mut client = RECT::default();
    // SAFETY: read-only geometry query on live window.
    if unsafe { GetClientRect(window, &mut client) }.is_err()
        || client.right <= 0
        || client.bottom <= 0
    {
        return None;
    }
    let dpi = unsafe { GetDpiForWindow(window) }.max(96) as i32;
    let buttons = caption_buttons_for_dp(client.right * 96 / dpi);
    buttons.iter().find_map(|(btn, r)| {
        let left = r.left * dpi / 96;
        let top = r.top * dpi / 96;
        let right = r.right * dpi / 96;
        let bottom = r.bottom * dpi / 96;
        (x >= left && x < right && y >= top && y < bottom).then_some(*btn)
    })
}

pub fn set_caption_hover(window: HWND, hot: Option<CaptionButton>) -> bool {
    let changed = ANIM.with(|a| {
        let mut state = a.borrow_mut();
        if state.caption_hot == hot {
            false
        } else {
            state.caption_hot = hot;
            true
        }
    });
    if changed && let Some(area) = caption_cluster_rect(window) {
        // SAFETY: invalidates only the caption button cluster for immediate redraw.
        unsafe {
            let _ = RedrawWindow(window, Some(&area), None, RDW_INVALIDATE | RDW_UPDATENOW);
        }
    }
    changed
}

pub fn set_caption_down(window: HWND, down: Option<CaptionButton>) {
    let changed = ANIM.with(|a| {
        let mut state = a.borrow_mut();
        if state.caption_down == down {
            false
        } else {
            state.caption_down = down;
            true
        }
    });
    if changed && let Some(area) = caption_cluster_rect(window) {
        // SAFETY: invalidates only the caption button cluster for immediate press feedback.
        unsafe {
            let _ = RedrawWindow(window, Some(&area), None, RDW_INVALIDATE | RDW_UPDATENOW);
        }
    }
}

pub fn caption_down() -> Option<CaptionButton> {
    ANIM.with(|a| a.borrow().caption_down)
}

fn disarm_timer_if_idle(window: HWND) {
    let active = ANIM.with(|a| a.borrow().has_active()) || any_backdrop_fading();
    if !active {
        ANIM.with(|a| {
            let mut state = a.borrow_mut();
            if state.timer_period_active {
                unsafe {
                    let _ = timeEndPeriod(1);
                }
                state.timer_period_active = false;
            }
        });
        if !window.0.is_null() {
            unsafe {
                let _ = KillTimer(window, ANIM_TIMER_ID);
            }
        }
    }
}

fn tab_axis(tab: Tab) -> f32 {
    match tab {
        Tab::Library | Tab::Sources => 0.0,
        Tab::Settings => 1.0,
        Tab::Clock => 2.0,
    }
}

pub fn tab_slide_direction(from: Tab, to: Tab) -> i32 {
    let rank = |tab: Tab| match tab {
        Tab::Library => 0,
        Tab::Sources => 1,
        Tab::Settings => 2,
        Tab::Clock => 3,
    };
    if rank(to) >= rank(from) { -1 } else { 1 }
}

fn tab_slide_pos(tab: Tab) -> f32 {
    ANIM.with(|a| {
        let state = a.borrow();
        if let Some(slide) = &state.tab_slide {
            let raw = slide.start.elapsed().as_secs_f32() * 1000.0 / TAB_ANIM_MS as f32;
            let t = ease_out_cubic(raw);
            slide.from_settings + (slide.to_settings - slide.from_settings) * t
        } else {
            tab_axis(tab)
        }
    })
}

fn toggle_progress(id: usize, checked: bool, parent: HWND) -> f32 {
    let mut should_arm = false;
    let pos = ANIM.with(|a| {
        let mut state = a.borrow_mut();
        let now = Instant::now();
        let target_f = if checked { 1.0 } else { 0.0 };
        match state.toggles.get_mut(&id) {
            None => {
                state.toggles.insert(
                    id,
                    ToggleAnim {
                        from: target_f,
                        pos: target_f,
                        target: checked,
                        start: now,
                        settled: true,
                    },
                );
                target_f
            }
            Some(entry) => {
                let current_target = if entry.target { 1.0 } else { 0.0 };
                let raw =
                    now.duration_since(entry.start).as_secs_f32() * 1000.0 / TOGGLE_ANIM_MS as f32;
                entry.pos = if entry.settled || raw >= 1.0 {
                    entry.settled = true;
                    current_target
                } else {
                    entry.from + (current_target - entry.from) * ease_out_cubic(raw)
                };
                if entry.target != checked {
                    entry.from = entry.pos;
                    entry.target = checked;
                    entry.start = now;
                    if animations_enabled(parent) {
                        entry.settled = false;
                        should_arm = true;
                    } else {
                        entry.pos = target_f;
                        entry.from = target_f;
                        entry.settled = true;
                    }
                }
                entry.pos
            }
        }
    });
    if should_arm {
        arm_anim_timer(parent);
    }
    pos
}

pub fn start_tab_pill_anim(window: HWND, from_tab: Tab, to_tab: Tab) {
    let to_pos = tab_axis(to_tab);
    if (tab_axis(from_tab) - to_pos).abs() < f32::EPSILON || !animations_enabled(window) {
        ANIM.with(|a| a.borrow_mut().tab_slide = None);
        return;
    }
    let current = tab_slide_pos(from_tab);
    ANIM.with(|a| {
        a.borrow_mut().tab_slide = Some(TabSlideAnim {
            from_settings: current,
            to_settings: to_pos,
            start: Instant::now(),
        });
    });
    arm_anim_timer(window);
}

unsafe fn set_child_visible_no_redraw(child: HWND, visible: bool) {
    if child.0.is_null() {
        return;
    }
    let flag = if visible {
        SWP_SHOWWINDOW
    } else {
        SWP_HIDEWINDOW
    };
    unsafe {
        if !visible || IsWindow(child).as_bool() {
            if matches!(GetDlgCtrlID(child) as usize, SEARCH | CLOCK_HEX_EDIT) {
                sync_search_layering(GetParent(child).unwrap_or_default(), child, visible);
            }
            let _ = SetWindowPos(
                child,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW | flag,
            );
        }
    }
}

pub(crate) unsafe fn sync_child_visibility(child: HWND, visible: bool) {
    unsafe {
        set_child_visible_no_redraw(child, visible);
    }
}

#[cfg(test)]
pub unsafe fn paint_children_into(
    parent: HWND,
    dc: HDC,
    controls: &[(usize, HWND)],
    filter_clip: Option<RECT>,
    dib_bits: Option<(*mut u32, i32, i32)>,
) {
    // SAFETY: parent and child HWNDs live on this synchronous UI thread; DIB pointer bounds validated.
    unsafe {
        paint_children_with_visibility(parent, dc, controls, filter_clip, dib_bits, true);
    }
}

unsafe fn paint_children_with_visibility(
    parent: HWND,
    dc: HDC,
    controls: &[(usize, HWND)],
    filter_clip: Option<RECT>,
    dib_bits: Option<(*mut u32, i32, i32)>,
    require_visible: bool,
) {
    // SAFETY: parent and child HWNDs live on this synchronous UI thread; DIB pointer bounds validated.
    unsafe {
        let clip_rgn = CreateRectRgn(0, 0, 0, 0);
        for &(id, child) in controls {
            if child.0.is_null()
                || (require_visible && GetWindowLongW(child, GWL_STYLE) as u32 & WS_VISIBLE.0 == 0)
            {
                continue;
            }
            let mut r = RECT::default();
            if GetWindowRect(child, &mut r).is_err() {
                continue;
            }
            let mut pt = [
                POINT {
                    x: r.left,
                    y: r.top,
                },
                POINT {
                    x: r.right,
                    y: r.bottom,
                },
            ];
            MapWindowPoints(None, parent, &mut pt);
            let child_rect = rect(pt[0].x, pt[0].y, pt[1].x, pt[1].y);
            if let Some(clip) = filter_clip
                && (child_rect.right <= clip.left
                    || child_rect.left >= clip.right
                    || child_rect.bottom <= clip.top
                    || child_rect.top >= clip.bottom)
            {
                continue;
            }
            if id == SEARCH || id == CLOCK_HEX_EDIT {
                let cw = child_rect.right - child_rect.left;
                let ch = child_rect.bottom - child_rect.top;
                if cw <= 0 || ch <= 0 {
                    continue;
                }
                let temp_dc = CreateCompatibleDC(dc);
                if !temp_dc.0.is_null() {
                    let mut temp_bits = std::ptr::null_mut();
                    if let Ok(temp_bmp) = CreateDIBSection(
                        temp_dc,
                        &BITMAPINFO {
                            bmiHeader: BITMAPINFOHEADER {
                                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                                biWidth: cw,
                                biHeight: -ch,
                                biPlanes: 1,
                                biBitCount: 32,
                                biCompression: BI_RGB.0,
                                ..Default::default()
                            },
                            ..Default::default()
                        },
                        DIB_RGB_COLORS,
                        &mut temp_bits,
                        None,
                        0,
                    ) {
                        let prev_bmp = SelectObject(temp_dc, temp_bmp);
                        if !temp_bits.is_null() && cw > 0 && ch > 0 {
                            let Some(total) = (cw as usize)
                                .checked_mul(ch as usize)
                                .filter(|&n| n <= isize::MAX as usize / std::mem::size_of::<u32>())
                            else {
                                SelectObject(temp_dc, prev_bmp);
                                let _ = DeleteObject(temp_bmp);
                                let _ = DeleteDC(temp_dc);
                                continue;
                            };
                            std::slice::from_raw_parts_mut(temp_bits as *mut u32, total)
                                .fill(control_color(id));
                            SendMessageW(
                                child,
                                WM_PRINT,
                                WPARAM(temp_dc.0 as usize),
                                LPARAM((PRF_CLIENT | PRF_NONCLIENT | PRF_ERASEBKGND) as isize),
                            );
                            let _ = GdiFlush();
                            let bounds = dib_bits.and_then(|(bits, w, h)| {
                                if bits.is_null() || w <= 0 || h <= 0 {
                                    return None;
                                }
                                let (cx0, cy0, cx1, cy1) = match filter_clip {
                                    Some(clip) => (clip.left, clip.top, clip.right, clip.bottom),
                                    None => (0, 0, w, h),
                                };
                                let x0 = child_rect.left.max(0).max(cx0);
                                let y0 = child_rect.top.max(0).max(cy0);
                                let x1 = child_rect.right.min(w).min(cx1);
                                let y1 = child_rect.bottom.min(h).min(cy1);
                                (x1 > x0 && y1 > y0).then_some((bits, w, h, x0, y0, x1, y1))
                            });
                            if let Some((bits, w, h, x0, y0, x1, y1)) = bounds {
                                let _ = GdiFlush();
                                let a = if glass_enabled(parent) {
                                    SEARCH_ALPHA
                                } else {
                                    255
                                };
                                let inv = 255u8 - a;
                                let temp_slice =
                                    std::slice::from_raw_parts(temp_bits as *const u32, total);
                                let dst_slice =
                                    std::slice::from_raw_parts_mut(bits, (w * h) as usize);
                                for y in y0..y1 {
                                    let dst_row = y as usize * w as usize;
                                    let src_row = (y - child_rect.top) as usize * cw as usize;
                                    for x in x0..x1 {
                                        let src =
                                            temp_slice[src_row + (x - child_rect.left) as usize];
                                        if a == 255 {
                                            dst_slice[dst_row + x as usize] =
                                                (255u32 << 24) | (src & 0x00ff_ffff);
                                        } else {
                                            let bg = dst_slice[dst_row + x as usize];
                                            let bg_a = ((bg >> 24) & 255) as u8;
                                            let bg_r = ((bg >> 16) & 255) as u8;
                                            let bg_g = ((bg >> 8) & 255) as u8;
                                            let bg_b = (bg & 255) as u8;
                                            let src_r = ((src >> 16) & 255) as u8;
                                            let src_g = ((src >> 8) & 255) as u8;
                                            let src_b = (src & 255) as u8;
                                            let out_a = (u16::from(a)
                                                + (u16::from(bg_a) * u16::from(inv) + 127) / 255)
                                                .min(255)
                                                as u8;
                                            let out_r = (u16::from(premul_channel(src_r, a))
                                                + (u16::from(bg_r) * u16::from(inv) + 127) / 255)
                                                .min(u16::from(out_a))
                                                as u8;
                                            let out_g = (u16::from(premul_channel(src_g, a))
                                                + (u16::from(bg_g) * u16::from(inv) + 127) / 255)
                                                .min(u16::from(out_a))
                                                as u8;
                                            let out_b = (u16::from(premul_channel(src_b, a))
                                                + (u16::from(bg_b) * u16::from(inv) + 127) / 255)
                                                .min(u16::from(out_a))
                                                as u8;
                                            dst_slice[dst_row + x as usize] = (u32::from(out_a)
                                                << 24)
                                                | (u32::from(out_r) << 16)
                                                | (u32::from(out_g) << 8)
                                                | u32::from(out_b);
                                        }
                                    }
                                }
                            } else {
                                let _ = BitBlt(
                                    dc,
                                    child_rect.left,
                                    child_rect.top,
                                    cw,
                                    ch,
                                    temp_dc,
                                    0,
                                    0,
                                    SRCCOPY,
                                );
                            }
                        }
                        SelectObject(temp_dc, prev_bmp);
                        let _ = DeleteObject(temp_bmp);
                        let _ = DeleteDC(temp_dc);
                        continue;
                    }
                    let _ = DeleteDC(temp_dc);
                }
            }
            let state = SaveDC(dc);
            if let Some(clip) = filter_clip {
                let _ = IntersectClipRect(dc, clip.left, clip.top, clip.right, clip.bottom);
            }
            let _ = SetViewportOrgEx(dc, child_rect.left, child_rect.top, None);
            if !clip_rgn.0.is_null() && GetWindowRgn(child, clip_rgn).0 != ERROR {
                let _ = OffsetRgn(clip_rgn, child_rect.left, child_rect.top);
                let _ = ExtSelectClipRgn(dc, clip_rgn, RGN_AND);
            }
            SendMessageW(
                child,
                WM_PRINT,
                WPARAM(dc.0 as usize),
                LPARAM((PRF_CLIENT | PRF_NONCLIENT | PRF_ERASEBKGND) as isize),
            );
            let _ = RestoreDC(dc, state);
        }
        if !clip_rgn.0.is_null() {
            let _ = DeleteObject(clip_rgn);
        }
    }
}

pub fn capture_region(
    window: HWND,
    clip: RECT,
    controls: &[(usize, HWND)],
) -> Option<CapturedLayer> {
    if window.0.is_null() {
        return None;
    }
    // SAFETY: transient offscreen 32-bit DIB and DC are deleted before returning.
    unsafe {
        let mut client = RECT::default();
        if GetClientRect(window, &mut client).is_err() {
            return None;
        }
        let bounds = rect(
            clip.left.max(0),
            clip.top.max(0),
            clip.right.min(client.right),
            clip.bottom.min(client.bottom),
        );
        let cw = bounds.right - bounds.left;
        let ch = bounds.bottom - bounds.top;
        if client.right <= 0 || client.bottom <= 0 || cw <= 0 || ch <= 0 {
            return None;
        }
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(screen);
        let _ = ReleaseDC(None, screen);
        if dc.0.is_null() {
            return None;
        }
        let mut bits = std::ptr::null_mut();
        let Ok(bitmap) = CreateDIBSection(
            dc,
            &BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: client.right,
                    biHeight: -client.bottom,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            },
            DIB_RGB_COLORS,
            &mut bits,
            None,
            0,
        ) else {
            let _ = DeleteDC(dc);
            return None;
        };
        let prev = SelectObject(dc, bitmap);
        let Some(total) = (client.right > 0 && client.bottom > 0 && !bits.is_null())
            .then(|| (client.right as usize).checked_mul(client.bottom as usize))
            .flatten()
            .filter(|&n| n <= isize::MAX as usize / std::mem::size_of::<u32>())
        else {
            SelectObject(dc, prev);
            let _ = DeleteObject(bitmap);
            let _ = DeleteDC(dc);
            return None;
        };
        std::slice::from_raw_parts_mut(bits as *mut u32, total).fill(0);
        struct CaptureRegionGuard(bool);
        impl Drop for CaptureRegionGuard {
            fn drop(&mut self) {
                IN_CAPTURE_REGION.with(|c| c.set(self.0));
            }
        }
        let _capture_guard = CaptureRegionGuard(IN_CAPTURE_REGION.with(|c| c.replace(true)));
        paint_into_rect(window, dc, Some(bounds));
        drop(_capture_guard);
        let require_visible = CAPTURE_REQUIRE_VISIBLE.with(Cell::get);
        paint_children_with_visibility(
            window,
            dc,
            controls,
            Some(bounds),
            Some((bits as *mut u32, client.right, client.bottom)),
            require_visible,
        );
        let _ = GdiFlush();
        let src = std::slice::from_raw_parts(bits as *const u32, total);
        let mut pixels = Vec::with_capacity((cw * ch) as usize);
        for y in bounds.top..bounds.bottom {
            let row = y as usize * client.right as usize;
            pixels.extend_from_slice(&src[row + bounds.left as usize..row + bounds.right as usize]);
        }
        SelectObject(dc, prev);
        let _ = DeleteObject(bitmap);
        let _ = DeleteDC(dc);
        Some(CapturedLayer {
            pixels,
            width: cw,
            height: ch,
        })
    }
}

pub fn capture_region_controls(
    window: HWND,
    bounds: RECT,
    controls: &[(usize, HWND)],
) -> Option<CapturedLayer> {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            CAPTURE_REQUIRE_VISIBLE.with(|slot| slot.set(self.0));
        }
    }
    let prev = CAPTURE_REQUIRE_VISIBLE.with(|slot| slot.replace(false));
    let _guard = Restore(prev);
    capture_region(window, bounds, controls)
}

#[allow(dead_code, clippy::too_many_arguments)]
pub fn begin_transition(
    window: HWND,
    clip: RECT,
    direction: i32,
    duration_ms: u32,
    old_layer: CapturedLayer,
    new_layer: CapturedLayer,
    hidden: Vec<HWND>,
    restore_focus: Option<HWND>,
    covers_body: bool,
) {
    begin_transition_with_hide(
        window,
        clip,
        direction,
        duration_ms,
        old_layer,
        new_layer,
        &[],
        hidden,
        restore_focus,
        covers_body,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn begin_transition_with_hide(
    window: HWND,
    clip: RECT,
    direction: i32,
    duration_ms: u32,
    old_layer: CapturedLayer,
    new_layer: CapturedLayer,
    to_hide: &[HWND],
    hidden: Vec<HWND>,
    restore_focus: Option<HWND>,
    covers_body: bool,
) {
    cancel_transition(window);
    if !animations_enabled(window) {
        unsafe {
            for &child in to_hide {
                set_child_visible_no_redraw(child, false);
            }
            for &child in &hidden {
                set_child_visible_no_redraw(child, true);
            }
            if let Some(target) = restore_focus
                && !target.0.is_null()
                && IsWindow(target).as_bool()
                && IsWindowVisible(target).as_bool()
            {
                let _ = SetFocus(target);
            }
            if !window.0.is_null() && IsWindow(window).as_bool() {
                let _ = RedrawWindow(
                    window,
                    Some(&clip),
                    None,
                    RDW_INVALIDATE | RDW_FRAME | RDW_UPDATENOW | RDW_ALLCHILDREN,
                );
            }
        }
        return;
    }
    unsafe {
        for &child in to_hide.iter().chain(hidden.iter()) {
            set_child_visible_no_redraw(child, false);
        }
    }
    ANIM.with(|a| {
        a.borrow_mut().transition = Some(TransitionAnim {
            clip,
            direction,
            start: Instant::now(),
            duration_ms: duration_ms.max(1),
            old_layer,
            new_layer,
            hidden,
            restore_focus,
            covers_body,
        });
    });
    arm_anim_timer(window);
    unsafe {
        let _ = RedrawWindow(window, Some(&clip), None, RDW_INVALIDATE | RDW_UPDATENOW);
    }
}

fn end_transition(window: HWND, anim: TransitionAnim) {
    unsafe {
        for &child in &anim.hidden {
            set_child_visible_no_redraw(child, true);
        }
        if let Some(target) = anim.restore_focus
            && !target.0.is_null()
            && IsWindow(target).as_bool()
            && IsWindowVisible(target).as_bool()
        {
            let _ = SetFocus(target);
        }
        if !window.0.is_null() && IsWindow(window).as_bool() {
            let _ = RedrawWindow(
                window,
                Some(&anim.clip),
                None,
                RDW_INVALIDATE | RDW_FRAME | RDW_UPDATENOW | RDW_ALLCHILDREN,
            );
        }
    }
    drop(anim.old_layer);
    drop(anim.new_layer);
    trim_transient_caches();
}

pub fn cancel_transition(window: HWND) {
    let taken = ANIM.with(|a| a.borrow_mut().transition.take());
    if let Some(anim) = taken {
        end_transition(window, anim);
        disarm_timer_if_idle(window);
    }
}

pub fn tick_animations(window: HWND) -> bool {
    if window.0.is_null() || unsafe { !IsWindow(window).as_bool() || IsIconic(window).as_bool() } {
        cancel_transition(window);
        ANIM.with(|a| {
            let mut state = a.borrow_mut();
            state.tab_slide = None;
            state.toggles.clear();
        });
        TRANSITION_BACKDROP.with(|slot| {
            let mut bd = slot.borrow_mut();
            if bd.fading && (window.0.is_null() || bd.hwnd == window.0 as isize) {
                bd.fading = false;
                bd.fade_start = None;
                bd.fade_duration_ms = 0;
            }
        });
        disarm_timer_if_idle(window);
        return false;
    }
    let now = Instant::now();
    let mut invalidate_tabs = false;
    let mut invalidate_toggles = Vec::new();
    let mut finished_transition = None;
    let mut transition_clip = None;
    let mut fade_tick = false;
    let mut finish_fade = false;
    ANIM.with(|a| {
        let mut state = a.borrow_mut();
        if let Some(slide) = &state.tab_slide {
            invalidate_tabs = true;
            if now.duration_since(slide.start).as_secs_f32() * 1000.0 >= TAB_ANIM_MS as f32 {
                state.tab_slide = None;
            }
        }
        for (&id, entry) in &mut state.toggles {
            if !entry.settled {
                invalidate_toggles.push(id);
                let target_f = if entry.target { 1.0 } else { 0.0 };
                let raw =
                    now.duration_since(entry.start).as_secs_f32() * 1000.0 / TOGGLE_ANIM_MS as f32;
                if raw >= 1.0 {
                    entry.pos = target_f;
                    entry.from = target_f;
                    entry.settled = true;
                } else {
                    entry.pos = entry.from + (target_f - entry.from) * ease_out_cubic(raw);
                }
            }
        }
        if let Some(trans) = &state.transition {
            if now.duration_since(trans.start).as_secs_f32() * 1000.0 >= trans.duration_ms as f32 {
                finished_transition = state.transition.take();
            } else {
                transition_clip = Some(trans.clip);
            }
        }
    });
    TRANSITION_BACKDROP.with(|slot| {
        let mut bd = slot.borrow_mut();
        if bd.active && bd.fading && bd.hwnd == window.0 as isize {
            let hidden = unsafe { !IsWindowVisible(window).as_bool() };
            let elapsed_ms = bd
                .fade_start
                .map(|start| now.duration_since(start).as_secs_f32() * 1000.0)
                .unwrap_or(bd.fade_warmup_ms as f32 + bd.fade_duration_ms as f32);
            let fade_elapsed = elapsed_ms - bd.fade_warmup_ms as f32;
            if hidden
                || !os_window_animations_enabled()
                || !glass_enabled(window)
                || !user_acrylic_enabled()
                || !transparency_enabled()
                || fade_elapsed >= bd.fade_duration_ms as f32
            {
                bd.fading = false;
                bd.fade_start = None;
                bd.fade_warmup_ms = 0;
                bd.fade_duration_ms = 0;
                finish_fade = true;
            } else if fade_elapsed >= 0.0 {
                fade_tick = true;
            }
        }
    });
    unsafe {
        if invalidate_tabs {
            for tab_id in [TAB_LIBRARY, TAB_SETTINGS, TAB_CLOCK] {
                if let Ok(h) = GetDlgItem(window, tab_id as i32)
                    && !h.0.is_null()
                {
                    let _ = RedrawWindow(h, None, None, RDW_INVALIDATE | RDW_UPDATENOW);
                }
            }
        }
        for id in invalidate_toggles {
            if let Ok(h) = GetDlgItem(window, id as i32)
                && !h.0.is_null()
            {
                let _ = RedrawWindow(h, None, None, RDW_INVALIDATE | RDW_UPDATENOW);
            }
        }
        if let Some(anim) = finished_transition {
            end_transition(window, anim);
        } else if !fade_tick && let Some(clip) = transition_clip {
            let _ = RedrawWindow(
                window,
                Some(&clip),
                None,
                RDW_INVALIDATE | RDW_UPDATENOW | RDW_NOCHILDREN,
            );
        }
    }
    if finish_fade {
        finish_backdrop_transition(window);
    } else if fade_tick && !glass_enabled(window) {
        unsafe {
            redraw_backdrop_surfaces(window);
        }
    }
    disarm_timer_if_idle(window);
    ANIM.with(|a| a.borrow().has_active()) || backdrop_fading(window)
}

pub fn set_tab(tab: Tab) {
    if tab != Tab::Clock {
        CLOCK_WHEEL_CACHE.with(|slot| *slot.borrow_mut() = None);
        CLOCK_FOCUS.with(|f| f.set(None));
    }
    SKIN.with(|s| s.borrow_mut().tab = tab);
}

pub fn clear_font_cache() {
    FONTS.with(|f| {
        for (_, font) in f.borrow_mut().drain() {
            // SAFETY: UI thread exclusively owns cached GDI font handles.
            unsafe {
                let _ = DeleteObject(font);
            }
        }
    });
    CLOCK_WHEEL_CACHE.with(|slot| *slot.borrow_mut() = None);
}

pub fn clear() {
    SKIN.with(|s| {
        let mut skin = s.borrow_mut();
        skin.thumbnails.clear();
        skin.thumb_seq = 0;
        skin.tiles.clear();
        skin.selected = None;
        skin.marked.clear();
        skin.playing.clear();
        skin.playing_badges.clear();
        skin.library_empty = true;
    });
    ANIM.with(|a| {
        let mut state = a.borrow_mut();
        if state.timer_period_active {
            unsafe {
                let _ = timeEndPeriod(1);
            }
        }
        *state = AnimState::default();
    });
    BRUSHES.with(|b| {
        for (_, brush) in b.borrow_mut().drain() {
            unsafe {
                let _ = DeleteObject(brush);
            }
        }
    });
    PENS.with(|p| {
        for (_, pen) in p.borrow_mut().drain() {
            unsafe {
                let _ = DeleteObject(pen);
            }
        }
    });
    clear_font_cache();
    CLOCK_FOCUS.with(|f| f.set(None));
    TRANSITION_BACKDROP.with(|slot| *slot.borrow_mut() = TransitionBackdrop::default());
    BX_COLS_SCRATCH.with(|slot| *slot.borrow_mut() = Vec::new());
    BLUR_ROW_SCRATCH.with(|slot| *slot.borrow_mut() = (Vec::new(), Vec::new(), Vec::new()));
    TEXT_SCRATCH.with(|slot| *slot.borrow_mut() = TextScratch::default());
    SYNCED_LAYOUT.with(|slot| slot.set(None));
    invalidate_theme_cache();
    invalidate_os_settings_cache();
}

/// Frees scratch DIBs and inactive offscreen caches once transitions or panel paints settle.
pub fn trim_transient_caches() {
    TEXT_SCRATCH.with(|slot| slot.borrow_mut().reset());
    BX_COLS_SCRATCH.with(|slot| *slot.borrow_mut() = Vec::new());
    BLUR_ROW_SCRATCH.with(|slot| *slot.borrow_mut() = (Vec::new(), Vec::new(), Vec::new()));
    if SKIN.with(|s| s.borrow().tab != Tab::Clock) {
        CLOCK_WHEEL_CACHE.with(|slot| *slot.borrow_mut() = None);
    }
}

/// Releases panel-only GDI handles, thumbnail bitmaps, backdrop buffers, and scratch memory
/// while hidden in the system tray. All caches lazily rebuild on next `show()`.
pub fn trim_for_tray() {
    retain_thumbnails(&[]);
    invalidate_backdrop_cache();
    CLOCK_WHEEL_CACHE.with(|slot| *slot.borrow_mut() = None);
    TEXT_SCRATCH.with(|slot| slot.borrow_mut().reset());
    BX_COLS_SCRATCH.with(|slot| *slot.borrow_mut() = Vec::new());
    BLUR_ROW_SCRATCH.with(|slot| *slot.borrow_mut() = (Vec::new(), Vec::new(), Vec::new()));
    BRUSHES.with(|b| {
        let mut map = b.borrow_mut();
        for (_, brush) in map.drain() {
            // SAFETY: UI thread exclusively owns cached GDI brush handles while panel is hidden.
            unsafe {
                let _ = DeleteObject(brush);
            }
        }
        map.shrink_to_fit();
    });
    PENS.with(|p| {
        let mut map = p.borrow_mut();
        for (_, pen) in map.drain() {
            // SAFETY: UI thread exclusively owns cached GDI pen handles while panel is hidden.
            unsafe {
                let _ = DeleteObject(pen);
            }
        }
        map.shrink_to_fit();
    });
    clear_font_cache();
    FONTS.with(|f| f.borrow_mut().shrink_to_fit());
    invalidate_theme_cache();
    SKIN.with(|s| {
        let mut skin = s.borrow_mut();
        skin.marked.shrink_to_fit();
        skin.playing.shrink_to_fit();
        skin.playing_badges.shrink_to_fit();
        skin.tiles.shrink_to_fit();
    });
}

#[derive(Default)]
struct TransitionBackdrop {
    active: bool,
    captured_while_visible: bool,
    drag_move: bool,
    acrylic_suspended: bool,
    fading: bool,
    fade_start: Option<Instant>,
    fade_warmup_ms: u32,
    fade_duration_ms: u32,
    hwnd: isize,
    win_rect: RECT,
    mon_rect: RECT,
    width: i32,
    height: i32,
    pixels: Vec<u32>,
    raw_pixels: Vec<u32>,
    raw_mon_rect: RECT,
    wallpaper_key: Option<PathBuf>,
}
impl TransitionBackdrop {
    fn reset_state(&mut self) -> bool {
        let was_fading = self.fading;
        self.active = false;
        self.captured_while_visible = false;
        self.drag_move = false;
        self.acrylic_suspended = false;
        self.fading = false;
        self.fade_start = None;
        self.fade_warmup_ms = 0;
        self.fade_duration_ms = 0;
        self.pixels = Vec::new();
        was_fading
    }
}

#[inline(always)]
fn div255_round(v: u32) -> u32 {
    let q = v + 127;
    (q + 1 + (q >> 8)) >> 8
}

#[inline(always)]
fn sample_row_subpixel(row: &[u32], width: i32, sx_fp: i32) -> (u32, u32, u32, u32) {
    let x0 = sx_fp >> 8;
    if x0 + 1 < 0 || x0 >= width {
        return (0, 0, 0, 0);
    }
    let fx = (sx_fp & 255) as u32;
    let p0 = if x0 >= 0 && x0 < width {
        row[x0 as usize]
    } else {
        0
    };
    if fx == 0 {
        return (
            (p0 >> 16) & 255,
            (p0 >> 8) & 255,
            p0 & 255,
            (p0 >> 24) & 255,
        );
    }
    let p1 = if x0 + 1 >= 0 && x0 + 1 < width {
        row[(x0 + 1) as usize]
    } else {
        0
    };
    if (p0 | p1) == 0 {
        return (0, 0, 0, 0);
    }
    let inv = 256 - fx;
    (
        (((p0 >> 16) & 255) * inv + ((p1 >> 16) & 255) * fx + 128) >> 8,
        (((p0 >> 8) & 255) * inv + ((p1 >> 8) & 255) * fx + 128) >> 8,
        ((p0 & 255) * inv + (p1 & 255) * fx + 128) >> 8,
        (((p0 >> 24) & 255) * inv + ((p1 >> 24) & 255) * fx + 128) >> 8,
    )
}

#[inline(always)]
fn write_transition_pixel(
    pixel: &mut RGBQUAD,
    mut fr: u32,
    mut fg: u32,
    mut fb: u32,
    mut fa: u32,
    glass_active: bool,
) {
    if !glass_active {
        let inv = 255 - fa;
        fr = (fr + div255_round(u32::from(pixel.rgbRed) * inv)).min(255);
        fg = (fg + div255_round(u32::from(pixel.rgbGreen) * inv)).min(255);
        fb = (fb + div255_round(u32::from(pixel.rgbBlue) * inv)).min(255);
        fa = 255;
    }
    let out_a = fa as u8;
    pixel.rgbRed = fr.min(fa) as u8;
    pixel.rgbGreen = fg.min(fa) as u8;
    pixel.rgbBlue = fb.min(fa) as u8;
    pixel.rgbReserved = out_a;
}

struct PaintRuntime {
    initialized: bool,
}
impl PaintRuntime {
    fn new() -> Self {
        Self {
            initialized: unsafe { BufferedPaintInit() }.is_ok(),
        }
    }
}
impl Drop for PaintRuntime {
    fn drop(&mut self) {
        if self.initialized {
            unsafe {
                let _ = BufferedPaintUnInit();
            }
        }
    }
}
#[derive(Default)]
struct CachedTheme {
    primary_hwnd: isize,
    primary: HTHEME,
    fallback: HTHEME,
}
impl CachedTheme {
    fn invalidate(&mut self) {
        if self.primary.0 != 0 {
            unsafe {
                let _ = CloseThemeData(self.primary);
            }
            self.primary = HTHEME(0);
        }
        self.primary_hwnd = 0;
        if self.fallback.0 != 0 {
            unsafe {
                let _ = CloseThemeData(self.fallback);
            }
            self.fallback = HTHEME(0);
        }
    }
    unsafe fn get_or_open(&mut self, window: HWND) -> HTHEME {
        if window.0.is_null() {
            if self.fallback.0 == 0 {
                self.fallback = unsafe { OpenThemeData(HWND::default(), w!("WINDOW")) };
            }
            return self.fallback;
        }
        if unsafe { !IsWindow(window).as_bool() } {
            return HTHEME(0);
        }
        let key = window.0 as isize;
        if self.primary_hwnd == key && self.primary.0 != 0 {
            return self.primary;
        }
        if self.primary.0 != 0 {
            unsafe {
                let _ = CloseThemeData(self.primary);
            }
            self.primary = HTHEME(0);
        }
        let opened = unsafe { OpenThemeData(window, w!("WINDOW")) };
        if opened.0 != 0 {
            self.primary_hwnd = key;
            self.primary = opened;
        } else {
            self.primary_hwnd = 0;
        }
        opened
    }
}
impl Drop for CachedTheme {
    fn drop(&mut self) {
        self.invalidate();
    }
}

#[derive(Default)]
struct TextScratch {
    dc: HDC,
    bmp: HBITMAP,
    prev: HGDIOBJ,
    bits: *mut u32,
    w: i32,
    h: i32,
}
impl TextScratch {
    fn reset(&mut self) {
        if !self.dc.0.is_null() {
            unsafe {
                if !self.prev.0.is_null() {
                    let _ = SelectObject(self.dc, self.prev);
                }
                if !self.bmp.0.is_null() {
                    let _ = DeleteObject(self.bmp);
                }
                let _ = DeleteDC(self.dc);
            }
        }
        self.dc = HDC::default();
        self.bmp = HBITMAP::default();
        self.prev = HGDIOBJ::default();
        self.bits = std::ptr::null_mut();
        self.w = 0;
        self.h = 0;
    }

    unsafe fn ensure(&mut self, min_w: i32, min_h: i32) -> bool {
        let min_w = min_w.max(1);
        let min_h = min_h.max(1);
        if !self.dc.0.is_null() && !self.bits.is_null() && self.w >= min_w && self.h >= min_h {
            return true;
        }
        self.reset();
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.0.is_null() {
                return false;
            }
            let cap_w = min_w.max(256);
            let cap_h = min_h.max(64);
            let mut bits = std::ptr::null_mut();
            let Ok(bmp) = CreateDIBSection(
                dc,
                &BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: cap_w,
                        biHeight: -cap_h,
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                },
                DIB_RGB_COLORS,
                &mut bits,
                None,
                0,
            ) else {
                let _ = DeleteDC(dc);
                return false;
            };
            if bits.is_null() {
                let _ = DeleteObject(bmp);
                let _ = DeleteDC(dc);
                return false;
            }
            let prev = SelectObject(dc, bmp);
            self.dc = dc;
            self.bmp = bmp;
            self.prev = prev;
            self.bits = bits as *mut u32;
            self.w = cap_w;
            self.h = cap_h;
            true
        }
    }
}
impl Drop for TextScratch {
    fn drop(&mut self) {
        self.reset();
    }
}

thread_local! {
    static PAINT_RUNTIME: PaintRuntime = PaintRuntime::new();
    static GLASS_BUFFER: Cell<isize> = const { Cell::new(0) };
    static GLASS_AREA: Cell<RECT> = const { Cell::new(RECT { left: 0, top: 0, right: 0, bottom: 0 }) };
    static GLASS_TEXT: Cell<bool> = const { Cell::new(false) };
    static TEXT_THEME: Cell<HTHEME> = const { Cell::new(HTHEME(0)) };
    static TEXT_SCRATCH: RefCell<TextScratch> = RefCell::new(TextScratch::default());
    static THEME_CACHE: RefCell<CachedTheme> = RefCell::new(CachedTheme::default());
    static OS_SETTINGS_CACHE: Cell<(Option<bool>, Option<bool>, Option<bool>)> =
        const { Cell::new((None, None, None)) };
    static BX_COLS_SCRATCH: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
    static BLUR_ROW_SCRATCH: RefCell<(Vec<u32>, Vec<u32>, Vec<u32>)> =
        const { RefCell::new((Vec::new(), Vec::new(), Vec::new())) };
    static USER_ACRYLIC: Cell<bool> = const { Cell::new(false) };
    static CAPTURE_REQUIRE_VISIBLE: Cell<bool> = const { Cell::new(true) };
    static TRANSITION_BACKDROP: RefCell<TransitionBackdrop> = RefCell::new(TransitionBackdrop::default());
    static SYNCED_LAYOUT: Cell<Option<(isize, i32, i32, i32)>> = const { Cell::new(None) };
    static IN_CAPTURE_REGION: Cell<bool> = const { Cell::new(false) };
}

struct TextTargetGuard {
    old_theme: HTHEME,
    old_buffer: isize,
    old_area: RECT,
    old_glass: bool,
}
impl TextTargetGuard {
    fn push(theme: HTHEME, buffer: isize, area: RECT, glass_text: bool) -> Self {
        Self {
            old_theme: TEXT_THEME.with(|slot| slot.replace(theme)),
            old_buffer: GLASS_BUFFER.with(|slot| slot.replace(buffer)),
            old_area: GLASS_AREA.with(|slot| slot.replace(area)),
            old_glass: GLASS_TEXT.with(|slot| slot.replace(glass_text)),
        }
    }
}
impl Drop for TextTargetGuard {
    fn drop(&mut self) {
        TEXT_THEME.with(|slot| slot.set(self.old_theme));
        GLASS_BUFFER.with(|slot| slot.set(self.old_buffer));
        GLASS_AREA.with(|slot| slot.set(self.old_area));
        GLASS_TEXT.with(|slot| slot.set(self.old_glass));
    }
}

unsafe fn cached_window_theme(window: HWND) -> HTHEME {
    THEME_CACHE.with(|cache| unsafe { cache.borrow_mut().get_or_open(window) })
}

pub fn invalidate_theme_cache() {
    THEME_CACHE.with(|cache| cache.borrow_mut().invalidate());
}

pub fn invalidate_os_settings_cache() {
    OS_SETTINGS_CACHE.with(|cache| cache.set((None, None, None)));
}

#[inline]
fn colorref_to_rgb(c: u32) -> u32 {
    let r = c & 0xFF;
    let g = (c >> 8) & 0xFF;
    let b = (c >> 16) & 0xFF;
    (r << 16) | (g << 8) | b
}

pub fn high_contrast_active() -> bool {
    if let Some(cached) = OS_SETTINGS_CACHE.with(|cache| cache.get().2) {
        return cached;
    }
    let mut hc = HIGHCONTRASTW {
        cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    // SAFETY: read-only OS high-contrast query via stack-allocated HIGHCONTRASTW.
    let active = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cbSize,
            Some((&mut hc as *mut HIGHCONTRASTW).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
            && hc.dwFlags.0 & HCF_HIGHCONTRASTON.0 != 0
    };
    OS_SETTINGS_CACHE.with(|cache| {
        let (tr, anim, _) = cache.get();
        cache.set((tr, anim, Some(active)));
    });
    active
}

#[derive(Clone, Copy)]
struct HighContrastColors {
    window: u32,
    window_text: u32,
    btn_face: u32,
    btn_text: u32,
    highlight: u32,
    highlight_text: u32,
    gray_text: u32,
    border: u32,
}

fn high_contrast_colors() -> Option<HighContrastColors> {
    if !high_contrast_active() {
        return None;
    }
    // SAFETY: GetSysColor is a read-only Win32 system palette lookup.
    unsafe {
        Some(HighContrastColors {
            window: colorref_to_rgb(GetSysColor(COLOR_WINDOW)),
            window_text: colorref_to_rgb(GetSysColor(COLOR_WINDOWTEXT)),
            btn_face: colorref_to_rgb(GetSysColor(COLOR_BTNFACE)),
            btn_text: colorref_to_rgb(GetSysColor(COLOR_BTNTEXT)),
            highlight: colorref_to_rgb(GetSysColor(COLOR_HIGHLIGHT)),
            highlight_text: colorref_to_rgb(GetSysColor(COLOR_HIGHLIGHTTEXT)),
            gray_text: colorref_to_rgb(GetSysColor(COLOR_GRAYTEXT)),
            border: colorref_to_rgb(GetSysColor(COLOR_WINDOWFRAME)),
        })
    }
}

pub fn set_user_acrylic(enabled: bool) {
    USER_ACRYLIC.with(|slot| slot.set(enabled));
}

pub fn user_acrylic_enabled() -> bool {
    USER_ACRYLIC.with(Cell::get)
}
struct PaintBuffer {
    handle: isize,
    target: HDC,
    dc: HDC,
    area: RECT,
    window_hwnd: isize,
    client_origin: Option<POINT>,
}
#[inline(always)]
fn fill_interior_pixel(
    pixel: &mut RGBQUAD,
    fill_alpha: u8,
    sheen_w_u8: u32,
    sheen_target_r: u32,
    sheen_target_g: u32,
    sheen_target_b: u32,
) {
    if pixel.rgbReserved != 0 {
        return;
    }
    if sheen_w_u8 == 0 {
        if fill_alpha < 255 {
            pixel.rgbRed = premul_channel(pixel.rgbRed, fill_alpha);
            pixel.rgbGreen = premul_channel(pixel.rgbGreen, fill_alpha);
            pixel.rgbBlue = premul_channel(pixel.rgbBlue, fill_alpha);
        }
        pixel.rgbReserved = fill_alpha;
        return;
    }
    let inv = 255 - sheen_w_u8;
    let r = div255_round(u32::from(pixel.rgbRed) * inv + sheen_target_r * sheen_w_u8) as u8;
    let g = div255_round(u32::from(pixel.rgbGreen) * inv + sheen_target_g * sheen_w_u8) as u8;
    let b = div255_round(u32::from(pixel.rgbBlue) * inv + sheen_target_b * sheen_w_u8) as u8;
    if fill_alpha < 255 {
        pixel.rgbRed = premul_channel(r, fill_alpha);
        pixel.rgbGreen = premul_channel(g, fill_alpha);
        pixel.rgbBlue = premul_channel(b, fill_alpha);
    } else {
        pixel.rgbRed = r;
        pixel.rgbGreen = g;
        pixel.rgbBlue = b;
    }
    pixel.rgbReserved = fill_alpha;
}

impl PaintBuffer {
    unsafe fn new(target: HDC, area: RECT) -> Option<Self> {
        // SAFETY: forwards to buffered paint initialization without attached root window override.
        unsafe { Self::new_for_window(target, area, 0, None) }
    }
    unsafe fn new_for_window(
        target: HDC,
        area: RECT,
        window_hwnd: isize,
        client_origin: Option<POINT>,
    ) -> Option<Self> {
        if target.0.is_null()
            || area.right <= area.left
            || area.bottom <= area.top
            || !PAINT_RUNTIME.with(|runtime| runtime.initialized)
        {
            return None;
        }
        let params = BP_PAINTPARAMS {
            cbSize: std::mem::size_of::<BP_PAINTPARAMS>() as u32,
            dwFlags: BPPF_ERASE,
            ..Default::default()
        };
        let mut dc = HDC::default();
        let handle =
            unsafe { BeginBufferedPaint(target, &area, BPBF_TOPDOWNDIB, Some(&params), &mut dc) };
        if handle == 0 {
            return None;
        }
        if dc.0.is_null() {
            unsafe {
                let _ = EndBufferedPaint(handle, false);
            }
            return None;
        }
        Some(Self {
            handle,
            target,
            dc,
            area,
            window_hwnd,
            client_origin,
        })
    }
    unsafe fn opaque(&self) -> bool {
        unsafe { GdiFlush().as_bool() && BufferedPaintSetAlpha(self.handle, None, 255).is_ok() }
    }
    unsafe fn tint_background(&self, area: RECT, alpha: u8) -> bool {
        let width = self.area.right - self.area.left;
        let height = self.area.bottom - self.area.top;
        let y0 = area.top.max(self.area.top);
        let y1 = area.bottom.min(self.area.bottom);
        let x0 = area.left.max(self.area.left);
        let x1 = area.right.min(self.area.right);
        if y0 >= y1 || x0 >= x1 {
            return true;
        }
        let mut bits = std::ptr::null_mut();
        let mut stride = 0;
        if unsafe { GetBufferedPaintBits(self.handle, &mut bits, &mut stride) }.is_err()
            || bits.is_null()
            || stride < width
            || !unsafe { GdiFlush() }.as_bool()
        {
            return false;
        }
        let Some(len) = (stride as usize)
            .checked_mul(height as usize)
            .filter(|len| *len <= isize::MAX as usize / std::mem::size_of::<RGBQUAD>())
        else {
            return false;
        };
        // SAFETY: GetBufferedPaintBits owns stride * buffer height RGBQUADs until EndBufferedPaint.
        let pixels = unsafe { std::slice::from_raw_parts_mut(bits, len) };
        for y in y0..y1 {
            let row = (y - self.area.top) as usize * stride as usize;
            for x in x0..x1 {
                let pixel = &mut pixels[row + (x - self.area.left) as usize];
                if pixel.rgbReserved == 0 {
                    pixel.rgbBlue = premul_channel(pixel.rgbBlue, alpha);
                    pixel.rgbGreen = premul_channel(pixel.rgbGreen, alpha);
                    pixel.rgbRed = premul_channel(pixel.rgbRed, alpha);
                    pixel.rgbReserved = alpha;
                }
            }
        }
        true
    }
    unsafe fn clear_alpha(&self, area: RECT) -> bool {
        let width = self.area.right - self.area.left;
        let height = self.area.bottom - self.area.top;
        let y0 = area.top.max(self.area.top);
        let y1 = area.bottom.min(self.area.bottom);
        let x0 = area.left.max(self.area.left);
        let x1 = area.right.min(self.area.right);
        if y0 >= y1 || x0 >= x1 {
            return true;
        }
        let mut bits = std::ptr::null_mut();
        let mut stride = 0;
        if unsafe { GetBufferedPaintBits(self.handle, &mut bits, &mut stride) }.is_err()
            || bits.is_null()
            || stride < width
            || !unsafe { GdiFlush() }.as_bool()
        {
            return false;
        }
        let Some(len) = (stride as usize)
            .checked_mul(height as usize)
            .filter(|len| *len <= isize::MAX as usize / std::mem::size_of::<RGBQUAD>())
        else {
            return false;
        };
        let pixels = unsafe { std::slice::from_raw_parts_mut(bits, len) };
        for y in y0..y1 {
            let row = (y - self.area.top) as usize * stride as usize;
            for x in x0..x1 {
                pixels[row + (x - self.area.left) as usize].rgbReserved = 0;
            }
        }
        true
    }
    unsafe fn apply_rounded_rect_mask(&self, bounds: RECT, mask: &RoundedMask) -> bool {
        let width = self.area.right - self.area.left;
        let height = self.area.bottom - self.area.top;
        let bounds_w = bounds.right - bounds.left;
        let bounds_h = bounds.bottom - bounds.top;
        let rect_left = bounds.left.max(self.area.left);
        let rect_top = bounds.top.max(self.area.top);
        let rect_right = bounds.right.min(self.area.right);
        let rect_bottom = bounds.bottom.min(self.area.bottom);
        if width <= 0
            || height <= 0
            || bounds_w <= 0
            || bounds_h <= 0
            || rect_right <= rect_left
            || rect_bottom <= rect_top
        {
            return true;
        }
        let mut bits = std::ptr::null_mut();
        let mut stride = 0;
        if unsafe { GetBufferedPaintBits(self.handle, &mut bits, &mut stride) }.is_err()
            || bits.is_null()
            || stride < width
            || !unsafe { GdiFlush() }.as_bool()
        {
            return false;
        }
        let Some(len) = (stride as usize)
            .checked_mul(height as usize)
            .filter(|len| *len <= isize::MAX as usize / std::mem::size_of::<RGBQUAD>())
        else {
            return false;
        };
        // SAFETY: GetBufferedPaintBits owns stride * buffer height RGBQUADs until EndBufferedPaint.
        let pixels = unsafe { std::slice::from_raw_parts_mut(bits, len) };
        let w = bounds_w as f32;
        let h = bounds_h as f32;
        let hw = w * 0.5;
        let hh = h * 0.5;
        let radius = (mask.ellipse as f32 * 0.5).min(hw).min(hh);
        let split_rgb = |c: u32| -> (f32, f32, f32) {
            (
                ((c >> 16) & 255) as f32,
                ((c >> 8) & 255) as f32,
                (c & 255) as f32,
            )
        };
        let (br, bg, bb) = split_rgb(mask.border);
        let (tr, tg, tb) = split_rgb(mask.top_rim);
        let (dr, dg, db) = split_rgb(mask.bottom_rim);
        let (fr, fg, fb) = split_rgb(mask.focus);
        let (hr, hg, hb) = split_rgb(mask.host_color);
        let fa = f32::from(mask.fill_alpha);
        let fill_scale = fa / 255.0;
        let ba = f32::from(mask.border_alpha);
        let ha = f32::from(mask.host_alpha);
        let host_pre_r = hr * ha / 255.0;
        let host_pre_g = hg * ha / 255.0;
        let host_pre_b = hb * ha / 255.0;
        let safe_inset = mask.border_width
            + if mask.focus != 0 {
                mask.focus_inset + 2.0
            } else {
                1.0
            };
        let corner_band = (radius + safe_inset).ceil() as i32;
        let edge_band = (safe_inset + 1.0).ceil() as i32;
        let focus_center = -(mask.border_width + mask.focus_inset - 0.5);
        let light_band = (radius + 4.0).clamp(2.0, hh.max(2.0));
        let apply_sheen = |c: f32, target: f32, weight: f32| -> f32 {
            (c + (target - c) * weight).clamp(0.0, 255.0)
        };
        for y in rect_top..rect_bottom {
            let row_offset = (y - self.area.top) as usize * stride as usize;
            let col_start = (rect_left - self.area.left) as usize;
            let col_end = (rect_right - self.area.left) as usize;
            let row = &mut pixels[row_offset + col_start..row_offset + col_end];
            let yi = y - bounds.top;
            let py = yi as f32 + 0.5;
            let top_edge = if mask.top_rim != 0 && py < light_band {
                (1.0 - (py - 0.5) / light_band).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let bot_edge = if mask.bottom_rim != 0 && py > h - light_band {
                (1.0 - ((h - 0.5) - py) / light_band).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let face_sheen = if mask.sheen_strength != 0.0 && h > 0.0 {
                let v = (py / h).clamp(0.0, 1.0);
                if v < 0.42 {
                    mask.sheen_strength * (1.0 - v / 0.42)
                } else if v > 0.62 {
                    -mask.sheen_strength * 0.35 * ((v - 0.62) / 0.38)
                } else {
                    0.0
                }
            } else {
                0.0
            };
            let (sheen_target_r, sheen_target_g, sheen_target_b, sheen_w) = if face_sheen > 0.0 {
                (252.0, 249.0, 242.0, face_sheen.clamp(0.0, 0.38))
            } else {
                (22.0, 22.0, 26.0, (-face_sheen).clamp(0.0, 0.25))
            };
            let sheen_w_u8 = (sheen_w * 255.0).round() as u32;
            let sheen_tr_u32 = sheen_target_r as u32;
            let sheen_tg_u32 = sheen_target_g as u32;
            let sheen_tb_u32 = sheen_target_b as u32;
            let top_w = top_edge * 0.78;
            let bot_w = bot_edge * 0.52;
            let mut row_br = br;
            let mut row_bg = bg;
            let mut row_bb = bb;
            if top_w > 0.0 {
                row_br += (tr - row_br) * top_w;
                row_bg += (tg - row_bg) * top_w;
                row_bb += (tb - row_bb) * top_w;
            }
            if bot_w > 0.0 {
                row_br += (dr - row_br) * bot_w;
                row_bg += (dg - row_bg) * bot_w;
                row_bb += (db - row_bb) * bot_w;
            }
            let row_ba =
                (ba + (255.0 - ba) * (0.58 * top_edge + 0.28 * bot_edge)).clamp(0.0, 255.0);
            let border_scale = row_ba / 255.0;
            let border_pre_r = row_br * border_scale;
            let border_pre_g = row_bg * border_scale;
            let border_pre_b = row_bb * border_scale;
            let y_inner = yi >= edge_band && yi < bounds_h - edge_band;
            let y_deep = yi >= corner_band && yi < bounds_h - corner_band;
            let fast_margin = if y_deep {
                Some(edge_band)
            } else if y_inner {
                Some(corner_band)
            } else {
                None
            };
            let x_base = rect_left - bounds.left;
            let (fast_start, fast_end) = match fast_margin {
                Some(margin) => {
                    let s = (margin - x_base).clamp(0, row.len() as i32) as usize;
                    let e =
                        ((bounds_w - margin) - x_base).clamp(s as i32, row.len() as i32) as usize;
                    (s, e)
                }
                None => (0, 0),
            };
            let process_edge = |offset: usize, pixel: &mut RGBQUAD| {
                let xi = x_base + offset as i32;
                let px = xi as f32 + 0.5;
                let qx = (px - hw).abs() - (hw - radius);
                let qy = (py - hh).abs() - (hh - radius);
                let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius;
                if d <= -safe_inset {
                    fill_interior_pixel(
                        pixel,
                        mask.fill_alpha,
                        sheen_w_u8,
                        sheen_tr_u32,
                        sheen_tg_u32,
                        sheen_tb_u32,
                    );
                    return;
                }
                let shape_cov = (0.5 - d).clamp(0.0, 1.0);
                let inner_cov = (0.5 - (d + mask.border_width)).clamp(0.0, 1.0);
                let border_cov = (shape_cov - inner_cov).max(0.0);
                let out_cov = 1.0 - shape_cov;
                let (src_r, src_g, src_b) = if pixel.rgbReserved == 0 && sheen_w > 0.0 {
                    (
                        apply_sheen(f32::from(pixel.rgbRed), sheen_target_r, sheen_w),
                        apply_sheen(f32::from(pixel.rgbGreen), sheen_target_g, sheen_w),
                        apply_sheen(f32::from(pixel.rgbBlue), sheen_target_b, sheen_w),
                    )
                } else {
                    (
                        f32::from(pixel.rgbRed),
                        f32::from(pixel.rgbGreen),
                        f32::from(pixel.rgbBlue),
                    )
                };
                let (mut fill_pre_r, mut fill_pre_g, mut fill_pre_b, mut fill_a) =
                    if pixel.rgbReserved == 255 {
                        (src_r, src_g, src_b, 255.0)
                    } else {
                        (
                            src_r * fill_scale,
                            src_g * fill_scale,
                            src_b * fill_scale,
                            fa,
                        )
                    };
                if mask.focus != 0 {
                    let focus_cov = (1.0 - (d - focus_center).abs()).clamp(0.0, 1.0);
                    if focus_cov > 0.0 {
                        fill_pre_r = fill_pre_r * (1.0 - focus_cov) + fr * focus_cov;
                        fill_pre_g = fill_pre_g * (1.0 - focus_cov) + fg * focus_cov;
                        fill_pre_b = fill_pre_b * (1.0 - focus_cov) + fb * focus_cov;
                        fill_a = fill_a * (1.0 - focus_cov) + 255.0 * focus_cov;
                    }
                }
                let out_a = (fill_a * inner_cov + row_ba * border_cov + ha * out_cov)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                let blend = |f_pre: f32, b_pre: f32, h_pre: f32| -> u8 {
                    (f_pre * inner_cov + b_pre * border_cov + h_pre * out_cov)
                        .round()
                        .clamp(0.0, f32::from(out_a)) as u8
                };
                pixel.rgbRed = blend(fill_pre_r, border_pre_r, host_pre_r);
                pixel.rgbGreen = blend(fill_pre_g, border_pre_g, host_pre_g);
                pixel.rgbBlue = blend(fill_pre_b, border_pre_b, host_pre_b);
                pixel.rgbReserved = out_a;
            };
            if fast_start < fast_end {
                let (left_edge, rest) = row.split_at_mut(fast_start);
                let (mid_span, right_edge) = rest.split_at_mut(fast_end - fast_start);
                for (offset, pixel) in left_edge.iter_mut().enumerate() {
                    process_edge(offset, pixel);
                }
                for pixel in mid_span.iter_mut() {
                    fill_interior_pixel(
                        pixel,
                        mask.fill_alpha,
                        sheen_w_u8,
                        sheen_tr_u32,
                        sheen_tg_u32,
                        sheen_tb_u32,
                    );
                }
                for (i, pixel) in right_edge.iter_mut().enumerate() {
                    process_edge(fast_end + i, pixel);
                }
            } else {
                for (offset, pixel) in row.iter_mut().enumerate() {
                    process_edge(offset, pixel);
                }
            }
        }
        true
    }
    unsafe fn draw_toggle_switch(
        &self,
        track: RECT,
        t: f32,
        pressed: bool,
        hot: bool,
        disabled: bool,
        glass: bool,
    ) -> bool {
        let width = self.area.right - self.area.left;
        let height = self.area.bottom - self.area.top;
        let tw = track.right - track.left;
        let th = track.bottom - track.top;
        let y0 = (track.top - 1).max(self.area.top);
        let y1 = (track.bottom + 2).min(self.area.bottom);
        let x0 = (track.left - 1).max(self.area.left);
        let x1 = (track.right + 1).min(self.area.right);
        if width <= 0 || height <= 0 || tw <= 4 || th <= 4 || y0 >= y1 || x0 >= x1 {
            return true;
        }
        let mut bits = std::ptr::null_mut();
        let mut stride = 0;
        if unsafe { GetBufferedPaintBits(self.handle, &mut bits, &mut stride) }.is_err()
            || bits.is_null()
            || stride < width
            || !unsafe { GdiFlush() }.as_bool()
        {
            return false;
        }
        let Some(len) = (stride as usize)
            .checked_mul(height as usize)
            .filter(|len| *len <= isize::MAX as usize / std::mem::size_of::<RGBQUAD>())
        else {
            return false;
        };
        let pixels = unsafe { std::slice::from_raw_parts_mut(bits, len) };
        let w = tw as f32;
        let h = th as f32;
        let hw = w * 0.5;
        let hh = h * 0.5;
        let pill_r = hh;
        let pad = (h * 0.14).max(2.0);
        let knob_r = (hh - pad).max(3.0);
        let knob_cx = pad + knob_r + t * (w - 2.0 * (pad + knob_r));
        let knob_cy = hh;

        let off_fill = if disabled {
            DISABLED_FILL
        } else if pressed {
            CARD_LIT
        } else if hot {
            mix(INK, CREAM, 16, 100)
        } else {
            mix(INK, CREAM, 11, 100)
        };
        let on_fill = if disabled {
            DISABLED_BORDER
        } else if pressed {
            ACCENT_DARK
        } else if hot {
            ACCENT_HOVER
        } else {
            ACCENT
        };
        let track_color = lerp_rgb(off_fill, on_fill, t);
        let off_alpha = if !glass {
            255
        } else if hot || pressed {
            156
        } else {
            132
        };
        let on_alpha = if glass { 244 } else { 255 };
        let track_alpha = lerp_u8(off_alpha, on_alpha, t) as f32;
        let off_border = if disabled {
            DISABLED_BORDER
        } else if hot {
            CREAM
        } else {
            GLASS_RIM
        };
        let on_border = if pressed { ACCENT_DEEP } else { ACCENT_SOFT };
        let border_color = lerp_rgb(off_border, on_border, t);
        let split = |c: u32| -> (f32, f32, f32) {
            (
                ((c >> 16) & 255) as f32,
                ((c >> 8) & 255) as f32,
                (c & 255) as f32,
            )
        };
        let (tfr, tfg, tfb) = split(track_color);
        let (tbr, tbg, tbb) = split(border_color);
        let (kr_base, kg_base, kb_base) = split(if disabled { DISABLED_TEXT } else { CREAM });
        let over_pre = |dst_r: f32,
                        dst_g: f32,
                        dst_b: f32,
                        dst_a: f32,
                        src_r: f32,
                        src_g: f32,
                        src_b: f32,
                        src_a: f32|
         -> (f32, f32, f32, f32) {
            let sa = (src_a / 255.0).clamp(0.0, 1.0);
            let inv = 1.0 - sa;
            (
                src_r * sa + dst_r * inv,
                src_g * sa + dst_g * inv,
                src_b * sa + dst_b * inv,
                (src_a + dst_a * inv).clamp(0.0, 255.0),
            )
        };
        for y in y0..y1 {
            let row = (y - self.area.top) as usize * stride as usize;
            let py = (y - track.top) as f32 + 0.5;
            for x in x0..x1 {
                let pixel = &mut pixels[row + (x - self.area.left) as usize];
                let px = (x - track.left) as f32 + 0.5;
                let qx = (px - hw).abs() - (hw - pill_r).max(0.0);
                let qy = (py - hh).abs() - (hh - pill_r).max(0.0);
                let d_track = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - pill_r;
                let bg_r = f32::from(pixel.rgbRed);
                let bg_g = f32::from(pixel.rgbGreen);
                let bg_b = f32::from(pixel.rgbBlue);
                let bg_a = if !glass && pixel.rgbReserved == 0 {
                    255.0
                } else {
                    f32::from(pixel.rgbReserved)
                };

                let track_cov = (0.5 - d_track).clamp(0.0, 1.0);
                let inner_cov = (0.5 - (d_track + 1.0)).clamp(0.0, 1.0);
                let border_cov = (track_cov - inner_cov).max(0.0);
                // Concave inner recess when OFF, warm dome lift when ON.
                let v = (py / h).clamp(0.0, 1.0);
                let depth = ((0.5 - v) * 2.0) * (t * 0.22 - (1.0 - t) * 0.20);
                let face_r = (tfr * (1.0 + depth)).clamp(0.0, 255.0);
                let face_g = (tfg * (1.0 + depth)).clamp(0.0, 255.0);
                let face_b = (tfb * (1.0 + depth)).clamp(0.0, 255.0);
                let trk_a = track_alpha * inner_cov + 236.0 * border_cov;
                let trk_r = if track_cov > 0.0 {
                    (face_r * track_alpha * inner_cov + tbr * 236.0 * border_cov) / trk_a.max(1.0)
                } else {
                    0.0
                };
                let trk_g = if track_cov > 0.0 {
                    (face_g * track_alpha * inner_cov + tbg * 236.0 * border_cov) / trk_a.max(1.0)
                } else {
                    0.0
                };
                let trk_b = if track_cov > 0.0 {
                    (face_b * track_alpha * inner_cov + tbb * 236.0 * border_cov) / trk_a.max(1.0)
                } else {
                    0.0
                };
                let (mut cur_r, mut cur_g, mut cur_b, mut cur_a) = if track_cov > 0.0 {
                    over_pre(bg_r, bg_g, bg_b, bg_a, trk_r, trk_g, trk_b, trk_a)
                } else {
                    (bg_r, bg_g, bg_b, bg_a)
                };

                // Soft 3D knob shadow over track.
                let d_shadow = (px - knob_cx).hypot(py - (knob_cy + 1.3)) - (knob_r + 1.1);
                let shadow_cov = (0.5 - d_shadow).clamp(0.0, 1.0);
                if shadow_cov > 0.0 {
                    let s_a = shadow_cov * 136.0;
                    (cur_r, cur_g, cur_b, cur_a) =
                        over_pre(cur_r, cur_g, cur_b, cur_a, 8.0, 8.0, 10.0, s_a);
                }

                // 3D spherical thumb with upper-left specular highlight and grounded rim.
                let d_knob = (px - knob_cx).hypot(py - knob_cy) - knob_r;
                let knob_cov = (0.5 - d_knob).clamp(0.0, 1.0);
                if knob_cov > 0.0 {
                    let nx = ((px - knob_cx) / knob_r).clamp(-1.0, 1.0);
                    let ny = ((py - knob_cy) / knob_r).clamp(-1.0, 1.0);
                    let spec = (-nx * 0.45 - ny * 0.85).clamp(0.0, 1.0) * 0.22;
                    let rim = (d_knob / 1.0 + 0.5).clamp(0.0, 1.0) * 0.14;
                    let kr = (kr_base + (255.0 - kr_base) * spec - kr_base * rim).clamp(0.0, 255.0);
                    let kg = (kg_base + (255.0 - kg_base) * spec - kg_base * rim).clamp(0.0, 255.0);
                    let kb = (kb_base + (255.0 - kb_base) * spec - kb_base * rim).clamp(0.0, 255.0);
                    (cur_r, cur_g, cur_b, cur_a) =
                        over_pre(cur_r, cur_g, cur_b, cur_a, kr, kg, kb, knob_cov * 255.0);
                }
                let out_a = cur_a.round().clamp(0.0, 255.0) as u8;
                pixel.rgbRed = cur_r.round().clamp(0.0, f32::from(out_a)) as u8;
                pixel.rgbGreen = cur_g.round().clamp(0.0, f32::from(out_a)) as u8;
                pixel.rgbBlue = cur_b.round().clamp(0.0, f32::from(out_a)) as u8;
                pixel.rgbReserved = out_a;
            }
        }
        true
    }
    unsafe fn composite_transition(
        &self,
        trans: &TransitionAnim,
        now: Instant,
        glass_active: bool,
    ) -> bool {
        let width = self.area.right - self.area.left;
        let height = self.area.bottom - self.area.top;
        let y0 = trans.clip.top.max(self.area.top);
        let y1 = trans.clip.bottom.min(self.area.bottom);
        let x0 = trans.clip.left.max(self.area.left);
        let x1 = trans.clip.right.min(self.area.right);
        if y0 >= y1 || x0 >= x1 {
            return true;
        }
        let mut bits = std::ptr::null_mut();
        let mut stride = 0;
        if width <= 0
            || height <= 0
            || unsafe { GetBufferedPaintBits(self.handle, &mut bits, &mut stride) }.is_err()
            || bits.is_null()
            || stride < width
            || !unsafe { GdiFlush() }.as_bool()
        {
            return false;
        }
        let Some(len) = (stride as usize)
            .checked_mul(height as usize)
            .filter(|len| *len <= isize::MAX as usize / std::mem::size_of::<RGBQUAD>())
        else {
            return false;
        };
        let pixels = unsafe { std::slice::from_raw_parts_mut(bits, len) };
        let elapsed_ms = now.duration_since(trans.start).as_secs_f32() * 1000.0;
        let raw = if elapsed_ms <= 4.0 {
            0.0
        } else {
            (elapsed_ms / trans.duration_ms as f32).clamp(0.0, 1.0)
        };
        let ease = ease_out_quart(raw);
        let clip_w = (trans.clip.right - trans.clip.left).max(1) as f32;
        let slide = if trans.covers_body {
            (clip_w / 16.0).clamp(16.0, 28.0)
        } else {
            (clip_w / 22.0).clamp(14.0, 22.0)
        };
        // Separate exit and enter phases so two 3x3 grids never ghost at 50%/50% over each other.
        let old_t = (raw / 0.55).clamp(0.0, 1.0);
        let old_ease = ease_out_cubic(old_t);
        // Subpixel 256th-px shifts eliminate discrete integer pixel snapping / edge jitter.
        let dx_old_fp = (trans.direction as f32 * (slide * 0.65) * old_ease * 256.0).round() as i32;
        let dx_new_fp = (-trans.direction as f32 * slide * (1.0 - ease) * 256.0).round() as i32;
        let w_old = ((1.0 - old_ease) * 256.0).round().clamp(0.0, 256.0) as u32;
        let w_new = (ease * 256.0).round().clamp(0.0, 256.0) as u32;
        let w_sum = (w_old + w_new).max(256);
        let sx_old_start = ((x0 - trans.clip.left) << 8) - dx_old_fp;
        let sx_new_start = ((x0 - trans.clip.left) << 8) - dx_new_fp;
        let col_start = (x0 - self.area.left) as usize;
        let row_len = (x1 - x0) as usize;
        if w_old == 0 {
            for y in y0..y1 {
                let dst_start = (y - self.area.top) as usize * stride as usize + col_start;
                let row_pixels = &mut pixels[dst_start..dst_start + row_len];
                let ly = y - trans.clip.top;
                if ly < 0 || ly >= trans.new_layer.height {
                    if glass_active {
                        row_pixels.fill(RGBQUAD::default());
                    } else {
                        for pixel in row_pixels {
                            pixel.rgbReserved = 255;
                        }
                    }
                    continue;
                }
                let new_row = &trans.new_layer.pixels[(ly * trans.new_layer.width) as usize..];
                let mut sx_new = sx_new_start;
                if w_new == 256 {
                    for pixel in row_pixels {
                        let (nr, ng, nb, na) =
                            sample_row_subpixel(new_row, trans.new_layer.width, sx_new);
                        sx_new += 256;
                        if (nr | ng | nb | na) == 0 {
                            if glass_active {
                                *pixel = RGBQUAD::default();
                            } else {
                                pixel.rgbReserved = 255;
                            }
                        } else {
                            write_transition_pixel(pixel, nr, ng, nb, na, glass_active);
                        }
                    }
                } else {
                    for pixel in row_pixels {
                        let (nr, ng, nb, na) =
                            sample_row_subpixel(new_row, trans.new_layer.width, sx_new);
                        sx_new += 256;
                        if (nr | ng | nb | na) == 0 {
                            if glass_active {
                                *pixel = RGBQUAD::default();
                            } else {
                                pixel.rgbReserved = 255;
                            }
                        } else {
                            let fr = (nr * w_new + 128) >> 8;
                            let fg = (ng * w_new + 128) >> 8;
                            let fb = (nb * w_new + 128) >> 8;
                            let fa = ((na * w_new + 128) >> 8).min(255);
                            write_transition_pixel(pixel, fr, fg, fb, fa, glass_active);
                        }
                    }
                }
            }
        } else {
            let half_w = w_sum >> 1;
            for y in y0..y1 {
                let dst_start = (y - self.area.top) as usize * stride as usize + col_start;
                let row_pixels = &mut pixels[dst_start..dst_start + row_len];
                let ly = y - trans.clip.top;
                let old_row = (ly >= 0 && ly < trans.old_layer.height)
                    .then(|| &trans.old_layer.pixels[(ly * trans.old_layer.width) as usize..]);
                let new_row = (ly >= 0 && ly < trans.new_layer.height)
                    .then(|| &trans.new_layer.pixels[(ly * trans.new_layer.width) as usize..]);
                let mut sx_old = sx_old_start;
                let mut sx_new = sx_new_start;
                for pixel in row_pixels {
                    let (or, og, ob, oa) = match old_row {
                        Some(row) => sample_row_subpixel(row, trans.old_layer.width, sx_old),
                        None => (0, 0, 0, 0),
                    };
                    let (nr, ng, nb, na) = match new_row {
                        Some(row) => sample_row_subpixel(row, trans.new_layer.width, sx_new),
                        None => (0, 0, 0, 0),
                    };
                    sx_old += 256;
                    sx_new += 256;
                    if (oa | na | or | og | ob | nr | ng | nb) == 0 {
                        if glass_active {
                            *pixel = RGBQUAD::default();
                        } else {
                            pixel.rgbReserved = 255;
                        }
                        continue;
                    }
                    let (fr, fg, fb, fa) = if w_sum == 256 {
                        (
                            (or * w_old + nr * w_new + 128) >> 8,
                            (og * w_old + ng * w_new + 128) >> 8,
                            (ob * w_old + nb * w_new + 128) >> 8,
                            ((oa * w_old + na * w_new + 128) >> 8).min(255),
                        )
                    } else {
                        (
                            (or * w_old + nr * w_new + half_w) / w_sum,
                            (og * w_old + ng * w_new + half_w) / w_sum,
                            (ob * w_old + nb * w_new + half_w) / w_sum,
                            ((oa * w_old + na * w_new + half_w) / w_sum).min(255),
                        )
                    };
                    write_transition_pixel(pixel, fr, fg, fb, fa, glass_active);
                }
            }
        }
        true
    }
    unsafe fn draw_caption_glyph(
        &self,
        area: RECT,
        btn: CaptionButton,
        maximized: bool,
        dpi: i32,
        color: u32,
    ) -> bool {
        let width = self.area.right - self.area.left;
        let height = self.area.bottom - self.area.top;
        let y0 = area.top.max(self.area.top);
        let y1 = area.bottom.min(self.area.bottom);
        let x0 = area.left.max(self.area.left);
        let x1 = area.right.min(self.area.right);
        if y0 >= y1 || x0 >= x1 {
            return true;
        }
        let mut bits = std::ptr::null_mut();
        let mut stride = 0;
        if width <= 0
            || height <= 0
            || unsafe { GetBufferedPaintBits(self.handle, &mut bits, &mut stride) }.is_err()
            || bits.is_null()
            || stride < width
            || !unsafe { GdiFlush() }.as_bool()
        {
            return false;
        }
        let Some(len) = (stride as usize)
            .checked_mul(height as usize)
            .filter(|len| *len <= isize::MAX as usize / std::mem::size_of::<RGBQUAD>())
        else {
            return false;
        };
        let pixels = unsafe { std::slice::from_raw_parts_mut(bits, len) };
        let scale_f = dpi as f32 / 96.0;
        let cx = (area.left + area.right) as f32 * 0.5;
        let cy = (area.top + area.bottom) as f32 * 0.5;
        let half_len = 5.0 * scale_f;
        let half_w = (0.65 * scale_f).max(0.55);
        let r = ((color >> 16) & 255) as f32;
        let g = ((color >> 8) & 255) as f32;
        let b = (color & 255) as f32;
        let segment_dist = |px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32| -> f32 {
            let abx = bx - ax;
            let aby = by - ay;
            let denom = abx * abx + aby * aby;
            let t = if denom > 0.0 {
                (((px - ax) * abx + (py - ay) * aby) / denom).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let dx = px - (ax + abx * t);
            let dy = py - (ay + aby * t);
            (dx * dx + dy * dy).sqrt()
        };
        let box_outline_dist = |px: f32, py: f32, left: f32, top: f32, right: f32, bottom: f32| {
            let d1 = segment_dist(px, py, left, top, right, top);
            let d2 = segment_dist(px, py, right, top, right, bottom);
            let d3 = segment_dist(px, py, right, bottom, left, bottom);
            let d4 = segment_dist(px, py, left, bottom, left, top);
            d1.min(d2).min(d3).min(d4)
        };
        for y in y0..y1 {
            let row = (y - self.area.top) as usize * stride as usize;
            let py = y as f32 + 0.5;
            for x in x0..x1 {
                let px = x as f32 + 0.5;
                let dist = match btn {
                    CaptionButton::Minimize => {
                        segment_dist(px, py, cx - half_len, cy, cx + half_len, cy)
                    }
                    CaptionButton::Maximize if !maximized => box_outline_dist(
                        px,
                        py,
                        cx - half_len,
                        cy - half_len,
                        cx + half_len,
                        cy + half_len,
                    ),
                    CaptionButton::Maximize => {
                        let s = 3.8 * scale_f;
                        let shift = 2.0 * scale_f;
                        let front = box_outline_dist(
                            px,
                            py,
                            cx - s - shift * 0.5,
                            cy - s + shift * 0.5,
                            cx + s - shift * 0.5,
                            cy + s + shift * 0.5,
                        );
                        let back_top = segment_dist(
                            px,
                            py,
                            cx - s + shift * 0.5,
                            cy - s - shift * 0.5,
                            cx + s + shift * 0.5,
                            cy - s - shift * 0.5,
                        );
                        let back_right = segment_dist(
                            px,
                            py,
                            cx + s + shift * 0.5,
                            cy - s - shift * 0.5,
                            cx + s + shift * 0.5,
                            cy + s - shift * 0.5,
                        );
                        front.min(back_top).min(back_right)
                    }
                    CaptionButton::Close => {
                        let d1 = segment_dist(
                            px,
                            py,
                            cx - half_len,
                            cy - half_len,
                            cx + half_len,
                            cy + half_len,
                        );
                        let d2 = segment_dist(
                            px,
                            py,
                            cx + half_len,
                            cy - half_len,
                            cx - half_len,
                            cy + half_len,
                        );
                        d1.min(d2)
                    }
                };
                let cov = (half_w + 0.5 - dist).clamp(0.0, 1.0);
                if cov <= 0.0 {
                    continue;
                }
                let sa = (cov * 255.0).round() as u32;
                let inv = 255u32.saturating_sub(sa);
                let pixel = &mut pixels[row + (x - self.area.left) as usize];
                let out_a = (sa + (u32::from(pixel.rgbReserved) * inv + 127) / 255).min(255);
                let sr = (r * cov).round() as u32;
                let sg = (g * cov).round() as u32;
                let sb = (b * cov).round() as u32;
                pixel.rgbRed =
                    ((sr + (u32::from(pixel.rgbRed) * inv + 127) / 255) as u8).min(out_a as u8);
                pixel.rgbGreen =
                    ((sg + (u32::from(pixel.rgbGreen) * inv + 127) / 255) as u8).min(out_a as u8);
                pixel.rgbBlue =
                    ((sb + (u32::from(pixel.rgbBlue) * inv + 127) / 255) as u8).min(out_a as u8);
                pixel.rgbReserved = out_a as u8;
            }
        }
        true
    }
    unsafe fn blend_transition_backdrop(&self) {
        if IN_CAPTURE_REGION.with(Cell::get) {
            return;
        }
        let width = self.area.right - self.area.left;
        let height = self.area.bottom - self.area.top;
        if width <= 0 || height <= 0 {
            return;
        }
        TRANSITION_BACKDROP.with(|slot| {
            let bd = slot.borrow();
            if !bd.active || bd.pixels.is_empty() || bd.width <= 0 || bd.height <= 0 {
                return;
            }
            let total_bg = (bd.width as usize).saturating_mul(bd.height as usize);
            if bd.pixels.len() < total_bg {
                return;
            }
            let elapsed_ms = bd
                .fade_start
                .map(|start| start.elapsed().as_secs_f32() * 1000.0)
                .unwrap_or(0.0);
            let fade_elapsed = (elapsed_ms - bd.fade_warmup_ms as f32).max(0.0);
            let weight = backdrop_fade_weight(bd.fading, fade_elapsed, bd.fade_duration_ms);
            if weight == 0 {
                return;
            }
            // SAFETY: self.target is valid for the buffered paint session until EndBufferedPaint.
            let dc_wnd = unsafe { WindowFromDC(self.target) };
            let (root, ox, oy) = if !dc_wnd.0.is_null() {
                let anc = unsafe { GetAncestor(dc_wnd, GA_ROOT) };
                let root = if anc.0.is_null() { dc_wnd } else { anc };
                if root.0 as isize != bd.hwnd {
                    return;
                }
                let (ox, oy) = if dc_wnd == root {
                    (0, 0)
                } else {
                    let mut pts = [POINT::default()];
                    unsafe {
                        MapWindowPoints(dc_wnd, root, &mut pts);
                    }
                    (pts[0].x, pts[0].y)
                };
                (root, ox, oy)
            } else if self.window_hwnd != 0 && self.window_hwnd == bd.hwnd {
                (HWND(self.window_hwnd as *mut _), 0, 0)
            } else {
                return;
            };
            if glass_enabled(root) {
                return;
            }
            let (win_left, win_top) = if let Some(pt) = self.client_origin {
                (pt.x, pt.y)
            } else if unsafe {
                IsWindow(root).as_bool()
                    && !IsIconic(root).as_bool()
                    && IsWindowVisible(root).as_bool()
            } {
                let mut pt = POINT::default();
                if unsafe { ClientToScreen(root, &mut pt).as_bool() } {
                    (pt.x, pt.y)
                } else {
                    (bd.win_rect.left, bd.win_rect.top)
                }
            } else {
                (bd.win_rect.left, bd.win_rect.top)
            };
            let mut bits = std::ptr::null_mut();
            let mut stride = 0;
            if unsafe { GetBufferedPaintBits(self.handle, &mut bits, &mut stride) }.is_err()
                || bits.is_null()
                || stride < width
                || !unsafe { GdiFlush() }.as_bool()
            {
                return;
            }
            let Some(len) = (stride as usize)
                .checked_mul(height as usize)
                .filter(|len| *len <= isize::MAX as usize / std::mem::size_of::<RGBQUAD>())
            else {
                return;
            };
            let mon_w = (bd.mon_rect.right - bd.mon_rect.left).max(1);
            let mon_h = (bd.mon_rect.bottom - bd.mon_rect.top).max(1);
            let bw = bd.width;
            let bh = bd.height;
            // SAFETY: GetBufferedPaintBits owns stride * buffer height RGBQUADs until EndBufferedPaint.
            let pixels = unsafe { std::slice::from_raw_parts_mut(bits, len) };
            BX_COLS_SCRATCH.with(|scratch| {
                let mut bx_cols = scratch.borrow_mut();
                bx_cols.clear();
                bx_cols.extend((0..width).map(|x| {
                    let sx = win_left + ox + self.area.left + x;
                    let rel_x = (sx - bd.mon_rect.left).clamp(0, mon_w - 1);
                    ((rel_x as i64 * bw as i64) / mon_w as i64).clamp(0, (bw - 1) as i64) as usize
                }));
                for y in 0..height {
                    let sy = win_top + oy + self.area.top + y;
                    let rel_y = (sy - bd.mon_rect.top).clamp(0, mon_h - 1);
                    let by = ((rel_y as i64 * bh as i64) / mon_h as i64).clamp(0, (bh - 1) as i64)
                        as usize;
                    let bg_row = &bd.pixels[by * bw as usize..(by + 1) * bw as usize];
                    let dst_row = y as usize * stride as usize;
                    for (&bx, pixel) in bx_cols
                        .iter()
                        .zip(&mut pixels[dst_row..dst_row + width as usize])
                    {
                        let a_ui = u32::from(pixel.rgbReserved);
                        if a_ui < 255 {
                            let inv_ui = 255 - a_ui;
                            let bg_factor = if weight >= 255 {
                                inv_ui
                            } else {
                                div255_round(inv_ui * weight)
                            };
                            if bg_factor > 0 {
                                let bg = bg_row[bx];
                                let bg_r = (bg >> 16) & 255;
                                let bg_g = (bg >> 8) & 255;
                                let bg_b = bg & 255;
                                let out_a = (a_ui + bg_factor).min(255) as u8;
                                pixel.rgbRed = (u32::from(pixel.rgbRed)
                                    + div255_round(bg_r * bg_factor))
                                .min(u32::from(out_a))
                                    as u8;
                                pixel.rgbGreen = (u32::from(pixel.rgbGreen)
                                    + div255_round(bg_g * bg_factor))
                                .min(u32::from(out_a))
                                    as u8;
                                pixel.rgbBlue = (u32::from(pixel.rgbBlue)
                                    + div255_round(bg_b * bg_factor))
                                .min(u32::from(out_a))
                                    as u8;
                                pixel.rgbReserved = out_a;
                            }
                        }
                    }
                }
            });
        });
    }
    unsafe fn finish(mut self) -> bool {
        unsafe {
            self.blend_transition_backdrop();
            let result = EndBufferedPaint(self.handle, true).is_ok();
            self.handle = 0;
            result
        }
    }
}
impl Drop for PaintBuffer {
    fn drop(&mut self) {
        if self.handle != 0 {
            unsafe {
                let _ = EndBufferedPaint(self.handle, false);
            }
        }
    }
}

pub fn glass_enabled(window: HWND) -> bool {
    !window.0.is_null() && unsafe { GetPropW(window, GLASS_PROPERTY).0 == window.0 }
}

pub unsafe fn fill(dc: HDC, r: RECT, color: u32) {
    // SAFETY: cached brush belongs to this UI thread and outlives synchronous fill.
    unsafe {
        FillRect(dc, &r, brush(color));
    }
}
unsafe fn rounded(dc: HDC, r: RECT, color: u32, border: u32, radius: i32) {
    // SAFETY: cached brush and pen belong to this UI thread; restore prior DC selections.
    unsafe {
        let b = SelectObject(dc, brush(color));
        let p = SelectObject(dc, cached_pen(1, border));
        let _ = RoundRect(dc, r.left, r.top, r.right, r.bottom, radius, radius);
        SelectObject(dc, b);
        SelectObject(dc, p);
    }
}
unsafe fn raised_rounded(dc: HDC, r: RECT, color: u32, border: u32, highlight: u32, radius: i32) {
    // SAFETY: cached brush and pens belong to this UI thread; restore prior DC selections.
    unsafe {
        rounded(dc, r, color, border, radius);
        if highlight != 0 && r.right - r.left > radius * 2 && r.bottom - r.top > radius {
            let old = SelectObject(dc, cached_pen(1, highlight));
            let _ = MoveToEx(dc, r.left + radius / 2, r.top + 1, None);
            let _ = LineTo(dc, r.right - radius / 2, r.top + 1);
            SelectObject(dc, old);
        }
    }
}
struct GlassLabelReq<'a> {
    buffer: isize,
    area: RECT,
    font: HFONT,
    theme: HTHEME,
    text_buf: &'a mut [u16],
    dst_rect: RECT,
    color: u32,
    flags: DRAW_TEXT_FORMAT,
}
unsafe fn draw_glass_label(req: GlassLabelReq<'_>) -> bool {
    let GlassLabelReq {
        buffer,
        area: buf_area,
        font,
        theme,
        text_buf,
        dst_rect: r,
        color,
        flags,
    } = req;
    let Some(clip) = intersect_rects(r, buf_area) else {
        return true;
    };
    let rw = clip.right - clip.left;
    let rh = clip.bottom - clip.top;
    let buf_w = buf_area.right - buf_area.left;
    let buf_h = buf_area.bottom - buf_area.top;
    if rw <= 0 || rh <= 0 || buf_w <= 0 || buf_h <= 0 {
        return true;
    }

    // SAFETY: reads/writes owned TEXT_SCRATCH DIB and buffer's synchronous GetBufferedPaintBits slice.
    unsafe {
        let mut bits = std::ptr::null_mut();
        let mut stride = 0;
        if !GdiFlush().as_bool()
            || GetBufferedPaintBits(buffer, &mut bits, &mut stride).is_err()
            || bits.is_null()
            || stride < buf_w
        {
            return false;
        }
        let Some(dst_len) = (stride as usize)
            .checked_mul(buf_h as usize)
            .filter(|len| *len <= isize::MAX as usize / std::mem::size_of::<RGBQUAD>())
        else {
            return false;
        };
        let dst = std::slice::from_raw_parts_mut(bits, dst_len);

        TEXT_SCRATCH.with(|slot| {
            let mut scratch = slot.borrow_mut();
            if !scratch.ensure(rw, rh) || scratch.bits.is_null() || scratch.w < rw || scratch.h < rh
            {
                return false;
            }
            let sw = scratch.w as usize;
            let Some(total_rows) = (rh as usize)
                .checked_mul(sw)
                .filter(|&n| n <= isize::MAX as usize / std::mem::size_of::<u32>())
            else {
                return false;
            };
            let src_bits = std::slice::from_raw_parts_mut(scratch.bits, total_rows);
            src_bits.fill(0);

            let saved = SaveDC(scratch.dc);
            let _ = IntersectClipRect(scratch.dc, 0, 0, rw, rh);
            let old_font = SelectObject(scratch.dc, font);
            let mut local_r = RECT {
                left: r.left - clip.left,
                top: r.top - clip.top,
                right: r.right - clip.left,
                bottom: r.bottom - clip.top,
            };

            let themed_ok = theme.0 != 0
                && DrawThemeTextEx(
                    theme,
                    scratch.dc,
                    0,
                    0,
                    text_buf,
                    flags | DT_NOPREFIX,
                    &mut local_r,
                    Some(&DTTOPTS {
                        dwSize: std::mem::size_of::<DTTOPTS>() as u32,
                        dwFlags: DTT_COMPOSITED | DTT_TEXTCOLOR,
                        crText: COLORREF(0x00FF_FFFF),
                        ..Default::default()
                    }),
                )
                .is_ok();

            if !themed_ok {
                src_bits.fill(0);
                let mut retry_r = RECT {
                    left: r.left - clip.left,
                    top: r.top - clip.top,
                    right: r.right - clip.left,
                    bottom: r.bottom - clip.top,
                };
                SetTextColor(scratch.dc, COLORREF(0x00FF_FFFF));
                SetBkMode(scratch.dc, TRANSPARENT);
                DrawTextW(scratch.dc, text_buf, &mut retry_r, flags | DT_NOPREFIX);
            }
            let _ = GdiFlush();
            SelectObject(scratch.dc, old_font);
            if saved != 0 {
                let _ = RestoreDC(scratch.dc, saved);
            }

            let fr = (color >> 16) & 255;
            let fg = (color >> 8) & 255;
            let fb = color & 255;
            let ox = (clip.left - buf_area.left) as usize;
            let oy = (clip.top - buf_area.top) as usize;
            for y in 0..rh as usize {
                let src_row = &src_bits[y * sw..y * sw + rw as usize];
                let dst_off = (oy + y) * stride as usize + ox;
                let dst_row = &mut dst[dst_off..dst_off + rw as usize];
                for (&spx, pixel) in src_row.iter().zip(dst_row.iter_mut()) {
                    let rgb = spx & 0x00FF_FFFF;
                    if rgb == 0 {
                        continue;
                    }
                    let cov = if themed_ok {
                        ((spx >> 24) & 255)
                            .max(((spx >> 16) & 255).max((spx >> 8) & 255).max(spx & 255))
                    } else {
                        let sr = (spx >> 16) & 255;
                        let sg = (spx >> 8) & 255;
                        let sb = spx & 255;
                        ((sr * 77 + sg * 150 + sb * 29 + 128) >> 8).min(255)
                    };
                    if cov == 0 {
                        continue;
                    }
                    let inv = 255 - cov;
                    let out_a = (cov + div255_round(u32::from(pixel.rgbReserved) * inv)).min(255);
                    pixel.rgbRed = ((div255_round(fr * cov)
                        + div255_round(u32::from(pixel.rgbRed) * inv))
                        as u8)
                        .min(out_a as u8);
                    pixel.rgbGreen = ((div255_round(fg * cov)
                        + div255_round(u32::from(pixel.rgbGreen) * inv))
                        as u8)
                        .min(out_a as u8);
                    pixel.rgbBlue = ((div255_round(fb * cov)
                        + div255_round(u32::from(pixel.rgbBlue) * inv))
                        as u8)
                        .min(out_a as u8);
                    pixel.rgbReserved = out_a as u8;
                }
            }
            true
        })
    }
}

unsafe fn measure_label_width(dc: HDC, text: &str, size: i32, bold: bool) -> i32 {
    if text.is_empty() {
        return 0;
    }
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    let mut bounds = RECT::default();
    // SAFETY: selects cached font temporarily for read-only DrawTextW(DT_CALCRECT) measurement.
    unsafe {
        let font = cached_font(size, bold);
        let old = SelectObject(dc, font);
        let _ = DrawTextW(
            dc,
            &mut wide,
            &mut bounds,
            DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX,
        );
        SelectObject(dc, old);
    }
    (bounds.right - bounds.left).max(0)
}

unsafe fn label(
    dc: HDC,
    text: &str,
    r: RECT,
    size: i32,
    bold: bool,
    color: u32,
    flags: DRAW_TEXT_FORMAT,
) {
    if text.is_empty() || r.right <= r.left || r.bottom <= r.top {
        return;
    }
    // SAFETY: drawing borrows temporary UTF-16 buffer and thread-cached font until return.
    unsafe {
        let font = cached_font(size, bold);
        let mut stack = [0u16; 256];
        let mut heap = Vec::new();
        let text_buf: &mut [u16] = {
            let mut len = 0usize;
            let mut overflow = false;
            for unit in text.encode_utf16() {
                if len == stack.len() {
                    overflow = true;
                    break;
                }
                stack[len] = unit;
                len += 1;
            }
            if overflow {
                heap.extend_from_slice(&stack);
                heap.extend(text.encode_utf16().skip(stack.len()));
                &mut heap
            } else {
                &mut stack[..len]
            }
        };
        let buffer = GLASS_BUFFER.with(Cell::get);
        if buffer != 0 && GLASS_TEXT.with(Cell::get) {
            let theme = TEXT_THEME.with(Cell::get);
            let buf_area = GLASS_AREA.with(Cell::get);
            if draw_glass_label(GlassLabelReq {
                buffer,
                area: buf_area,
                font,
                theme,
                text_buf,
                dst_rect: r,
                color,
                flags,
            }) {
                return;
            }
        }
        let old = SelectObject(dc, font);
        SetTextColor(dc, rgb(color));
        SetBkMode(dc, TRANSPARENT);
        let mut local = r;
        DrawTextW(dc, text_buf, &mut local, flags | DT_NOPREFIX);
        SelectObject(dc, old);
    }
}
unsafe fn image(dc: HDC, bitmap: HBITMAP, r: RECT) {
    // SAFETY: bitmap stays owned by Skin, temporary DC restores its original bitmap before deletion.
    unsafe {
        let mut b = BITMAP::default();
        if GetObjectW(
            bitmap,
            std::mem::size_of::<BITMAP>() as i32,
            Some((&mut b as *mut BITMAP).cast()),
        ) == 0
            || b.bmWidth <= 0
            || b.bmHeight <= 0
        {
            return;
        }
        let width = r.right - r.left;
        let height = r.bottom - r.top;
        if width <= 0 || height <= 0 {
            return;
        }
        let source = CreateCompatibleDC(dc);
        let old = SelectObject(source, bitmap);
        let (sw, sh) = if i64::from(b.bmWidth) * i64::from(height)
            > i64::from(b.bmHeight) * i64::from(width)
        {
            (b.bmHeight * width / height, b.bmHeight)
        } else {
            (b.bmWidth, b.bmWidth * height / width)
        };
        SetStretchBltMode(dc, HALFTONE);
        let _ = StretchBlt(
            dc,
            r.left,
            r.top,
            width,
            height,
            source,
            (b.bmWidth - sw) / 2,
            (b.bmHeight - sh) / 2,
            sw,
            sh,
            SRCCOPY,
        );
        SelectObject(source, old);
        let _ = DeleteDC(source);
    }
}
fn filename(path: &Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Wallpaper")
        .to_owned()
}
fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|s| s.to_str())
        .unwrap_or("MEDIA")
        .to_ascii_uppercase()
}
fn window_text(hwnd: HWND) -> String {
    unsafe {
        let n = GetWindowTextLengthW(hwnd).clamp(0, 32768) as usize;
        if n < 256 {
            let mut buf = [0u16; 256];
            let written = GetWindowTextW(hwnd, &mut buf).max(0) as usize;
            String::from_utf16_lossy(&buf[..written])
        } else {
            let mut text = vec![0u16; n + 1];
            let written = GetWindowTextW(hwnd, &mut text).max(0) as usize;
            String::from_utf16_lossy(&text[..written])
        }
    }
}

struct RoundedMask {
    ellipse: i32,
    border: u32,
    border_width: f32,
    border_alpha: u8,
    fill_alpha: u8,
    focus: u32,
    focus_inset: f32,
    host_color: u32,
    host_alpha: u8,
    top_rim: u32,
    bottom_rim: u32,
    sheen_strength: f32,
}

pub unsafe fn draw_item(item: &DRAWITEMSTRUCT) {
    // SAFETY: the owner-draw DC stays borrowed until this synchronous dispatch returns.
    unsafe {
        let parent = if !item.hwndItem.0.is_null() {
            GetParent(item.hwndItem).unwrap_or_default()
        } else {
            HWND::default()
        };
        if item.rcItem.right <= item.rcItem.left
            || item.rcItem.bottom <= item.rcItem.top
            || (!parent.0.is_null() && IsIconic(parent).as_bool())
        {
            return;
        }
        if let Some(buffer) =
            PaintBuffer::new_for_window(item.hDC, item.rcItem, parent.0 as isize, None)
        {
            let glass = glass_enabled(parent);
            let theme = if glass {
                cached_window_theme(parent)
            } else {
                HTHEME(0)
            };
            let glass_active = glass && theme.0 != 0;
            let _text_guard =
                TextTargetGuard::push(theme, buffer.handle, buffer.area, glass_active);
            let buffered = DRAWITEMSTRUCT {
                hDC: buffer.dc,
                ..*item
            };
            let ok = draw_item_into(&buffered, glass_active, Some(&buffer));
            drop(_text_guard);
            if ok && buffer.finish() {
                return;
            }
        }
        if !parent.0.is_null() {
            disable_backdrop(parent);
        }
        let _ = draw_item_into(item, false, None);
    }
}

unsafe fn draw_item_into(
    item: &DRAWITEMSTRUCT,
    glass_active: bool,
    buffer: Option<&PaintBuffer>,
) -> bool {
    let id = item.CtlID as usize;
    let dpi = unsafe { GetDpiForWindow(item.hwndItem) }.max(96) as i32;
    let s = |n: i32| n * dpi / 96;
    let r = item.rcItem;
    let dc = item.hDC;
    let buffered = buffer.is_some();
    let (host_color, glass_host_alpha) = control_surface(id);
    let is_card_host = host_color == CARD;
    let host_alpha = if glass_active { glass_host_alpha } else { 255 };
    let ellipse = control_corner_ellipse(id, dpi);
    // SAFETY: child rect pixels remain owned for the duration of synchronous owner-draw dispatch.
    unsafe {
        if id == PAGE {
            fill(dc, r, host_color);
            if let Some(buffer) = buffer
                && !buffer.tint_background(r, host_alpha)
            {
                return false;
            }
            label(
                dc,
                &window_text(item.hwndItem),
                r,
                s(13),
                false,
                MUTED,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
            return true;
        }
        let hide_focus = item.itemState.0 & ODS_NOFOCUSRECT_FLAG != 0
            || (!item.hwndItem.0.is_null() && {
                let parent = GetParent(item.hwndItem).unwrap_or_default();
                !parent.0.is_null()
                    && SendMessageW(parent, WM_QUERYUISTATE, WPARAM(0), LPARAM(0)).0
                        & UISF_HIDEFOCUS_FLAG
                        != 0
            });
        let focus_visible = item.itemState.0 & ODS_FOCUS.0 != 0
            && item.itemState.0 & ODS_DISABLED.0 == 0
            && !hide_focus;
        let is_tab = matches!(id, TAB_LIBRARY | TAB_SETTINGS | TAB_CLOCK);
        let current_tab = SKIN.with(|s| s.borrow().tab);
        let active_tab = is_tab
            && ((matches!(current_tab, Tab::Library | Tab::Sources) && id == TAB_LIBRARY)
                || (current_tab == Tab::Settings && id == TAB_SETTINGS)
                || (current_tab == Tab::Clock && id == TAB_CLOCK));
        let tab_weight = if !is_tab {
            0.0
        } else {
            let pos = tab_slide_pos(current_tab);
            let target = match id {
                TAB_SETTINGS => 1.0,
                TAB_CLOCK => 2.0,
                _ => 0.0,
            };
            (1.0 - (pos - target).abs()).clamp(0.0, 1.0)
        };
        let hot = is_hot(item.hwndItem);
        let focus_color = if !focus_visible {
            0
        } else if (is_tab && active_tab) || (id == 102 && item.itemState.0 & ODS_SELECTED.0 == 0) {
            TEXT_ON_DARK
        } else {
            ACCENT_SOFT
        };
        if id == PREVIEW || (TILE_BASE..TILE_BASE + 9).contains(&id) {
            let mut active_tile = false;
            let mut playing_badge: Option<String> = None;
            let mut missing_label = None;
            let mut title_text = None;
            let mut checked = None;
            let mut card_border = LINE;
            let mut card_top_rim = 0u32;
            let mut card_bottom_rim = INK;
            let mut card_sheen = 0.0f32;
            let mut fill_alpha = 255u8;
            let mut border_alpha = 255u8;
            let area = rect(
                r.left + s(3),
                r.top + s(3),
                r.right - s(3),
                if id == PREVIEW {
                    r.bottom - s(3)
                } else {
                    r.bottom - s(28)
                },
            );
            SKIN.with(|skin| {
                let skin = skin.borrow();
                let path = if id == PREVIEW {
                    skin.selected.as_ref()
                } else {
                    skin.tiles.get(&id)
                };
                let active = id != PREVIEW && path.is_some() && path == skin.selected.as_ref();
                active_tile = active;
                if let Some(path) = path
                    && skin.playing.contains(path)
                {
                    playing_badge = Some(
                        skin.playing_badges
                            .get(path)
                            .cloned()
                            .unwrap_or_else(|| "Active".to_owned()),
                    );
                }
                let card_color = if id == PREVIEW {
                    INK
                } else if active {
                    ACTIVE_SURFACE
                } else if hot {
                    CARD_LIT
                } else {
                    CARD
                };
                card_border = if active {
                    ACCENT
                } else if hot && id != PREVIEW {
                    GLASS_RIM
                } else {
                    HIGHLIGHT
                };
                fill_alpha = if !glass_active {
                    255
                } else if id == PREVIEW {
                    if path.is_some() { CARD_ALPHA } else { 12 }
                } else if active {
                    ACTIVE_TILE_ALPHA
                } else if hot {
                    HOVER_ALPHA
                } else {
                    CONTROL_ALPHA
                };
                border_alpha = if !glass_active || active {
                    255
                } else if hot && id != PREVIEW {
                    240
                } else {
                    BORDER_ALPHA
                };
                let card_highlight = if id == PREVIEW {
                    0
                } else if active {
                    ACCENT_SOFT
                } else if hot {
                    CREAM
                } else {
                    GLASS_RIM
                };
                card_top_rim = card_highlight;
                card_bottom_rim = if active { ACCENT_DEEP } else { INK };
                card_sheen = if id == PREVIEW {
                    0.0
                } else if hot {
                    0.24
                } else {
                    0.18
                };
                if buffered {
                    fill(dc, r, card_color);
                } else {
                    fill(dc, r, host_color);
                    raised_rounded(dc, r, card_color, card_border, card_highlight, ellipse);
                }
                if let Some(path) = path {
                    if let Some(entry) = skin.thumbnails.get(path) {
                        image(dc, entry.bitmap.0, area);
                        if let Some(buffer) = buffer {
                            let _ = GdiFlush();
                            let _ = BufferedPaintSetAlpha(buffer.handle, Some(&area), 255);
                        }
                    } else {
                        missing_label = Some(extension(path));
                    }
                    if id != PREVIEW {
                        title_text = Some(filename(path));
                        checked = Some(skin.marked.contains(path));
                    }
                } else {
                    missing_label = Some("Select a wallpaper".to_owned());
                }
            });
            if let Some(buffer) = buffer {
                let mask = RoundedMask {
                    ellipse,
                    border: card_border,
                    border_width: if active_tile { s(2).max(1) as f32 } else { 1.0 },
                    border_alpha,
                    fill_alpha,
                    focus: focus_color,
                    focus_inset: s(3).max(2) as f32,
                    host_color,
                    host_alpha,
                    top_rim: card_top_rim,
                    bottom_rim: card_bottom_rim,
                    sheen_strength: card_sheen,
                };
                if !buffer.apply_rounded_rect_mask(r, &mask) {
                    return false;
                }
            }
            if let Some(ref missing) = missing_label {
                label(
                    dc,
                    missing,
                    area,
                    s(if title_text.is_some() || missing != "Select a wallpaper" {
                        24
                    } else {
                        15
                    }),
                    missing != "Select a wallpaper",
                    if id == PREVIEW { MUTED_ON_DARK } else { MUTED },
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
            }
            if let Some(ref title) = title_text {
                let title_rect = rect(
                    r.left + s(8),
                    r.bottom - s(24),
                    r.right - s(8),
                    r.bottom - s(4),
                );
                label(
                    dc,
                    title,
                    title_rect,
                    s(13),
                    true,
                    TEXT,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                );
                if let Some(ref badge_text) = playing_badge {
                    let text_w = measure_label_width(dc, badge_text, s(10), true);
                    let max_w = (area.right - area.left - s(10)).max(s(46));
                    let badge_w = (text_w + s(14)).max(s(46)).min(max_w);
                    let badge_h = s(18);
                    let badge_rect = rect(
                        area.right - badge_w - s(5),
                        area.bottom - badge_h - s(5),
                        area.right - s(5),
                        area.bottom - s(5),
                    );
                    raised_rounded(dc, badge_rect, ACCENT_DEEP, ACCENT, ACCENT_SOFT, s(4));
                    if let Some(buffer) = buffer {
                        let _ = buffer.tint_background(badge_rect, 255);
                    }
                    label(
                        dc,
                        badge_text,
                        badge_rect,
                        s(10),
                        true,
                        TEXT_ON_DARK,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                    );
                }
            }
            if let Some(checked) = checked {
                let box_rect = rect(r.left + s(8), r.top + s(8), r.left + s(24), r.top + s(24));
                rounded(
                    dc,
                    box_rect,
                    if checked { ACCENT } else { INK },
                    if checked { ACCENT_DARK } else { LINE },
                    s(6),
                );
                if checked {
                    let pen = CreatePen(PS_SOLID, s(2).max(1), rgb(INK));
                    let old = SelectObject(dc, pen);
                    let _ = MoveToEx(dc, box_rect.left + s(4), box_rect.top + s(8), None);
                    let _ = LineTo(dc, box_rect.left + s(7), box_rect.top + s(11));
                    let _ = LineTo(dc, box_rect.left + s(12), box_rect.top + s(5));
                    SelectObject(dc, old);
                    let _ = DeleteObject(pen);
                }
                if let Some(buffer) = buffer {
                    let _ = buffer.tint_background(box_rect, 255);
                }
            }
            if !buffered && active_tile {
                let pen = CreatePen(PS_SOLID, s(2).max(1), rgb(ACCENT));
                let old_pen = SelectObject(dc, pen);
                let old_brush = SelectObject(dc, GetStockObject(NULL_BRUSH));
                let _ = RoundRect(dc, r.left, r.top, r.right, r.bottom, ellipse, ellipse);
                SelectObject(dc, old_brush);
                SelectObject(dc, old_pen);
                let _ = DeleteObject(pen);
            }
            if !buffered && focus_color != 0 {
                let focus_r = ellipse.saturating_sub(s(4)).max(s(4));
                let focus = rect(r.left + s(3), r.top + s(3), r.right - s(3), r.bottom - s(3));
                let pen = CreatePen(PS_SOLID, 1, rgb(focus_color));
                let old_pen = SelectObject(dc, pen);
                let old_brush = SelectObject(dc, GetStockObject(NULL_BRUSH));
                let _ = RoundRect(
                    dc,
                    focus.left,
                    focus.top,
                    focus.right,
                    focus.bottom,
                    focus_r,
                    focus_r,
                );
                SelectObject(dc, old_brush);
                SelectObject(dc, old_pen);
                let _ = DeleteObject(pen);
            }
            return true;
        }

        let text = window_text(item.hwndItem);
        let disabled = item.itemState.0 & ODS_DISABLED.0 != 0;
        let pressed = item.itemState.0 & ODS_SELECTED.0 != 0;
        let primary = id == 102;
        let hc = high_contrast_colors();
        let (color, border, top_rim, bottom_rim, sheen_strength) = if let Some(hc) = hc {
            if disabled {
                (hc.btn_face, hc.gray_text, 0, 0, 0.0)
            } else if (is_tab && active_tab) || primary || hot || pressed {
                (hc.highlight, hc.window_text, 0, 0, 0.0)
            } else {
                (hc.btn_face, hc.border, 0, 0, 0.0)
            }
        } else if disabled {
            (
                if is_card_host { DISABLED_FILL } else { PANEL },
                DISABLED_BORDER,
                0,
                0,
                0.0,
            )
        } else if is_tab {
            let base_c = if pressed {
                mix(INK, CREAM, 12, 100)
            } else if hot {
                CARD_LIT
            } else {
                CARD
            };
            let active_c = if pressed { ACCENT_DARK } else { ACCENT };
            let c = lerp_rgb(base_c, active_c, tab_weight);
            let b = lerp_rgb(
                if hot { GLASS_RIM } else { HIGHLIGHT },
                ACCENT_DARK,
                tab_weight,
            );
            let top = lerp_rgb(
                if pressed { INK } else { CREAM },
                if pressed { ACCENT_DEEP } else { ACCENT_SOFT },
                tab_weight,
            );
            let bot = lerp_rgb(INK, ACCENT_DEEP, tab_weight);
            let sheen = if pressed {
                -0.09
            } else {
                0.22 + 0.04 * tab_weight + if hot { 0.06 } else { 0.0 }
            };
            (c, b, top, bot, sheen)
        } else if primary {
            if pressed {
                (ACCENT_DARK, ACCENT_DEEP, ACCENT_DEEP, ACCENT_SOFT, -0.10)
            } else if hot {
                (ACCENT_HOVER, ACCENT_SOFT, CREAM, ACCENT_DEEP, 0.20)
            } else {
                (ACCENT, ACCENT_DARK, CREAM, ACCENT_DEEP, 0.15)
            }
        } else if pressed {
            (CARD_LIT, HIGHLIGHT, INK, HIGHLIGHT, -0.09)
        } else if hot {
            (CARD_LIT, GLASS_RIM, CREAM, INK, 0.30)
        } else {
            (CARD, HIGHLIGHT, CREAM, INK, 0.24)
        };
        let fill_alpha = if !glass_active || hc.is_some() {
            255
        } else if disabled {
            if is_card_host { 36 } else { 44 }
        } else if is_tab {
            let base_a = if pressed {
                132
            } else if hot {
                HOVER_ALPHA
            } else {
                CONTROL_ALPHA
            };
            // Keep active tab fully opaque so INK on ORANGE strictly preserves >= 4.71:1 AA contrast.
            lerp_u8(base_a, 255, tab_weight)
        } else if primary {
            255
        } else if pressed {
            140
        } else if hot {
            HOVER_ALPHA
        } else {
            CONTROL_ALPHA
        };
        let border_alpha = if !glass_active || hc.is_some() || (primary && !disabled) {
            255
        } else if is_tab {
            lerp_u8(if hot { 240 } else { BORDER_ALPHA }, 255, tab_weight)
        } else if disabled {
            132
        } else if hot || pressed {
            244
        } else {
            BORDER_ALPHA
        };
        if buffered {
            fill(dc, r, color);
        } else {
            fill(dc, r, host_color);
            raised_rounded(dc, r, color, border, top_rim, ellipse);
        }
        if let Some(buffer) = buffer {
            let mask = RoundedMask {
                ellipse,
                border,
                border_width: 1.0,
                border_alpha,
                fill_alpha,
                focus: focus_color,
                focus_inset: s(3).max(2) as f32,
                host_color,
                host_alpha,
                top_rim,
                bottom_rim,
                sheen_strength,
            };
            if !buffer.apply_rounded_rect_mask(r, &mask) {
                return false;
            }
        }
        let selector = matches!(
            id,
            105 | 106
                | FOLDER_FILTER
                | FPS
                | SORT
                | QUALITY
                | GPU_PREF
                | AUDIO
                | SLIDESHOW
                | BATTERY_MODE
        );
        let compact_selector = matches!(id, FPS | QUALITY | AUDIO | BATTERY_MODE);
        let label_color = if let Some(hc) = hc {
            if disabled {
                hc.gray_text
            } else if (is_tab && active_tab) || primary || hot || pressed {
                hc.highlight_text
            } else {
                hc.btn_text
            }
        } else if disabled {
            DISABLED_TEXT
        } else if primary && pressed {
            TEXT_ON_DARK
        } else if primary {
            TEXT_ON_ACCENT
        } else if is_tab && pressed && tab_weight >= 0.55 {
            // Pressed active tab uses ACCENT_DARK (#ad451b); CREAM yields 4.98:1 AA contrast vs INK's 3.28:1.
            TEXT_ON_DARK
        } else if is_tab {
            lerp_rgb(
                TEXT_ON_DARK,
                TEXT_ON_ACCENT,
                if tab_weight >= 0.55 { tab_weight } else { 0.0 },
            )
        } else {
            TEXT
        };
        label(
            dc,
            &text,
            rect(
                r.left
                    + s(if compact_selector {
                        10
                    } else if selector {
                        12
                    } else {
                        8
                    }),
                r.top,
                r.right
                    - s(if compact_selector {
                        24
                    } else if selector {
                        32
                    } else {
                        8
                    }),
                r.bottom,
            ),
            s(14),
            primary || active_tab,
            label_color,
            (if selector { DT_LEFT } else { DT_CENTER })
                | DT_VCENTER
                | DT_SINGLELINE
                | DT_END_ELLIPSIS
                | DT_NOPREFIX,
        );
        if selector {
            let chevron_color = if disabled { DISABLED_TEXT } else { MUTED };
            let pen = CreatePen(PS_SOLID, s(2).max(1), rgb(chevron_color));
            let old = SelectObject(dc, pen);
            let x = r.right - s(if compact_selector { 14 } else { 18 });
            let y = (r.top + r.bottom) / 2;
            let _ = MoveToEx(dc, x - s(4), y - s(2), None);
            let _ = LineTo(dc, x, y + s(2));
            let _ = LineTo(dc, x + s(4), y - s(2));
            SelectObject(dc, old);
            let _ = DeleteObject(pen);
            if let Some(buffer) = buffer {
                let chevron = rect(x - s(6), y - s(4), x + s(6), y + s(4));
                let _ = buffer.tint_background(chevron, 255);
            }
        }
        if !buffered && focus_color != 0 {
            let focus_r = ellipse.saturating_sub(s(4)).max(s(4));
            let focus = rect(r.left + s(3), r.top + s(3), r.right - s(3), r.bottom - s(3));
            let pen = CreatePen(PS_SOLID, 1, rgb(focus_color));
            let old_pen = SelectObject(dc, pen);
            let old_brush = SelectObject(dc, GetStockObject(NULL_BRUSH));
            let _ = RoundRect(
                dc,
                focus.left,
                focus.top,
                focus.right,
                focus.bottom,
                focus_r,
                focus_r,
            );
            SelectObject(dc, old_brush);
            SelectObject(dc, old_pen);
            let _ = DeleteObject(pen);
        }
        true
    }
}

#[repr(C)]
struct WindowCompositionAttribData {
    attrib: u32,
    pv_data: *mut std::ffi::c_void,
    cb_data: usize,
}

#[repr(C)]
struct AccentPolicy {
    accent_state: u32,
    accent_flags: u32,
    gradient_color: u32,
    animation_id: u32,
}

pub fn transparency_enabled() -> bool {
    if let Some(cached) = OS_SETTINGS_CACHE.with(|cache| cache.get().0) {
        return cached;
    }
    // SAFETY: read-only OS high-contrast flag and HKCU transparency registry setting.
    let value = unsafe {
        let mut hc = HIGHCONTRASTW {
            cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32,
            ..Default::default()
        };
        if SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cbSize,
            Some((&mut hc as *mut HIGHCONTRASTW).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
            && hc.dwFlags.0 & HCF_HIGHCONTRASTON.0 != 0
        {
            false
        } else {
            let mut enabled = 1u32;
            let mut bytes = std::mem::size_of::<u32>() as u32;
            let status = RegGetValueW(
                HKEY_CURRENT_USER,
                w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
                w!("EnableTransparency"),
                RRF_RT_REG_DWORD,
                None,
                Some((&mut enabled as *mut u32).cast()),
                Some(&mut bytes),
            );
            !(status.is_ok() && bytes == std::mem::size_of::<u32>() as u32 && enabled == 0)
        }
    };
    OS_SETTINGS_CACHE.with(|cache| {
        let (_, anim, hc) = cache.get();
        cache.set((Some(value), anim, hc));
    });
    value
}

unsafe fn set_acrylic_composition(window: HWND, enable: bool) -> bool {
    type SetWindowCompositionAttributeFn =
        unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> BOOL;
    static SWCA_FN: OnceLock<Option<SetWindowCompositionAttributeFn>> = OnceLock::new();
    // SAFETY: user32.dll is permanently resident in GUI processes and stack buffers outlive the call.
    unsafe {
        let Some(func) = *SWCA_FN.get_or_init(|| {
            let user32 = GetModuleHandleW(w!("user32.dll")).ok()?;
            let proc_addr = GetProcAddress(user32, s!("SetWindowCompositionAttribute"))?;
            Some(std::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                SetWindowCompositionAttributeFn,
            >(proc_addr))
        }) else {
            return false;
        };
        let mut policy = AccentPolicy {
            accent_state: if enable { 4 } else { 0 },
            accent_flags: 2,
            gradient_color: if enable { ACRYLIC_TINT_COLOR } else { 0 },
            animation_id: 0,
        };
        let mut data = WindowCompositionAttribData {
            attrib: 0x13,
            pv_data: (&mut policy as *mut AccentPolicy).cast(),
            cb_data: std::mem::size_of::<AccentPolicy>(),
        };
        func(window, &mut data).as_bool()
    }
}

unsafe fn sync_edit_layerings(window: HWND) {
    for id in [SEARCH, CLOCK_HEX_EDIT] {
        if let Ok(edit) = unsafe { GetDlgItem(window, id as i32) } {
            unsafe {
                sync_search_layering(window, edit, IsWindowVisible(edit).as_bool());
            }
        }
    }
}

unsafe fn sync_search_layering(parent: HWND, search: HWND, visible: bool) {
    if search.0.is_null() {
        return;
    }
    // SAFETY: UI thread controls parent/child window styles; only visible SEARCH under glass needs WS_EX_LAYERED.
    unsafe {
        let needs_layered = visible && !parent.0.is_null() && glass_enabled(parent);
        let extended = GetWindowLongPtrW(search, GWL_EXSTYLE);
        if needs_layered {
            let layered = extended | WS_EX_LAYERED.0 as isize;
            if layered != extended {
                SetWindowLongPtrW(search, GWL_EXSTYLE, layered);
            }
            let _ = SetLayeredWindowAttributes(search, COLORREF(0), SEARCH_ALPHA, LWA_ALPHA);
        } else {
            let stripped = extended & !(WS_EX_LAYERED.0 as isize);
            if stripped != extended {
                SetWindowLongPtrW(search, GWL_EXSTYLE, stripped);
            }
        }
    }
}

unsafe fn apply_accent_acrylic(window: HWND) -> bool {
    use windows::Win32::{Graphics::Dwm::*, UI::Controls::MARGINS};
    // SAFETY: window is a live HWND; DWM calls and transient blur region stay on UI thread.
    unsafe {
        let none = DWMSBT_NONE.0;
        // Disable Win11 SystemBackdrop (DWMSBT_NONE) and keep client frame margins {0} so DWM
        // never draws #2B2B2B/#484848 system backdrop sheets during minimize/maximize/restore;
        // enable per-pixel client alpha via DwmEnableBlurBehindWindow + SetWindowCompositionAttribute(ACCENT_ENABLE_ACRYLICBLURBEHIND).
        let _ = DwmSetWindowAttribute(
            window,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&none as *const i32).cast(),
            std::mem::size_of_val(&none) as u32,
        );
        let _ = DwmExtendFrameIntoClientArea(window, &MARGINS::default());
        let region = CreateRectRgn(0, 0, -1, -1);
        let blur = DWM_BLURBEHIND {
            dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION | DWM_BB_TRANSITIONONMAXIMIZED,
            fEnable: true.into(),
            hRgnBlur: region,
            fTransitionOnMaximized: false.into(),
        };
        let blur_ok = DwmEnableBlurBehindWindow(window, &blur).is_ok();
        if !region.0.is_null() {
            let _ = DeleteObject(region);
        }
        blur_ok && set_acrylic_composition(window, true)
    }
}

unsafe fn apply_hybrid_acrylic(window: HWND) -> bool {
    use windows::Win32::Graphics::Dwm::*;
    // SAFETY: window is a live HWND; falls back to DWMSBT_TRANSIENTWINDOW only if AccentPolicy fails.
    unsafe {
        if apply_accent_acrylic(window) {
            return true;
        }
        let acrylic = DWMSBT_TRANSIENTWINDOW.0;
        DwmSetWindowAttribute(
            window,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&acrylic as *const i32).cast(),
            std::mem::size_of_val(&acrylic) as u32,
        )
        .is_ok()
    }
}

#[inline(always)]
fn blur_div_round(sum: u32, half: u32, recip: u64) -> u32 {
    ((u64::from(sum + half) * recip) >> 32) as u32
}

fn box_blur_horizontal(src: &[u32], dst: &mut [u32], width: i32, height: i32, radius: i32) {
    if width <= 0 || height <= 0 || radius <= 0 {
        return;
    }
    let w = width as usize;
    let h = height as usize;
    let total = w.saturating_mul(h);
    if src.len() < total || dst.len() < total {
        return;
    }
    let denom = (radius * 2 + 1) as u32;
    let half = denom / 2;
    let recip = ((1u64 << 32) + u64::from(denom) - 1) / u64::from(denom);
    let r = radius as usize;
    let max_x = width - 1;
    let has_middle = w > r * 2 + 1;

    for (src_row, dst_row) in src[..total]
        .chunks_exact(w)
        .zip(dst[..total].chunks_exact_mut(w))
    {
        let mut sum_r = 0u32;
        let mut sum_g = 0u32;
        let mut sum_b = 0u32;
        for dx in -radius..=radius {
            let px = src_row[dx.clamp(0, max_x) as usize];
            sum_r += (px >> 16) & 255;
            sum_g += (px >> 8) & 255;
            sum_b += px & 255;
        }
        if has_middle {
            let left_px = src_row[0];
            let left_r = (left_px >> 16) & 255;
            let left_g = (left_px >> 8) & 255;
            let left_b = left_px & 255;
            for x in 0..r {
                dst_row[x] = (blur_div_round(sum_r, half, recip) << 16)
                    | (blur_div_round(sum_g, half, recip) << 8)
                    | blur_div_round(sum_b, half, recip);
                let add = src_row[x + 1 + r];
                sum_r = sum_r + ((add >> 16) & 255) - left_r;
                sum_g = sum_g + ((add >> 8) & 255) - left_g;
                sum_b = sum_b + (add & 255) - left_b;
            }
            let mid_len = w - r * 2 - 1;
            let rem_slice = &src_row[..mid_len];
            let add_slice = &src_row[2 * r + 1..2 * r + 1 + mid_len];
            for ((out, &rem), &add) in dst_row[r..r + mid_len]
                .iter_mut()
                .zip(rem_slice)
                .zip(add_slice)
            {
                *out = (blur_div_round(sum_r, half, recip) << 16)
                    | (blur_div_round(sum_g, half, recip) << 8)
                    | blur_div_round(sum_b, half, recip);
                sum_r = sum_r + ((add >> 16) & 255) - ((rem >> 16) & 255);
                sum_g = sum_g + ((add >> 8) & 255) - ((rem >> 8) & 255);
                sum_b = sum_b + (add & 255) - (rem & 255);
            }
            let right_px = src_row[w - 1];
            let right_r = (right_px >> 16) & 255;
            let right_g = (right_px >> 8) & 255;
            let right_b = right_px & 255;
            for x in (w - r - 1)..w {
                dst_row[x] = (blur_div_round(sum_r, half, recip) << 16)
                    | (blur_div_round(sum_g, half, recip) << 8)
                    | blur_div_round(sum_b, half, recip);
                if x + 1 < w {
                    let rem = src_row[x - r];
                    sum_r = sum_r + right_r - ((rem >> 16) & 255);
                    sum_g = sum_g + right_g - ((rem >> 8) & 255);
                    sum_b = sum_b + right_b - (rem & 255);
                }
            }
        } else {
            for x in 0..width {
                dst_row[x as usize] = (blur_div_round(sum_r, half, recip) << 16)
                    | (blur_div_round(sum_g, half, recip) << 8)
                    | blur_div_round(sum_b, half, recip);
                if x + 1 < width {
                    let rem = src_row[(x - radius).clamp(0, max_x) as usize];
                    let add = src_row[(x + 1 + radius).clamp(0, max_x) as usize];
                    sum_r = sum_r + ((add >> 16) & 255) - ((rem >> 16) & 255);
                    sum_g = sum_g + ((add >> 8) & 255) - ((rem >> 8) & 255);
                    sum_b = sum_b + (add & 255) - (rem & 255);
                }
            }
        }
    }
}

fn box_blur_vertical(src: &[u32], dst: &mut [u32], width: i32, height: i32, radius: i32) {
    if width <= 0 || height <= 0 || radius <= 0 {
        return;
    }
    let w = width as usize;
    let h = height as usize;
    let total = w.saturating_mul(h);
    if src.len() < total || dst.len() < total {
        return;
    }
    let denom = (radius * 2 + 1) as u32;
    let half = denom / 2;
    let recip = ((1u64 << 32) + u64::from(denom) - 1) / u64::from(denom);
    let max_y = height - 1;

    // Row-major scan keeps L1 reads/writes sequential and auto-vectorizable (opt-cache-friendly).
    BLUR_ROW_SCRATCH.with(|slot| {
        let mut scratch = slot.borrow_mut();
        let (sum_r, sum_g, sum_b) = &mut *scratch;
        sum_r.clear();
        sum_r.resize(w, 0);
        sum_g.clear();
        sum_g.resize(w, 0);
        sum_b.clear();
        sum_b.resize(w, 0);

        for dy in -radius..=radius {
            let row_idx = dy.clamp(0, max_y) as usize * w;
            let row = &src[row_idx..row_idx + w];
            for (((&px, sr), sg), sb) in row
                .iter()
                .zip(sum_r.iter_mut())
                .zip(sum_g.iter_mut())
                .zip(sum_b.iter_mut())
            {
                *sr += (px >> 16) & 255;
                *sg += (px >> 8) & 255;
                *sb += px & 255;
            }
        }

        for (y_usize, dst_row) in dst[..total].chunks_exact_mut(w).enumerate() {
            for (((out, &sr), &sg), &sb) in dst_row
                .iter_mut()
                .zip(sum_r.iter())
                .zip(sum_g.iter())
                .zip(sum_b.iter())
            {
                *out = (blur_div_round(sr, half, recip) << 16)
                    | (blur_div_round(sg, half, recip) << 8)
                    | blur_div_round(sb, half, recip);
            }
            let y = y_usize as i32;
            if y + 1 < height {
                let rem_idx = (y - radius).clamp(0, max_y) as usize * w;
                let add_idx = (y + 1 + radius).clamp(0, max_y) as usize * w;
                let rem_row = &src[rem_idx..rem_idx + w];
                let add_row = &src[add_idx..add_idx + w];
                for ((((&rem, &add), sr), sg), sb) in rem_row
                    .iter()
                    .zip(add_row.iter())
                    .zip(sum_r.iter_mut())
                    .zip(sum_g.iter_mut())
                    .zip(sum_b.iter_mut())
                {
                    *sr = *sr + ((add >> 16) & 255) - ((rem >> 16) & 255);
                    *sg = *sg + ((add >> 8) & 255) - ((rem >> 8) & 255);
                    *sb = *sb + (add & 255) - (rem & 255);
                }
            }
        }
    });
}

fn active_wallpaper_bitmap() -> Option<HBITMAP> {
    SKIN.with(|s| {
        let skin = s.borrow();
        let path = skin
            .playing
            .first()
            .or(skin.selected.as_ref())
            .or_else(|| skin.tiles.values().next())?;
        skin.thumbnails
            .get(path)
            .map(|e| e.bitmap.0)
            .filter(|h| !h.0.is_null())
    })
}

fn current_wallpaper_key() -> Option<PathBuf> {
    SKIN.with(|s| s.borrow().playing.first().cloned())
}

fn map_rect_to_backdrop(
    win_rect: RECT,
    mon_rect: RECT,
    backdrop_w: i32,
    backdrop_h: i32,
) -> Option<RECT> {
    if backdrop_w <= 0 || backdrop_h <= 0 {
        return None;
    }
    let mon_w = mon_rect.right - mon_rect.left;
    let mon_h = mon_rect.bottom - mon_rect.top;
    if mon_w <= 0 || mon_h <= 0 {
        return Some(rect(0, 0, backdrop_w, backdrop_h));
    }
    let wl = (win_rect.left - mon_rect.left).clamp(0, mon_w);
    let wt = (win_rect.top - mon_rect.top).clamp(0, mon_h);
    let wr = (win_rect.right - mon_rect.left).clamp(0, mon_w);
    let wb = (win_rect.bottom - mon_rect.top).clamp(0, mon_h);
    if wr <= wl || wb <= wt {
        return None;
    }
    let dl = (wl as i64 * backdrop_w as i64 / mon_w as i64) as i32;
    let dt = (wt as i64 * backdrop_h as i64 / mon_h as i64) as i32;
    let dr = ((wr as i64 * backdrop_w as i64 + mon_w as i64 - 1) / mon_w as i64)
        .min(backdrop_w as i64) as i32;
    let db = ((wb as i64 * backdrop_h as i64 + mon_h as i64 - 1) / mon_h as i64)
        .min(backdrop_h as i64) as i32;
    (dr > dl && db > dt).then_some(rect(dl, dt, dr, db))
}

fn map_backdrop_overlay_rects(
    win_rect: RECT,
    mon_rect: RECT,
    backdrop_w: i32,
    backdrop_h: i32,
    bmp_w: i32,
    bmp_h: i32,
) -> Option<(RECT, RECT)> {
    if backdrop_w <= 0 || backdrop_h <= 0 || bmp_w <= 0 || bmp_h <= 0 {
        return None;
    }
    let mon_w = mon_rect.right - mon_rect.left;
    let mon_h = mon_rect.bottom - mon_rect.top;
    if mon_w <= 0 || mon_h <= 0 {
        return Some((rect(0, 0, backdrop_w, backdrop_h), rect(0, 0, bmp_w, bmp_h)));
    }
    let dst = map_rect_to_backdrop(win_rect, mon_rect, backdrop_w, backdrop_h)?;
    let wl = (win_rect.left - mon_rect.left).clamp(0, mon_w);
    let wt = (win_rect.top - mon_rect.top).clamp(0, mon_h);
    let wr = (win_rect.right - mon_rect.left).clamp(0, mon_w);
    let wb = (win_rect.bottom - mon_rect.top).clamp(0, mon_h);
    let sl = (wl as i64 * bmp_w as i64 / mon_w as i64).clamp(0, (bmp_w - 1) as i64) as i32;
    let st = (wt as i64 * bmp_h as i64 / mon_h as i64).clamp(0, (bmp_h - 1) as i64) as i32;
    let sr = ((wr as i64 * bmp_w as i64 + mon_w as i64 - 1) / mon_w as i64)
        .clamp(sl as i64 + 1, bmp_w as i64) as i32;
    let sb = ((wb as i64 * bmp_h as i64 + mon_h as i64 - 1) / mon_h as i64)
        .clamp(st as i64 + 1, bmp_h as i64) as i32;
    Some((dst, rect(sl, st, sr, sb)))
}

#[inline(always)]
fn tint_transition_backdrop_pixel(px: u32) -> u32 {
    let tint_a = (ACRYLIC_TINT_COLOR >> 24) & 255;
    let inv_a = 255 - tint_a;
    let tint_b = (ACRYLIC_TINT_COLOR >> 16) & 255;
    let tint_g = (ACRYLIC_TINT_COLOR >> 8) & 255;
    let tint_r = ACRYLIC_TINT_COLOR & 255;
    let r = (px >> 16) & 255;
    let g = (px >> 8) & 255;
    let b = px & 255;
    let y_px = (77 * r + 150 * g + 29 * b + 128) >> 8;
    // Preserve ~94% of wallpaper chroma before the Ink Black Acrylic tint blend.
    let desat = |ch: u32| -> u32 { div255_round(ch * 240 + y_px * 15) };
    let dr = desat(r);
    let dg = desat(g);
    let db = desat(b);
    let y_desat = (77 * dr + 150 * dg + 29 * db + 128) >> 8;
    let y_target = 22 + div255_round(y_px * 44);
    let dy = y_target as i32 - y_desat as i32;
    let blend = |ch: u32, tint_ch: u32| -> u32 {
        let shifted = (ch as i32 + dy).clamp(0, 255) as u32;
        div255_round(shifted * inv_a + tint_ch * tint_a)
    };
    let out_r = blend(dr, tint_r);
    let out_g = blend(dg, tint_g);
    let out_b = blend(db, tint_b);
    0xFF00_0000 | (out_r << 16) | (out_g << 8) | out_b
}

fn blend_u32_rgb(a: u32, b: u32, weight_b: u32, span: u32) -> u32 {
    let span = span.max(1);
    let weight_a = span.saturating_sub(weight_b);
    let half = span / 2;
    let ch = |shift: u32| -> u32 {
        let ca = (a >> shift) & 255;
        let cb = (b >> shift) & 255;
        (ca * weight_a + cb * weight_b + half) / span
    };
    0xFF00_0000 | (ch(16) << 16) | (ch(8) << 8) | ch(0)
}

fn fill_occluded_backdrop_from_border(buf: &mut [u32], width: i32, height: i32, dst: RECT) {
    if width <= 0 || height <= 0 {
        return;
    }
    let w = width as usize;
    let has_left = dst.left > 0;
    let has_right = dst.right < width;
    let has_top = dst.top > 0;
    let has_bottom = dst.bottom < height;
    let dst_w = (dst.right - dst.left) as u32;
    let dst_h = (dst.bottom - dst.top) as u32;
    if (!has_left && !has_right && !has_top && !has_bottom) || dst_w == 0 || dst_h == 0 {
        for y in dst.top.max(0)..dst.bottom.min(height) {
            let row = y as usize * w;
            let x0 = dst.left.max(0) as usize;
            let x1 = dst.right.min(width) as usize;
            if x1 > x0 {
                buf[row + x0..row + x1].fill(0xFF08_090C);
            }
        }
        return;
    }
    let top_row = has_top.then(|| ((dst.top - 1) as usize) * w);
    let bottom_row = has_bottom.then(|| (dst.bottom as usize) * w);
    for y in dst.top.max(0)..dst.bottom.min(height) {
        let row = y as usize * w;
        let left_px = has_left.then(|| buf[row + (dst.left - 1) as usize]);
        let right_px = has_right.then(|| buf[row + dst.right as usize]);
        let wy = (y - dst.top + 1) as u32;
        for x in dst.left.max(0)..dst.right.min(width) {
            let horiz = match (left_px, right_px) {
                (Some(l), Some(r)) => {
                    Some(blend_u32_rgb(l, r, (x - dst.left + 1) as u32, dst_w + 1))
                }
                (Some(l), None) => Some(l),
                (None, Some(r)) => Some(r),
                (None, None) => None,
            };
            let top_px = top_row.map(|tr| buf[tr + x as usize]);
            let bottom_px = bottom_row.map(|br| buf[br + x as usize]);
            let vert = match (top_px, bottom_px) {
                (Some(t), Some(b)) => Some(blend_u32_rgb(t, b, wy, dst_h + 1)),
                (Some(t), None) => Some(t),
                (None, Some(b)) => Some(b),
                (None, None) => None,
            };
            buf[row + x as usize] = match (horiz, vert) {
                (Some(h), Some(v)) => blend_u32_rgb(h, v, 1, 2),
                (Some(h), None) => h,
                (None, Some(v)) => v,
                (None, None) => 0xFF08_090C,
            };
        }
    }
}

unsafe fn capture_transition_backdrop(window: HWND) {
    const BACKDROP_W: i32 = 480;
    const BACKDROP_H: i32 = 270;
    const BACKDROP_BLUR_RADIUS: i32 = 5;
    // SAFETY: window is a live HWND; screen DC, memory DC, and DIB section are freed before returning.
    unsafe {
        let iconic = IsIconic(window).as_bool();
        let visible = IsWindowVisible(window).as_bool();
        let mut win_rect = RECT::default();
        if iconic {
            let mut wp = WINDOWPLACEMENT {
                length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            if GetWindowPlacement(window, &mut wp).is_ok() {
                if wp.flags.0 & WPF_RESTORETOMAXIMIZED.0 != 0 {
                    let mon = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
                    let mut mi = MONITORINFO {
                        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                        ..Default::default()
                    };
                    if GetMonitorInfoW(mon, &mut mi).as_bool() {
                        win_rect = mi.rcWork;
                    } else {
                        win_rect = wp.rcNormalPosition;
                    }
                } else {
                    win_rect = wp.rcNormalPosition;
                }
            } else {
                let _ = GetWindowRect(window, &mut win_rect);
            }
        } else {
            let mut client = RECT::default();
            let mut pt = POINT::default();
            if GetClientRect(window, &mut client).is_ok()
                && ClientToScreen(window, &mut pt).as_bool()
            {
                win_rect = rect(
                    pt.x + client.left,
                    pt.y + client.top,
                    pt.x + client.right,
                    pt.y + client.bottom,
                );
            } else {
                let _ = GetWindowRect(window, &mut win_rect);
            }
        }
        let mon = MonitorFromRect(&win_rect, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let mon_rect = if GetMonitorInfoW(mon, &mut mi).as_bool() {
            mi.rcMonitor
        } else {
            win_rect
        };
        let total = (BACKDROP_W * BACKDROP_H) as usize;
        let wp_key = current_wallpaper_key();
        let cached_raw = TRANSITION_BACKDROP.with(|slot| {
            let bd = slot.borrow();
            (!bd.raw_pixels.is_empty()
                && bd.hwnd == window.0 as isize
                && bd.raw_mon_rect == mon_rect
                && bd.wallpaper_key == wp_key
                && bd.raw_pixels.len() == total)
                .then(|| bd.raw_pixels.clone())
        });
        let mon_w = mon_rect.right - mon_rect.left;
        let mon_h = mon_rect.bottom - mon_rect.top;
        let mut captured_raw: Option<Vec<u32>> = None;
        if mon_w > 0 && mon_h > 0 {
            let screen = GetDC(None);
            if !screen.0.is_null() {
                let mem_dc = CreateCompatibleDC(screen);
                if !mem_dc.0.is_null() {
                    let mut bits = std::ptr::null_mut();
                    if let Ok(bitmap) = CreateDIBSection(
                        mem_dc,
                        &BITMAPINFO {
                            bmiHeader: BITMAPINFOHEADER {
                                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                                biWidth: BACKDROP_W,
                                biHeight: -BACKDROP_H,
                                biPlanes: 1,
                                biBitCount: 32,
                                biCompression: BI_RGB.0,
                                ..Default::default()
                            },
                            ..Default::default()
                        },
                        DIB_RGB_COLORS,
                        &mut bits,
                        None,
                        0,
                    ) {
                        let prev = SelectObject(mem_dc, bitmap);
                        if !bits.is_null() {
                            let _ = SetStretchBltMode(mem_dc, HALFTONE);
                            let _ = SetBrushOrgEx(mem_dc, 0, 0, None);
                            if StretchBlt(
                                mem_dc,
                                0,
                                0,
                                BACKDROP_W,
                                BACKDROP_H,
                                screen,
                                mon_rect.left,
                                mon_rect.top,
                                mon_w,
                                mon_h,
                                SRCCOPY,
                            )
                            .as_bool()
                            {
                                if iconic || !visible {
                                    let _ = GdiFlush();
                                    captured_raw = Some(
                                        std::slice::from_raw_parts(bits as *const u32, total)
                                            .to_vec(),
                                    );
                                } else if let Some(prev_raw) = cached_raw.as_ref() {
                                    let _ = GdiFlush();
                                    let mut raw_buf =
                                        std::slice::from_raw_parts(bits as *const u32, total)
                                            .to_vec();
                                    if let Some(dst) = map_rect_to_backdrop(
                                        win_rect, mon_rect, BACKDROP_W, BACKDROP_H,
                                    ) {
                                        for y in dst.top..dst.bottom {
                                            let row = y as usize * BACKDROP_W as usize;
                                            let x0 = dst.left as usize;
                                            let x1 = dst.right as usize;
                                            raw_buf[row + x0..row + x1]
                                                .copy_from_slice(&prev_raw[row + x0..row + x1]);
                                        }
                                    }
                                    captured_raw = Some(raw_buf);
                                } else {
                                    let mut overlaid = false;
                                    if let Some(hbmp) = active_wallpaper_bitmap() {
                                        let mut bm = BITMAP::default();
                                        if GetObjectW(
                                            hbmp,
                                            std::mem::size_of::<BITMAP>() as i32,
                                            Some((&mut bm as *mut BITMAP).cast()),
                                        ) != 0
                                            && bm.bmWidth > 0
                                            && bm.bmHeight > 0
                                        {
                                            let bmp_dc = CreateCompatibleDC(screen);
                                            if !bmp_dc.0.is_null() {
                                                let old_bmp = SelectObject(bmp_dc, hbmp);
                                                if !old_bmp.is_invalid() {
                                                    if let Some((dst, src)) =
                                                        map_backdrop_overlay_rects(
                                                            win_rect,
                                                            mon_rect,
                                                            BACKDROP_W,
                                                            BACKDROP_H,
                                                            bm.bmWidth,
                                                            bm.bmHeight,
                                                        )
                                                    {
                                                        let _ = SetStretchBltMode(mem_dc, HALFTONE);
                                                        let _ = SetBrushOrgEx(mem_dc, 0, 0, None);
                                                        overlaid = StretchBlt(
                                                            mem_dc,
                                                            dst.left,
                                                            dst.top,
                                                            dst.right - dst.left,
                                                            dst.bottom - dst.top,
                                                            bmp_dc,
                                                            src.left,
                                                            src.top,
                                                            src.right - src.left,
                                                            src.bottom - src.top,
                                                            SRCCOPY,
                                                        )
                                                        .as_bool();
                                                    }
                                                    SelectObject(bmp_dc, old_bmp);
                                                }
                                                let _ = DeleteDC(bmp_dc);
                                            }
                                        }
                                    }
                                    let _ = GdiFlush();
                                    let mut raw_buf =
                                        std::slice::from_raw_parts(bits as *const u32, total)
                                            .to_vec();
                                    if !overlaid
                                        && let Some(dst) = map_rect_to_backdrop(
                                            win_rect, mon_rect, BACKDROP_W, BACKDROP_H,
                                        )
                                    {
                                        fill_occluded_backdrop_from_border(
                                            &mut raw_buf,
                                            BACKDROP_W,
                                            BACKDROP_H,
                                            dst,
                                        );
                                    }
                                    captured_raw = Some(raw_buf);
                                }
                            }
                        }
                        SelectObject(mem_dc, prev);
                        let _ = DeleteObject(bitmap);
                    }
                    let _ = DeleteDC(mem_dc);
                }
                let _ = ReleaseDC(None, screen);
            }
        }
        let next_raw = if let Some(raw) = captured_raw {
            raw
        } else if let Some(prev_raw) = cached_raw {
            prev_raw
        } else {
            vec![0xFF08_090C; total]
        };
        let mut buf = next_raw.clone();
        let mut temp = vec![0u32; total];
        for _ in 0..3 {
            box_blur_horizontal(
                &buf,
                &mut temp,
                BACKDROP_W,
                BACKDROP_H,
                BACKDROP_BLUR_RADIUS,
            );
            box_blur_vertical(
                &temp,
                &mut buf,
                BACKDROP_W,
                BACKDROP_H,
                BACKDROP_BLUR_RADIUS,
            );
        }
        for px in &mut buf {
            *px = tint_transition_backdrop_pixel(*px);
        }
        TRANSITION_BACKDROP.with(|slot| {
            let mut bd = slot.borrow_mut();
            bd.pixels = buf;
            bd.raw_pixels = next_raw;
            bd.raw_mon_rect = mon_rect;
            bd.wallpaper_key = wp_key;
            bd.hwnd = window.0 as isize;
            bd.win_rect = win_rect;
            bd.mon_rect = mon_rect;
            bd.width = BACKDROP_W;
            bd.height = BACKDROP_H;
        });
    }
}

#[cfg(test)]
thread_local! {
    static OS_ANIM_OVERRIDE: Cell<Option<bool>> = const { Cell::new(None) };
}

#[cfg(test)]
pub fn set_os_animations_for_test(enabled: Option<bool>) {
    OS_ANIM_OVERRIDE.with(|slot| slot.set(enabled));
    invalidate_os_settings_cache();
}

pub fn os_window_animations_enabled() -> bool {
    #[cfg(test)]
    if let Some(enabled) = OS_ANIM_OVERRIDE.with(Cell::get) {
        return enabled;
    }
    if let Some(cached) = OS_SETTINGS_CACHE.with(|cache| cache.get().1) {
        return cached;
    }
    // SAFETY: read-only OS animation queries via stack-allocated BOOL and ANIMATIONINFO.
    let enabled = unsafe {
        let mut client_anim = BOOL(1);
        if SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&mut client_anim as *mut BOOL).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
            && !client_anim.as_bool()
        {
            false
        } else {
            let mut anim = ANIMATIONINFO {
                cbSize: std::mem::size_of::<ANIMATIONINFO>() as u32,
                iMinAnimate: 1,
            };
            !(SystemParametersInfoW(
                SPI_GETANIMATION,
                anim.cbSize,
                Some((&mut anim as *mut ANIMATIONINFO).cast()),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
            .is_ok()
                && anim.iMinAnimate == 0)
        }
    };
    OS_SETTINGS_CACHE.with(|cache| {
        let (tr, _, hc) = cache.get();
        cache.set((tr, Some(enabled), hc));
    });
    enabled
}

pub fn invalidate_backdrop_cache() {
    TRANSITION_BACKDROP.with(|slot| {
        let mut bd = slot.borrow_mut();
        if !bd.active {
            bd.pixels = Vec::new();
        }
        bd.raw_pixels = Vec::new();
        bd.raw_mon_rect = RECT::default();
        bd.wallpaper_key = None;
    });
    CLOCK_WHEEL_CACHE.with(|slot| *slot.borrow_mut() = None);
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn prime_backdrop_capture(window: HWND) {
    if window.0.is_null() || !os_window_animations_enabled() {
        return;
    }
    // SAFETY: primes cached desktop pixels before first ShowWindow without toggling active backdrop state.
    unsafe {
        if !IsWindow(window).as_bool()
            || IsWindowVisible(window).as_bool()
            || !glass_enabled(window)
            || !user_acrylic_enabled()
            || !transparency_enabled()
        {
            return;
        }
        capture_transition_backdrop(window);
    }
}

pub fn backdrop_transition_active(window: HWND) -> bool {
    !window.0.is_null()
        && TRANSITION_BACKDROP.with(|slot| {
            let bd = slot.borrow();
            bd.active && bd.hwnd == window.0 as isize
        })
}

fn any_backdrop_fading() -> bool {
    TRANSITION_BACKDROP.with(|slot| {
        let bd = slot.borrow();
        bd.active && bd.fading
    })
}

pub fn backdrop_fading(window: HWND) -> bool {
    !window.0.is_null()
        && TRANSITION_BACKDROP.with(|slot| {
            let bd = slot.borrow();
            bd.active && bd.fading && bd.hwnd == window.0 as isize
        })
}

pub fn backdrop_captured_while_visible(window: HWND) -> bool {
    !window.0.is_null()
        && TRANSITION_BACKDROP.with(|slot| {
            let bd = slot.borrow();
            bd.active && bd.hwnd == window.0 as isize && bd.captured_while_visible
        })
}

fn reset_transition_backdrop(window: HWND, allow_null: bool) {
    if window.0.is_null() && !allow_null {
        return;
    }
    let cleared_fading = TRANSITION_BACKDROP.with(|slot| {
        let mut bd = slot.borrow_mut();
        if (allow_null && window.0.is_null()) || bd.hwnd == window.0 as isize {
            bd.reset_state()
        } else {
            false
        }
    });
    if cleared_fading {
        disarm_timer_if_idle(window);
    }
}

pub fn clear_backdrop_transition(window: HWND) {
    reset_transition_backdrop(window, false);
}

unsafe fn redraw_backdrop_surfaces(window: HWND) {
    // SAFETY: window and child controls are live UI-thread HWNDs; SEARCH is opaque CARD so ValidateRect prevents caret flicker.
    unsafe {
        let _ = RedrawWindow(
            window,
            None,
            None,
            RDW_INVALIDATE | RDW_NOERASE | RDW_ALLCHILDREN,
        );
        if let Ok(search) = GetDlgItem(window, SEARCH as i32)
            && !search.0.is_null()
            && IsWindowVisible(search).as_bool()
        {
            let _ = ValidateRect(search, None);
        }
        let _ = RedrawWindow(window, None, None, RDW_UPDATENOW | RDW_ALLCHILDREN);
    }
}

pub fn drag_move_backdrop_active(window: HWND) -> bool {
    !window.0.is_null()
        && TRANSITION_BACKDROP.with(|slot| {
            let bd = slot.borrow();
            bd.active && bd.drag_move && bd.hwnd == window.0 as isize
        })
}

/// Tracks active drag-move state without freezing or suspending live DWM Acrylic so the
/// animated desktop wallpaper remains live and transparent behind the window during moves.
pub fn begin_drag_move_backdrop(window: HWND) -> bool {
    if window.0.is_null() {
        return false;
    }
    if drag_move_backdrop_active(window) {
        return true;
    }
    // SAFETY: window is a live visible non-iconic HWND on the UI thread.
    unsafe {
        if !IsWindow(window).as_bool()
            || IsIconic(window).as_bool()
            || !IsWindowVisible(window).as_bool()
            || !glass_enabled(window)
            || !user_acrylic_enabled()
            || !transparency_enabled()
        {
            return false;
        }
        let mon = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let mon_rect = if GetMonitorInfoW(mon, &mut mi).as_bool() {
            mi.rcMonitor
        } else {
            RECT::default()
        };
        TRANSITION_BACKDROP.with(|slot| {
            let mut bd = slot.borrow_mut();
            bd.hwnd = window.0 as isize;
            bd.mon_rect = mon_rect;
            if bd.pixels.is_empty() {
                bd.width = 1;
                bd.height = 1;
                bd.pixels.push(0xFF08_090C);
            }
            bd.active = true;
            bd.captured_while_visible = true;
            bd.drag_move = true;
            bd.acrylic_suspended = false;
            bd.fading = false;
            bd.fade_start = None;
            bd.fade_warmup_ms = 0;
            bd.fade_duration_ms = 0;
        });
        disarm_timer_if_idle(window);
        true
    }
}

pub fn end_drag_move_backdrop(window: HWND) {
    if window.0.is_null() {
        return;
    }
    let (was_drag, mon_changed) = TRANSITION_BACKDROP.with(|slot| {
        let mut bd = slot.borrow_mut();
        if bd.hwnd == window.0 as isize && bd.drag_move {
            bd.drag_move = false;
            let mut changed = false;
            // SAFETY: window is a live UI-thread HWND.
            unsafe {
                let mon = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
                let mut mi = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if GetMonitorInfoW(mon, &mut mi).as_bool() && bd.mon_rect != mi.rcMonitor {
                    changed = true;
                }
            }
            (bd.active, changed)
        } else {
            (false, false)
        }
    });
    if mon_changed {
        finish_backdrop_transition(window);
    } else if was_drag {
        begin_backdrop_fade(window);
    }
}

pub fn cancel_drag_move_backdrop(window: HWND) {
    if drag_move_backdrop_active(window) {
        finish_backdrop_transition(window);
    }
}

pub fn begin_backdrop_transition(window: HWND) {
    if window.0.is_null() {
        return;
    }
    if !os_window_animations_enabled() {
        clear_backdrop_transition(window);
        return;
    }
    // SAFETY: bakes blurred desktop backdrop into PaintBuffer during DWM minimize/restore transitions.
    unsafe {
        if !IsWindow(window).as_bool()
            || !glass_enabled(window)
            || !user_acrylic_enabled()
            || !transparency_enabled()
        {
            return;
        }
        let iconic_or_hidden = IsIconic(window).as_bool() || !IsWindowVisible(window).as_bool();
        if backdrop_transition_active(window) && !backdrop_fading(window) && !iconic_or_hidden {
            return;
        }
        capture_transition_backdrop(window);
        TRANSITION_BACKDROP.with(|slot| {
            let mut bd = slot.borrow_mut();
            bd.active = true;
            bd.captured_while_visible = !iconic_or_hidden;
            bd.drag_move = false;
            bd.fading = false;
            bd.fade_start = None;
            bd.fade_duration_ms = 0;
        });
        disarm_timer_if_idle(window);
    }
}

/// Starts a smoothstep fade-out of the baked transition backdrop into live Acrylic.
pub fn begin_backdrop_fade(window: HWND) {
    if window.0.is_null() {
        return;
    }
    if !os_window_animations_enabled() {
        finish_backdrop_transition(window);
        return;
    }
    // SAFETY: checks window visibility and Acrylic eligibility on the UI thread before starting fade.
    let can_fade = unsafe {
        IsWindow(window).as_bool()
            && !IsIconic(window).as_bool()
            && IsWindowVisible(window).as_bool()
            && glass_enabled(window)
            && user_acrylic_enabled()
            && transparency_enabled()
    };
    if !can_fade {
        finish_backdrop_transition(window);
        return;
    }
    let started = TRANSITION_BACKDROP.with(|slot| {
        let mut bd = slot.borrow_mut();
        if !bd.active || bd.hwnd != window.0 as isize || bd.pixels.is_empty() {
            return None;
        }
        let was_suspended = std::mem::take(&mut bd.acrylic_suspended);
        if !bd.fading {
            bd.fading = true;
            bd.fade_start = Some(Instant::now());
            bd.fade_warmup_ms = if was_suspended { 40 } else { 0 };
            bd.fade_duration_ms = BACKDROP_FADE_MS;
        }
        Some(was_suspended)
    });
    let Some(was_suspended) = started else {
        return;
    };
    if was_suspended {
        // Re-enable live hardware Acrylic once behind the opaque warmup hold before fade-out begins.
        // SAFETY: window is a live non-iconic HWND on the UI thread.
        unsafe {
            let _ = set_acrylic_composition(window, true);
        }
    }
    arm_anim_timer(window);
}

#[cfg(test)]
pub fn expire_backdrop_fade_for_test(window: HWND) {
    TRANSITION_BACKDROP.with(|slot| {
        let mut bd = slot.borrow_mut();
        if bd.active && bd.fading && (window.0.is_null() || bd.hwnd == window.0 as isize) {
            bd.fade_start =
                Some(std::time::Instant::now() - std::time::Duration::from_millis(1000));
        }
    });
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn end_minimize_backdrop_transition(window: HWND) {
    clear_backdrop_transition(window);
}

pub fn finish_backdrop_transition(window: HWND) {
    let was_suspended = TRANSITION_BACKDROP.with(|slot| {
        let bd = slot.borrow();
        (window.0.is_null() || bd.hwnd == window.0 as isize) && bd.acrylic_suspended
    });
    reset_transition_backdrop(window, true);
    trim_transient_caches();
    if window.0.is_null() {
        return;
    }
    // SAFETY: restores steady-state ACCENT_ENABLE_ACRYLICBLURBEHIND if still suspended.
    unsafe {
        if !IsWindow(window).as_bool()
            || IsIconic(window).as_bool()
            || !IsWindowVisible(window).as_bool()
        {
            return;
        }
        if was_suspended
            && glass_enabled(window)
            && user_acrylic_enabled()
            && transparency_enabled()
        {
            let _ = set_acrylic_composition(window, true);
        }
        if !glass_enabled(window) {
            redraw_backdrop_surfaces(window);
        }
    }
}

pub fn sync_child_positions(window: HWND) {
    if window.0.is_null() {
        return;
    }
    // SAFETY: window is a live non-iconic HWND on the UI thread; DeferWindowPos updates child bounds synchronously without redraw.
    unsafe {
        if !IsWindow(window).as_bool() || IsIconic(window).as_bool() {
            return;
        }
        let mut r = RECT::default();
        if GetClientRect(window, &mut r).is_err() || r.right <= r.left || r.bottom <= r.top {
            return;
        }
        let dpi = GetDpiForWindow(window).max(96) as i32;
        let width = r.right * 96 / dpi;
        let height = r.bottom * 96 / dpi;
        if width <= 0 || height <= 0 {
            return;
        }
        let scale = |n: i32| n * dpi / 96;
        let layout = Layout::new(width, height);
        let mut items = Vec::new();
        let mut cur = GetWindow(window, GW_CHILD).ok();
        while let Some(child) = cur {
            let id = GetDlgCtrlID(child) as usize;
            if let Some(area) = layout.control(id) {
                items.push((child, area));
            }
            cur = GetWindow(child, GW_HWNDNEXT).ok();
        }
        let mut synced = items.is_empty();
        if !items.is_empty()
            && let Ok(mut hdwp) = BeginDeferWindowPos(items.len() as i32)
        {
            let mut valid = true;
            for &(child, area) in &items {
                match DeferWindowPos(
                    hdwp,
                    child,
                    None,
                    scale(area.left),
                    scale(area.top),
                    scale(area.right - area.left),
                    scale(area.bottom - area.top),
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW,
                ) {
                    Ok(next) => hdwp = next,
                    Err(_) => {
                        valid = false;
                        break;
                    }
                }
            }
            if valid && EndDeferWindowPos(hdwp).is_ok() {
                synced = true;
            }
            for (child, _) in items {
                let _ = round_control(child);
            }
        }
        if synced {
            SYNCED_LAYOUT.with(|slot| slot.set(Some((window.0 as isize, dpi, width, height))));
        }
        if glass_enabled(window)
            && user_acrylic_enabled()
            && transparency_enabled()
            && !drag_move_backdrop_active(window)
        {
            let _ = set_acrylic_composition(window, true);
        }
    }
}

pub fn take_synced_layout(window: HWND, dpi: i32, width: i32, height: i32) -> bool {
    SYNCED_LAYOUT.with(|slot| {
        let matched =
            !window.0.is_null() && slot.get() == Some((window.0 as isize, dpi, width, height));
        if matched {
            slot.set(None);
        }
        matched
    })
}

pub fn enable_backdrop(window: HWND) -> bool {
    use windows::Win32::Graphics::Dwm::*;
    if window.0.is_null() {
        return false;
    }
    // SAFETY: all attributes, composition flags, and properties belong to this window HWND.
    unsafe {
        let dark = 1i32;
        let round = DWMWCP_ROUND.0;
        let allow_transitions = 0i32;
        let _ = DwmSetWindowAttribute(
            window,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark as *const i32).cast(),
            std::mem::size_of_val(&dark) as u32,
        );
        let _ = DwmSetWindowAttribute(
            window,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&round as *const i32).cast(),
            std::mem::size_of_val(&round) as u32,
        );
        let _ = DwmSetWindowAttribute(
            window,
            DWMWA_TRANSITIONS_FORCEDISABLED,
            (&allow_transitions as *const i32).cast(),
            std::mem::size_of_val(&allow_transitions) as u32,
        );
        let can_glass = PAINT_RUNTIME.with(|runtime| runtime.initialized)
            && user_acrylic_enabled()
            && transparency_enabled()
            && DwmIsCompositionEnabled().is_ok_and(|value| value.as_bool());
        if !can_glass {
            disable_backdrop(window);
            return false;
        }
        if glass_enabled(window) {
            if !drag_move_backdrop_active(window) {
                let _ = set_acrylic_composition(window, true);
            }
            sync_edit_layerings(window);
            return true;
        }
        let backdrop_ok = apply_hybrid_acrylic(window);
        let enabled = backdrop_ok
            && SetPropW(
                window,
                GLASS_PROPERTY,
                windows::Win32::Foundation::HANDLE(window.0),
            )
            .is_ok();
        if !enabled {
            disable_backdrop(window);
            return false;
        }
        sync_edit_layerings(window);
        true
    }
}

pub fn refresh_acrylic_backdrop(window: HWND) {
    if window.0.is_null() {
        return;
    }
    // SAFETY: re-applies AccentPolicy on live non-iconic Acrylic windows immediately on maximize/restore.
    unsafe {
        if IsWindow(window).as_bool()
            && !IsIconic(window).as_bool()
            && IsWindowVisible(window).as_bool()
            && glass_enabled(window)
            && user_acrylic_enabled()
            && transparency_enabled()
            && !drag_move_backdrop_active(window)
        {
            let _ = set_acrylic_composition(window, true);
        }
    }
}

pub fn disable_backdrop(window: HWND) {
    use windows::Win32::{Graphics::Dwm::*, UI::Controls::MARGINS};
    reset_transition_backdrop(window, false);
    invalidate_backdrop_cache();
    unsafe {
        let was_enabled = glass_enabled(window);
        let _ = RemovePropW(window, GLASS_PROPERTY);
        let _ = set_acrylic_composition(window, false);
        let blur = DWM_BLURBEHIND {
            dwFlags: DWM_BB_ENABLE,
            fEnable: false.into(),
            ..Default::default()
        };
        let _ = DwmEnableBlurBehindWindow(window, &blur);
        let none = DWMSBT_NONE.0;
        let _ = DwmSetWindowAttribute(
            window,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&none as *const i32).cast(),
            std::mem::size_of_val(&none) as u32,
        );
        let allow_transitions = 0i32;
        let _ = DwmSetWindowAttribute(
            window,
            DWMWA_TRANSITIONS_FORCEDISABLED,
            (&allow_transitions as *const i32).cast(),
            std::mem::size_of_val(&allow_transitions) as u32,
        );
        let _ = DwmExtendFrameIntoClientArea(window, &MARGINS::default());
        sync_edit_layerings(window);
        if was_enabled {
            let _ = RedrawWindow(window, None, None, RDW_INVALIDATE | RDW_ALLCHILDREN);
        }
    }
}

fn intersect_rects(a: RECT, b: RECT) -> Option<RECT> {
    let left = a.left.max(b.left);
    let top = a.top.max(b.top);
    let right = a.right.min(b.right);
    let bottom = a.bottom.min(b.bottom);
    (right > left && bottom > top).then_some(rect(left, top, right, bottom))
}

fn rects_intersect(a: RECT, b: RECT) -> bool {
    a.right.min(b.right) > a.left.max(b.left) && a.bottom.min(b.bottom) > a.top.max(b.top)
}

fn rect_contains(outer: RECT, inner: RECT) -> bool {
    outer.left <= inner.left
        && outer.top <= inner.top
        && outer.right >= inner.right
        && outer.bottom >= inner.bottom
}

fn subtract_rect(base: RECT, hole: RECT) -> [Option<RECT>; 4] {
    let Some(cut) = intersect_rects(base, hole) else {
        return [Some(base), None, None, None];
    };
    let top = (cut.top > base.top).then_some(rect(base.left, base.top, base.right, cut.top));
    let bottom =
        (cut.bottom < base.bottom).then_some(rect(base.left, cut.bottom, base.right, base.bottom));
    let left = (cut.left > base.left).then_some(rect(base.left, cut.top, cut.left, cut.bottom));
    let right =
        (cut.right < base.right).then_some(rect(cut.right, cut.top, base.right, cut.bottom));
    [top, bottom, left, right]
}

pub unsafe fn paint(window: HWND) {
    // SAFETY: UI-thread BeginPaint/EndPaint pair; supplied HDC is valid until EndPaint.
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(window, &mut ps);
        let mut client = RECT::default();
        if GetClientRect(window, &mut client).is_ok()
            && ps.rcPaint.right > ps.rcPaint.left
            && ps.rcPaint.bottom > ps.rcPaint.top
        {
            if let Some(dirty) = intersect_rects(ps.rcPaint, client) {
                paint_into_rect(window, dc, Some(dirty));
            }
        } else {
            paint_into_rect(window, dc, None);
        }
        let _ = EndPaint(window, &ps);
    }
}

#[cfg_attr(not(test), allow(dead_code))]
pub unsafe fn paint_into(window: HWND, target: HDC) {
    // SAFETY: buffers, theme handle and target DC stay on this synchronous UI-thread call.
    unsafe {
        paint_into_rect(window, target, None);
    }
}

pub unsafe fn paint_into_rect(window: HWND, target: HDC, clip_rect: Option<RECT>) {
    // SAFETY: buffers, theme handle and target DC stay on this synchronous UI-thread call.
    unsafe {
        let mut client = RECT::default();
        if GetClientRect(window, &mut client).is_err()
            || IsIconic(window).as_bool()
            || client.right <= client.left
            || client.bottom <= client.top
        {
            return;
        }
        let area = match clip_rect {
            Some(clip) => match intersect_rects(clip, client) {
                Some(dirty) => dirty,
                None => return,
            },
            None => client,
        };
        let client_origin = if !window.0.is_null()
            && IsWindow(window).as_bool()
            && !IsIconic(window).as_bool()
            && IsWindowVisible(window).as_bool()
        {
            let mut pt = POINT::default();
            ClientToScreen(window, &mut pt).as_bool().then_some(pt)
        } else {
            None
        };
        if let Some(buffer) =
            PaintBuffer::new_for_window(target, area, window.0 as isize, client_origin)
        {
            let glass = glass_enabled(window);
            let theme = if glass {
                cached_window_theme(window)
            } else {
                HTHEME::default()
            };
            let glass_active = glass && theme.0 != 0;
            let _text_guard =
                TextTargetGuard::push(theme, buffer.handle, buffer.area, glass_active);
            let rendered = paint_scene(window, buffer.dc, Some(&buffer), glass_active, area);
            drop(_text_guard);
            let ready = rendered && (glass_active || buffer.opaque());
            if ready && buffer.finish() {
                if glass && theme.0 == 0 {
                    disable_backdrop(window);
                }
                return;
            }
        }
        disable_backdrop(window);
        let saved = SaveDC(target);
        if clip_rect.is_some() {
            let _ = IntersectClipRect(target, area.left, area.top, area.right, area.bottom);
        }
        paint_scene(window, target, None, false, area);
        if saved != 0 {
            let _ = RestoreDC(target, saved);
        }
    }
}

unsafe fn paint_scene(
    window: HWND,
    dc: HDC,
    buffer: Option<&PaintBuffer>,
    glass_active: bool,
    dirty: RECT,
) -> bool {
    // SAFETY: caller supplies a valid drawing HDC; this function owns no paint session.
    unsafe {
        let mut client = RECT::default();
        let _ = GetClientRect(window, &mut client);
        let dpi = GetDpiForWindow(window).max(96) as i32;
        let scale = |n: i32| n * dpi / 96;
        let pixels = |r: Rect| rect(scale(r.left), scale(r.top), scale(r.right), scale(r.bottom));
        let layout = Layout::new(client.right * 96 / dpi, client.bottom * 96 / dpi);
        let (tab, empty_view, empty_library) = SKIN.with(|skin| {
            let skin = skin.borrow();
            (skin.tab, skin.tiles.is_empty(), skin.library_empty)
        });
        let (has_transition, covers_body, trans_clip) = ANIM.with(|a| {
            a.borrow()
                .transition
                .as_ref()
                .map_or((false, false, RECT::default()), |t| {
                    (true, t.covers_body, t.clip)
                })
        });
        let skip_trans_bg = glass_active && buffer.is_some() && has_transition;
        let divider_px = scale(1).max(1);
        let divider_color = if glass_active { GLASS_RIM } else { LINE };
        let top_divider = rect(0, 0, scale(layout.client.right), divider_px);
        let header_divider = rect(
            0,
            scale(layout.header.bottom) - divider_px,
            scale(layout.client.right),
            scale(layout.header.bottom),
        );
        let caption_divider = rect(
            scale(layout.caption_divider.left),
            scale(layout.caption_divider.top),
            scale(layout.caption_divider.left) + divider_px,
            scale(layout.caption_divider.bottom),
        );
        let footer_divider = rect(
            0,
            scale(layout.footer.top),
            scale(layout.client.right),
            scale(layout.footer.top) + divider_px,
        );
        let side_divider = rect(
            scale(layout.sidebar.left),
            scale(layout.header.bottom),
            scale(layout.sidebar.left) + divider_px,
            scale(layout.footer.top),
        );
        let h_divider = |r: Rect| {
            rect(
                scale(r.left),
                scale(r.top),
                scale(r.right),
                scale(r.top) + divider_px,
            )
        };
        let side_inner_divider = layout.sidebar_divider.map(h_divider);
        let prefs_divider = layout.settings_dividers[0].map(h_divider);
        let resources_divider = layout.settings_dividers[1].map(h_divider);
        let sources_divider = layout.sources_divider.map(h_divider);
        let (caption_hot, caption_down) = ANIM.with(|a| {
            let state = a.borrow();
            (state.caption_hot, state.caption_down)
        });
        let caption_style = |btn: CaptionButton| -> Option<(u32, u32, u8)> {
            let down = caption_down == Some(btn);
            let hot = caption_hot == Some(btn);
            if !down && !hot {
                return None;
            }
            if btn == CaptionButton::Close {
                Some(if down {
                    (0xa82215, 0xd14b3c, 240)
                } else {
                    (0xc42b1c, 0xe05848, 224)
                })
            } else {
                Some(if down {
                    (CARD, HIGHLIGHT, ACTIVE_TILE_ALPHA)
                } else {
                    (CARD_LIT, GLASS_RIM, HOVER_ALPHA)
                })
            }
        };
        let fill_clipped = |r: RECT, color: u32| {
            let Some(sub) = intersect_rects(r, dirty) else {
                return;
            };
            if skip_trans_bg {
                for piece in subtract_rect(sub, trans_clip).into_iter().flatten() {
                    fill(dc, piece, color);
                }
            } else {
                fill(dc, sub, color);
            }
        };
        let should_paint_box =
            |r: RECT| rects_intersect(r, dirty) && !(skip_trans_bg && rect_contains(trans_clip, r));

        let hc = high_contrast_colors();
        let body_col = hc.map_or(BODY, |c| c.window);
        let card_col = hc.map_or(CARD, |c| c.window);
        let footer_col = hc.map_or(FOOTER, |c| c.window);
        let line_col = hc.map_or(LINE, |c| c.border);
        let highlight_col = hc.map_or(HIGHLIGHT, |c| c.border);
        let div_col = hc.map_or(divider_color, |c| c.border);

        fill_clipped(pixels(layout.client), body_col);
        fill_clipped(pixels(layout.header), body_col);
        fill_clipped(top_divider, div_col);
        fill_clipped(header_divider, div_col);
        fill_clipped(caption_divider, div_col);
        for &(btn, area) in &layout.caption_buttons {
            let area_px = pixels(area);
            if should_paint_box(area_px)
                && let Some((bg, border, _)) = caption_style(btn)
            {
                raised_rounded(dc, area_px, bg, border, border, scale(8));
            }
        }
        if !covers_body {
            match tab {
                Tab::Library => {
                    fill_clipped(pixels(layout.sidebar), card_col);
                    fill_clipped(side_divider, div_col);
                    if let Some(div) = side_inner_divider {
                        fill_clipped(div, div_col);
                    }
                }
                Tab::Settings | Tab::Clock => {
                    let prefs_px = pixels(layout.settings_preferences_panel);
                    if should_paint_box(prefs_px) {
                        raised_rounded(dc, prefs_px, card_col, line_col, highlight_col, scale(12));
                    }
                    let res_px = pixels(layout.settings_resources_panel);
                    if should_paint_box(res_px) {
                        raised_rounded(dc, res_px, card_col, line_col, highlight_col, scale(12));
                    }
                    if let Some(div) = prefs_divider {
                        fill_clipped(div, div_col);
                    }
                    if tab == Tab::Settings
                        && let Some(div) = resources_divider
                    {
                        fill_clipped(div, div_col);
                    }
                }
                Tab::Sources => {
                    let src_px = pixels(layout.sources_panel);
                    if should_paint_box(src_px) {
                        raised_rounded(dc, src_px, card_col, line_col, highlight_col, scale(12));
                    }
                    if let Some(div) = sources_divider {
                        fill_clipped(div, div_col);
                    }
                }
            }
        }
        fill_clipped(pixels(layout.footer), footer_col);
        fill_clipped(footer_divider, div_col);
        if let Some(buffer) = buffer {
            if glass_active {
                let tint_clipped = |r: RECT, alpha: u8| -> bool {
                    let Some(sub) = intersect_rects(r, dirty) else {
                        return true;
                    };
                    if skip_trans_bg {
                        for piece in subtract_rect(sub, trans_clip).into_iter().flatten() {
                            if !buffer.tint_background(piece, alpha) {
                                return false;
                            }
                        }
                        true
                    } else {
                        buffer.tint_background(sub, alpha)
                    }
                };
                let mut div_ok = tint_clipped(top_divider, DIVIDER_ALPHA)
                    && tint_clipped(header_divider, DIVIDER_ALPHA)
                    && tint_clipped(caption_divider, DIVIDER_ALPHA)
                    && tint_clipped(footer_divider, DIVIDER_ALPHA);
                for &(btn, area) in &layout.caption_buttons {
                    let area_px = pixels(area);
                    if should_paint_box(area_px)
                        && let Some((_, border, alpha)) = caption_style(btn)
                    {
                        div_ok &= buffer.apply_rounded_rect_mask(
                            area_px,
                            &RoundedMask {
                                ellipse: scale(8),
                                border,
                                border_width: 1.0,
                                border_alpha: BORDER_ALPHA,
                                fill_alpha: alpha,
                                focus: 0,
                                focus_inset: 0.0,
                                host_color: INK,
                                host_alpha: PANEL_ALPHA,
                                top_rim: GLASS_RIM,
                                bottom_rim: INK,
                                sheen_strength: 0.0,
                            },
                        );
                    }
                }
                let card_mask = RoundedMask {
                    ellipse: scale(12),
                    border: LINE,
                    border_width: 1.0,
                    border_alpha: BORDER_ALPHA,
                    fill_alpha: CARD_ALPHA,
                    focus: 0,
                    focus_inset: 0.0,
                    host_color: INK,
                    host_alpha: PANEL_ALPHA,
                    top_rim: GLASS_RIM,
                    bottom_rim: INK,
                    sheen_strength: 0.0,
                };
                let panel_ok = if covers_body {
                    true
                } else {
                    match tab {
                        Tab::Library => {
                            let inner_ok =
                                side_inner_divider.is_none_or(|d| tint_clipped(d, DIVIDER_ALPHA));
                            inner_ok
                                && tint_clipped(side_divider, DIVIDER_ALPHA)
                                && tint_clipped(pixels(layout.sidebar), CARD_ALPHA)
                        }
                        Tab::Settings | Tab::Clock => {
                            let p_div_ok =
                                prefs_divider.is_none_or(|d| tint_clipped(d, DIVIDER_ALPHA));
                            let r_div_ok = tab != Tab::Settings
                                || resources_divider.is_none_or(|d| tint_clipped(d, DIVIDER_ALPHA));
                            let prefs_px = pixels(layout.settings_preferences_panel);
                            let res_px = pixels(layout.settings_resources_panel);
                            p_div_ok
                                && r_div_ok
                                && (!should_paint_box(prefs_px)
                                    || buffer.apply_rounded_rect_mask(prefs_px, &card_mask))
                                && (!should_paint_box(res_px)
                                    || buffer.apply_rounded_rect_mask(res_px, &card_mask))
                        }
                        Tab::Sources => {
                            let s_div_ok =
                                sources_divider.is_none_or(|d| tint_clipped(d, DIVIDER_ALPHA));
                            let src_px = pixels(layout.sources_panel);
                            s_div_ok
                                && (!should_paint_box(src_px)
                                    || buffer.apply_rounded_rect_mask(src_px, &card_mask))
                        }
                    }
                };
                // Window canvas, elevated cards, and dividers all transmit the acrylic backdrop at layered alpha levels.
                if !div_ok || !panel_ok || !tint_clipped(client, PANEL_ALPHA) {
                    return false;
                }
            }
            if has_transition {
                let comp_ok = ANIM.with(|a| {
                    a.borrow().transition.as_ref().is_none_or(|t| {
                        buffer.composite_transition(t, Instant::now(), glass_active)
                    })
                });
                if !comp_ok {
                    return false;
                }
            }
        }
        let label_clipped =
            |text: &str, r: RECT, px: i32, bold: bool, color: u32, flags: DRAW_TEXT_FORMAT| {
                if rects_intersect(r, dirty) {
                    label(dc, text, r, px, bold, color, flags);
                }
            };
        label_clipped(
            "WallpaperLive",
            pixels(layout.title),
            scale(21),
            true,
            TEXT_ON_DARK,
            DT_SINGLELINE,
        );
        {
            use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, IsZoomed};
            let maximized = !window.0.is_null() && IsZoomed(window).as_bool();
            let focused = !window.0.is_null() && GetForegroundWindow() == window;
            for &(btn, area) in &layout.caption_buttons {
                let area_px = pixels(area);
                if !rects_intersect(area_px, dirty) {
                    continue;
                }
                let active = caption_hot == Some(btn) || caption_down == Some(btn);
                let glyph_color = if active || focused {
                    TEXT_ON_DARK
                } else {
                    MUTED
                };
                if let Some(buffer) = buffer {
                    let _ = buffer.draw_caption_glyph(area_px, btn, maximized, dpi, glyph_color);
                } else {
                    let pen = CreatePen(PS_SOLID, scale(1).max(1), rgb(glyph_color));
                    let old_pen = SelectObject(dc, pen);
                    let cx = (area_px.left + area_px.right) / 2;
                    let cy = (area_px.top + area_px.bottom) / 2;
                    let r = scale(5);
                    match btn {
                        CaptionButton::Minimize => {
                            let _ = MoveToEx(dc, cx - r, cy, None);
                            let _ = LineTo(dc, cx + r, cy);
                        }
                        CaptionButton::Maximize => {
                            let old_brush = SelectObject(dc, GetStockObject(NULL_BRUSH));
                            let _ = Rectangle(dc, cx - r, cy - r, cx + r + 1, cy + r + 1);
                            SelectObject(dc, old_brush);
                        }
                        CaptionButton::Close => {
                            let _ = MoveToEx(dc, cx - r, cy - r, None);
                            let _ = LineTo(dc, cx + r + 1, cy + r + 1);
                            let _ = MoveToEx(dc, cx + r, cy - r, None);
                            let _ = LineTo(dc, cx - r - 1, cy + r + 1);
                        }
                    }
                    SelectObject(dc, old_pen);
                    let _ = DeleteObject(pen);
                }
            }
        }
        if !covers_body {
            match tab {
                Tab::Library => {
                    label_clipped(
                        "Library",
                        pixels(layout.library_title),
                        scale(25),
                        true,
                        TEXT,
                        DT_SINGLELINE,
                    );
                    label_clipped(
                        "Bring your own live wallpapers.",
                        pixels(layout.library_note),
                        scale(13),
                        false,
                        MUTED,
                        DT_SINGLELINE | DT_END_ELLIPSIS,
                    );
                    if empty_view && !has_transition {
                        let area = layout.library;
                        label_clipped(
                            if empty_library {
                                "No wallpapers yet"
                            } else {
                                "No matching wallpapers"
                            },
                            pixels(Rect {
                                bottom: area.top + 40,
                                ..area
                            }),
                            scale(23),
                            true,
                            TEXT,
                            DT_SINGLELINE | DT_END_ELLIPSIS,
                        );
                        label_clipped(
                            if empty_library {
                                "Add a media file or folder. Originals stay where they are."
                            } else {
                                "Clear the search or choose All folders to see your library."
                            },
                            pixels(Rect {
                                top: area.top + 56,
                                bottom: area.top + 120,
                                ..area
                            }),
                            scale(15),
                            false,
                            MUTED,
                            DT_WORDBREAK,
                        );
                        label_clipped(
                            if empty_library {
                                "MP4  GIF  MKV  WebM  MOV  AVI"
                            } else {
                                "Your files remain in the library."
                            },
                            pixels(Rect {
                                top: area.top + 132,
                                bottom: area.top + 156,
                                ..area
                            }),
                            scale(13),
                            false,
                            MUTED,
                            DT_SINGLELINE | DT_END_ELLIPSIS,
                        );
                    }
                    label_clipped(
                        "Selected wallpaper",
                        pixels(layout.preview_title),
                        scale(16),
                        true,
                        TEXT,
                        DT_SINGLELINE,
                    );
                    label_clipped(
                        "Display",
                        pixels(layout.display_label),
                        scale(13),
                        true,
                        MUTED,
                        DT_SINGLELINE,
                    );
                    label_clipped(
                        "Placement",
                        pixels(layout.fit_label),
                        scale(13),
                        true,
                        MUTED,
                        DT_SINGLELINE,
                    );
                }
                Tab::Settings => {
                    label_clipped(
                        "Settings",
                        pixels(layout.settings_title),
                        scale(25),
                        true,
                        TEXT,
                        DT_SINGLELINE,
                    );
                    label_clipped(
                        "Playback preferences and application details",
                        pixels(layout.settings_subtitle),
                        scale(13),
                        false,
                        MUTED,
                        DT_SINGLELINE,
                    );
                    label_clipped(
                        "Playback & startup",
                        pixels(layout.preferences_title),
                        scale(16),
                        true,
                        TEXT,
                        DT_SINGLELINE,
                    );
                    label_clipped(
                        "Resources & support",
                        pixels(layout.resources_title),
                        scale(16),
                        true,
                        TEXT,
                        DT_SINGLELINE,
                    );
                }
                Tab::Clock => {
                    label_clipped(
                        "Day clock",
                        pixels(layout.settings_title),
                        scale(25),
                        true,
                        TEXT,
                        DT_SINGLELINE,
                    );
                    label_clipped(
                        "Mond-style clock: behind desktop shortcuts or interactive on desktop (drag from center)",
                        pixels(layout.settings_subtitle),
                        scale(13),
                        false,
                        MUTED,
                        DT_SINGLELINE,
                    );
                    label_clipped(
                        "Desktop widget",
                        pixels(layout.preferences_title),
                        scale(16),
                        true,
                        TEXT,
                        DT_SINGLELINE,
                    );
                    label_clipped(
                        "Size, opacity & colour",
                        pixels(layout.resources_title),
                        scale(16),
                        true,
                        TEXT,
                        DT_SINGLELINE,
                    );
                    let res_px = pixels(layout.settings_resources_panel);
                    if rects_intersect(res_px, dirty) {
                        paint_clock_appearance_controls(dc, buffer, &layout, dpi, glass_active);
                    }
                }
                Tab::Sources => {
                    label_clipped(
                        "Where to find wallpapers",
                        pixels(layout.sources_title),
                        scale(25),
                        true,
                        TEXT,
                        DT_SINGLELINE,
                    );
                    label_clipped(
                        "Browse in your browser, then import local media.",
                        pixels(layout.sources_subtitle),
                        scale(14),
                        false,
                        MUTED,
                        DT_SINGLELINE,
                    );
                }
            }
        }
        true
    }
}

pub fn prepare_control(window: HWND) -> Result<(), String> {
    // SAFETY: subclass executes on the control's UI thread and owns no Rust pointer.
    unsafe {
        let style = GetWindowLongW(window, GWL_STYLE) as u32;
        let mut class = [0u16; 32];
        let count = GetClassNameW(window, &mut class).max(0) as usize;
        let class_name = String::from_utf16_lossy(&class[..count]);
        if class_name == "Edit" && matches!(GetDlgCtrlID(window) as usize, SEARCH | CLOCK_HEX_EDIT)
        {
            // Native editing, selection and caret repaint outside WM_PAINT; composite this child with frosted alpha only while visible under glass.
            let parent = GetParent(window).unwrap_or_default();
            sync_search_layering(parent, window, IsWindowVisible(window).as_bool());
        }
        let button = class_name == "Button";
        if button {
            let class_style = GetClassLongPtrW(window, GCL_STYLE) as usize;
            let stripped = class_style & !(CS_PARENTDC.0 as usize);
            if stripped != class_style {
                SetClassLongPtrW(window, GCL_STYLE, stripped as isize);
            }
        }
        let owner_draw = button && style & 0xf == BS_OWNERDRAW as u32;
        if !SetWindowSubclass(window, Some(control_proc), 1, usize::from(owner_draw)).as_bool() {
            return Err("Could not initialize opaque native control painting".into());
        }
    }
    Ok(())
}

pub fn round_control(_window: HWND) -> Result<(), String> {
    // Owner-drawn buttons and cards already paint exact host-matched anti-aliased rounded corners
    // without allocating per-HWND GDI SetWindowRgn clipping regions.
    Ok(())
}

fn control_color(id: usize) -> u32 {
    if id == 113 {
        FOOTER
    } else if id == SEARCH {
        CARD
    } else if id == CLOCK_HEX_EDIT {
        INK
    } else {
        control_surface(id).0
    }
}

unsafe fn is_static_window(window: HWND) -> bool {
    let mut class = [0u16; 16];
    let count = unsafe { GetClassNameW(window, &mut class) }.max(0) as usize;
    String::from_utf16_lossy(&class[..count]) == "Static"
}

fn sys_color_hex(index: SYS_COLOR_INDEX) -> u32 {
    // SAFETY: GetSysColor reads the active Windows theme palette entry without side effects.
    let c = unsafe { GetSysColor(index) };
    ((c & 0xff) << 16) | (c & 0xff00) | ((c >> 16) & 0xff)
}

unsafe fn utf16_width(dc: HDC, font: HFONT, units: &[u16]) -> i32 {
    if units.is_empty() {
        return 0;
    }
    // SAFETY: temporarily selects the thread-cached control font into the paint DC to measure extents.
    unsafe {
        let old = SelectObject(dc, font);
        let mut size = windows::Win32::Foundation::SIZE::default();
        let ok = GetTextExtentPoint32W(dc, units, &mut size).as_bool();
        SelectObject(dc, old);
        if ok { size.cx } else { 0 }
    }
}

struct StatusLineSpan {
    x0: i32,
    y0: i32,
    line_start: usize,
    line_end: usize,
    sel_rel_start: usize,
    sel_rel_end: usize,
}

unsafe fn collect_status_selection_spans(
    window: HWND,
    area: RECT,
    units: &[u16],
    sel_start: usize,
    sel_end: usize,
) -> Vec<StatusLineSpan> {
    const EM_GETFIRSTVISIBLELINE_MSG: u32 = 0x00CE;
    const EM_GETLINECOUNT_MSG: u32 = 0x00BA;
    const EM_LINEINDEX_MSG: u32 = 0x00BB;
    const EM_LINELENGTH_MSG: u32 = 0x00C1;
    const EM_POSFROMCHAR_MSG: u32 = 0x00D6;
    // SAFETY: synchronous standard EDIT metric messages against an owned HWND on the UI thread.
    unsafe {
        let first_line = SendMessageW(window, EM_GETFIRSTVISIBLELINE_MSG, WPARAM(0), LPARAM(0))
            .0
            .max(0) as usize;
        let line_count = SendMessageW(window, EM_GETLINECOUNT_MSG, WPARAM(0), LPARAM(0))
            .0
            .max(0) as usize;
        let sel0 = sel_start.min(sel_end).min(units.len());
        let sel1 = sel_start.max(sel_end).min(units.len());
        let mut spans = Vec::with_capacity(line_count.saturating_sub(first_line));
        for line_idx in first_line..line_count {
            let line_start_raw =
                SendMessageW(window, EM_LINEINDEX_MSG, WPARAM(line_idx), LPARAM(0)).0;
            if line_start_raw < 0 {
                break;
            }
            let line_start = line_start_raw as usize;
            let line_len = SendMessageW(window, EM_LINELENGTH_MSG, WPARAM(line_start), LPARAM(0))
                .0
                .max(0) as usize;
            let line_end = (line_start + line_len).min(units.len());
            if line_start >= line_end {
                continue;
            }
            let pos = SendMessageW(window, EM_POSFROMCHAR_MSG, WPARAM(line_start), LPARAM(0)).0;
            if pos == -1 {
                continue;
            }
            let x0 = (pos & 0xffff) as i16 as i32;
            let y0 = ((pos >> 16) & 0xffff) as i16 as i32;
            if y0 >= area.bottom {
                break;
            }
            let max_rel = line_end - line_start;
            let sel_rel_start = sel0.saturating_sub(line_start).min(max_rel);
            let sel_rel_end = sel1.saturating_sub(line_start).min(max_rel);
            spans.push(StatusLineSpan {
                x0,
                y0,
                line_start,
                line_end,
                sel_rel_start,
                sel_rel_end,
            });
        }
        spans
    }
}

unsafe fn paint_control_into(window: HWND, dc: HDC, area: RECT) {
    // SAFETY: DefSubclassProc reaches the original native control, not this subclass again.
    unsafe {
        let id = GetDlgCtrlID(window) as usize;
        let parent = GetParent(window).unwrap_or_default();
        if area.right <= area.left
            || area.bottom <= area.top
            || (!parent.0.is_null() && IsIconic(parent).as_bool())
        {
            return;
        }
        let mut class = [0u16; 32];
        let count = GetClassNameW(window, &mut class).max(0) as usize;
        let static_text = String::from_utf16_lossy(&class[..count]) == "Static";
        let checkbox = matches!(
            id,
            107 | 108
                | 121
                | ACRYLIC
                | AUTO_UPDATES
                | CLOCK_ENABLE
                | CLOCK_LOCK
                | CLOCK_BEHIND_ICONS
                | CLOCK_24H
        );
        let status_edit = id == 113;
        let mut status_sel: Option<(usize, usize)> = None;
        if status_edit {
            let (mut sel_start, mut sel_end) = (0u32, 0u32);
            SendMessageW(
                window,
                EM_GETSEL,
                WPARAM((&mut sel_start as *mut u32) as usize),
                LPARAM((&mut sel_end as *mut u32) as isize),
            );
            if sel_start != sel_end {
                status_sel = Some((sel_start as usize, sel_end as usize));
            }
        }
        let color = control_color(id);
        let _ = status_sel;
        if let Some(buffer) = PaintBuffer::new_for_window(dc, area, parent.0 as isize, None) {
            if static_text || checkbox || status_edit {
                let glass = glass_enabled(parent);
                let (surface_color, surface_alpha) = control_surface(id);
                let theme = if glass {
                    cached_window_theme(parent)
                } else {
                    HTHEME(0)
                };
                let dpi = GetDpiForWindow(window).max(96) as i32;
                let s = |n: i32| n * dpi / 96;
                let mut text_area = area;
                let mut toggle_track = RECT::default();
                let mut toggle_state = (false, false, false, false, 0.0f32);
                let alpha_ok = if checkbox {
                    let state = SendMessageW(window, BM_GETSTATE, WPARAM(0), LPARAM(0)).0;
                    let checked = state & 3 == 1;
                    let pressed = state & 4 != 0;
                    let disabled = GetWindowLongW(window, GWL_STYLE) as u32 & WS_DISABLED.0 != 0;
                    let hot = is_hot(window) && !disabled;
                    let t = toggle_progress(id, checked, parent);
                    toggle_state = (checked, pressed, disabled, hot, t);
                    let glass = theme.0 != 0;
                    fill(
                        buffer.dc,
                        area,
                        if hot || pressed { CARD_LIT } else { CARD },
                    );
                    let row_mask = RoundedMask {
                        ellipse: s(8),
                        border: if checked {
                            ACCENT_DARK
                        } else if glass || hot || pressed {
                            HIGHLIGHT
                        } else {
                            LINE
                        },
                        border_width: 1.0,
                        border_alpha: if !glass {
                            255
                        } else if pressed || hot {
                            224
                        } else {
                            176
                        },
                        fill_alpha: if !glass {
                            255
                        } else if pressed {
                            104
                        } else if hot {
                            84
                        } else {
                            44
                        },
                        focus: 0,
                        focus_inset: 0.0,
                        host_color: surface_color,
                        host_alpha: if glass { surface_alpha } else { 255 },
                        top_rim: if hot { CREAM } else { GLASS_RIM },
                        bottom_rim: INK,
                        sheen_strength: if pressed {
                            -0.06
                        } else if hot {
                            0.24
                        } else {
                            0.18
                        },
                    };
                    buffer.apply_rounded_rect_mask(area, &row_mask)
                } else {
                    fill(buffer.dc, area, surface_color);
                    if theme.0 != 0 {
                        buffer.tint_background(area, surface_alpha)
                    } else {
                        true
                    }
                };
                let text_size = s(if id == PAGE { 13 } else { 14 });
                let status_lines = if let Some((sel_start, sel_end)) = status_sel {
                    let units: Vec<u16> = window_text(window).encode_utf16().collect();
                    let spans =
                        collect_status_selection_spans(window, area, &units, sel_start, sel_end);
                    if spans.is_empty() {
                        None
                    } else {
                        let status_font = cached_font(text_size, false);
                        let old = SelectObject(buffer.dc, status_font);
                        let mut tm = TEXTMETRICW::default();
                        let line_h = if GetTextMetricsW(buffer.dc, &mut tm).as_bool() {
                            tm.tmHeight.max(1)
                        } else {
                            s(18).max(1)
                        };
                        SelectObject(buffer.dc, old);
                        let hl_bg = sys_color_hex(COLOR_HIGHLIGHT);
                        let hl_fg = sys_color_hex(COLOR_HIGHLIGHTTEXT);
                        for span in &spans {
                            if span.sel_rel_start >= span.sel_rel_end {
                                continue;
                            }
                            let line_units = &units[span.line_start..span.line_end];
                            let x_start = span.x0
                                + utf16_width(
                                    buffer.dc,
                                    status_font,
                                    &line_units[..span.sel_rel_start],
                                );
                            let x_end = span.x0
                                + utf16_width(
                                    buffer.dc,
                                    status_font,
                                    &line_units[..span.sel_rel_end],
                                );
                            let hl = rect(
                                x_start.max(area.left),
                                span.y0.max(area.top),
                                x_end.min(area.right),
                                (span.y0 + line_h).min(area.bottom),
                            );
                            if hl.right > hl.left && hl.bottom > hl.top {
                                fill(buffer.dc, hl, hl_bg);
                                if theme.0 != 0 {
                                    let _ = GdiFlush();
                                    let _ = BufferedPaintSetAlpha(buffer.handle, Some(&hl), 255);
                                }
                            }
                        }
                        Some((units, spans, line_h, hl_fg, status_font))
                    }
                } else {
                    None
                };
                let _text_guard =
                    TextTargetGuard::push(theme, buffer.handle, buffer.area, theme.0 != 0);
                if checkbox {
                    let track_h = (s(22).max(16) / 2) * 2;
                    let track_w = s(40).max(28);
                    let top = (area.top + area.bottom - track_h) / 2;
                    let right = (area.right - s(10)).max(area.left + track_w + s(8));
                    toggle_track = rect(right - track_w, top, right, top + track_h);
                    text_area.left = (area.left + s(12)).min(toggle_track.left);
                    text_area.right = (toggle_track.left - s(12)).max(text_area.left);
                }
                let (_, pressed, disabled, hot, toggle_t) = toggle_state;
                if let Some((units, spans, line_h, hl_fg, status_font)) = status_lines {
                    for span in &spans {
                        let line_units = &units[span.line_start..span.line_end];
                        let w_sel_start =
                            utf16_width(buffer.dc, status_font, &line_units[..span.sel_rel_start]);
                        let w_sel_end =
                            utf16_width(buffer.dc, status_font, &line_units[..span.sel_rel_end]);
                        let w_end = utf16_width(buffer.dc, status_font, line_units);
                        let segments = [
                            (
                                0,
                                span.sel_rel_start,
                                span.x0,
                                span.x0 + w_sel_start,
                                TEXT_ON_DARK,
                            ),
                            (
                                span.sel_rel_start,
                                span.sel_rel_end,
                                span.x0 + w_sel_start,
                                span.x0 + w_sel_end,
                                hl_fg,
                            ),
                            (
                                span.sel_rel_end,
                                line_units.len(),
                                span.x0 + w_sel_end,
                                span.x0 + w_end,
                                TEXT_ON_DARK,
                            ),
                        ];
                        for (start, end, left, right, seg_color) in segments {
                            if start < end && right > left {
                                let seg_text = String::from_utf16_lossy(&line_units[start..end]);
                                label(
                                    buffer.dc,
                                    &seg_text,
                                    rect(
                                        left,
                                        span.y0,
                                        right.max(left + 1),
                                        (span.y0 + line_h).min(area.bottom),
                                    ),
                                    text_size,
                                    false,
                                    seg_color,
                                    DT_LEFT | DT_TOP | DT_SINGLELINE | DT_NOPREFIX,
                                );
                            }
                        }
                    }
                } else {
                    label(
                        buffer.dc,
                        &window_text(window),
                        text_area,
                        text_size,
                        false,
                        if status_edit {
                            TEXT_ON_DARK
                        } else if checkbox && disabled {
                            DISABLED_TEXT
                        } else if id == 112 || checkbox {
                            TEXT
                        } else {
                            MUTED
                        },
                        if id == PAGE {
                            DT_CENTER | DT_VCENTER | DT_SINGLELINE
                        } else if checkbox {
                            DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS
                        } else if id == 112 {
                            DT_SINGLELINE | DT_END_ELLIPSIS
                        } else if status_edit {
                            DT_WORDBREAK | DT_EDITCONTROL | DT_NOPREFIX
                        } else {
                            DT_WORDBREAK
                        },
                    );
                }
                if checkbox {
                    let _ = buffer.draw_toggle_switch(
                        toggle_track,
                        toggle_t,
                        pressed,
                        hot,
                        disabled,
                        theme.0 != 0,
                    );
                    let state = SendMessageW(window, BM_GETSTATE, WPARAM(0), LPARAM(0)).0;
                    let hide_focus = !parent.0.is_null()
                        && SendMessageW(parent, WM_QUERYUISTATE, WPARAM(0), LPARAM(0)).0
                            & UISF_HIDEFOCUS_FLAG
                            != 0;
                    if state & 8 != 0 && !hide_focus {
                        let focus_r = rect(
                            area.left + 1,
                            area.top + s(2),
                            area.right - 1,
                            area.bottom - s(2),
                        );
                        for edge in [
                            rect(focus_r.left, focus_r.top, focus_r.right, focus_r.top + 1),
                            rect(
                                focus_r.left,
                                focus_r.bottom - 1,
                                focus_r.right,
                                focus_r.bottom,
                            ),
                            rect(focus_r.left, focus_r.top, focus_r.left + 1, focus_r.bottom),
                            rect(
                                focus_r.right - 1,
                                focus_r.top,
                                focus_r.right,
                                focus_r.bottom,
                            ),
                        ] {
                            fill(buffer.dc, edge, ACCENT_SOFT);
                            let _ = GdiFlush();
                            let _ = BufferedPaintSetAlpha(buffer.handle, Some(&edge), 255);
                        }
                    }
                }
                drop(_text_guard);
                if theme.0 != 0 {
                    if alpha_ok && buffer.finish() {
                        return;
                    }
                    disable_backdrop(parent);
                } else if buffer.opaque() && buffer.finish() {
                    return;
                }
            } else {
                fill(buffer.dc, area, color);
                DefSubclassProc(
                    window,
                    WM_PRINTCLIENT,
                    WPARAM(buffer.dc.0 as usize),
                    LPARAM(PRF_CLIENT as isize),
                );
                if buffer.opaque() && buffer.finish() {
                    return;
                }
            }
        }
        if !parent.0.is_null() {
            disable_backdrop(parent);
        }
        fill(dc, area, color);
        if static_text || checkbox {
            let dpi = GetDpiForWindow(window).max(96) as i32;
            label(
                dc,
                &window_text(window),
                area,
                if id == PAGE { 13 } else { 14 } * dpi / 96,
                false,
                if id == 112 || checkbox { TEXT } else { MUTED },
                if id == PAGE {
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE
                } else if checkbox {
                    DT_SINGLELINE | DT_VCENTER
                } else if id == 112 {
                    DT_SINGLELINE | DT_END_ELLIPSIS
                } else {
                    DT_WORDBREAK
                },
            );
            return;
        }
        DefSubclassProc(
            window,
            WM_PRINTCLIENT,
            WPARAM(dc.0 as usize),
            LPARAM(PRF_CLIENT as isize),
        );
    }
}

unsafe extern "system" fn control_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        VK_DOWN, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, VK_TAB, VK_UP,
    };
    const WM_MOUSELEAVE: u32 = 0x02A3;
    const WM_ENABLE: u32 = 0x000A;
    unsafe {
        let owner_draw = data != 0;
        let ctrl_id = GetDlgCtrlID(window) as usize;
        match message {
            WM_SETTEXT | WM_ENABLE
                if !owner_draw && (ctrl_id == 113 || is_static_window(window)) =>
            {
                // Static's default handler paints directly on GetDC during WM_SETTEXT/WM_ENABLE,
                // bypassing PaintBuffer and leaving an opaque box over Acrylic glass.
                // Clear WS_VISIBLE briefly while DefSubclassProc updates state, then repaint via WM_PAINT.
                let style = GetWindowLongW(window, GWL_STYLE) as u32;
                if style & WS_VISIBLE.0 != 0 {
                    SetWindowLongW(window, GWL_STYLE, (style & !WS_VISIBLE.0) as i32);
                    let res = DefSubclassProc(window, message, wparam, lparam);
                    SetWindowLongW(window, GWL_STYLE, style as i32);
                    let parent = GetParent(window).unwrap_or_default();
                    if !parent.0.is_null() && IsWindowVisible(parent).as_bool() {
                        let _ = RedrawWindow(window, None, None, RDW_INVALIDATE | RDW_UPDATENOW);
                    } else {
                        let _ = InvalidateRect(window, None, false);
                    }
                    return res;
                }
                DefSubclassProc(window, message, wparam, lparam)
            }
            WM_PAINT if !owner_draw => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(window, &mut ps);
                let mut area = RECT::default();
                if GetClientRect(window, &mut area).is_ok() {
                    paint_control_into(window, dc, area);
                }
                let _ = EndPaint(window, &ps);
                LRESULT(0)
            }
            WM_PRINTCLIENT if !owner_draw && wparam.0 != 0 => {
                let mut area = RECT::default();
                if GetClientRect(window, &mut area).is_ok() {
                    paint_control_into(window, HDC(wparam.0 as *mut _), area);
                }
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN => {
                if let Ok(parent) = GetParent(window)
                    && !parent.0.is_null()
                {
                    let _ = SendMessageW(
                        parent,
                        WM_CHANGEUISTATE,
                        WPARAM(UIS_SET as usize | ((UISF_HIDEFOCUS as usize) << 16)),
                        LPARAM(0),
                    );
                }
                let res = DefSubclassProc(window, message, wparam, lparam);
                if ctrl_id == 113 {
                    let _ = RedrawWindow(window, None, None, RDW_INVALIDATE | RDW_UPDATENOW);
                }
                res
            }
            WM_LBUTTONUP | WM_SETFOCUS | WM_KILLFOCUS | WM_KEYUP => {
                let res = DefSubclassProc(window, message, wparam, lparam);
                if GetDlgCtrlID(window) as usize == 113 {
                    if message == WM_SETFOCUS {
                        let _ = HideCaret(window);
                    }
                    let _ = RedrawWindow(window, None, None, RDW_INVALIDATE | RDW_UPDATENOW);
                }
                res
            }
            WM_MOUSEMOVE => {
                let ctrl_id = GetDlgCtrlID(window) as usize;
                let interactive = owner_draw
                    || matches!(
                        ctrl_id,
                        107 | 108
                            | 121
                            | ACRYLIC
                            | AUTO_UPDATES
                            | CLOCK_ENABLE
                            | CLOCK_LOCK
                            | CLOCK_BEHIND_ICONS
                            | CLOCK_24H
                    );
                if interactive {
                    let prev_hot = ANIM.with(|a| {
                        let mut state = a.borrow_mut();
                        let prev = state.hot;
                        state.hot = window.0 as isize;
                        prev
                    });
                    if prev_hot != window.0 as isize {
                        let mut tme = TRACKMOUSEEVENT {
                            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: window,
                            dwHoverTime: 0,
                        };
                        let _ = TrackMouseEvent(&mut tme);
                        if prev_hot != 0 {
                            let old_hwnd = HWND(prev_hot as *mut _);
                            if IsWindow(old_hwnd).as_bool() {
                                let _ = InvalidateRect(old_hwnd, None, false);
                            }
                        }
                        let _ = InvalidateRect(window, None, false);
                    }
                }
                let res = DefSubclassProc(window, message, wparam, lparam);
                if wparam.0 & 1 != 0 && ctrl_id == 113 {
                    let _ = RedrawWindow(window, None, None, RDW_INVALIDATE | RDW_UPDATENOW);
                }
                res
            }
            WM_MOUSELEAVE => {
                let cleared = ANIM.with(|a| {
                    let mut state = a.borrow_mut();
                    if state.hot == window.0 as isize {
                        state.hot = 0;
                        true
                    } else {
                        false
                    }
                });
                if cleared {
                    let _ = InvalidateRect(window, None, false);
                }
                DefSubclassProc(window, message, wparam, lparam)
            }
            WM_KEYDOWN => {
                let key = wparam.0 as u16;
                if matches!(
                    key,
                    x if x == VK_TAB.0
                        || x == VK_LEFT.0
                        || x == VK_RIGHT.0
                        || x == VK_UP.0
                        || x == VK_DOWN.0
                        || x == VK_SPACE.0
                        || x == VK_RETURN.0
                ) && let Ok(parent) = GetParent(window)
                    && !parent.0.is_null()
                {
                    let _ = SendMessageW(
                        parent,
                        WM_CHANGEUISTATE,
                        WPARAM(UIS_CLEAR as usize | ((UISF_HIDEFOCUS as usize) << 16)),
                        LPARAM(0),
                    );
                }
                if key == VK_RETURN.0
                    && ctrl_id == CLOCK_HEX_EDIT
                    && let Ok(parent) = GetParent(window)
                    && !parent.0.is_null()
                {
                    let _ = SetFocus(parent);
                    return LRESULT(0);
                }
                let res = DefSubclassProc(window, message, wparam, lparam);
                if ctrl_id == 113 {
                    let _ = RedrawWindow(window, None, None, RDW_INVALIDATE | RDW_UPDATENOW);
                }
                res
            }
            WM_NCDESTROY => {
                ANIM.with(|a| {
                    let mut state = a.borrow_mut();
                    if state.hot == window.0 as isize {
                        state.hot = 0;
                    }
                });
                let _ = RemoveWindowSubclass(window, Some(control_proc), id);
                DefSubclassProc(window, message, wparam, lparam)
            }
            _ => DefSubclassProc(window, message, wparam, lparam),
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn paint_dropdown_into(
    target: HDC,
    area: RECT,
    items: &[&str],
    checked: &[bool],
    separator_before: &[bool],
    has_check_gutter: bool,
    highlight_checked: bool,
    hover_index: Option<usize>,
    item_h: i32,
    scroll_top: usize,
    reveal_t: f32,
    dpi: i32,
    glass: bool,
) -> bool {
    if area.right <= area.left || area.bottom <= area.top {
        return false;
    }
    let s = |n: i32| n * dpi.max(96) / 96;
    unsafe {
        let Some(buffer) = PaintBuffer::new(target, area) else {
            return false;
        };
        let theme = if glass {
            cached_window_theme(HWND::default())
        } else {
            HTHEME(0)
        };
        let _text_guard = TextTargetGuard::push(theme, buffer.handle, buffer.area, glass);
        let ok = (|| -> bool {
            fill(buffer.dc, area, CARD);
            let outer_mask = RoundedMask {
                ellipse: s(12),
                border: LINE,
                border_width: 1.0,
                border_alpha: if glass { BORDER_ALPHA } else { 255 },
                fill_alpha: if glass { DROPDOWN_ALPHA } else { 255 },
                focus: 0,
                focus_inset: 0.0,
                host_color: INK,
                host_alpha: if glass { 0 } else { 255 },
                top_rim: GLASS_RIM,
                bottom_rim: INK,
                sheen_strength: 0.03,
            };
            if !buffer.apply_rounded_rect_mask(area, &outer_mask) {
                return false;
            }
            let pad_y = s(6);
            let pad_x = s(6);
            let gutter = if has_check_gutter { s(26) } else { s(12) };
            let slide_y = ((1.0 - ease_out_cubic(reveal_t)) * (-s(6) as f32)).round() as i32;
            let clip = CreateRectRgn(
                area.left + 1,
                area.top + pad_y,
                area.right - 1,
                (area.bottom - pad_y).max(area.top + pad_y + 1),
            );
            let saved = SaveDC(buffer.dc);
            if !clip.0.is_null() {
                let _ = ExtSelectClipRgn(buffer.dc, clip, RGN_AND);
                let _ = DeleteObject(clip);
            }
            let host_alpha = if glass { DROPDOWN_ALPHA } else { 255 };
            for (idx, text) in items.iter().enumerate().skip(scroll_top) {
                let top = area.top + pad_y + (idx - scroll_top) as i32 * item_h + slide_y;
                if top >= area.bottom - pad_y {
                    break;
                }
                let raw_row = rect(area.left + pad_x, top, area.right - pad_x, top + item_h);
                if raw_row.right <= raw_row.left || raw_row.bottom <= raw_row.top {
                    continue;
                }
                let has_sep =
                    idx > scroll_top && separator_before.get(idx).copied().unwrap_or(false);
                if has_sep {
                    let sep = rect(
                        area.left + s(10),
                        raw_row.top,
                        area.right - s(10),
                        raw_row.top + s(1).max(1),
                    );
                    fill(buffer.dc, sep, if glass { GLASS_RIM } else { LINE });
                    if glass {
                        let _ = buffer.tint_background(sep, DIVIDER_ALPHA);
                    }
                }
                let row = if has_sep {
                    rect(
                        raw_row.left,
                        raw_row.top + s(2),
                        raw_row.right,
                        raw_row.bottom,
                    )
                } else {
                    raw_row
                };
                if row.bottom <= row.top {
                    continue;
                }
                let item_checked = checked.get(idx).copied().unwrap_or(false);
                if Some(idx) == hover_index {
                    fill(buffer.dc, row, CARD_LIT);
                    let _ = buffer.clear_alpha(row);
                    let hover_mask = RoundedMask {
                        ellipse: s(8),
                        border: HIGHLIGHT,
                        border_width: 1.0,
                        border_alpha: if glass { 192 } else { 255 },
                        fill_alpha: if glass { 172 } else { 255 },
                        focus: 0,
                        focus_inset: 0.0,
                        host_color: CARD,
                        host_alpha,
                        top_rim: CREAM,
                        bottom_rim: INK,
                        sheen_strength: 0.06,
                    };
                    let _ = buffer.apply_rounded_rect_mask(row, &hover_mask);
                } else if highlight_checked && item_checked {
                    fill(buffer.dc, row, ACTIVE_SURFACE);
                    let _ = buffer.clear_alpha(row);
                    let active_mask = RoundedMask {
                        ellipse: s(8),
                        border: ACCENT_DARK,
                        border_width: 1.0,
                        border_alpha: if glass { 116 } else { 200 },
                        fill_alpha: if glass { 88 } else { 255 },
                        focus: 0,
                        focus_inset: 0.0,
                        host_color: CARD,
                        host_alpha,
                        top_rim: ACCENT_SOFT,
                        bottom_rim: INK,
                        sheen_strength: 0.02,
                    };
                    let _ = buffer.apply_rounded_rect_mask(row, &active_mask);
                }
                if item_checked {
                    let cy = (row.top + row.bottom) / 2;
                    let cx = row.left + gutter / 2;
                    let u = (gutter / 6).max(3);
                    let stroke = (gutter / 13).max(2);
                    let pen = CreatePen(PS_SOLID, stroke, rgb(ACCENT));
                    let old_pen = SelectObject(buffer.dc, pen);
                    let _ = MoveToEx(buffer.dc, cx - u, cy, None);
                    let _ = LineTo(buffer.dc, cx - u / 4, cy + u * 3 / 4);
                    let _ = LineTo(buffer.dc, cx + u * 5 / 4, cy - u * 3 / 4);
                    SelectObject(buffer.dc, old_pen);
                    let _ = DeleteObject(pen);
                    let check_box = rect(cx - u - 2, cy - u - 2, cx + u * 2, cy + u * 2);
                    let _ = buffer.tint_background(check_box, 255);
                }
                let text_r = rect(row.left + gutter, row.top, row.right - s(10), row.bottom);
                label(
                    buffer.dc,
                    text,
                    text_r,
                    s(14),
                    highlight_checked && item_checked,
                    TEXT,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
                );
            }
            let _ = RestoreDC(buffer.dc, saved);
            true
        })();
        drop(_text_guard);
        ok && buffer.finish()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdatePopupHit {
    Close,
    Update,
    WhatsNew,
    Disable,
}

#[derive(Clone, Copy, Debug)]
pub struct UpdatePopupLayout {
    pub width: i32,
    pub height: i32,
    pub close: RECT,
    pub update_btn: RECT,
    pub whats_new_btn: RECT,
    pub disable_link: RECT,
    pub footer_visible: bool,
}

impl UpdatePopupLayout {
    pub fn measure_with_footer(dpi: i32, downloading: bool, footer_visible: bool) -> Self {
        let s = |n: i32| n * dpi.max(96) / 96;
        let width = s(368);
        let height = if footer_visible { s(154) } else { s(126) };
        let update_w = if downloading { s(134) } else { s(88) };
        let btn_top = s(76);
        let btn_h = s(32);
        let update_btn = rect(s(46), btn_top, s(46) + update_w, btn_top + btn_h);
        let whats_new_btn = rect(
            update_btn.right + s(10),
            btn_top,
            update_btn.right + s(10) + s(116),
            btn_top + btn_h,
        );
        Self {
            width,
            height,
            close: rect(width - s(40), s(14), width - s(12), s(42)),
            update_btn,
            whats_new_btn,
            disable_link: if footer_visible {
                rect(s(46), s(118), s(212), s(142))
            } else {
                rect(0, 0, 0, 0)
            },
            footer_visible,
        }
    }

    pub fn hit_test(&self, x: i32, y: i32) -> Option<UpdatePopupHit> {
        let contains = |r: RECT| x >= r.left && x < r.right && y >= r.top && y < r.bottom;
        if contains(self.close) {
            Some(UpdatePopupHit::Close)
        } else if contains(self.update_btn) {
            Some(UpdatePopupHit::Update)
        } else if contains(self.whats_new_btn) {
            Some(UpdatePopupHit::WhatsNew)
        } else if self.footer_visible && contains(self.disable_link) {
            Some(UpdatePopupHit::Disable)
        } else {
            None
        }
    }
}

pub(crate) struct UpdatePopupPaint<'a> {
    pub layout: &'a UpdatePopupLayout,
    pub title: &'a str,
    pub subtitle: &'a str,
    pub update_label: &'a str,
    pub secondary_label: &'a str,
    pub secondary_external: bool,
    pub footer_label: Option<&'a str>,
    pub downloading: bool,
    pub hover: Option<UpdatePopupHit>,
    pub pressed: Option<UpdatePopupHit>,
    pub focused: Option<UpdatePopupHit>,
    pub dpi: i32,
    pub glass: bool,
}

pub(crate) unsafe fn paint_update_popup_into(
    target: HDC,
    area: RECT,
    paint: &UpdatePopupPaint<'_>,
) -> bool {
    let layout = paint.layout;
    let title = paint.title;
    let subtitle = paint.subtitle;
    let update_label = paint.update_label;
    let secondary_label = paint.secondary_label;
    let secondary_external = paint.secondary_external;
    let footer_label = paint.footer_label;
    let downloading = paint.downloading;
    let hover = paint.hover;
    let pressed = paint.pressed;
    let focused = paint.focused;
    let dpi = paint.dpi;
    let hc = high_contrast_colors();
    let glass = paint.glass && hc.is_none();
    if area.right <= area.left || area.bottom <= area.top {
        return false;
    }
    let s = |n: i32| n * dpi.max(96) / 96;
    let card_bg = hc.map_or(CARD, |c| c.window);
    let line_col = hc.map_or(LINE, |c| c.border);
    let text_col = hc.map_or(TEXT, |c| c.window_text);
    let muted_col = hc.map_or(MUTED, |c| c.window_text);
    let focus_ring_light = hc.map_or(CREAM, |c| c.window_text);
    let focus_ring_accent = hc.map_or(INK, |c| c.highlight_text);
    // SAFETY: target HDC owns area for the synchronous buffered paint session.
    unsafe {
        let Some(buffer) = PaintBuffer::new(target, area) else {
            return false;
        };
        let theme = if glass {
            cached_window_theme(HWND::default())
        } else {
            HTHEME(0)
        };
        let _text_guard = TextTargetGuard::push(theme, buffer.handle, buffer.area, glass);
        let ok = (|| -> bool {
            let card_alpha = if glass { DROPDOWN_ALPHA } else { 255 };
            fill(buffer.dc, area, card_bg);
            let outer_mask = RoundedMask {
                ellipse: s(12),
                border: line_col,
                border_width: 1.0,
                border_alpha: if glass { BORDER_ALPHA } else { 255 },
                fill_alpha: card_alpha,
                focus: 0,
                focus_inset: 0.0,
                host_color: INK,
                host_alpha: if glass { 0 } else { 255 },
                top_rim: if hc.is_some() { line_col } else { GLASS_RIM },
                bottom_rim: if hc.is_some() { line_col } else { INK },
                sheen_strength: if hc.is_some() { 0.0 } else { 0.03 },
            };
            if !buffer.apply_rounded_rect_mask(area, &outer_mask) {
                return false;
            }

            // Refresh icon on top-left (two opposed semicircular arcs + arrow tips).
            let cx = s(27);
            let cy = s(28);
            let rad = s(7).max(5);
            let stroke = (s(2) / 2).max(1);
            let old_pen = SelectObject(buffer.dc, cached_pen(stroke, text_col));
            let _ = Arc(
                buffer.dc,
                cx - rad,
                cy - rad,
                cx + rad + 1,
                cy + rad + 1,
                cx + rad,
                cy - rad / 2,
                cx - rad,
                cy,
            );
            let _ = MoveToEx(buffer.dc, cx + rad, cy - rad / 2 - s(3), None);
            let _ = LineTo(buffer.dc, cx + rad, cy - rad / 2 + s(1));
            let _ = LineTo(buffer.dc, cx + rad - s(4), cy - rad / 2 + s(1));
            let _ = Arc(
                buffer.dc,
                cx - rad,
                cy - rad,
                cx + rad + 1,
                cy + rad + 1,
                cx - rad,
                cy + rad / 2,
                cx + rad,
                cy,
            );
            let _ = MoveToEx(buffer.dc, cx - rad, cy + rad / 2 + s(3), None);
            let _ = LineTo(buffer.dc, cx - rad, cy + rad / 2 - s(1));
            let _ = LineTo(buffer.dc, cx - rad + s(4), cy + rad / 2 - s(1));
            SelectObject(buffer.dc, old_pen);
            let _ = buffer.tint_background(
                rect(
                    cx - rad - s(3),
                    cy - rad - s(3),
                    cx + rad + s(4),
                    cy + rad + s(4),
                ),
                255,
            );

            // Close (x) button top-right.
            let c_focus = focused == Some(UpdatePopupHit::Close);
            if hover == Some(UpdatePopupHit::Close)
                || pressed == Some(UpdatePopupHit::Close)
                || c_focus
            {
                let cr = layout.close;
                fill(buffer.dc, cr, hc.map_or(CARD_LIT, |c| c.highlight));
                let _ = buffer.clear_alpha(cr);
                let _ = buffer.apply_rounded_rect_mask(
                    cr,
                    &RoundedMask {
                        ellipse: s(8),
                        border: hc.map_or(HIGHLIGHT, |c| c.border),
                        border_width: 1.0,
                        border_alpha: if glass { 196 } else { 255 },
                        fill_alpha: if hc.is_some() {
                            255
                        } else if pressed == Some(UpdatePopupHit::Close) {
                            200
                        } else if hover == Some(UpdatePopupHit::Close) {
                            164
                        } else {
                            96
                        },
                        focus: if c_focus { focus_ring_light } else { 0 },
                        focus_inset: s(2).max(2) as f32,
                        host_color: card_bg,
                        host_alpha: card_alpha,
                        top_rim: if hc.is_some() { 0 } else { CREAM },
                        bottom_rim: if hc.is_some() { 0 } else { INK },
                        sheen_strength: if hc.is_some() { 0.0 } else { 0.04 },
                    },
                );
            }
            let ccx = (layout.close.left + layout.close.right) / 2;
            let ccy = (layout.close.top + layout.close.bottom) / 2;
            let x_r = s(4).max(3);
            let x_color = if let Some(hc) = hc {
                if hover == Some(UpdatePopupHit::Close) || c_focus {
                    hc.highlight_text
                } else {
                    hc.window_text
                }
            } else if hover == Some(UpdatePopupHit::Close) || c_focus {
                TEXT
            } else {
                MUTED
            };
            let old_x = SelectObject(buffer.dc, cached_pen(stroke, x_color));
            let _ = MoveToEx(buffer.dc, ccx - x_r, ccy - x_r, None);
            let _ = LineTo(buffer.dc, ccx + x_r + 1, ccy + x_r + 1);
            let _ = MoveToEx(buffer.dc, ccx + x_r, ccy - x_r, None);
            let _ = LineTo(buffer.dc, ccx - x_r - 1, ccy + x_r + 1);
            SelectObject(buffer.dc, old_x);
            let _ = buffer.tint_background(layout.close, 255);

            // Title & subtitle.
            label(
                buffer.dc,
                title,
                rect(s(46), s(16), layout.close.left - s(8), s(40)),
                s(15),
                true,
                text_col,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
            );
            label(
                buffer.dc,
                subtitle,
                rect(s(46), s(42), layout.width - s(16), s(66)),
                s(13),
                false,
                muted_col,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
            );

            // Primary pill button ("Update" / "Downloading...").
            let u_hot = hover == Some(UpdatePopupHit::Update) && !downloading;
            let u_down = pressed == Some(UpdatePopupHit::Update) && !downloading;
            let u_focus = focused == Some(UpdatePopupHit::Update) && !downloading;
            let u_fill = if let Some(hc) = hc {
                if downloading {
                    hc.btn_face
                } else {
                    hc.highlight
                }
            } else if downloading {
                DISABLED_FILL
            } else if u_down {
                ACCENT_DARK
            } else if u_hot {
                ACCENT_HOVER
            } else {
                ACCENT
            };
            fill(buffer.dc, layout.update_btn, u_fill);
            let _ = buffer.clear_alpha(layout.update_btn);
            let _ = buffer.apply_rounded_rect_mask(
                layout.update_btn,
                &RoundedMask {
                    ellipse: s(32),
                    border: if let Some(hc) = hc {
                        hc.border
                    } else if downloading {
                        DISABLED_BORDER
                    } else {
                        ACCENT_DARK
                    },
                    border_width: 1.0,
                    border_alpha: 255,
                    fill_alpha: if downloading && hc.is_none() {
                        220
                    } else {
                        255
                    },
                    focus: if u_focus {
                        if u_down {
                            focus_ring_light
                        } else {
                            focus_ring_accent
                        }
                    } else {
                        0
                    },
                    focus_inset: s(3).max(2) as f32,
                    host_color: card_bg,
                    host_alpha: card_alpha,
                    top_rim: if downloading || hc.is_some() {
                        0
                    } else {
                        ACCENT_SOFT
                    },
                    bottom_rim: if hc.is_some() { 0 } else { INK },
                    sheen_strength: if downloading || hc.is_some() {
                        0.0
                    } else {
                        0.06
                    },
                },
            );
            let u_text_col = if let Some(hc) = hc {
                if downloading {
                    hc.gray_text
                } else {
                    hc.highlight_text
                }
            } else if downloading {
                MUTED
            } else if u_down {
                // ACCENT_DARK (#ad451b) requires CREAM (4.98:1) for WCAG AA normal text.
                TEXT_ON_DARK
            } else {
                TEXT_ON_ACCENT
            };
            label(
                buffer.dc,
                update_label,
                layout.update_btn,
                s(13),
                true,
                u_text_col,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );

            // Secondary outlined pill ("What's new" + external link glyph).
            let w_hot = hover == Some(UpdatePopupHit::WhatsNew);
            let w_down = pressed == Some(UpdatePopupHit::WhatsNew);
            let w_focus = focused == Some(UpdatePopupHit::WhatsNew);
            let w_fill = if let Some(hc) = hc {
                if w_down || w_hot {
                    hc.highlight
                } else {
                    hc.btn_face
                }
            } else if w_down || w_hot {
                CARD_LIT
            } else {
                CARD
            };
            fill(buffer.dc, layout.whats_new_btn, w_fill);
            let _ = buffer.clear_alpha(layout.whats_new_btn);
            let _ = buffer.apply_rounded_rect_mask(
                layout.whats_new_btn,
                &RoundedMask {
                    ellipse: s(32),
                    border: if let Some(hc) = hc {
                        hc.border
                    } else if w_hot || w_focus {
                        HIGHLIGHT
                    } else {
                        LINE
                    },
                    border_width: 1.0,
                    border_alpha: if glass { BORDER_ALPHA } else { 255 },
                    fill_alpha: if hc.is_some() {
                        255
                    } else if w_down {
                        220
                    } else if w_hot {
                        if glass { 188 } else { 255 }
                    } else if glass {
                        120
                    } else {
                        255
                    },
                    focus: if w_focus { focus_ring_light } else { 0 },
                    focus_inset: s(3).max(2) as f32,
                    host_color: card_bg,
                    host_alpha: card_alpha,
                    top_rim: if hc.is_some() { 0 } else { GLASS_RIM },
                    bottom_rim: if hc.is_some() { 0 } else { INK },
                    sheen_strength: if hc.is_some() { 0.0 } else { 0.03 },
                },
            );
            let wn_text = if secondary_external {
                rect(
                    layout.whats_new_btn.left + s(12),
                    layout.whats_new_btn.top,
                    layout.whats_new_btn.right - s(26),
                    layout.whats_new_btn.bottom,
                )
            } else {
                layout.whats_new_btn
            };
            let w_text_col = if let Some(hc) = hc {
                if w_down || w_hot {
                    hc.highlight_text
                } else {
                    hc.btn_text
                }
            } else {
                TEXT
            };
            label(
                buffer.dc,
                secondary_label,
                wn_text,
                s(13),
                true,
                w_text_col,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
            if secondary_external {
                // External-link square + diagonal arrow icon.
                let ix = layout.whats_new_btn.right - s(22);
                let iy = (layout.whats_new_btn.top + layout.whats_new_btn.bottom) / 2 - s(5);
                let box_sz = s(10).max(8);
                let old_ext = SelectObject(
                    buffer.dc,
                    cached_pen(stroke, if hc.is_some() { w_text_col } else { MUTED }),
                );
                let _ = MoveToEx(buffer.dc, ix + box_sz / 2, iy, None);
                let _ = LineTo(buffer.dc, ix, iy);
                let _ = LineTo(buffer.dc, ix, iy + box_sz);
                let _ = LineTo(buffer.dc, ix + box_sz, iy + box_sz);
                let _ = LineTo(buffer.dc, ix + box_sz, iy + box_sz / 2);
                let _ = MoveToEx(buffer.dc, ix + box_sz / 2, iy + box_sz / 2, None);
                let _ = LineTo(buffer.dc, ix + box_sz + s(1), iy - s(1));
                let _ = MoveToEx(buffer.dc, ix + box_sz - s(3), iy - s(1), None);
                let _ = LineTo(buffer.dc, ix + box_sz + s(1), iy - s(1));
                let _ = LineTo(buffer.dc, ix + box_sz + s(1), iy + s(3));
                SelectObject(buffer.dc, old_ext);
                let _ = buffer.tint_background(
                    rect(ix - 2, iy - 3, ix + box_sz + s(4), iy + box_sz + 3),
                    255,
                );
            }

            if let Some(footer_text) = footer_label.filter(|_| layout.footer_visible) {
                let d_hot = hover == Some(UpdatePopupHit::Disable);
                let d_focus = focused == Some(UpdatePopupHit::Disable);
                label(
                    buffer.dc,
                    footer_text,
                    layout.disable_link,
                    s(12),
                    false,
                    if d_hot || d_focus {
                        text_col
                    } else {
                        muted_col
                    },
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                );
                if d_focus {
                    let old_p = SelectObject(buffer.dc, cached_pen(1, focus_ring_light));
                    let old_b = SelectObject(buffer.dc, GetStockObject(NULL_BRUSH));
                    let _ = RoundRect(
                        buffer.dc,
                        layout.disable_link.left - s(3),
                        layout.disable_link.top,
                        layout.disable_link.right + s(3),
                        layout.disable_link.bottom,
                        s(4),
                        s(4),
                    );
                    SelectObject(buffer.dc, old_b);
                    SelectObject(buffer.dc, old_p);
                    let _ = buffer.tint_background(
                        rect(
                            layout.disable_link.left - s(4),
                            layout.disable_link.top - 1,
                            layout.disable_link.right + s(4),
                            layout.disable_link.bottom + 1,
                        ),
                        255,
                    );
                }
            }
            theme.0 != 0 || buffer.opaque()
        })();
        drop(_text_guard);
        ok && buffer.finish()
    }
}

pub const CLOCK_SWATCHES: [u32; 4] = [0x00FF_FFFF, CREAM, ORANGE, INK];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClockUiState {
    pub size_pct: u32,
    pub opacity_pct: u32,
    pub hue: f32,
    pub sat: f32,
    pub val: f32,
    pub color: u32,
}

impl Default for ClockUiState {
    fn default() -> Self {
        Self {
            size_pct: 100,
            opacity_pct: 100,
            hue: 0.0,
            sat: 0.0,
            val: 1.0,
            color: 0x00FF_FFFF,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockDragTarget {
    SizeSlider,
    OpacitySlider,
    ColorWheel,
    BrightnessBar,
    Swatch(usize),
}

const CLOCK_FOCUS_ORDER: [ClockDragTarget; 8] = [
    ClockDragTarget::SizeSlider,
    ClockDragTarget::OpacitySlider,
    ClockDragTarget::Swatch(0),
    ClockDragTarget::Swatch(1),
    ClockDragTarget::Swatch(2),
    ClockDragTarget::Swatch(3),
    ClockDragTarget::ColorWheel,
    ClockDragTarget::BrightnessBar,
];

thread_local! {
    static CLOCK_UI: Cell<ClockUiState> = Cell::new(ClockUiState::default());
    static CLOCK_FOCUS: Cell<Option<ClockDragTarget>> = const { Cell::new(None) };
}

pub fn clock_focus() -> Option<ClockDragTarget> {
    CLOCK_FOCUS.with(Cell::get)
}

fn redraw_clock_panel(window: HWND) {
    if window.0.is_null() {
        return;
    }
    let mut client = RECT::default();
    if unsafe { GetClientRect(window, &mut client) }.is_err() {
        return;
    }
    let dpi = unsafe { GetDpiForWindow(window) }.max(96) as i32;
    let layout = Layout::new(client.right * 96 / dpi, client.bottom * 96 / dpi);
    let s = |n: i32| n * dpi / 96;
    let p = layout.settings_resources_panel;
    let rep = rect(s(p.left), s(p.top), s(p.right), s(p.bottom));
    // SAFETY: invalidates only the owned Clock appearance panel on UI thread.
    unsafe {
        let _ = RedrawWindow(
            window,
            Some(&rep),
            None,
            RDW_INVALIDATE | RDW_NOERASE | RDW_UPDATENOW,
        );
    }
}

pub fn set_clock_focus(window: HWND, target: Option<ClockDragTarget>) {
    let changed = CLOCK_FOCUS.with(|slot| slot.replace(target) != target);
    if changed {
        redraw_clock_panel(window);
    }
}

/// Steps keyboard focus across custom-painted Clock appearance controls.
/// Returns `true` if focus stayed inside the custom clock controls, or `false` when leaving to native controls.
pub fn step_clock_focus(window: HWND, reverse: bool) -> bool {
    let current = CLOCK_FOCUS.with(Cell::get);
    let next = match current {
        None => Some(if reverse {
            CLOCK_FOCUS_ORDER[CLOCK_FOCUS_ORDER.len() - 1]
        } else {
            CLOCK_FOCUS_ORDER[0]
        }),
        Some(target) => {
            let idx = CLOCK_FOCUS_ORDER
                .iter()
                .position(|&t| t == target)
                .unwrap_or(0);
            if reverse {
                idx.checked_sub(1).map(|i| CLOCK_FOCUS_ORDER[i])
            } else {
                CLOCK_FOCUS_ORDER.get(idx + 1).copied()
            }
        }
    };
    CLOCK_FOCUS.with(|slot| slot.set(next));
    redraw_clock_panel(window);
    next.is_some()
}

pub fn adjust_clock_focused(window: HWND, vk: u16, shift: bool) -> Option<ClockUiState> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        VK_DOWN, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, VK_UP,
    };
    let target = CLOCK_FOCUS.with(Cell::get)?;
    let step_mult = if shift { 2 } else { 1 };
    let updated = CLOCK_UI.with(|slot| {
        let mut st = slot.get();
        let mut changed = false;
        match target {
            ClockDragTarget::SizeSlider => {
                let delta = match vk {
                    x if x == VK_LEFT.0 || x == VK_DOWN.0 => -5 * step_mult,
                    x if x == VK_RIGHT.0 || x == VK_UP.0 => 5 * step_mult,
                    _ => 0,
                };
                if delta != 0 {
                    let next = (st.size_pct as i32 + delta).clamp(50, 200) as u32;
                    if next != st.size_pct {
                        st.size_pct = next;
                        changed = true;
                    }
                }
            }
            ClockDragTarget::OpacitySlider => {
                let delta = match vk {
                    x if x == VK_LEFT.0 || x == VK_DOWN.0 => -5 * step_mult,
                    x if x == VK_RIGHT.0 || x == VK_UP.0 => 5 * step_mult,
                    _ => 0,
                };
                if delta != 0 {
                    let next = (st.opacity_pct as i32 + delta).clamp(20, 100) as u32;
                    if next != st.opacity_pct {
                        st.opacity_pct = next;
                        changed = true;
                    }
                }
            }
            ClockDragTarget::Swatch(idx) => {
                if vk == VK_RETURN.0 || vk == VK_SPACE.0 {
                    if let Some(&col) = CLOCK_SWATCHES.get(idx) {
                        let (h, s, v) = rgb_to_hsv(col);
                        st.hue = h;
                        st.sat = s;
                        st.val = v;
                        st.color = col;
                        changed = true;
                    }
                } else if vk == VK_LEFT.0 || vk == VK_RIGHT.0 {
                    let next_idx = if vk == VK_LEFT.0 {
                        (idx + CLOCK_SWATCHES.len() - 1) % CLOCK_SWATCHES.len()
                    } else {
                        (idx + 1) % CLOCK_SWATCHES.len()
                    };
                    CLOCK_FOCUS.with(|f| f.set(Some(ClockDragTarget::Swatch(next_idx))));
                    if let Some(&col) = CLOCK_SWATCHES.get(next_idx) {
                        let (h, s, v) = rgb_to_hsv(col);
                        st.hue = h;
                        st.sat = s;
                        st.val = v;
                        st.color = col;
                        changed = true;
                    }
                }
            }
            ClockDragTarget::ColorWheel => {
                let hue_step = (1.0 / 24.0) * step_mult as f32;
                let sat_step = 0.08 * step_mult as f32;
                match vk {
                    x if x == VK_LEFT.0 => {
                        st.hue = (st.hue - hue_step).rem_euclid(1.0);
                        st.sat = st.sat.max(0.25);
                        st.val = st.val.max(0.5);
                        st.color = hsv_to_rgb(st.hue, st.sat, st.val);
                        changed = true;
                    }
                    x if x == VK_RIGHT.0 => {
                        st.hue = (st.hue + hue_step).rem_euclid(1.0);
                        st.sat = st.sat.max(0.25);
                        st.val = st.val.max(0.5);
                        st.color = hsv_to_rgb(st.hue, st.sat, st.val);
                        changed = true;
                    }
                    x if x == VK_UP.0 => {
                        st.sat = (st.sat + sat_step).clamp(0.0, 1.0);
                        st.val = st.val.max(0.5);
                        st.color = hsv_to_rgb(st.hue, st.sat, st.val);
                        changed = true;
                    }
                    x if x == VK_DOWN.0 => {
                        st.sat = (st.sat - sat_step).clamp(0.0, 1.0);
                        st.color = hsv_to_rgb(st.hue, st.sat, st.val);
                        changed = true;
                    }
                    _ => {}
                }
            }
            ClockDragTarget::BrightnessBar => {
                let delta = match vk {
                    x if x == VK_LEFT.0 || x == VK_DOWN.0 => -0.05 * step_mult as f32,
                    x if x == VK_RIGHT.0 || x == VK_UP.0 => 0.05 * step_mult as f32,
                    _ => 0.0,
                };
                if delta != 0.0 {
                    st.val = (st.val + delta).clamp(0.0, 1.0);
                    st.color = hsv_to_rgb(st.hue, st.sat, st.val);
                    changed = true;
                }
            }
        }
        if changed {
            slot.set(st);
            Some(st)
        } else {
            None
        }
    });
    if updated.is_some() {
        redraw_clock_panel(window);
    }
    updated
}

pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> u32 {
    let h = h.rem_euclid(1.0) * 6.0;
    let s = s.clamp(0.0, 1.0);
    let v = v.clamp(0.0, 1.0);
    let i = h.floor() as i32;
    let f = h - i as f32;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    let (r, g, b) = match i.rem_euclid(6) {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    let to_u8 = |c: f32| (c * 255.0).round().clamp(0.0, 255.0) as u32;
    (to_u8(r) << 16) | (to_u8(g) << 8) | to_u8(b)
}

pub fn rgb_to_hsv(color: u32) -> (f32, f32, f32) {
    let r = ((color >> 16) & 255) as f32 / 255.0;
    let g = ((color >> 8) & 255) as f32 / 255.0;
    let b = (color & 255) as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let v = max;
    let s = if max > 0.0 { delta / max } else { 0.0 };
    let h = if delta <= f32::EPSILON {
        0.0
    } else if (max - r).abs() <= f32::EPSILON {
        ((g - b) / delta).rem_euclid(6.0) / 6.0
    } else if (max - g).abs() <= f32::EPSILON {
        (((b - r) / delta) + 2.0) / 6.0
    } else {
        (((r - g) / delta) + 4.0) / 6.0
    };
    (h, s, v)
}

pub fn clock_ui_state() -> ClockUiState {
    CLOCK_UI.with(Cell::get)
}

pub fn sync_clock_ui(size_pct: u32, opacity_pct: u32, color: u32) {
    let color = color & 0x00FF_FFFF;
    let (hue, sat, val) = rgb_to_hsv(color);
    CLOCK_UI.with(|slot| {
        let prev = slot.get();
        // Preserve hue/sat when user drags brightness to black so wheel thumb stays put.
        let (hue, sat) = if val <= 0.001 && prev.color == color {
            (prev.hue, prev.sat)
        } else {
            (hue, sat)
        };
        slot.set(ClockUiState {
            size_pct: size_pct.clamp(50, 200),
            opacity_pct: opacity_pct.clamp(20, 100),
            hue,
            sat,
            val,
            color,
        });
    });
}

struct ClockAppearanceGeom {
    size_track: RECT,
    size_hit: RECT,
    size_label: RECT,
    size_value: RECT,
    opacity_track: RECT,
    opacity_hit: RECT,
    opacity_label: RECT,
    opacity_value: RECT,
    divider: RECT,
    colour_title: RECT,
    colour_hint: RECT,
    swatches: [RECT; 4],
    hex_pill: RECT,
    wheel_cx: i32,
    wheel_cy: i32,
    wheel_r: i32,
    val_bar: RECT,
    val_hit: RECT,
}

fn clock_appearance_geom(layout: &Layout, dpi: i32) -> ClockAppearanceGeom {
    let s = |n: i32| n * dpi.max(96) / 96;
    let rx = s(layout.resources_title.left);
    let rw = s(layout.resources_title.right - layout.resources_title.left);
    let track_l = rx + s(76);
    let track_r = (rx + rw - s(54)).max(track_l + s(40));
    let sz_cy = s(240);
    let op_cy = s(282);
    let track_h = s(4).max(4);
    let panel_b = s(layout.settings_resources_panel.bottom);
    let avail_h = (panel_b - s(320)).max(s(170));
    let wheel_r = ((avail_h - s(48)) / 2).clamp(s(44), s(62));
    let wheel_cx = (rx + rw - wheel_r - s(16)).max(rx + s(190));
    let wheel_cy = s(326) + wheel_r;
    let val_top = wheel_cy + wheel_r + s(14);
    let bar_w = (wheel_r * 2 + s(16)).min(rw / 2);
    let val_left = wheel_cx - bar_w / 2;
    let mut swatches = [RECT::default(); 4];
    for (i, slot) in swatches.iter_mut().enumerate() {
        let sx = rx + i as i32 * s(32);
        *slot = rect(sx, s(420), sx + s(24), s(444));
    }
    ClockAppearanceGeom {
        size_track: rect(track_l, sz_cy - track_h / 2, track_r, sz_cy + track_h / 2),
        size_hit: rect(track_l - s(8), sz_cy - s(14), track_r + s(8), sz_cy + s(14)),
        size_label: rect(rx, sz_cy - s(12), track_l - s(8), sz_cy + s(12)),
        size_value: rect(track_r + s(8), sz_cy - s(12), rx + rw, sz_cy + s(12)),
        opacity_track: rect(track_l, op_cy - track_h / 2, track_r, op_cy + track_h / 2),
        opacity_hit: rect(track_l - s(8), op_cy - s(14), track_r + s(8), op_cy + s(14)),
        opacity_label: rect(rx, op_cy - s(12), track_l - s(8), op_cy + s(12)),
        opacity_value: rect(track_r + s(8), op_cy - s(12), rx + rw, op_cy + s(12)),
        divider: rect(rx, s(308), rx + rw, s(308) + s(1).max(1)),
        colour_title: rect(
            rx,
            s(324),
            (wheel_cx - wheel_r - s(16)).max(rx + s(80)),
            s(348),
        ),
        colour_hint: rect(
            rx,
            s(352),
            (wheel_cx - wheel_r - s(16)).max(rx + s(80)),
            s(410),
        ),
        swatches,
        hex_pill: rect(rx, val_top - s(4), rx + s(96), val_top + s(22)),
        wheel_cx,
        wheel_cy,
        wheel_r,
        val_bar: rect(val_left, val_top, val_left + bar_w, val_top + s(14)),
        val_hit: rect(
            val_left - s(8),
            val_top - s(8),
            val_left + bar_w + s(8),
            val_top + s(22),
        ),
    }
}

pub fn clock_control_hit(window: HWND, x: i32, y: i32) -> Option<ClockDragTarget> {
    if SKIN.with(|s| s.borrow().tab) != Tab::Clock || window.0.is_null() {
        return None;
    }
    let mut client = RECT::default();
    if unsafe { GetClientRect(window, &mut client) }.is_err() {
        return None;
    }
    let dpi = unsafe { GetDpiForWindow(window) }.max(96) as i32;
    let layout = Layout::new(client.right * 96 / dpi, client.bottom * 96 / dpi);
    let g = clock_appearance_geom(&layout, dpi);
    let in_rect = |r: RECT| x >= r.left && x < r.right && y >= r.top && y < r.bottom;
    if in_rect(g.size_hit) {
        return Some(ClockDragTarget::SizeSlider);
    }
    if in_rect(g.opacity_hit) {
        return Some(ClockDragTarget::OpacitySlider);
    }
    let dx = (x - g.wheel_cx) as f32;
    let dy = (y - g.wheel_cy) as f32;
    if dx * dx + dy * dy <= ((g.wheel_r + 6) * (g.wheel_r + 6)) as f32 {
        return Some(ClockDragTarget::ColorWheel);
    }
    if in_rect(g.val_hit) {
        return Some(ClockDragTarget::BrightnessBar);
    }
    for (i, &sw) in g.swatches.iter().enumerate() {
        if in_rect(sw) {
            return Some(ClockDragTarget::Swatch(i));
        }
    }
    None
}

pub fn apply_clock_pointer(window: HWND, target: ClockDragTarget, x: i32, y: i32) -> ClockUiState {
    let mut client = RECT::default();
    let _ = unsafe { GetClientRect(window, &mut client) };
    let dpi = unsafe { GetDpiForWindow(window) }.max(96) as i32;
    let layout = Layout::new(client.right * 96 / dpi, client.bottom * 96 / dpi);
    let g = clock_appearance_geom(&layout, dpi);

    let next = CLOCK_UI.with(|slot| {
        let mut st = slot.get();
        match target {
            ClockDragTarget::SizeSlider => {
                let span = (g.size_track.right - g.size_track.left).max(1) as f32;
                let t = ((x - g.size_track.left) as f32 / span).clamp(0.0, 1.0);
                st.size_pct = (50.0 + t * 150.0).round() as u32;
            }
            ClockDragTarget::OpacitySlider => {
                let span = (g.opacity_track.right - g.opacity_track.left).max(1) as f32;
                let t = ((x - g.opacity_track.left) as f32 / span).clamp(0.0, 1.0);
                st.opacity_pct = (20.0 + t * 80.0).round() as u32;
            }
            ClockDragTarget::ColorWheel => {
                let dx = (x - g.wheel_cx) as f32;
                let dy = (y - g.wheel_cy) as f32;
                let r = g.wheel_r.max(1) as f32;
                let dist = (dx * dx + dy * dy).sqrt();
                st.sat = (dist / r).clamp(0.0, 1.0);
                if st.sat > 0.02 {
                    st.hue = (dy.atan2(dx) / (2.0 * std::f32::consts::PI)).rem_euclid(1.0);
                }
                if st.val < 0.15 {
                    st.val = 1.0;
                }
                st.color = hsv_to_rgb(st.hue, st.sat, st.val);
            }
            ClockDragTarget::BrightnessBar => {
                let span = (g.val_bar.right - g.val_bar.left).max(1) as f32;
                st.val = ((x - g.val_bar.left) as f32 / span).clamp(0.0, 1.0);
                st.color = hsv_to_rgb(st.hue, st.sat, st.val);
            }
            ClockDragTarget::Swatch(idx) => {
                if let Some(&col) = CLOCK_SWATCHES.get(idx) {
                    let (h, s, v) = rgb_to_hsv(col);
                    st.hue = h;
                    st.sat = s;
                    st.val = v;
                    st.color = col;
                }
            }
        }
        slot.set(st);
        st
    });

    if !window.0.is_null() {
        let s = |n: i32| n * dpi / 96;
        let p = layout.settings_resources_panel;
        let rep = rect(s(p.left), s(p.top), s(p.right), s(p.bottom));
        unsafe {
            let _ = RedrawWindow(
                window,
                Some(&rep),
                None,
                RDW_INVALIDATE | RDW_NOERASE | RDW_UPDATENOW,
            );
        }
    }
    next
}

struct CachedClockWheel {
    wheel_r: i32,
    pad: i32,
    side: i32,
    // Base full-value (V=1.0) wheel cached per radius so brightness drags skip atan2/sqrt/hsv_to_rgb.
    base_pixels: Vec<u32>,
    val_q: u8,
    pixels: Vec<u32>,
}

thread_local! {
    static CLOCK_WHEEL_CACHE: RefCell<Option<CachedClockWheel>> = const { RefCell::new(None) };
}

unsafe fn paint_clock_appearance_controls(
    dc: HDC,
    buffer: Option<&PaintBuffer>,
    layout: &Layout,
    dpi: i32,
    glass_active: bool,
) {
    let s = |n: i32| n * dpi.max(96) / 96;
    let st = CLOCK_UI.with(Cell::get);
    let focused_target = CLOCK_FOCUS.with(Cell::get);
    let g = clock_appearance_geom(layout, dpi);
    let hc = high_contrast_colors();
    let focus_col = hc.map_or(CREAM, |c| c.window_text);

    // SAFETY: dc & PaintBuffer are valid synchronously inside paint_scene.
    unsafe {
        fill(
            dc,
            g.divider,
            hc.map_or(if glass_active { GLASS_RIM } else { LINE }, |c| c.border),
        );
        if let Some(buf) = buffer
            && glass_active
        {
            let _ = buf.tint_background(g.divider, DIVIDER_ALPHA);
        }

        // Helper for drawing a clean slider bar + circular handle + text labels + optional focus outline.
        let draw_slider = |label_r: RECT,
                           val_r: RECT,
                           track: RECT,
                           hit: RECT,
                           frac: f32,
                           text: &str,
                           val_str: &str,
                           focused: bool| {
            label(
                dc,
                text,
                label_r,
                s(13),
                false,
                hc.map_or(MUTED, |c| c.window_text),
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            label(
                dc,
                val_str,
                val_r,
                s(13),
                true,
                hc.map_or(TEXT, |c| c.window_text),
                DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
            );
            fill(dc, track, hc.map_or(LINE, |c| c.border));
            let filled_w =
                ((track.right - track.left) as f32 * frac.clamp(0.0, 1.0)).round() as i32;
            let fill_r = rect(
                track.left,
                track.top,
                (track.left + filled_w).max(track.left),
                track.bottom,
            );
            fill(dc, fill_r, hc.map_or(ACCENT, |c| c.highlight));
            let kr = s(7).max(6);
            let kx = track.left + filled_w;
            let ky = (track.top + track.bottom) / 2;
            let knob_r = rect(kx - kr, ky - kr, kx + kr, ky + kr);
            rounded(
                dc,
                knob_r,
                hc.map_or(TEXT, |c| c.window_text),
                hc.map_or(INK, |c| c.window),
                kr * 2,
            );
            if focused {
                let old_p = SelectObject(dc, cached_pen(1, focus_col));
                let old_b = SelectObject(dc, GetStockObject(NULL_BRUSH));
                let _ = RoundRect(
                    dc,
                    hit.left,
                    hit.top + s(2),
                    hit.right,
                    hit.bottom - s(2),
                    s(6),
                    s(6),
                );
                SelectObject(dc, old_b);
                SelectObject(dc, old_p);
            }
            if let Some(buf) = buffer {
                let _ = buf.tint_background(track, 255);
                let _ = buf.tint_background(knob_r, 255);
                if focused {
                    let _ = buf.tint_background(hit, 255);
                }
            }
        };

        draw_slider(
            g.size_label,
            g.size_value,
            g.size_track,
            g.size_hit,
            (st.size_pct as f32 - 50.0) / 150.0,
            "Size",
            &format!("{}%", st.size_pct),
            focused_target == Some(ClockDragTarget::SizeSlider),
        );
        draw_slider(
            g.opacity_label,
            g.opacity_value,
            g.opacity_track,
            g.opacity_hit,
            (st.opacity_pct as f32 - 20.0) / 80.0,
            "Opacity",
            &format!("{}%", st.opacity_pct),
            focused_target == Some(ClockDragTarget::OpacitySlider),
        );

        label(
            dc,
            "Colour",
            g.colour_title,
            s(14),
            true,
            hc.map_or(TEXT, |c| c.window_text),
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        label(
            dc,
            "Use the wheel & bar, or sample anywhere on screen.",
            g.colour_hint,
            s(12),
            false,
            hc.map_or(MUTED, |c| c.window_text),
            DT_LEFT | DT_WORDBREAK,
        );

        for (i, &sw) in g.swatches.iter().enumerate() {
            let col = CLOCK_SWATCHES[i];
            let active = (st.color & 0x00FF_FFFF) == (col & 0x00FF_FFFF);
            let focused = focused_target == Some(ClockDragTarget::Swatch(i));
            rounded(
                dc,
                sw,
                col,
                if focused {
                    focus_col
                } else if active {
                    ACCENT
                } else {
                    LINE
                },
                s(12),
            );
            if focused {
                let outer = rect(
                    sw.left - s(2),
                    sw.top - s(2),
                    sw.right + s(2),
                    sw.bottom + s(2),
                );
                let old_p = SelectObject(dc, cached_pen(1, focus_col));
                let old_b = SelectObject(dc, GetStockObject(NULL_BRUSH));
                let _ = RoundRect(
                    dc,
                    outer.left,
                    outer.top,
                    outer.right,
                    outer.bottom,
                    s(14),
                    s(14),
                );
                SelectObject(dc, old_b);
                SelectObject(dc, old_p);
                if let Some(buf) = buffer {
                    let _ = buf.tint_background(outer, 255);
                }
            } else if let Some(buf) = buffer {
                let _ = buf.tint_background(sw, 255);
            }
        }

        // Hex colour badge backing pill (editable CLOCK_HEX_EDIT sits inside).
        rounded(
            dc,
            g.hex_pill,
            hc.map_or(INK, |c| c.window),
            hc.map_or(LINE, |c| c.border),
            s(8),
        );
        if let Some(buf) = buffer {
            let _ = buf.tint_background(g.hex_pill, 255);
        }

        if focused_target == Some(ClockDragTarget::ColorWheel) {
            let wr = rect(
                g.wheel_cx - g.wheel_r - s(4),
                g.wheel_cy - g.wheel_r - s(4),
                g.wheel_cx + g.wheel_r + s(4),
                g.wheel_cy + g.wheel_r + s(4),
            );
            let old_p = SelectObject(dc, cached_pen(1, focus_col));
            let old_b = SelectObject(dc, GetStockObject(NULL_BRUSH));
            let _ = Ellipse(dc, wr.left, wr.top, wr.right, wr.bottom);
            SelectObject(dc, old_b);
            SelectObject(dc, old_p);
            if let Some(buf) = buffer {
                let _ = buf.tint_background(wr, 255);
            }
        } else if focused_target == Some(ClockDragTarget::BrightnessBar) {
            let br = rect(
                g.val_bar.left - s(3),
                g.val_bar.top - s(3),
                g.val_bar.right + s(3),
                g.val_bar.bottom + s(3),
            );
            let old_p = SelectObject(dc, cached_pen(1, focus_col));
            let old_b = SelectObject(dc, GetStockObject(NULL_BRUSH));
            let _ = RoundRect(dc, br.left, br.top, br.right, br.bottom, s(4), s(4));
            SelectObject(dc, old_b);
            SelectObject(dc, old_p);
            if let Some(buf) = buffer {
                let _ = buf.tint_background(br, 255);
            }
        }

        // Pixel-rendered HSV wheel & linear brightness bar into PaintBuffer DIB bits.
        if let Some(buf) = buffer {
            let mut bits = std::ptr::null_mut();
            let mut stride = 0;
            let buf_w = buf.area.right - buf.area.left;
            let buf_h = buf.area.bottom - buf.area.top;
            if buf_w > 0
                && buf_h > 0
                && GdiFlush().as_bool()
                && GetBufferedPaintBits(buf.handle, &mut bits, &mut stride).is_ok()
                && !bits.is_null()
                && stride >= buf_w
                && let Some(len) = (stride as usize)
                    .checked_mul(buf_h as usize)
                    .filter(|&n| n <= isize::MAX as usize / std::mem::size_of::<u32>())
            {
                let pixels = std::slice::from_raw_parts_mut(bits as *mut u32, len);
                let wheel_r = g.wheel_r.max(1);
                let r = wheel_r as f32;
                let pad = wheel_r + 2;
                let side = pad * 2 + 1;
                let val_effective = st.val.max(0.18);
                let val_q = (val_effective * 255.0).round().clamp(0.0, 255.0) as u8;
                CLOCK_WHEEL_CACHE.with(|slot| {
                    let mut cache = slot.borrow_mut();
                    let rebuild_base = cache.as_ref().is_none_or(|c| {
                        c.wheel_r != wheel_r
                            || c.side != side
                            || c.base_pixels.len() != (side as usize) * (side as usize)
                    });
                    if rebuild_base {
                        let mut base = vec![0u32; (side as usize) * (side as usize)];
                        let r_sq = (r + 1.0) * (r + 1.0);
                        let inv_2pi = 1.0 / (2.0 * std::f32::consts::PI);
                        for dy in -pad..=pad {
                            let row = (dy + pad) as usize * side as usize;
                            for dx in -pad..=pad {
                                let dist_sq = (dx * dx + dy * dy) as f32;
                                if dist_sq <= r_sq {
                                    let dist = dist_sq.sqrt();
                                    let sat = (dist / r).clamp(0.0, 1.0);
                                    let hue =
                                        ((dy as f32).atan2(dx as f32) * inv_2pi).rem_euclid(1.0);
                                    let col = hsv_to_rgb(hue, sat, 1.0);
                                    // Bit 24 distinguishes interior wheel pixels from 1px rim pixels.
                                    base[row + (dx + pad) as usize] = if dist <= r {
                                        0xFF00_0000 | col
                                    } else {
                                        0xFE55_5555
                                    };
                                }
                            }
                        }
                        *cache = Some(CachedClockWheel {
                            wheel_r,
                            pad,
                            side,
                            base_pixels: base,
                            val_q: 0,
                            pixels: Vec::new(),
                        });
                    }
                    if let Some(c) = cache.as_mut() {
                        if c.val_q != val_q || c.pixels.len() != c.base_pixels.len() {
                            c.pixels.resize(c.base_pixels.len(), 0);
                            let v_u32 = u32::from(val_q);
                            for (dst, &src) in c.pixels.iter_mut().zip(&c.base_pixels) {
                                if src == 0 {
                                    *dst = 0;
                                } else if (src >> 24) == 0xFE {
                                    *dst = 0xFF55_5555;
                                } else {
                                    let rr = (((src >> 16) & 255) * v_u32 + 127) / 255;
                                    let gg = (((src >> 8) & 255) * v_u32 + 127) / 255;
                                    let bb = ((src & 255) * v_u32 + 127) / 255;
                                    *dst = 0xFF00_0000 | (rr << 16) | (gg << 8) | bb;
                                }
                            }
                            c.val_q = val_q;
                        }
                        for dy in -c.pad..=c.pad {
                            let py = g.wheel_cy + dy - buf.area.top;
                            if py < 0 || py >= buf_h {
                                continue;
                            }
                            let dst_row = py as usize * stride as usize;
                            let src_row = (dy + c.pad) as usize * c.side as usize;
                            for dx in -c.pad..=c.pad {
                                let px = g.wheel_cx + dx - buf.area.left;
                                if px < 0 || px >= buf_w {
                                    continue;
                                }
                                let src = c.pixels[src_row + (dx + c.pad) as usize];
                                if src != 0 {
                                    pixels[dst_row + px as usize] = src;
                                }
                            }
                        }
                    }
                });
                // Selection ring inside wheel.
                let ang = st.hue * 2.0 * std::f32::consts::PI;
                let tx = (g.wheel_cx as f32 + st.sat * r * ang.cos()).round() as i32;
                let ty = (g.wheel_cy as f32 + st.sat * r * ang.sin()).round() as i32;
                let tr = s(5).max(4);
                for dy in -tr..=tr {
                    let py = ty + dy - buf.area.top;
                    if py < 0 || py >= buf_h {
                        continue;
                    }
                    let row = py as usize * stride as usize;
                    for dx in -tr..=tr {
                        let px = tx + dx - buf.area.left;
                        if px < 0 || px >= buf_w {
                            continue;
                        }
                        let d = ((dx * dx + dy * dy) as f32).sqrt();
                        if (d - (tr - 1) as f32).abs() <= 1.2 {
                            pixels[row + px as usize] = 0xFFFF_FFFF;
                        } else if (d - tr as f32).abs() <= 1.1 {
                            pixels[row + px as usize] = 0xFF11_1111;
                        }
                    }
                }
                // Brightness bar gradient.
                let bw = (g.val_bar.right - g.val_bar.left).max(1);
                for py_abs in g.val_bar.top..g.val_bar.bottom {
                    let py = py_abs - buf.area.top;
                    if py < 0 || py >= buf_h {
                        continue;
                    }
                    let row = py as usize * stride as usize;
                    for px_abs in g.val_bar.left..g.val_bar.right {
                        let px = px_abs - buf.area.left;
                        if px < 0 || px >= buf_w {
                            continue;
                        }
                        let v = (px_abs - g.val_bar.left) as f32 / (bw - 1).max(1) as f32;
                        let col = hsv_to_rgb(st.hue, st.sat, v);
                        let edge = py_abs == g.val_bar.top
                            || py_abs == g.val_bar.bottom - 1
                            || px_abs == g.val_bar.left
                            || px_abs == g.val_bar.right - 1;
                        pixels[row + px as usize] =
                            if edge { 0xFF66_6666 } else { 0xFF00_0000 | col };
                    }
                }
                // Brightness thumb indicator.
                let vx = g.val_bar.left + (st.val * bw as f32).round() as i32;
                let vy = (g.val_bar.top + g.val_bar.bottom) / 2;
                let vr = s(7).max(6);
                for dy in -vr..=vr {
                    let py = vy + dy - buf.area.top;
                    if py < 0 || py >= buf_h {
                        continue;
                    }
                    let row = py as usize * stride as usize;
                    for dx in -vr..=vr {
                        let px = vx + dx - buf.area.left;
                        if px < 0 || px >= buf_w {
                            continue;
                        }
                        let d = ((dx * dx + dy * dy) as f32).sqrt();
                        if d <= vr as f32 {
                            pixels[row + px as usize] = if d >= (vr - 2) as f32 {
                                0xFFFF_FFFF
                            } else {
                                0xFF00_0000 | (st.color & 0x00FF_FFFF)
                            };
                        }
                    }
                }
            }
        }
    }
}

pub unsafe fn control_colors(message: u32, dc: HDC, window: HWND) -> Option<LRESULT> {
    if !matches!(
        message,
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORBTN
    ) {
        return None;
    }
    // SAFETY: native control requests a persistent UI-owned brush, deleted only after windows close.
    unsafe {
        let id = GetDlgCtrlID(window) as usize;
        if matches!(id, 113 | SEARCH | CLOCK_HEX_EDIT) {
            SetBkMode(dc, OPAQUE);
        } else {
            SetBkMode(dc, TRANSPARENT);
        }
        let hc = high_contrast_colors();
        SetTextColor(
            dc,
            rgb(if let Some(hc) = hc {
                hc.window_text
            } else if id == 113 {
                TEXT_ON_DARK
            } else if matches!(
                id,
                VERSION | CACHE_INFO | SOURCES_NOTE | SETTINGS_NOTE | SETTINGS_INFO
            ) {
                MUTED
            } else {
                TEXT
            }),
        );
        let color = hc.map_or_else(|| control_color(id), |c| c.window);
        SetBkColor(dc, rgb(color));
        Some(LRESULT(brush(color).0 as isize))
    }
}
thread_local! {
    static BRUSHES: RefCell<HashMap<u32, HBRUSH>> = RefCell::new(HashMap::new());
    static PENS: RefCell<HashMap<(i32, u32), HPEN>> = RefCell::new(HashMap::new());
    static FONTS: RefCell<HashMap<(i32, bool), HFONT>> = RefCell::new(HashMap::new());
}
pub fn brush(color: u32) -> HBRUSH {
    BRUSHES.with(|b| {
        *b.borrow_mut()
            .entry(color)
            .or_insert_with(|| unsafe { CreateSolidBrush(rgb(color)) })
    })
}
fn cached_pen(width: i32, color: u32) -> HPEN {
    let w = width.max(1);
    PENS.with(|p| {
        *p.borrow_mut()
            .entry((w, color))
            .or_insert_with(|| unsafe { CreatePen(PS_SOLID, w, rgb(color)) })
    })
}
fn cached_font(size: i32, bold: bool) -> HFONT {
    FONTS.with(|f| {
        *f.borrow_mut()
            .entry((size, bold))
            .or_insert_with(|| unsafe {
                CreateFontW(
                    -size,
                    0,
                    0,
                    0,
                    if bold { 600 } else { 400 },
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET.0 as u32,
                    OUT_DEFAULT_PRECIS.0 as u32,
                    CLIP_DEFAULT_PRECIS.0 as u32,
                    CLEARTYPE_QUALITY.0 as u32,
                    0,
                    w!("Segoe UI"),
                )
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn overlap(a: Rect, b: Rect) -> bool {
        a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
    }
    #[test]
    fn identity_colors_anchor_semantic_roles() {
        assert_eq!((INK, CREAM, ORANGE), (0x111111, 0xf3eee3, 0xd9541e));
        assert_eq!((BODY, CANVAS, FOOTER), (INK, INK, INK));
        assert_eq!((TEXT, TEXT_ON_DARK, TEXT_ON_ACCENT), (CREAM, CREAM, INK));
        assert_eq!(ACCENT, ORANGE);
        fn luminance(color: u32) -> f64 {
            let channel = |shift: u32| {
                let value = f64::from((color >> shift) & 255u32) / 255.0;
                if value <= 0.04045 {
                    value / 12.92
                } else {
                    ((value + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
        }
        for (foreground, background) in [
            (TEXT, INK),
            (TEXT, CARD),
            (TEXT, 0x6a6a6a),
            (MUTED, CARD),
            (INK, ORANGE),
            (TEXT, ACCENT_DARK),
            (MUTED, 0x3c3c3b),
        ] {
            let a = luminance(foreground);
            let b = luminance(background);
            assert!(
                (a.max(b) + 0.05) / (a.min(b) + 0.05) >= 4.5,
                "text contrast below AA"
            );
        }
    }

    #[test]
    fn rounded_controls_cover_native_erase_and_keep_opaque_alpha() {
        // SAFETY: test-owned memory DC and bitmap never attach to the desktop.
        unsafe {
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(
                dc,
                &BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: 120,
                        biHeight: -36,
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                },
                DIB_RGB_COLORS,
                &mut bits,
                None,
                0,
            )
            .expect("control DIB");
            let old = SelectObject(dc, bitmap);
            std::slice::from_raw_parts_mut(bits as *mut u32, 120 * 36).fill(0xffff_ffff);
            draw_item(&DRAWITEMSTRUCT {
                CtlID: TILE_BASE as u32,
                hDC: dc,
                rcItem: rect(0, 0, 120, 36),
                ..Default::default()
            });
            let _ = GdiFlush();
            let pixels = std::slice::from_raw_parts(bits as *const u32, 120 * 36);
            let corner = pixels[0];
            let center = pixels[18 * 120 + 100];
            SelectObject(dc, old);
            let _ = DeleteObject(bitmap);
            let _ = DeleteDC(dc);
            assert_eq!(
                corner & 0x00ff_ffff,
                INK,
                "canvas tile corners must match Ink backdrop without residual boxes"
            );
            assert_eq!(
                center,
                0xff00_0000 | CARD,
                "foreground controls must reach DWM with alpha 255"
            );
        }
    }

    #[test]
    fn host_surface_and_focus_states_match_controls() {
        assert_eq!(control_color(PAGE), INK);
        assert_eq!(control_color(SEARCH), CARD);
        assert_eq!(control_color(113), FOOTER);
        assert_eq!(control_surface(TAB_LIBRARY), (INK, PANEL_ALPHA));
        assert_eq!(control_surface(PREVIOUS), (INK, PANEL_ALPHA));
        assert_eq!(control_surface(PAGE), (INK, PANEL_ALPHA));
        assert_eq!(control_surface(113), (FOOTER, PANEL_ALPHA));
        assert_eq!(control_surface(PRODUCT_WEBSITE), (CARD, CARD_ALPHA));
        assert_eq!(control_surface(TRANSPARENT_BAR), (CARD, CARD_ALPHA));
        assert_eq!(control_surface(CHECK_UPDATES), (CARD, CARD_ALPHA));
        assert_eq!(control_surface(VERSION), (CARD, CARD_ALPHA));

        // SAFETY: test-owned memory DC and DIB never attach to any desktop window.
        unsafe {
            let draw_pixels = |id: usize, state: u32| -> Vec<u32> {
                let dc = CreateCompatibleDC(None);
                let mut bits = std::ptr::null_mut();
                let bitmap = CreateDIBSection(
                    dc,
                    &BITMAPINFO {
                        bmiHeader: BITMAPINFOHEADER {
                            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                            biWidth: 120,
                            biHeight: -36,
                            biPlanes: 1,
                            biBitCount: 32,
                            biCompression: BI_RGB.0,
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                    DIB_RGB_COLORS,
                    &mut bits,
                    None,
                    0,
                )
                .expect("control test DIB");
                let old = SelectObject(dc, bitmap);
                std::slice::from_raw_parts_mut(bits as *mut u32, 120 * 36).fill(0xffff_ffff);
                let mut item = DRAWITEMSTRUCT {
                    CtlID: id as u32,
                    hDC: dc,
                    rcItem: rect(0, 0, 120, 36),
                    ..Default::default()
                };
                item.itemState.0 = state;
                draw_item(&item);
                let _ = GdiFlush();
                let result = std::slice::from_raw_parts(bits as *const u32, 120 * 36).to_vec();
                SelectObject(dc, old);
                let _ = DeleteObject(bitmap);
                let _ = DeleteDC(dc);
                result
            };

            let tab_pixels = draw_pixels(TAB_LIBRARY, 0);
            assert_eq!(tab_pixels[0] & 0x00ff_ffff, INK);

            let panel_pixels = draw_pixels(PRODUCT_WEBSITE, 0);
            assert_eq!(panel_pixels[0] & 0x00ff_ffff, CARD);

            let disabled_prev = draw_pixels(PREVIOUS, ODS_DISABLED.0);
            assert_eq!(disabled_prev[0] & 0x00ff_ffff, INK);
            assert_eq!(disabled_prev[18 * 120 + 60] & 0x00ff_ffff, PANEL);

            let disabled_card_btn = draw_pixels(REMOVE, ODS_DISABLED.0);
            assert_eq!(disabled_card_btn[0] & 0x00ff_ffff, CARD);
            assert_eq!(
                disabled_card_btn[18 * 120 + 60] & 0x00ff_ffff,
                DISABLED_FILL
            );

            let focused_key = draw_pixels(NEXT, ODS_FOCUS.0);
            let focused_mouse = draw_pixels(NEXT, ODS_FOCUS.0 | ODS_NOFOCUSRECT_FLAG);
            let key_focus_count = focused_key
                .iter()
                .filter(|px| **px & 0x00ff_ffff == ACCENT_SOFT)
                .count();
            let mouse_focus_count = focused_mouse
                .iter()
                .filter(|px| **px & 0x00ff_ffff == ACCENT_SOFT)
                .count();
            assert!(
                key_focus_count > 20,
                "keyboard focus ring must remain visible"
            );
            assert_eq!(
                mouse_focus_count, 0,
                "ODS_NOFOCUSRECT must suppress focus outline on click"
            );
        }
    }

    #[test]
    fn rounded_panel_mask_keeps_card_opaque_and_corners_translucent() {
        // SAFETY: test-owned memory DC and DIB never attach to any desktop window.
        unsafe {
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(
                dc,
                &BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: 80,
                        biHeight: -80,
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                },
                DIB_RGB_COLORS,
                &mut bits,
                None,
                0,
            )
            .expect("panel mask test DIB");
            let old = SelectObject(dc, bitmap);
            std::slice::from_raw_parts_mut(bits as *mut u32, 80 * 80).fill(0);
            let full = rect(0, 0, 80, 80);
            let panel = rect(10, 10, 70, 70);
            let buffer = PaintBuffer::new(dc, full).expect("buffered paint");
            fill(buffer.dc, full, BODY);
            raised_rounded(buffer.dc, panel, CARD, LINE, HIGHLIGHT, 12);
            assert!(buffer.apply_rounded_rect_mask(
                panel,
                &RoundedMask {
                    ellipse: 12,
                    border: LINE,
                    border_width: 1.0,
                    border_alpha: BORDER_ALPHA,
                    fill_alpha: CARD_ALPHA,
                    focus: 0,
                    focus_inset: 0.0,
                    host_color: INK,
                    host_alpha: PANEL_ALPHA,
                    top_rim: GLASS_RIM,
                    bottom_rim: INK,
                    sheen_strength: 0.0,
                },
            ));
            assert!(buffer.tint_background(full, PANEL_ALPHA));
            assert!(buffer.finish());
            let _ = GdiFlush();
            let pixels = std::slice::from_raw_parts(bits as *const u8, 80 * 80 * 4);
            let px = |x: usize, y: usize| -> [u8; 4] {
                let i = (y * 80 + x) * 4;
                pixels[i..i + 4].try_into().expect("BGRA pixel")
            };
            let bg = premul_channel(17, PANEL_ALPHA);
            let card_b = premul_channel((CARD & 255) as u8, CARD_ALPHA);
            let card_g = premul_channel(((CARD >> 8) & 255) as u8, CARD_ALPHA);
            let card_r = premul_channel(((CARD >> 16) & 255) as u8, CARD_ALPHA);
            assert_eq!(px(4, 4), [bg, bg, bg, PANEL_ALPHA]);
            assert_eq!(
                px(10, 10),
                [bg, bg, bg, PANEL_ALPHA],
                "rounded panel corner outside arc must match acrylic canvas"
            );
            assert_eq!(
                px(10, 40)[3],
                BORDER_ALPHA,
                "panel border must use frosted border alpha"
            );
            let center = px(40, 40);
            assert_eq!(
                center,
                [card_b, card_g, card_r, CARD_ALPHA],
                "panel interior must use frosted Card acrylic alpha"
            );

            // Overlay rounded glyph over frosted Card must promote only painted interior pixels.
            std::slice::from_raw_parts_mut(bits as *mut u32, 80 * 80).fill(0);
            let overlay = PaintBuffer::new(dc, full).expect("overlay buffer");
            fill(overlay.dc, full, CARD);
            assert!(overlay.tint_background(full, CARD_ALPHA));
            let glyph = rect(30, 30, 50, 50);
            rounded(overlay.dc, glyph, ACCENT, ACCENT_DARK, 8);
            assert!(overlay.tint_background(glyph, 255));
            assert!(overlay.finish());
            let _ = GdiFlush();
            assert_eq!(
                px(30, 30),
                [card_b, card_g, card_r, CARD_ALPHA],
                "rounded overlay corner must preserve translucent card alpha"
            );
            assert_eq!(px(40, 40)[3], 255, "overlay interior must be opaque");
            SelectObject(dc, old);
            let _ = DeleteObject(bitmap);
            let _ = DeleteDC(dc);
        }
    }

    #[test]
    fn thumbnail_blit_preserves_source_rgb() {
        // SAFETY: test owns both memory DCs and DIB sections for the whole draw.
        unsafe {
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: 4,
                    biHeight: -4,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let target_dc = CreateCompatibleDC(None);
            assert!(!target_dc.0.is_null());
            let mut source_bits = std::ptr::null_mut();
            let mut target_bits = std::ptr::null_mut();
            let source = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut source_bits, None, 0)
                .expect("source DIB");
            let target =
                CreateDIBSection(target_dc, &info, DIB_RGB_COLORS, &mut target_bits, None, 0)
                    .expect("target DIB");
            std::slice::from_raw_parts_mut(source_bits as *mut u32, 16).fill(0xff2a7bc4);
            let old_target = SelectObject(target_dc, target);
            image(target_dc, source, rect(0, 0, 4, 4));
            let _ = GdiFlush();
            let pixel = *std::slice::from_raw_parts(target_bits as *const u32, 16)
                .get(5)
                .unwrap();
            assert_eq!(pixel & 0x00ff_ffff, 0x002a_7bc4);
            SelectObject(target_dc, old_target);
            let _ = DeleteObject(source);
            let _ = DeleteObject(target);
            let _ = DeleteDC(target_dc);
        }
    }

    #[test]
    fn layout_reserves_pager_and_footer_at_all_supported_sizes() {
        for (width, height) in [
            (MIN_CLIENT_WIDTH, MIN_CLIENT_HEIGHT),
            (1024, 680),
            (1080, 740),
            (1280, 720),
            (1920, 1080),
        ] {
            let layout = Layout::new(width, height);
            for dpi in [96, 120, 144, 192] {
                let scale = |r: Rect| Rect {
                    left: r.left * dpi / 96,
                    top: r.top * dpi / 96,
                    right: r.right * dpi / 96,
                    bottom: r.bottom * dpi / 96,
                };
                let client = scale(layout.client);
                for (_, area) in &layout.controls {
                    assert!(
                        client.covers(scale(*area)),
                        "control outside {width}x{height} at {dpi} DPI: {area:?}"
                    );
                }
                for (i, tile) in layout.tile_rects.iter().enumerate() {
                    assert!(tile.right - tile.left >= 168 && tile.bottom - tile.top >= 74);
                    assert!(scale(layout.library).covers(scale(*tile)));
                    assert!(!overlap(scale(*tile), scale(layout.pager)));
                    assert!(!overlap(scale(*tile), scale(layout.footer)));
                    for other in &layout.tile_rects[i + 1..] {
                        assert!(!overlap(scale(*tile), scale(*other)));
                    }
                }
                for id in [
                    PREVIEW, 112, 105, 106, FPS, QUALITY, GPU_PREF, AUDIO, REMOVE, 102, 103, 104,
                ] {
                    assert!(scale(layout.sidebar).covers(scale(layout.control(id).unwrap())));
                }
                for id in [PREVIOUS, NEXT, PAGE] {
                    assert!(scale(layout.pager).covers(scale(layout.control(id).unwrap())));
                }
                let selection = layout.control(SELECT_ALL).unwrap();
                assert_eq!(selection.top, layout.control(SEARCH).unwrap().top);
                assert_eq!(selection.top, layout.control(SORT).unwrap().top);
                let folder = layout.control(FOLDER_FILTER).unwrap();
                assert!(selection.bottom < folder.top);
                assert!(folder.bottom < layout.library.top);
                assert!(layout.control(SEARCH).unwrap().right < layout.control(SORT).unwrap().left);
                assert!(layout.control(SORT).unwrap().right < selection.left);
                assert!(!overlap(scale(selection), scale(layout.pager)));
                assert!(layout.control(FIND_WALLPAPERS).unwrap().left > layout.library_title.right);
                assert!(
                    layout.control(PRODUCT_WEBSITE).unwrap().top
                        > layout.control(CLEAR_CACHE).unwrap().bottom
                );
                assert!(layout.control(PRODUCT_WEBSITE).unwrap().bottom <= layout.pager.top);
                assert_eq!(layout.control(PREVIOUS).unwrap().left, layout.pager.left);
            }
            for tab in [Tab::Library, Tab::Settings, Tab::Sources] {
                for (i, (id, area)) in layout.controls.iter().enumerate() {
                    if !visible_on(tab, *id) {
                        continue;
                    }
                    for (other_id, other) in &layout.controls[i + 1..] {
                        if visible_on(tab, *other_id) {
                            assert!(
                                !overlap(*area, *other),
                                "{tab:?}: {id} overlaps {other_id} at {width}x{height}"
                            );
                        }
                    }
                    if tab == Tab::Library {
                        for tile in layout.tile_rects {
                            assert!(!overlap(*area, tile), "control {id} overlaps a tile");
                        }
                    }
                }
            }
            let area = |id| layout.control(id).unwrap();
            assert!(visible_on(Tab::Settings, SAWERIA));
            assert!(!visible_on(Tab::Library, SAWERIA));
            assert!(!visible_on(Tab::Sources, SAWERIA));
            assert_eq!(area(SAWERIA).left, area(SUPPORT).left);
            assert_eq!(area(SAWERIA).right, area(SUPPORT).right);
            assert_eq!(area(SAWERIA).top, area(SUPPORT).bottom + 12);
            assert!(area(SAWERIA).bottom + 24 <= layout.footer.top);
            for (left, right) in [
                (FPS, QUALITY),
                (AUDIO, REMOVE),
                (103, 104),
                (PRODUCT_WEBSITE, TRANSPARENT_BAR),
            ] {
                assert_eq!(area(left).top, area(right).top);
                assert_eq!(area(left).bottom, area(right).bottom);
                assert_eq!(
                    area(left).right - area(left).left,
                    area(right).right - area(right).left
                );
            }
            assert_eq!(area(PRODUCT_WEBSITE).top, area(SUPPORT).top);
            assert!(visible_on(Tab::Settings, TRANSPARENT_BAR));
            assert!(!visible_on(Tab::Library, TRANSPARENT_BAR));
            assert_eq!(area(TRANSPARENT_BAR).right, area(AUTO_UPDATES).right);
            assert_eq!(layout.pager.top, area(103).top);
            assert_eq!(layout.preferences_title.top, layout.resources_title.top);
            assert_eq!(area(107).left, area(108).left);
            assert_eq!(area(107).left, area(121).left);
            assert_eq!(area(107).left, area(ACRYLIC).left);
            assert!(area(ACRYLIC).top > area(108).bottom);
            assert!(visible_on(Tab::Settings, BATTERY_MODE));
            assert!(!visible_on(Tab::Library, BATTERY_MODE));
            assert!(area(BATTERY_MODE).left > area(107).right);
            assert_eq!(area(BATTERY_MODE).right, area(121).right);
            assert!(visible_on(Tab::Settings, SLIDESHOW));
            assert!(!visible_on(Tab::Library, SLIDESHOW));
            assert_eq!(area(SLIDESHOW).left, area(CLEAR_CACHE).left);
            assert_eq!(area(SLIDESHOW).right, area(CLEAR_CACHE).right);
            assert!(area(SLIDESHOW).top > area(CLEAR_CACHE).bottom);
            assert!(area(SLIDESHOW).bottom < area(SETTINGS_INFO).top);
            assert!(area(FPS).bottom + 12 <= area(AUDIO).top);
            assert_eq!(area(SOURCES_BACK).top, layout.sources_title.top);
            for id in SITE_BASE..SITE_BASE + 4 {
                assert_eq!(area(id).left, area(SOURCES_NOTE).left);
                assert_eq!(area(id).right, area(SOURCES_NOTE).right);
                assert_eq!(area(id).bottom - area(id).top, 44);
                assert!(area(id).bottom < area(SOURCES_NOTE).top);
            }
            assert!(area(SOURCES_NOTE).bottom < layout.footer.top);
            assert!(area(SETTINGS_INFO).bottom < area(SUPPORT).top);
            assert!(visible_on(Tab::Library, QUALITY));
            assert!(!visible_on(Tab::Settings, QUALITY));
            assert!(!visible_on(Tab::Clock, QUALITY));
            assert!(area(QUALITY).top == area(FPS).top);
            assert!(area(QUALITY).bottom == area(FPS).bottom);
            assert!(area(QUALITY).left > area(FPS).right);
            assert_eq!(area(QUALITY).right, area(REMOVE).right);
            assert!(area(QUALITY).bottom + 12 <= area(REMOVE).top);
            assert!(visible_on(Tab::Settings, CHECK_UPDATES));
            assert!(!visible_on(Tab::Library, CHECK_UPDATES));
            assert!(area(CHECK_UPDATES).left > area(VERSION).right);
            assert!(area(CHECK_UPDATES).bottom < area(CACHE_INFO).top);
            assert_eq!(area(CHECK_UPDATES).right, area(CLEAR_CACHE).right);
            assert!(visible_on(Tab::Library, GPU_PREF));
            assert!(!visible_on(Tab::Settings, GPU_PREF));
            assert!(!visible_on(Tab::Clock, GPU_PREF));
            assert_eq!(area(GPU_PREF).left, area(FPS).left);
            assert_eq!(area(GPU_PREF).right, area(QUALITY).right);
            assert!(area(GPU_PREF).top > area(FPS).bottom);
            assert!(area(GPU_PREF).bottom + 12 <= area(AUDIO).top);
            assert_eq!(area(105).bottom - area(105).top, 32);
            assert_eq!(layout.control(TILE_BASE), Some(layout.tile_rects[0]));
            assert!(layout.control(TILE_BASE + 9).is_none());
        }
    }

    #[test]
    fn toggle_switch_3d_pill_and_glass_dropdown_preserve_premultiplied_alpha() {
        // SAFETY: test-owned memory DIB sections never touch any desktop window.
        unsafe {
            let create_dib = |w: i32, h: i32| {
                let dc = CreateCompatibleDC(None);
                let mut bits = std::ptr::null_mut();
                let bitmap = CreateDIBSection(
                    dc,
                    &BITMAPINFO {
                        bmiHeader: BITMAPINFOHEADER {
                            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                            biWidth: w,
                            biHeight: -h,
                            biPlanes: 1,
                            biBitCount: 32,
                            biCompression: BI_RGB.0,
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                    DIB_RGB_COLORS,
                    &mut bits,
                    None,
                    0,
                )
                .expect("test DIB");
                let prev = SelectObject(dc, bitmap);
                (dc, bitmap, prev, bits)
            };

            // Verify 3D pill toggle draws Cream spherical knob on left when OFF (t=0) and Orange track on right when ON (t=1).
            let (dc, bitmap, prev, bits) = create_dib(60, 32);
            std::slice::from_raw_parts_mut(bits as *mut u32, 60 * 32).fill(0);
            let full = rect(0, 0, 60, 32);
            let track = rect(10, 5, 50, 27);
            let buf_off = PaintBuffer::new(dc, full).expect("toggle off buffer");
            fill(buf_off.dc, full, CARD);
            assert!(buf_off.tint_background(full, CARD_ALPHA));
            assert!(buf_off.draw_toggle_switch(track, 0.0, false, false, false, true));
            assert!(buf_off.finish());
            let _ = GdiFlush();
            let px_off = std::slice::from_raw_parts(bits as *const u8, 60 * 32 * 4);
            let at = |buf: &[u8], w: usize, x: usize, y: usize| -> [u8; 4] {
                let i = (y * w + x) * 4;
                buf[i..i + 4].try_into().unwrap()
            };
            // Outside pill stays CARD frosted backdrop; left knob interior is opaque Cream-lit (alpha 255); right track stays frosted.
            assert_eq!(at(px_off, 60, 2, 2)[3], CARD_ALPHA);
            assert_eq!(at(px_off, 60, 21, 16)[3], 255);
            assert!(at(px_off, 60, 21, 16)[2] > 200);
            assert!(at(px_off, 60, 42, 16)[3] >= 120 && at(px_off, 60, 42, 16)[3] < 200);

            std::slice::from_raw_parts_mut(bits as *mut u32, 60 * 32).fill(0);
            let buf_on = PaintBuffer::new(dc, full).expect("toggle on buffer");
            fill(buf_on.dc, full, CARD);
            assert!(buf_on.tint_background(full, CARD_ALPHA));
            assert!(buf_on.draw_toggle_switch(track, 1.0, false, false, false, true));
            assert!(buf_on.finish());
            let _ = GdiFlush();
            let px_on = std::slice::from_raw_parts(bits as *const u8, 60 * 32 * 4);
            assert_eq!(at(px_on, 60, 39, 16)[3], 255);
            // Left track when ON uses warm ORANGE channel (red dominant).
            let tr = at(px_on, 60, 18, 16);
            assert!(tr[2] > tr[0] + 40 && tr[3] > 200);
            assert!(
                px_on
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| p[..3].iter().all(|c| *c <= p[3]))
            );
            std::slice::from_raw_parts_mut(bits as *mut u32, 60 * 32).fill(0);
            let buf_opaque = PaintBuffer::new(dc, full).expect("opaque toggle buffer");
            fill(buf_opaque.dc, full, CARD);
            assert!(buf_opaque.draw_toggle_switch(track, 1.0, false, false, false, false));
            assert!(buf_opaque.opaque());
            assert!(buf_opaque.finish());
            let _ = GdiFlush();
            let px_opaque = std::slice::from_raw_parts(bits as *const u8, 60 * 32 * 4);
            assert_eq!(
                at(px_opaque, 60, 11, 6),
                [
                    (CARD & 255) as u8,
                    ((CARD >> 8) & 255) as u8,
                    ((CARD >> 16) & 255) as u8,
                    255,
                ]
            );
            SelectObject(dc, prev);
            let _ = DeleteObject(bitmap);
            let _ = DeleteDC(dc);

            // Verify frosted glass dropdown keeps transparent corners, hover highlight pill, and premultiplied pixels.
            let (mdc, mbmp, mprev, mbits) = create_dib(220, 80);
            std::slice::from_raw_parts_mut(mbits as *mut u32, 220 * 80).fill(0);
            let items = ["All folders", "Live wallpapers"];
            assert!(paint_dropdown_into(
                mdc,
                rect(0, 0, 220, 80),
                &items,
                &[true, false],
                &[false, true],
                true,
                true,
                Some(1),
                32,
                0,
                1.0,
                96,
                true,
            ));
            let _ = GdiFlush();
            let mpx = std::slice::from_raw_parts(mbits as *const u8, 220 * 80 * 4);
            assert_eq!(at(mpx, 220, 0, 0), [0, 0, 0, 0]);
            assert_eq!(at(mpx, 220, 110, 3)[3], DROPDOWN_ALPHA);
            assert_eq!(at(mpx, 220, 110, 50)[3], 172);
            assert!(
                mpx.as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| p[..3].iter().all(|c| *c <= p[3]))
            );
            SelectObject(mdc, mprev);
            let _ = DeleteObject(mbmp);
            let _ = DeleteDC(mdc);
        }
    }

    #[test]
    fn thumbnail_cache_persists_across_pages_and_evicts_lru_preserving_active() {
        clear();
        let make_bitmap = || unsafe { CreateBitmap(1, 1, 1, 32, None) };
        let path = |idx: usize| PathBuf::from(format!(r"C:\wallpapers\clip-{idx:03}.mp4"));
        let paths: Vec<_> = (0..MAX_CACHED_THUMBNAILS + 2).map(path).collect();
        for p in &paths[..MAX_CACHED_THUMBNAILS] {
            let bmp = make_bitmap();
            assert!(!bmp.0.is_null());
            thumbnail(p.clone(), bmp);
        }
        selected(Some(paths[0].clone()));
        tiles(&[paths[1].clone(), paths[2].clone(), paths[10].clone()]);

        let extra = make_bitmap();
        assert!(!extra.0.is_null());
        thumbnail(paths[MAX_CACHED_THUMBNAILS].clone(), extra);

        assert!(has_thumbnail(&paths[0]));
        assert!(has_thumbnail(&paths[1]));
        assert!(has_thumbnail(&paths[2]));
        assert!(has_thumbnail(&paths[MAX_CACHED_THUMBNAILS]));
        assert!(!has_thumbnail(&paths[3]));

        // Paging to another set and retaining the library must preserve off-page cached items.
        tiles(&[paths[10].clone()]);
        retain_thumbnails(&paths);
        assert!(has_thumbnail(&paths[1]));
        assert!(has_thumbnail(&paths[10]));

        // Hiding to tray clears all cached thumbnails, and trimming transient caches resets scratch.
        retain_thumbnails(&[]);
        assert!(!has_thumbnail(&paths[0]));
        assert!(!has_thumbnail(&paths[MAX_CACHED_THUMBNAILS]));
        TEXT_SCRATCH.with(|s| unsafe {
            let _ = s.borrow_mut().ensure(64, 64);
            assert!(!s.borrow().dc.0.is_null());
        });
        trim_transient_caches();
        TEXT_SCRATCH.with(|s| assert!(s.borrow().dc.0.is_null()));
        clear();
    }

    #[test]
    fn layout_dividers_fit_inside_hosts_without_overlapping_controls() {
        for (width, height) in [(1080, 740), (920, 640)] {
            let layout = Layout::new(width, height);
            let inside = |inner: Rect, outer: Rect| {
                inner.left >= outer.left
                    && inner.right <= outer.right
                    && inner.top >= outer.top
                    && inner.bottom <= outer.bottom
            };
            let sidebar_div = layout.sidebar_divider.expect("sidebar divider");
            assert!(inside(sidebar_div, layout.sidebar));
            for (id, area) in &layout.controls {
                if visible_on(Tab::Library, *id) {
                    assert!(!overlap(sidebar_div, *area));
                }
            }
            let pref_div = layout.settings_dividers[0].expect("settings prefs divider");
            let res_div = layout.settings_dividers[1].expect("settings resources divider");
            assert!(inside(pref_div, layout.settings_preferences_panel));
            assert!(inside(res_div, layout.settings_resources_panel));
            for (id, area) in &layout.controls {
                if visible_on(Tab::Settings, *id) {
                    assert!(!overlap(pref_div, *area));
                    assert!(!overlap(res_div, *area));
                }
            }
            let src_div = layout.sources_divider.expect("sources divider");
            assert!(inside(src_div, layout.sources_panel));
            for (id, area) in &layout.controls {
                if visible_on(Tab::Sources, *id) {
                    assert!(!overlap(src_div, *area));
                }
            }
        }
    }

    #[test]
    fn animations_forced_for_windows_and_transparency_query_is_safe() {
        assert!(!animations_enabled(HWND::default()));
        let _ = transparency_enabled();
    }

    #[test]
    fn custom_caption_controls_keep_drag_gap_and_non_overlapping_bounds() {
        for (width, height) in [(MIN_CLIENT_WIDTH, MIN_CLIENT_HEIGHT), (1080, 740)] {
            let layout = Layout::new(width, height);
            assert!(layout.header.covers(layout.caption_divider));
            let add_folder = layout.control(ADD_FOLDER).unwrap();
            let add_wallpaper = layout.control(101).unwrap();
            let settings_tab = layout.control(TAB_SETTINGS).unwrap();
            assert!(add_wallpaper.left - settings_tab.right >= 100);
            assert!(layout.caption_divider.left > add_folder.right);
            assert!(layout.caption_divider.right <= layout.caption_buttons[0].1.left);

            for i in 0..layout.caption_buttons.len() {
                let (_, area) = layout.caption_buttons[i];
                assert!(layout.header.covers(area));
                assert!(!overlap(area, layout.caption_divider));
                assert!(!overlap(area, add_folder));
                assert!(!overlap(area, add_wallpaper));
                assert!(!overlap(area, settings_tab));
                if i + 1 < layout.caption_buttons.len() {
                    let (_, next) = layout.caption_buttons[i + 1];
                    assert!(area.right <= next.left);
                    assert!(!overlap(area, next));
                }
            }
        }
    }

    #[test]
    fn anim_interval_ms_stays_within_vsync_clamp_bounds() {
        let interval = anim_interval_ms();
        assert!(
            (8..=16).contains(&interval),
            "expected vsync animation interval in 8..=16 ms, got {interval}"
        );
    }

    #[test]
    fn caption_glyph_rendering_preserves_premultiplied_alpha() {
        // SAFETY: test-owned memory DIB section never touches any desktop window.
        unsafe {
            let w = 36i32;
            let h = 28i32;
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(
                dc,
                &BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: w,
                        biHeight: -h,
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                },
                DIB_RGB_COLORS,
                &mut bits,
                None,
                0,
            )
            .expect("caption glyph DIB");
            let prev = SelectObject(dc, bitmap);
            let full = rect(0, 0, w, h);

            for (btn, maximized) in [
                (CaptionButton::Minimize, false),
                (CaptionButton::Maximize, false),
                (CaptionButton::Maximize, true),
                (CaptionButton::Close, false),
            ] {
                std::slice::from_raw_parts_mut(bits as *mut u32, (w * h) as usize).fill(0);
                let buffer = PaintBuffer::new(dc, full).expect("caption paint buffer");
                fill(buffer.dc, full, CARD);
                assert!(buffer.tint_background(full, CARD_ALPHA));
                assert!(buffer.draw_caption_glyph(full, btn, maximized, 96, TEXT_ON_DARK));
                assert!(buffer.finish());
                let _ = GdiFlush();
                let pixels = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize);
                let at = |x: usize, y: usize| -> [u8; 4] {
                    let idx = (y * w as usize + x) * 4;
                    pixels[idx..idx + 4].try_into().unwrap()
                };
                assert_eq!(at(0, 0)[3], CARD_ALPHA);
                match btn {
                    CaptionButton::Minimize => {
                        let a_lo = at(w as usize / 2, h as usize / 2)[3];
                        let a_hi = at(w as usize / 2, h as usize / 2 - 1)[3];
                        assert!(a_lo >= 166 && a_lo == a_hi);
                    }
                    CaptionButton::Maximize => {
                        assert_eq!(at(w as usize / 2, h as usize / 2)[3], CARD_ALPHA);
                    }
                    CaptionButton::Close => {
                        assert!(at(w as usize / 2, h as usize / 2)[3] > 200);
                    }
                }
                assert!(
                    pixels
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]),
                    "non-premultiplied caption glyph pixel detected for {btn:?}"
                );
            }

            SelectObject(dc, prev);
            let _ = DeleteObject(bitmap);
            let _ = DeleteDC(dc);
        }
    }

    #[test]
    fn backdrop_transition_handles_null_hwnd_safely() {
        begin_backdrop_transition(HWND::default());
        end_minimize_backdrop_transition(HWND::default());
        finish_backdrop_transition(HWND::default());
        assert!(!glass_enabled(HWND::default()));
    }

    #[test]
    fn box_blur_and_transition_backdrop_state() {
        assert_eq!(SEARCH_ALPHA, 228);
        let w = 24i32;
        let h = 16i32;
        let total = (w * h) as usize;
        let uniform = vec![0x0034_5678u32; total];
        let mut temp = vec![0u32; total];
        let mut out = vec![0u32; total];
        box_blur_horizontal(&uniform, &mut temp, w, h, 5);
        box_blur_vertical(&temp, &mut out, w, h, 5);
        assert!(out.iter().all(|&px| px == 0x0034_5678));

        let mut impulse = vec![0u32; total];
        impulse[(h as usize / 2) * w as usize + (w as usize / 2)] = 0x00FF_FFFF;
        box_blur_horizontal(&impulse, &mut temp, w, h, 5);
        box_blur_vertical(&temp, &mut out, w, h, 5);
        let center = out[(h as usize / 2) * w as usize + (w as usize / 2)];
        let neighbor = out[(h as usize / 2) * w as usize + (w as usize / 2 + 2)];
        assert!(center > 0 && neighbor > 0 && center == neighbor);

        let fake_hwnd = HWND(std::ptr::dangling_mut());
        TRANSITION_BACKDROP.with(|slot| {
            let mut bd = slot.borrow_mut();
            bd.active = true;
            bd.hwnd = fake_hwnd.0 as isize;
        });
        end_minimize_backdrop_transition(fake_hwnd);
        assert!(!TRANSITION_BACKDROP.with(|slot| slot.borrow().active));
        clear();
    }

    struct ResetOsAnim;
    impl Drop for ResetOsAnim {
        fn drop(&mut self) {
            set_os_animations_for_test(None);
        }
    }

    #[test]
    fn backdrop_transition_active_clear_and_idempotency() {
        let _guard = ResetOsAnim;
        set_os_animations_for_test(Some(true));
        clear();
        assert!(!backdrop_transition_active(HWND::default()));
        clear_backdrop_transition(HWND::default());

        // SAFETY: tool WS_POPUP window lives only on this thread and is destroyed before returning.
        unsafe {
            let parent = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                0,
                0,
                240,
                120,
                None,
                None,
                None,
                None,
            )
            .expect("test parent");
            assert!(!backdrop_transition_active(parent));
            SetPropW(
                parent,
                GLASS_PROPERTY,
                windows::Win32::Foundation::HANDLE(parent.0),
            )
            .expect("glass prop");

            let sentinel = vec![0x1234_5678u32; 4];
            TRANSITION_BACKDROP.with(|slot| {
                let mut bd = slot.borrow_mut();
                bd.active = true;
                bd.hwnd = parent.0 as isize;
                bd.width = 2;
                bd.height = 2;
                bd.pixels = sentinel.clone();
            });
            assert!(backdrop_transition_active(parent));
            let other = HWND(std::ptr::dangling_mut());
            assert!(!backdrop_transition_active(other));

            // Idempotent while visible and active: must not re-capture or overwrite pixels.
            let _ = ShowWindow(parent, SW_SHOWNA);
            begin_backdrop_transition(parent);
            assert!(backdrop_transition_active(parent));
            TRANSITION_BACKDROP.with(|slot| {
                let bd = slot.borrow();
                assert_eq!((bd.width, bd.height), (2, 2));
                assert_eq!(bd.pixels, sentinel);
            });

            clear_backdrop_transition(other);
            assert!(backdrop_transition_active(parent));

            clear_backdrop_transition(parent);
            assert!(!backdrop_transition_active(parent));

            if user_acrylic_enabled() && transparency_enabled() {
                clear();
                set_os_animations_for_test(Some(false));
                let _ = ShowWindow(parent, SW_HIDE);
                prime_backdrop_capture(parent);
                TRANSITION_BACKDROP.with(|slot| {
                    assert!(slot.borrow().raw_pixels.is_empty());
                });
                TRANSITION_BACKDROP.with(|slot| {
                    let mut bd = slot.borrow_mut();
                    bd.active = true;
                    bd.hwnd = parent.0 as isize;
                });
                begin_backdrop_transition(parent);
                assert!(!backdrop_transition_active(parent));

                set_os_animations_for_test(Some(true));
                begin_backdrop_transition(parent);
                assert!(backdrop_transition_active(parent));
                TRANSITION_BACKDROP.with(|slot| {
                    let mut bd = slot.borrow_mut();
                    assert_eq!((bd.width, bd.height), (480, 270));
                    assert_eq!(bd.pixels.len(), 480 * 270);
                    assert_eq!(bd.raw_pixels.len(), 480 * 270);
                    bd.pixels[0] = 0xDEAD_BEEF;
                });
                invalidate_backdrop_cache();
                TRANSITION_BACKDROP.with(|slot| {
                    let bd = slot.borrow();
                    assert!(bd.raw_pixels.is_empty());
                    assert!(bd.wallpaper_key.is_none());
                    assert!(bd.active);
                });
                // Visible + active remains idempotent.
                let _ = ShowWindow(parent, SW_SHOWNA);
                begin_backdrop_transition(parent);
                assert!(backdrop_transition_active(parent));
                assert!(!backdrop_captured_while_visible(parent));
                TRANSITION_BACKDROP.with(|slot| {
                    assert_eq!(slot.borrow().pixels[0], 0xDEAD_BEEF);
                });
                // Hidden/iconic + active re-captures fresh unobstructed desktop pixels.
                let _ = ShowWindow(parent, SW_HIDE);
                begin_backdrop_transition(parent);
                assert!(backdrop_transition_active(parent));
                assert!(!backdrop_captured_while_visible(parent));
                TRANSITION_BACKDROP.with(|slot| {
                    let bd = slot.borrow();
                    assert_eq!((bd.width, bd.height), (480, 270));
                    assert_ne!(bd.pixels[0], 0xDEAD_BEEF);
                    assert_eq!(bd.raw_mon_rect, bd.mon_rect);
                });
                clear_backdrop_transition(parent);
                assert!(!backdrop_transition_active(parent));
                assert!(!backdrop_captured_while_visible(parent));

                // Visible fresh capture marks captured_while_visible so interrupted minimize->restore refreshes.
                let _ = ShowWindow(parent, SW_SHOWNA);
                begin_backdrop_transition(parent);
                assert!(backdrop_transition_active(parent));
                assert!(backdrop_captured_while_visible(parent));

                // Starting fade dissolves into live Acrylic across ticks, and a new transition resets fade back to full hold.
                begin_backdrop_fade(parent);
                assert!(backdrop_transition_active(parent));
                assert!(backdrop_fading(parent));
                assert!(tick_animations(parent));
                begin_backdrop_transition(parent);
                assert!(backdrop_transition_active(parent));
                assert!(!backdrop_fading(parent));

                begin_backdrop_fade(parent);
                assert!(backdrop_fading(parent));
                TRANSITION_BACKDROP.with(|slot| {
                    slot.borrow_mut().fade_start =
                        Some(Instant::now() - std::time::Duration::from_millis(300));
                });
                assert!(!tick_animations(parent));
                assert!(!backdrop_fading(parent));
                assert!(!backdrop_transition_active(parent));

                clear_backdrop_transition(parent);
                assert!(!backdrop_transition_active(parent));
                assert!(!backdrop_captured_while_visible(parent));
                assert!(!backdrop_fading(parent));
            }

            let _ = RemovePropW(parent, GLASS_PROPERTY);
            let _ = DestroyWindow(parent);
        }
        clear();
    }

    #[test]
    fn fill_occluded_backdrop_from_border_interpolates_or_falls_back() {
        let w = 10i32;
        let h = 8i32;
        let mut buf = vec![0xFF20_4080u32; (w * h) as usize];
        // Partial interior hole gets smooth border interpolation without #08090C black fill.
        for y in 2..6 {
            for x in 2..8 {
                buf[(y * w + x) as usize] = 0;
            }
        }
        fill_occluded_backdrop_from_border(&mut buf, w, h, rect(2, 2, 8, 6));
        assert!(
            buf[(3 * w + 4) as usize] == 0xFF20_4080,
            "uniform blue border should fill interior without black seam"
        );

        let mut full = vec![0xFF20_4080u32; (w * h) as usize];
        fill_occluded_backdrop_from_border(&mut full, w, h, rect(0, 0, w, h));
        assert!(full.iter().all(|&px| px == 0xFF08_090C));
    }

    #[test]
    fn tint_transition_backdrop_pixel_matches_cool_neutral_acrylic() {
        let rgb = |px: u32| -> (u32, u32, u32) { ((px >> 16) & 255, (px >> 8) & 255, px & 255) };
        let luma = |px: u32| -> u32 {
            let (r, g, b) = rgb(px);
            (77 * r + 150 * g + 29 * b + 128) >> 8
        };

        let dark = tint_transition_backdrop_pixel(0xFF20_2020);
        let mid = tint_transition_backdrop_pixel(0xFF80_8080);
        let bright = tint_transition_backdrop_pixel(0xFFB0_B0B0);
        let neutral_dark = tint_transition_backdrop_pixel(0xFF08_090C);
        let fallback = tint_transition_backdrop_pixel(0xFF11_1111);
        let black = tint_transition_backdrop_pixel(0xFF00_0000);
        let white = tint_transition_backdrop_pixel(0xFFFF_FFFF);
        for px in [dark, mid, bright, neutral_dark, fallback, black, white] {
            assert_eq!(px >> 24, 0xFF);
        }
        assert!((18..=26).contains(&luma(black)));
        assert!((20..=28).contains(&luma(neutral_dark)));
        assert!((21..=29).contains(&luma(fallback)));
        assert!((23..=31).contains(&luma(dark)));
        assert!((39..=47).contains(&luma(mid)));
        assert!((46..=54).contains(&luma(bright)));
        assert!((60..=68).contains(&luma(white)));
        assert!(luma(white) - luma(black) >= 35);
        let (fr, fg, fb) = rgb(fallback);
        assert!(fr == fg && fg == fb);
        let (ndr, _ndg, ndb) = rgb(neutral_dark);
        assert!(ndb >= ndr);

        let orange = tint_transition_backdrop_pixel(0xFFE0_8820);
        assert_eq!(orange >> 24, 0xFF);
        assert!((46..=62).contains(&luma(orange)));
        let (or, og, ob) = rgb(orange);
        assert!(or > og && og > ob);
        assert!(or - ob >= 90);

        let peach = tint_transition_backdrop_pixel(0xFFE0_88A0);
        assert_eq!(peach >> 24, 0xFF);
        assert!((42..=58).contains(&luma(peach)));
        let (pr, pg, pb) = rgb(peach);
        assert!(pr > pb && pb > pg);
        assert!(pr - pg >= 50);

        let amber_peach = tint_transition_backdrop_pixel(0xFFD8_9870);
        assert_eq!(amber_peach >> 24, 0xFF);
        assert!((42..=58).contains(&luma(amber_peach)));
        let (ar, ag, ab) = rgb(amber_peach);
        assert!(ar > ag && ag > ab);
        assert!(ar - ab >= 65);

        let cyan = tint_transition_backdrop_pixel(0xFF20_90D0);
        assert_eq!(cyan >> 24, 0xFF);
        assert!((44..=60).contains(&luma(cyan)));
        let (cr, cg, cb) = rgb(cyan);
        assert!(cb > cg && cg > cr);
        assert!(cb - cr >= 90);
    }

    #[test]
    fn search_control_print_opaque_bkmode_and_end_transition_show() {
        unsafe extern "system" fn test_ctlcolor_subclass(
            window: HWND,
            message: u32,
            wparam: WPARAM,
            lparam: LPARAM,
            _id: usize,
            _data: usize,
        ) -> LRESULT {
            if matches!(message, WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC)
                && let Some(handled) = unsafe {
                    control_colors(message, HDC(wparam.0 as *mut _), HWND(lparam.0 as *mut _))
                }
            {
                return handled;
            }
            unsafe { DefSubclassProc(window, message, wparam, lparam) }
        }

        // SAFETY: hidden WS_POPUP parent and child EDIT live only on this thread and are destroyed before returning.
        unsafe {
            let parent = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                0,
                0,
                240,
                80,
                None,
                None,
                None,
                None,
            )
            .expect("test parent");
            assert!(SetWindowSubclass(parent, Some(test_ctlcolor_subclass), 991, 0).as_bool());
            let search = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("EDIT"),
                w!(""),
                WS_CHILD | WS_BORDER | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
                16,
                16,
                180,
                32,
                parent,
                HMENU(SEARCH as *mut _),
                None,
                None,
            )
            .expect("test search edit");
            prepare_control(search).expect("prepare search control");

            let dc = CreateCompatibleDC(None);
            let _ = SetBkMode(dc, TRANSPARENT);
            assert!(control_colors(WM_CTLCOLOREDIT, dc, search).is_some());
            assert_eq!(GetBkColor(dc), rgb(CARD));
            assert_ne!(SetBkMode(dc, TRANSPARENT), TRANSPARENT.0 as i32);
            let _ = DeleteDC(dc);

            let layer = capture_region_controls(parent, rect(0, 0, 240, 80), &[(SEARCH, search)])
                .expect("captured search layer");
            let inside = layer.pixels[(32 * 240 + 150) as usize];
            assert_eq!(inside, (255u32 << 24) | CARD);

            assert_eq!(GetWindowLongW(search, GWL_STYLE) as u32 & WS_VISIBLE.0, 0);
            end_transition(
                parent,
                TransitionAnim {
                    clip: rect(0, 0, 240, 80),
                    direction: 1,
                    start: Instant::now(),
                    duration_ms: 1,
                    old_layer: CapturedLayer {
                        pixels: vec![0; 240 * 80],
                        width: 240,
                        height: 80,
                    },
                    new_layer: CapturedLayer {
                        pixels: vec![0; 240 * 80],
                        width: 240,
                        height: 80,
                    },
                    hidden: vec![search],
                    restore_focus: None,
                    covers_body: false,
                },
            );
            assert_ne!(GetWindowLongW(search, GWL_STYLE) as u32 & WS_VISIBLE.0, 0);
            assert_eq!(
                GetWindowLongPtrW(search, GWL_EXSTYLE) & WS_EX_LAYERED.0 as isize,
                0
            );
            let _ = SetPropW(
                parent,
                GLASS_PROPERTY,
                windows::Win32::Foundation::HANDLE(parent.0),
            );
            set_child_visible_no_redraw(search, true);
            assert_ne!(
                GetWindowLongPtrW(search, GWL_EXSTYLE) & WS_EX_LAYERED.0 as isize,
                0
            );
            set_child_visible_no_redraw(search, false);
            assert_eq!(GetWindowLongW(search, GWL_STYLE) as u32 & WS_VISIBLE.0, 0);
            assert_eq!(
                GetWindowLongPtrW(search, GWL_EXSTYLE) & WS_EX_LAYERED.0 as isize,
                0
            );
            set_child_visible_no_redraw(search, true);
            assert_ne!(GetWindowLongW(search, GWL_STYLE) as u32 & WS_VISIBLE.0, 0);
            assert_ne!(
                GetWindowLongPtrW(search, GWL_EXSTYLE) & WS_EX_LAYERED.0 as isize,
                0
            );
            let _ = RemovePropW(parent, GLASS_PROPERTY);
            set_child_visible_no_redraw(search, true);
            assert_eq!(
                GetWindowLongPtrW(search, GWL_EXSTYLE) & WS_EX_LAYERED.0 as isize,
                0
            );

            let child_dc = CreateCompatibleDC(None);
            let mut child_bits = std::ptr::null_mut();
            let child_bmp = CreateDIBSection(
                child_dc,
                &BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: 240,
                        biHeight: -80,
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                },
                DIB_RGB_COLORS,
                &mut child_bits,
                None,
                0,
            )
            .expect("child test DIB");
            let prev_bmp = SelectObject(child_dc, child_bmp);
            std::slice::from_raw_parts_mut(child_bits as *mut u32, 240 * 80).fill(0);
            paint_children_into(
                parent,
                child_dc,
                &[(SEARCH, search)],
                None,
                Some((child_bits as *mut u32, 240, 80)),
            );
            let _ = GdiFlush();
            let child_px = std::slice::from_raw_parts(child_bits as *const u32, 240 * 80);
            assert_eq!(child_px[0], 0);
            assert_eq!(child_px[32 * 240 + 150], (255u32 << 24) | CARD);
            SelectObject(child_dc, prev_bmp);
            let _ = DeleteObject(child_bmp);
            let _ = DeleteDC(child_dc);

            let _ = RemoveWindowSubclass(parent, Some(test_ctlcolor_subclass), 991);
            let _ = DestroyWindow(parent);
        }
    }

    #[test]
    fn ease_out_quart_and_transition_phase_separation() {
        assert_eq!(CARD_ALPHA, 16);
        assert_eq!(BORDER_ALPHA, 200);
        assert_eq!(DROPDOWN_ALPHA, 56);
        assert_eq!(ACRYLIC_TINT_COLOR, 0x0c11_1111);
        assert_eq!(ease_out_quart(-0.5), 0.0);
        assert_eq!(ease_out_quart(0.0), 0.0);
        assert_eq!(ease_out_quart(1.0), 1.0);
        assert_eq!(ease_out_quart(1.5), 1.0);
        assert!(ease_out_quart(0.5) > ease_out_cubic(0.5));

        // SAFETY: test-owned memory DC and DIB never attach to any desktop window.
        unsafe {
            let w = 40i32;
            let h = 20i32;
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(
                dc,
                &BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: w,
                        biHeight: -h,
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                },
                DIB_RGB_COLORS,
                &mut bits,
                None,
                0,
            )
            .expect("transition test DIB");
            let prev = SelectObject(dc, bitmap);
            let full = rect(0, 0, w, h);
            let start = Instant::now();
            let trans = TransitionAnim {
                clip: full,
                direction: 1,
                start,
                duration_ms: 100,
                old_layer: CapturedLayer {
                    pixels: vec![0xFF20_4080; (w * h) as usize],
                    width: w,
                    height: h,
                },
                new_layer: CapturedLayer {
                    pixels: vec![0xFFC0_6030; (w * h) as usize],
                    width: w,
                    height: h,
                },
                hidden: Vec::new(),
                restore_focus: None,
                covers_body: false,
            };
            let at = |buf: &[u8], x: usize, y: usize| -> [u8; 4] {
                let idx = (y * w as usize + x) * 4;
                buf[idx..idx + 4].try_into().unwrap()
            };

            // Synchronous frame 0 (<= 4ms) renders exact old_layer with zero initial jump.
            std::slice::from_raw_parts_mut(bits as *mut u32, (w * h) as usize).fill(0);
            let b0 = PaintBuffer::new(dc, full).expect("frame 0 buffer");
            assert!(b0.composite_transition(
                &trans,
                start + std::time::Duration::from_millis(2),
                true
            ));
            assert!(b0.finish());
            let _ = GdiFlush();
            let px0 = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize);
            assert_eq!(at(px0, 0, 10), [0x80, 0x40, 0x20, 0xFF]);
            assert_eq!(at(px0, 20, 10), [0x80, 0x40, 0x20, 0xFF]);

            // At 55% elapsed, old_layer has fully exited (w_old == 0) so no 50/50 ghosting remains.
            std::slice::from_raw_parts_mut(bits as *mut u32, (w * h) as usize).fill(0);
            let b55 = PaintBuffer::new(dc, full).expect("frame 55ms buffer");
            assert!(b55.composite_transition(
                &trans,
                start + std::time::Duration::from_millis(55),
                true
            ));
            assert!(b55.finish());
            let _ = GdiFlush();
            let px55 = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize);
            let mid = at(px55, 20, 10);
            assert!(mid[2] > mid[1] && mid[1] > mid[0] && mid[3] >= 240);
            assert!(
                px55.as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3])
            );

            // At 100% elapsed, new_layer settles cleanly.
            std::slice::from_raw_parts_mut(bits as *mut u32, (w * h) as usize).fill(0);
            let b100 = PaintBuffer::new(dc, full).expect("frame 100ms buffer");
            assert!(b100.composite_transition(
                &trans,
                start + std::time::Duration::from_millis(100),
                true
            ));
            assert!(b100.finish());
            let _ = GdiFlush();
            let px100 = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize);
            assert_eq!(at(px100, 20, 10), [0x30, 0x60, 0xC0, 0xFF]);

            SelectObject(dc, prev);
            let _ = DeleteObject(bitmap);
            let _ = DeleteDC(dc);
        }
    }

    #[test]
    fn active_wallpaper_bitmap_priority_and_backdrop_overlay_mapping() {
        clear();
        assert!(active_wallpaper_bitmap().is_none());

        let p_tile = PathBuf::from(r"C:\wallpapers\tile.mp4");
        let p_sel = PathBuf::from(r"C:\wallpapers\selected.mp4");
        let p_play = PathBuf::from(r"C:\wallpapers\playing.mp4");
        // SAFETY: CreateBitmap returns distinct owned 1bpp/32bpp handles freed by Skin::clear().
        unsafe {
            let b_tile = CreateBitmap(2, 2, 1, 32, None);
            let b_sel = CreateBitmap(2, 2, 1, 32, None);
            let b_play = CreateBitmap(2, 2, 1, 32, None);
            assert!(!b_tile.0.is_null() && !b_sel.0.is_null() && !b_play.0.is_null());

            thumbnail(p_tile.clone(), b_tile);
            thumbnail(p_sel.clone(), b_sel);
            thumbnail(p_play.clone(), b_play);

            tiles(std::slice::from_ref(&p_tile));
            assert_eq!(active_wallpaper_bitmap(), Some(b_tile));

            selected(Some(p_sel.clone()));
            assert_eq!(active_wallpaper_bitmap(), Some(b_sel));

            playing(Some(p_play.clone()));
            assert_eq!(active_wallpaper_bitmap(), Some(b_play));
        }
        clear();

        let mon = rect(0, 0, 1920, 1080);
        let win = rect(480, 270, 1440, 810);
        let (dst, src) = map_backdrop_overlay_rects(win, mon, 320, 180, 640, 360)
            .expect("centered window overlay rect");
        assert_eq!(
            (dst.left, dst.top, dst.right, dst.bottom),
            (80, 45, 240, 135)
        );
        assert_eq!(
            (src.left, src.top, src.right, src.bottom),
            (160, 90, 480, 270)
        );

        let (full_dst, full_src) =
            map_backdrop_overlay_rects(win, rect(0, 0, 0, 0), 320, 180, 640, 360)
                .expect("degenerate monitor falls back to full rect");
        assert_eq!(
            (full_dst.left, full_dst.top, full_dst.right, full_dst.bottom),
            (0, 0, 320, 180)
        );
        assert_eq!(
            (full_src.left, full_src.top, full_src.right, full_src.bottom),
            (0, 0, 640, 360)
        );
    }

    #[test]
    fn sync_child_positions_handles_null_and_updates_child_layout() {
        sync_child_positions(HWND::default());
        // SAFETY: hidden WS_POPUP parent and child BUTTON live on this thread and are destroyed before returning.
        unsafe {
            let parent = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                0,
                0,
                MIN_CLIENT_WIDTH,
                MIN_CLIENT_HEIGHT,
                None,
                None,
                None,
                None,
            )
            .expect("test parent");
            let child = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("BUTTON"),
                w!("Library"),
                WS_CHILD | WINDOW_STYLE(BS_OWNERDRAW as u32),
                0,
                0,
                10,
                10,
                parent,
                HMENU(TAB_LIBRARY as *mut _),
                None,
                None,
            )
            .expect("test tab button");
            sync_child_positions(parent);
            let mut client = RECT::default();
            GetClientRect(parent, &mut client).expect("parent client");
            let dpi = GetDpiForWindow(parent).max(96) as i32;
            let expected = Layout::new(client.right * 96 / dpi, client.bottom * 96 / dpi)
                .control(TAB_LIBRARY)
                .expect("TAB_LIBRARY layout");
            let mut child_rect = RECT::default();
            GetWindowRect(child, &mut child_rect).expect("child window rect");
            let mut pts = [
                POINT {
                    x: child_rect.left,
                    y: child_rect.top,
                },
                POINT {
                    x: child_rect.right,
                    y: child_rect.bottom,
                },
            ];
            MapWindowPoints(None, parent, &mut pts);
            assert_eq!(pts[0].x, expected.left * dpi / 96);
            assert_eq!(pts[0].y, expected.top * dpi / 96);
            assert_eq!(pts[1].x, expected.right * dpi / 96);
            assert_eq!(pts[1].y, expected.bottom * dpi / 96);
            let _ = DestroyWindow(parent);
        }
    }

    #[test]
    fn take_synced_layout_consumes_once_and_rejects_mismatches() {
        clear();
        sync_child_positions(HWND::default());
        assert!(!take_synced_layout(
            HWND::default(),
            96,
            MIN_CLIENT_WIDTH,
            MIN_CLIENT_HEIGHT
        ));

        // SAFETY: hidden WS_POPUP windows and child BUTTON live only on this thread and are destroyed before returning.
        unsafe {
            let zero_win = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            )
            .expect("zero-sized parent");
            let mut zr = RECT::default();
            GetClientRect(zero_win, &mut zr).expect("zero client");
            sync_child_positions(zero_win);
            if zr.right <= zr.left || zr.bottom <= zr.top {
                assert!(SYNCED_LAYOUT.with(Cell::get).is_none());
            }
            let _ = DestroyWindow(zero_win);
            clear();

            let parent = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                0,
                0,
                MIN_CLIENT_WIDTH,
                MIN_CLIENT_HEIGHT,
                None,
                None,
                None,
                None,
            )
            .expect("test parent");
            let _child = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("BUTTON"),
                w!("Library"),
                WS_CHILD | WINDOW_STYLE(BS_OWNERDRAW as u32),
                0,
                0,
                10,
                10,
                parent,
                HMENU(TAB_LIBRARY as *mut _),
                None,
                None,
            )
            .expect("test tab button");

            sync_child_positions(parent);
            let mut client = RECT::default();
            GetClientRect(parent, &mut client).expect("parent client");
            let dpi = GetDpiForWindow(parent).max(96) as i32;
            let width = client.right * 96 / dpi;
            let height = client.bottom * 96 / dpi;

            assert!(!take_synced_layout(HWND::default(), dpi, width, height));
            assert!(!take_synced_layout(
                HWND(std::ptr::dangling_mut()),
                dpi,
                width,
                height
            ));
            assert!(!take_synced_layout(parent, dpi + 24, width, height));
            assert!(!take_synced_layout(parent, dpi, width + 1, height));
            assert!(!take_synced_layout(parent, dpi, width, height + 1));

            assert!(take_synced_layout(parent, dpi, width, height));
            assert!(!take_synced_layout(parent, dpi, width, height));

            let _ = DestroyWindow(parent);
        }
        clear();
    }

    #[test]
    fn paint_into_rect_partial_dirty_matches_full_and_preserves_outside() {
        clear();
        // SAFETY: test-owned hidden parent and offscreen DIBs stay on this UI thread and are freed before exit.
        unsafe {
            let parent = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                0,
                0,
                MIN_CLIENT_WIDTH,
                MIN_CLIENT_HEIGHT,
                None,
                None,
                None,
                None,
            )
            .expect("test parent");
            let w = MIN_CLIENT_WIDTH;
            let h = MIN_CLIENT_HEIGHT;
            let total = (w * h) as usize;
            let make_dib = || {
                let dc = CreateCompatibleDC(None);
                let mut bits = std::ptr::null_mut();
                let bmp = CreateDIBSection(
                    dc,
                    &BITMAPINFO {
                        bmiHeader: BITMAPINFOHEADER {
                            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                            biWidth: w,
                            biHeight: -h,
                            biPlanes: 1,
                            biBitCount: 32,
                            biCompression: BI_RGB.0,
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                    DIB_RGB_COLORS,
                    &mut bits,
                    None,
                    0,
                )
                .expect("dib");
                let prev = SelectObject(dc, bmp);
                (dc, bmp, prev, bits as *mut u32)
            };

            let (full_dc, full_bmp, full_prev, full_bits) = make_dib();
            let (part_dc, part_bmp, part_prev, part_bits) = make_dib();
            std::slice::from_raw_parts_mut(full_bits, total).fill(0);
            std::slice::from_raw_parts_mut(part_bits, total).fill(0xDEAD_BEEF);

            let dirty = rect(180, 110, 620, 410);
            paint_into(parent, full_dc);
            paint_into_rect(parent, part_dc, Some(dirty));
            let _ = GdiFlush();

            let full_px = std::slice::from_raw_parts(full_bits as *const u32, total);
            let part_px = std::slice::from_raw_parts(part_bits as *const u32, total);
            for y in 0..h {
                let row = (y * w) as usize;
                for x in 0..w {
                    let idx = row + x as usize;
                    if x >= dirty.left && x < dirty.right && y >= dirty.top && y < dirty.bottom {
                        assert_eq!(part_px[idx], full_px[idx], "mismatch at ({x}, {y})");
                    } else {
                        assert_eq!(
                            part_px[idx], 0xDEAD_BEEF,
                            "untouched sentinel changed at ({x}, {y})"
                        );
                    }
                }
            }

            SelectObject(part_dc, part_prev);
            let _ = DeleteObject(part_bmp);
            let _ = DeleteDC(part_dc);
            SelectObject(full_dc, full_prev);
            let _ = DeleteObject(full_bmp);
            let _ = DeleteDC(full_dc);
            let _ = DestroyWindow(parent);
        }
        clear();
    }

    #[test]
    fn blend_transition_backdrop_uses_live_client_origin_across_move() {
        clear();
        // SAFETY: tool WS_POPUP window and offscreen DIB stay on this thread and are cleaned up before exit.
        unsafe {
            let win = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                0,
                0,
                120,
                80,
                None,
                None,
                None,
                None,
            )
            .expect("test window");
            let _ = ShowWindow(win, SW_SHOWNA);
            let _ = SetWindowPos(win, None, 240, 0, 120, 80, SWP_NOACTIVATE | SWP_NOZORDER);
            let mut live_origin = POINT::default();
            assert!(ClientToScreen(win, &mut live_origin).as_bool());

            let bw = 480i32;
            let bh = 270i32;
            let mut pixels = vec![0xFF10_2030u32; (bw * bh) as usize];
            for y in 0..bh {
                let row = (y * bw) as usize;
                pixels[row + 240..row + bw as usize].fill(0xFF90_A0B0);
            }
            TRANSITION_BACKDROP.with(|slot| {
                let mut bd = slot.borrow_mut();
                bd.active = true;
                bd.hwnd = win.0 as isize;
                // Intentionally leave stale win_rect on the left half of the monitor.
                bd.mon_rect = rect(
                    live_origin.x - 240,
                    live_origin.y,
                    live_origin.x + 240,
                    live_origin.y + 270,
                );
                bd.win_rect = rect(
                    live_origin.x - 240,
                    live_origin.y,
                    live_origin.x - 120,
                    live_origin.y + 80,
                );
                bd.width = bw;
                bd.height = bh;
                bd.pixels = pixels;
            });

            let w = 120i32;
            let h = 80i32;
            let total = (w * h) as usize;
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let bmp = CreateDIBSection(
                dc,
                &BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: w,
                        biHeight: -h,
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                },
                DIB_RGB_COLORS,
                &mut bits,
                None,
                0,
            )
            .expect("backdrop map DIB");
            let prev = SelectObject(dc, bmp);
            let dirty = rect(10, 10, 60, 50);

            for client_origin in [Some(live_origin), None] {
                std::slice::from_raw_parts_mut(bits as *mut u32, total).fill(0);
                let buffer = PaintBuffer::new_for_window(dc, dirty, win.0 as isize, client_origin)
                    .expect("window paint buffer");
                assert!(buffer.finish());
                let _ = GdiFlush();
                let out = std::slice::from_raw_parts(bits as *const u32, total);
                assert_eq!(out[(15 * w + 15) as usize], 0xFF90_A0B0);
                assert_eq!(out[0], 0);
            }

            // Mid-fade dissolves backdrop weight smoothly without hard-cutting to alpha=0.
            assert_eq!(backdrop_fade_weight(false, 999.0, 220), 255);
            assert_eq!(backdrop_fade_weight(true, 0.0, 220), 255);
            assert_eq!(backdrop_fade_weight(true, 110.0, 220), 128);
            assert_eq!(backdrop_fade_weight(true, 220.0, 220), 0);
            assert!(backdrop_fade_weight(true, 55.0, 220) > 128);
            assert!(backdrop_fade_weight(true, 165.0, 220) < 128);

            TRANSITION_BACKDROP.with(|slot| {
                let mut bd = slot.borrow_mut();
                bd.fading = true;
                bd.fade_start = Some(Instant::now() - std::time::Duration::from_millis(110));
                bd.fade_duration_ms = 220;
            });
            std::slice::from_raw_parts_mut(bits as *mut u32, total).fill(0);
            let buffer = PaintBuffer::new_for_window(dc, dirty, win.0 as isize, Some(live_origin))
                .expect("fading paint buffer");
            assert!(buffer.finish());
            let _ = GdiFlush();
            let faded_px =
                std::slice::from_raw_parts(bits as *const u32, total)[(15 * w + 15) as usize];
            let faded_a = (faded_px >> 24) & 255;
            let faded_r = (faded_px >> 16) & 255;
            let faded_g = (faded_px >> 8) & 255;
            let faded_b = faded_px & 255;
            assert!(faded_a > 0 && faded_a < 255);
            assert!(faded_r <= faded_a && faded_g <= faded_a && faded_b <= faded_a);

            // Completed fade leaves empty pixels at alpha=0 cleanly.
            TRANSITION_BACKDROP.with(|slot| {
                slot.borrow_mut().fade_start =
                    Some(Instant::now() - std::time::Duration::from_millis(300));
            });
            std::slice::from_raw_parts_mut(bits as *mut u32, total).fill(0);
            let buffer = PaintBuffer::new_for_window(dc, dirty, win.0 as isize, Some(live_origin))
                .expect("finished fade paint buffer");
            assert!(buffer.finish());
            let _ = GdiFlush();
            assert_eq!(
                std::slice::from_raw_parts(bits as *const u32, total)[(15 * w + 15) as usize],
                0
            );

            SelectObject(dc, prev);
            let _ = DeleteObject(bmp);
            let _ = DeleteDC(dc);
            let _ = DestroyWindow(win);
        }
        clear();
    }

    #[test]
    fn caption_buttons_for_dp_stay_exact() {
        for width in [980, 1180, 1600, 2560] {
            assert_eq!(
                caption_buttons_for_dp(width),
                Layout::new(width, 800).caption_buttons
            );
        }
    }

    #[test]
    fn backdrop_cleanup_and_cache_invalidation_release_allocations() {
        TRANSITION_BACKDROP.with(|slot| {
            let mut bd = slot.borrow_mut();
            bd.active = true;
            bd.pixels = vec![1; 1024];
            bd.raw_pixels = vec![2; 1024];
            let _ = bd.reset_state();
            assert_eq!(bd.pixels.capacity(), 0);
            assert_eq!(bd.raw_pixels.len(), 1024);
        });
        invalidate_backdrop_cache();
        TRANSITION_BACKDROP.with(|slot| {
            let bd = slot.borrow();
            assert_eq!(bd.pixels.capacity(), 0);
            assert_eq!(bd.raw_pixels.capacity(), 0);
        });
        invalidate_os_settings_cache();
        invalidate_theme_cache();
        let _ = transparency_enabled();
        let _ = os_window_animations_enabled();
        clear();
    }

    #[test]
    fn update_popup_layout_and_buffered_paint_render_cleanly() {
        clear();
        for dpi in [96, 144] {
            let layout = UpdatePopupLayout::measure_with_footer(dpi, false, true);
            assert!(layout.width >= 368 && layout.height >= 154);
            assert!(layout.update_btn.right < layout.whats_new_btn.left);
            assert_eq!(
                layout.hit_test(layout.close.left + 2, layout.close.top + 2),
                Some(UpdatePopupHit::Close)
            );
            assert_eq!(
                layout.hit_test(layout.update_btn.left + 4, layout.update_btn.top + 4),
                Some(UpdatePopupHit::Update)
            );
            assert_eq!(
                layout.hit_test(layout.whats_new_btn.left + 4, layout.whats_new_btn.top + 4),
                Some(UpdatePopupHit::WhatsNew)
            );
            assert_eq!(
                layout.hit_test(layout.disable_link.left + 4, layout.disable_link.top + 4),
                Some(UpdatePopupHit::Disable)
            );
            assert_eq!(layout.hit_test(2, 2), None);

            let decoder_layout = UpdatePopupLayout::measure_with_footer(dpi, false, false);
            assert!(decoder_layout.height < layout.height);
            assert_eq!(
                decoder_layout.hit_test(layout.disable_link.left + 4, layout.disable_link.top + 4),
                None
            );
        }

        // SAFETY: offscreen DIB created and destroyed solely within this test.
        unsafe {
            let layout = UpdatePopupLayout::measure_with_footer(96, false, true);
            let area = rect(0, 0, layout.width, layout.height);
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let bmp = CreateDIBSection(
                dc,
                &BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: layout.width,
                        biHeight: -layout.height,
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                },
                DIB_RGB_COLORS,
                &mut bits,
                None,
                0,
            )
            .expect("popup paint DIB");
            let prev = SelectObject(dc, bmp);
            assert!(paint_update_popup_into(
                dc,
                area,
                &UpdatePopupPaint {
                    layout: &layout,
                    title: "WallpaperLive 0.2.2 is out",
                    subtitle: "You are on 0.2.1. Read what changed, or update now.",
                    update_label: "Update",
                    secondary_label: "What's new",
                    secondary_external: true,
                    footer_label: Some("Don't check for updates"),
                    downloading: false,
                    hover: Some(UpdatePopupHit::WhatsNew),
                    pressed: None,
                    focused: Some(UpdatePopupHit::Update),
                    dpi: 96,
                    glass: false,
                },
            ));
            let _ = GdiFlush();
            let out = std::slice::from_raw_parts(
                bits as *const u32,
                (layout.width * layout.height) as usize,
            );
            let ux = ((layout.update_btn.left + layout.update_btn.right) / 2) as usize;
            let uy = ((layout.update_btn.top + layout.update_btn.bottom) / 2) as usize;
            assert_ne!(out[uy * layout.width as usize + ux] & 0x00FF_FFFF, 0);
            SelectObject(dc, prev);
            let _ = DeleteObject(bmp);
            let _ = DeleteDC(dc);
        }
        clear();
    }

    #[test]
    fn clock_appearance_hsv_and_layout_bounds_stay_clean() {
        assert_eq!(hsv_to_rgb(0.0, 1.0, 1.0), 0x00FF_0000);
        assert_eq!(hsv_to_rgb(1.0 / 3.0, 1.0, 1.0), 0x0000_FF00);
        assert_eq!(hsv_to_rgb(2.0 / 3.0, 1.0, 1.0), 0x0000_00FF);
        assert_eq!(hsv_to_rgb(0.0, 0.0, 1.0), 0x00FF_FFFF);
        let (h, s, v) = rgb_to_hsv(0x00D9_541E);
        let roundtrip = hsv_to_rgb(h, s, v);
        assert!((((roundtrip >> 16) & 255) as i32 - 0xD9).abs() <= 1);
        assert!((((roundtrip >> 8) & 255) as i32 - 0x54).abs() <= 1);
        assert!(((roundtrip & 255) as i32 - 0x1E).abs() <= 1);

        let layout = Layout::new(MIN_CLIENT_WIDTH, MIN_CLIENT_HEIGHT);
        let tab_clock = layout.control(TAB_CLOCK).unwrap();
        let tab_settings = layout.control(TAB_SETTINGS).unwrap();
        let add_btn = layout.control(101).unwrap();
        assert!(tab_clock.left > tab_settings.right && tab_clock.right < add_btn.left);
        for id in [
            CLOCK_ENABLE,
            CLOCK_LOCK,
            CLOCK_BEHIND_ICONS,
            CLOCK_24H,
            CLOCK_REPOSITION,
            CLOCK_RESET_POS,
        ] {
            let area = layout.control(id).unwrap();
            assert!(
                area.left >= layout.settings_preferences_panel.left
                    && area.right <= layout.settings_preferences_panel.right
                    && area.bottom <= layout.settings_preferences_panel.bottom
            );
            assert!(visible_on(Tab::Clock, id));
        }

        let g = clock_appearance_geom(&layout, 96);
        let pick_area = layout.control(CLOCK_PICK_COLOR).unwrap();
        let hex_area = layout.control(CLOCK_HEX_EDIT).unwrap();
        let confirm_area = layout.control(CLOCK_HEX_CONFIRM).unwrap();
        assert!(visible_on(Tab::Clock, CLOCK_PICK_COLOR));
        assert!(visible_on(Tab::Clock, CLOCK_HEX_EDIT));
        assert!(visible_on(Tab::Clock, CLOCK_HEX_CONFIRM));
        assert!(
            hex_area.left >= g.hex_pill.left
                && hex_area.right <= g.hex_pill.right
                && hex_area.top >= g.hex_pill.top
                && hex_area.bottom <= g.hex_pill.bottom
        );
        assert!(
            confirm_area.left > g.hex_pill.right
                && confirm_area.right < g.val_bar.left
                && confirm_area.bottom <= pick_area.top
        );
        assert!(
            g.wheel_r >= 44
                && g.val_bar.bottom <= pick_area.top
                && pick_area.bottom <= layout.settings_resources_panel.bottom
                && pick_area.left >= layout.settings_resources_panel.left
                && pick_area.right <= layout.settings_resources_panel.right
        );
    }

    #[test]
    fn glass_label_compositing_preserves_transparent_background() {
        clear();
        // SAFETY: self-contained offscreen DIB & PaintBuffer created and freed in this test.
        unsafe {
            let w = 220;
            let h = 64;
            let area = rect(0, 0, w, h);
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let bmp = CreateDIBSection(
                dc,
                &BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: w,
                        biHeight: -h,
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                },
                DIB_RGB_COLORS,
                &mut bits,
                None,
                0,
            )
            .expect("label test DIB");
            let prev = SelectObject(dc, bmp);

            let buffer = PaintBuffer::new(dc, area).expect("buffered paint");
            let left_r = rect(0, 0, 110, h);
            let right_r = rect(110, 0, w, h);
            fill(buffer.dc, left_r, BODY);
            fill(buffer.dc, right_r, CARD);
            assert!(buffer.tint_background(left_r, PANEL_ALPHA));
            assert!(buffer.tint_background(right_r, CARD_ALPHA));

            let mut pre_bits = std::ptr::null_mut();
            let mut pre_stride = 0;
            assert!(GdiFlush().as_bool());
            assert!(GetBufferedPaintBits(buffer.handle, &mut pre_bits, &mut pre_stride).is_ok());
            let pre = std::slice::from_raw_parts(
                pre_bits as *const RGBQUAD,
                (pre_stride as usize) * (h as usize),
            );
            // BeginBufferedPaint may return a shared scratch surface wider than `w`; inspect only `0..w`.
            for y in 0..h as usize {
                for x in 0..w as usize {
                    let p = pre[y * pre_stride as usize + x];
                    assert!(
                        p.rgbRed <= p.rgbReserved
                            && p.rgbGreen <= p.rgbReserved
                            && p.rgbBlue <= p.rgbReserved,
                        "pre-label violation at ({x}, {y}) stride={pre_stride}: r={} g={} b={} a={}",
                        p.rgbRed,
                        p.rgbGreen,
                        p.rgbBlue,
                        p.rgbReserved
                    );
                }
            }

            {
                let _guard = TextTargetGuard::push(HTHEME(0), buffer.handle, buffer.area, true);
                label(
                    buffer.dc,
                    "Hi",
                    rect(12, 10, 100, 50),
                    20,
                    true,
                    TEXT,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                );
                label(
                    buffer.dc,
                    "Card",
                    rect(120, 10, 208, 50),
                    20,
                    true,
                    TEXT,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                );
            }

            let mut bp_bits = std::ptr::null_mut();
            let mut stride = 0;
            assert!(GdiFlush().as_bool());
            assert!(GetBufferedPaintBits(buffer.handle, &mut bp_bits, &mut stride).is_ok());
            let out = std::slice::from_raw_parts(
                bp_bits as *const RGBQUAD,
                (stride as usize) * (h as usize),
            );
            // Non-glyph background pixels inside the label boxes must keep PANEL_ALPHA / CARD_ALPHA (never 255 black!).
            let left_bg = &out[48 * stride as usize + 95];
            assert_eq!(left_bg.rgbReserved, PANEL_ALPHA);
            let right_bg = &out[48 * stride as usize + 202];
            assert_eq!(right_bg.rgbReserved, CARD_ALPHA);
            // At least some glyph pixels must have been composited cleanly and stay premultiplied.
            let has_glyph = (12..48).any(|y| {
                (12..90).any(|x| {
                    let px = &out[y * stride as usize + x];
                    px.rgbReserved > 0 && px.rgbRed <= px.rgbReserved
                })
            });
            assert!(has_glyph, "glass label must draw antialiased glyph pixels");
            for y in 0..h as usize {
                for x in 0..w as usize {
                    let p = out[y * stride as usize + x];
                    assert!(
                        p.rgbRed <= p.rgbReserved
                            && p.rgbGreen <= p.rgbReserved
                            && p.rgbBlue <= p.rgbReserved,
                        "all pixels after glass label compositing must stay premultiplied: ({x}, {y}) stride={stride} r={} g={} b={} a={}",
                        p.rgbRed,
                        p.rgbGreen,
                        p.rgbBlue,
                        p.rgbReserved
                    );
                }
            }
            drop(buffer);
            SelectObject(dc, prev);
            let _ = DeleteObject(bmp);
            let _ = DeleteDC(dc);
        }
        clear();
    }

    #[test]
    fn static_text_update_preserves_glass_card_alpha_and_hex_edit_uses_ink() {
        unsafe extern "system" fn ctlcolor_subclass(
            window: HWND,
            message: u32,
            wparam: WPARAM,
            lparam: LPARAM,
            _id: usize,
            _data: usize,
        ) -> LRESULT {
            if matches!(message, WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC)
                && let Some(handled) = unsafe {
                    control_colors(message, HDC(wparam.0 as *mut _), HWND(lparam.0 as *mut _))
                }
            {
                return handled;
            }
            unsafe { DefSubclassProc(window, message, wparam, lparam) }
        }

        clear();
        // SAFETY: test-owned hidden POPUP parent + child controls created and destroyed synchronously.
        unsafe {
            let parent = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                0,
                0,
                280,
                120,
                None,
                None,
                None,
                None,
            )
            .expect("test parent");
            assert!(SetWindowSubclass(parent, Some(ctlcolor_subclass), 992, 0).as_bool());
            let _ = SetPropW(
                parent,
                GLASS_PROPERTY,
                windows::Win32::Foundation::HANDLE(parent.0),
            );
            let cache_lbl = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("Video cache: 49 MB of 2048 MB"),
                WS_CHILD
                    | WS_VISIBLE
                    | WINDOW_STYLE(windows::Win32::System::SystemServices::SS_ENDELLIPSIS.0),
                12,
                12,
                220,
                24,
                parent,
                HMENU(CACHE_INFO as *mut _),
                None,
                None,
            )
            .expect("test cache static");
            prepare_control(cache_lbl).expect("prepare cache static");

            let updated = w!("Video cache: 0 MB of 2048 MB");
            let _ = SetWindowTextW(cache_lbl, windows::core::PCWSTR(updated.as_ptr()));
            assert_eq!(window_text(cache_lbl), "Video cache: 0 MB of 2048 MB");
            assert_ne!(
                GetWindowLongW(cache_lbl, GWL_STYLE) as u32 & WS_VISIBLE.0,
                0
            );

            let layer =
                capture_region_controls(parent, rect(0, 0, 280, 120), &[(CACHE_INFO, cache_lbl)])
                    .expect("captured static layer");
            let bg = layer.pixels[(32 * 280 + 225) as usize];
            assert_eq!((bg >> 24) & 255, u32::from(CARD_ALPHA));

            let hex_edit = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("EDIT"),
                w!("#5D86A8"),
                WS_CHILD | WINDOW_STYLE(ES_CENTER as u32 | ES_AUTOHSCROLL as u32),
                12,
                52,
                84,
                20,
                parent,
                HMENU(CLOCK_HEX_EDIT as *mut _),
                None,
                None,
            )
            .expect("test hex edit");
            prepare_control(hex_edit).expect("prepare hex edit");
            assert_eq!(control_color(CLOCK_HEX_EDIT), INK);

            let dc = CreateCompatibleDC(None);
            let _ = SetBkMode(dc, TRANSPARENT);
            assert!(control_colors(WM_CTLCOLOREDIT, dc, hex_edit).is_some());
            assert_eq!(GetBkColor(dc), rgb(INK));
            let _ = DeleteDC(dc);

            set_child_visible_no_redraw(hex_edit, true);
            assert_ne!(
                GetWindowLongPtrW(hex_edit, GWL_EXSTYLE) & WS_EX_LAYERED.0 as isize,
                0
            );
            set_child_visible_no_redraw(hex_edit, false);
            assert_eq!(
                GetWindowLongPtrW(hex_edit, GWL_EXSTYLE) & WS_EX_LAYERED.0 as isize,
                0
            );

            let _ = RemoveWindowSubclass(parent, Some(ctlcolor_subclass), 992);
            let _ = DestroyWindow(parent);
        }
        clear();
    }

    #[test]
    fn tab_slide_direction_stays_spatially_consistent_across_all_tabs() {
        assert_eq!(tab_slide_direction(Tab::Library, Tab::Settings), -1);
        assert_eq!(tab_slide_direction(Tab::Settings, Tab::Clock), -1);
        assert_eq!(tab_slide_direction(Tab::Library, Tab::Clock), -1);
        assert_eq!(tab_slide_direction(Tab::Clock, Tab::Settings), 1);
        assert_eq!(tab_slide_direction(Tab::Settings, Tab::Library), 1);
        assert_eq!(tab_slide_direction(Tab::Clock, Tab::Library), 1);
        assert_eq!(tab_slide_direction(Tab::Library, Tab::Sources), -1);
        assert_eq!(tab_slide_direction(Tab::Sources, Tab::Library), 1);
        assert_eq!(tab_slide_direction(Tab::Sources, Tab::Settings), -1);
    }

    #[test]
    fn header_tabs_share_consistent_corner_ellipse() {
        for dpi in [96, 144] {
            let expected = control_corner_ellipse(TAB_LIBRARY, dpi);
            assert_eq!(control_corner_ellipse(TAB_SETTINGS, dpi), expected);
            assert_eq!(control_corner_ellipse(TAB_CLOCK, dpi), expected);
        }
    }

    #[test]
    fn box_blur_passes_match_exact_integer_reference() {
        let (w, h, r) = (29i32, 17i32, 5i32);
        let mut src = Vec::with_capacity((w * h) as usize);
        for y in 0..h {
            for x in 0..w {
                let cr = ((x * 37 + y * 19) & 255) as u32;
                let cg = ((x * 13 + y * 53 + 7) & 255) as u32;
                let cb = ((x * 61 + y * 11 + 23) & 255) as u32;
                src.push((cr << 16) | (cg << 8) | cb);
            }
        }
        let denom = (r * 2 + 1) as u32;
        let half = denom / 2;
        let mut ref_h = vec![0u32; (w * h) as usize];
        for y in 0..h {
            for x in 0..w {
                let (mut sr, mut sg, mut sb) = (0u32, 0u32, 0u32);
                for dx in -r..=r {
                    let px = src[(y * w + (x + dx).clamp(0, w - 1)) as usize];
                    sr += (px >> 16) & 255;
                    sg += (px >> 8) & 255;
                    sb += px & 255;
                }
                ref_h[(y * w + x) as usize] = (((sr + half) / denom) << 16)
                    | (((sg + half) / denom) << 8)
                    | ((sb + half) / denom);
            }
        }
        let mut ref_v = vec![0u32; (w * h) as usize];
        for y in 0..h {
            for x in 0..w {
                let (mut sr, mut sg, mut sb) = (0u32, 0u32, 0u32);
                for dy in -r..=r {
                    let px = ref_h[((y + dy).clamp(0, h - 1) * w + x) as usize];
                    sr += (px >> 16) & 255;
                    sg += (px >> 8) & 255;
                    sb += px & 255;
                }
                ref_v[(y * w + x) as usize] = (((sr + half) / denom) << 16)
                    | (((sg + half) / denom) << 8)
                    | ((sb + half) / denom);
            }
        }
        let mut got_h = vec![0u32; (w * h) as usize];
        let mut got_v = vec![0u32; (w * h) as usize];
        box_blur_horizontal(&src, &mut got_h, w, h, r);
        assert_eq!(got_h, ref_h);
        box_blur_vertical(&got_h, &mut got_v, w, h, r);
        assert_eq!(got_v, ref_v);
    }

    #[test]
    fn trim_for_tray_releases_scratch_and_backdrop_caches() {
        let mut src = vec![0x0011_2233u32; 64 * 32];
        let mut dst = vec![0u32; 64 * 32];
        box_blur_vertical(&src, &mut dst, 64, 32, 3);
        src[0] = dst[0];
        trim_for_tray();
        BLUR_ROW_SCRATCH.with(|s| {
            let (r, g, b) = &*s.borrow();
            assert_eq!(r.capacity(), 0);
            assert_eq!(g.capacity(), 0);
            assert_eq!(b.capacity(), 0);
        });
        TRANSITION_BACKDROP.with(|s| {
            let bd = s.borrow();
            assert!(bd.pixels.is_empty());
            assert!(bd.raw_pixels.is_empty());
        });
    }
}
