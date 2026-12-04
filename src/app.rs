use crate::{
    core::{Fit, PauseReasons, Rect, Settings, validate_media},
    desktop::{self, Monitor, Placement, Surface},
    mpv::{self, Event, Mpv},
    visuals,
};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    fs::{self, OpenOptions},
    io::{Read, Write},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    rc::Rc,
    sync::OnceLock,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{
            Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
            Gdi::*,
        },
        Storage::FileSystem::*,
        System::{
            Com::*,
            LibraryLoader::GetModuleHandleW,
            Memory::{GetProcessHeap, HeapCompact},
            Power::*,
            Registry::*,
            RemoteDesktop::*,
            SystemServices::*,
            Threading::*,
        },
        UI::{
            Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
            Controls::{
                BST_CHECKED, DRAWITEMSTRUCT, Dialogs::*, ICC_STANDARD_CLASSES,
                INITCOMMONCONTROLSEX, InitCommonControlsEx,
            },
            HiDpi::*,
            Input::KeyboardAndMouse::{
                EnableWindow, GetDoubleClickTime, GetFocus, GetKeyState, ReleaseCapture,
                SetCapture, SetFocus, TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, TrackMouseEvent,
                VK_CONTROL, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_F6, VK_LEFT, VK_RETURN, VK_RIGHT,
                VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
            },
            Shell::*,
            WindowsAndMessaging::*,
        },
    },
    core::{PCWSTR, PWSTR, w},
};

const ACTION: u32 = WM_APP + 1;
const LAYOUT: u32 = WM_APP + 2;
const POWER: u32 = WM_APP + 3;
const SESSION: u32 = WM_APP + 4;
const DISPLAY: u32 = WM_APP + 5;
const TRAY: u32 = WM_APP + 6;
const TRAY_EVENT: u32 = WM_APP + 7;
const DROP: u32 = WM_APP + 8;
const PICK: usize = 101;
const APPLY: usize = 102;
const PAUSE: usize = 103;
const STOP: usize = 104;
const SCREEN: usize = 105;
const FIT: usize = 106;
const BATTERY: usize = 107;
const STARTUP: usize = 108;
const OPEN: usize = 109;
const EXIT: usize = 110;
const HIDE: usize = 111;
const FILE: usize = 112;
const STATUS: usize = 113;
const THUMBNAIL: u32 = WM_APP + 9;
const PREPARED: u32 = WM_APP + 10;
const UPDATE_READY: u32 = WM_APP + 11;
const UPDATE_RELEASE: usize = visuals::CHECK_UPDATES;
const TRAY_AUDIO: usize = 182;
const POWER_SAVING_STATUS_GUID: windows::core::GUID =
    windows::core::GUID::from_u128(0xE009_58C0_C213_4ACE_AC77_FECC_ED2E_EEA5);
const CONTEXT_MENU: u32 = WM_APP + 12;
const UPDATE_DOWNLOAD: u32 = WM_APP + 13;
const DECODER_DOWNLOAD: u32 = WM_APP + 14;
const FOREGROUND_EVENT: u32 = WM_APP + 15;
const EVENT_SYSTEM_FOREGROUND: u32 = 0x0003;
const EVENT_SYSTEM_MOVESIZEEND: u32 = 0x000B;
const EVENT_SYSTEM_MINIMIZESTART: u32 = 0x0016;
const EVENT_SYSTEM_MINIMIZEEND: u32 = 0x0017;
const WINEVENT_OUTOFCONTEXT: u32 = 0x0000;
const WINEVENT_SKIPOWNPROCESS: u32 = 0x0002;
const CTX_SET: usize = 201;
const CTX_EXPLORER: usize = 202;
const CTX_COPY_PATH: usize = 203;
const CTX_REMOVE: usize = 204;
const CTX_RETRY_THUMBNAIL: usize = 205;
const WALLPAPER_SITES: [(&str, &str); 4] = [
    ("MyLiveWallpapers", "https://mylivewallpapers.com"),
    ("MoeWalls", "https://moewalls.com"),
    ("MotionBGs", "https://motionbgs.com"),
    ("DesktopHut", "https://www.desktophut.com"),
];
const PRODUCT_URL: &str = "https://livelydesk.vercel.app";
const TRANSPARENT_BAR_URL: &str = "https://github.com/Raflyf/TransparentBar/releases/latest";
const SUPPORT_URL: &str = "https://yapp.ink/raflyf";
const SAWERIA_URL: &str = "https://saweria.co/BuyMatcha";
const CLASS: PCWSTR = w!("WallpaperLive.Panel");
const APP_ID: PCWSTR = w!("Raflyf.WallpaperLive");
const RESTORE_BACKDROP_TIMER_ID: usize = 4;
const RESTORE_BACKDROP_MS: u32 = 320;
const ICONIC_PROPERTY: PCWSTR = w!("WallpaperLive.Iconic");
const SIZE_MOVE_PROPERTY: PCWSTR = w!("WallpaperLive.SizeMove");
static TASKBAR: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static WINDOW_EVENT_TARGET: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
static WINDOW_EVENT_PENDING: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

const MAX_DATA_FILE_BYTES: u64 = 1024 * 1024;
const MAX_DEFERRED_APP_MSGS: usize = 256;

thread_local! {
    static CLOCK_DRAG: Cell<Option<visuals::ClockDragTarget>> = const { Cell::new(None) };
    static HEX_EDIT_SYNC: Cell<bool> = const { Cell::new(false) };
    static ACTIVE_APP: RefCell<Option<(HWND, Rc<RefCell<App>>)>> = const { RefCell::new(None) };
    static DEFERRED_APP_MSGS: RefCell<VecDeque<(u32, WPARAM, LPARAM)>> =
        const { RefCell::new(VecDeque::new()) };
    static PENDING_DROPS: RefCell<VecDeque<Option<PathBuf>>> =
        const { RefCell::new(VecDeque::new()) };
    static APP_SHOULD_QUIT: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn internal_action_token() -> isize {
    static TOKEN: OnceLock<isize> = OnceLock::new();
    *TOKEN.get_or_init(|| {
        let mut bytes = [0u8; std::mem::size_of::<isize>()];
        for _ in 0..8 {
            if crate::update::random_bytes(&mut bytes).is_ok() {
                let value = isize::from_ne_bytes(bytes);
                if value != 0 {
                    return value;
                }
            }
        }
        let fallback = (std::process::id() as usize).wrapping_mul(0x9E37_79B9) ^ 0x5A5A_A5A5;
        if fallback == 0 { 1 } else { fallback as isize }
    })
}

pub(crate) fn is_disallowed_queued_pointer_msg(message: u32) -> bool {
    matches!(
        message,
        WM_NCCALCSIZE
            | WM_WINDOWPOSCHANGING
            | WM_DPICHANGED
            | WM_GETMINMAXINFO
            | WM_POWERBROADCAST
            | WM_DRAWITEM
            | WM_MEASUREITEM
    )
}

fn is_valid_lparam_ptr<T>(lparam: LPARAM) -> bool {
    let addr = lparam.0 as usize;
    addr >= 0x10000 && addr.is_multiple_of(std::mem::align_of::<T>())
}

fn action_allowed(wparam: WPARAM, lparam: LPARAM) -> bool {
    lparam.0 == internal_action_token() || (wparam.0 & 0xffff) == OPEN
}

fn read_bounded_utf8(path: &Path, max_bytes: u64) -> std::io::Result<String> {
    if crate::core::is_reparse_point(path)? {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "reparse point rejected",
        ));
    }
    let file = fs::File::open(path)?;
    let mut buf = Vec::new();
    file.take(max_bytes + 1).read_to_end(&mut buf)?;
    if buf.len() as u64 > max_bytes {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "file exceeds maximum allowed size",
        ));
    }
    String::from_utf8(buf).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

fn resolve_data_dir_from(
    override_dir: Option<std::ffi::OsString>,
    local_appdata: Option<std::ffi::OsString>,
) -> Result<PathBuf, String> {
    if let Some(raw) = override_dir.filter(|v| !v.is_empty()) {
        let path = PathBuf::from(raw);
        if crate::core::validate_path_syntax(&path).is_err()
            || !crate::core::is_fixed_or_removable_drive(&path)
            || crate::core::has_reparse_ancestor(&path).unwrap_or(true)
        {
            return Err(
                "WALLPAPERLIVE_DATA_DIR must be an absolute local directory without reparse points"
                    .into(),
            );
        }
        return Ok(path);
    }
    local_appdata
        .filter(|v| !v.is_empty())
        .map(|p| PathBuf::from(p).join("WallpaperLive"))
        .ok_or_else(|| "Windows data directory is unavailable".into())
}

fn is_safe_local_exe(path: &Path, expected_name: &str) -> bool {
    if crate::core::validate_path_syntax(path).is_err()
        || !crate::core::is_fixed_or_removable_drive(path)
    {
        return false;
    }
    let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    name.eq_ignore_ascii_case(expected_name)
        && path.is_file()
        && !crate::core::has_reparse_ancestor(path).unwrap_or(true)
}

fn process_image_path(pid: u32) -> Option<PathBuf> {
    if pid == 0 {
        return None;
    }
    // SAFETY: read-only limited-information process handle closed via Handle RAII guard.
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let handle = Handle(raw);
    let mut buf = vec![0u16; 4096];
    let mut len = buf.len() as u32;
    unsafe {
        QueryFullProcessImageNameW(
            handle.0,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
    }
    .ok()?;
    Some(PathBuf::from(String::from_utf16_lossy(
        &buf[..len as usize],
    )))
}

fn reveal_in_explorer(path: &Path) -> Result<(), String> {
    struct CoGuard(bool);
    impl Drop for CoGuard {
        fn drop(&mut self) {
            if self.0 {
                // SAFETY: balances CoInitializeEx on the same thread.
                unsafe { CoUninitialize() };
            }
        }
    }
    let wide_path = wide(&path.to_string_lossy());
    // SAFETY: invokes standard Shell item reveal API without spawning shell commands via PATH.
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _co = CoGuard(init == S_OK || init == S_FALSE);
        let pidl = ILCreateFromPathW(PCWSTR(wide_path.as_ptr()));
        if pidl.is_null() {
            return Err("Could not locate the file in File Explorer".into());
        }
        let res = SHOpenFolderAndSelectItems(pidl.cast_const(), None, 0);
        ILFree(Some(pidl.cast_const()));
        res.map_err(|_| "Could not open File Explorer for the selected file".to_string())
    }
}

const TB_CMD_STARTUP: usize = 1;
const TB_CMD_ABOUT: usize = 2;
const TB_CMD_EXIT: usize = 3;
const TB_CMD_CONNECTOR: usize = 4;
const TB_CMD_UPDATE: usize = 5;
const TB_CMD_PATTERN: usize = 6;
const TB_CMD_REDUCE_MOTION: usize = 7;
const TB_CMD_SUPPORT: usize = 8;
const TB_PIPE_NAME: &str = r"\\.\pipe\Raflyf.TransparentBar.Menu.v1";
const TB_MAX_RESPONSE_BYTES: usize = 8192;
const TB_MAX_MENU_ITEMS: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
struct DynamicMenuItem {
    id: usize,
    label: String,
    checked: bool,
    separator_before: bool,
}

fn strip_win32_mnemonic(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '&' {
            if chars.peek() == Some(&'&') {
                let _ = chars.next();
                out.push('&');
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn parse_dynamic_menu(raw: &str) -> Result<Vec<DynamicMenuItem>, String> {
    if raw.len() > TB_MAX_RESPONSE_BYTES {
        return Err("TransparentBar menu response exceeded size limit".into());
    }
    let mut lines = raw.lines();
    if lines.next() != Some("v1") {
        return Err("Unsupported TransparentBar menu protocol version".into());
    }
    let mut items = Vec::new();
    let mut seen_ids = std::collections::HashSet::new();
    for line in lines {
        if line.is_empty() || line == "end" {
            break;
        }
        if items.len() >= TB_MAX_MENU_ITEMS {
            return Err("TransparentBar menu exceeded item limit".into());
        }
        let mut parts = line.split('\t');
        let id = parts
            .next()
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|&id| id > 0)
            .ok_or("Invalid TransparentBar menu item id")?;
        let checked = match parts.next() {
            Some("0") => false,
            Some("1") => true,
            _ => return Err("Invalid TransparentBar menu checked flag".into()),
        };
        let separator_before = match parts.next() {
            Some("0") => false,
            Some("1") => true,
            _ => return Err("Invalid TransparentBar menu separator flag".into()),
        };
        let raw_label = parts.next().ok_or("Missing TransparentBar menu label")?;
        if parts.next().is_some() || raw_label.chars().any(char::is_control) {
            return Err("Malformed TransparentBar menu entry".into());
        }
        let label = strip_win32_mnemonic(raw_label).trim().to_owned();
        if label.is_empty() || !seen_ids.insert(id) {
            return Err("Invalid or duplicate TransparentBar menu entry".into());
        }
        items.push(DynamicMenuItem {
            id,
            label,
            checked,
            separator_before,
        });
    }
    if items.is_empty() {
        return Err("TransparentBar returned an empty menu".into());
    }
    Ok(items)
}

fn query_transparentbar_pipe(request: &str, multi_line: bool) -> Result<String, String> {
    let mut file = None;
    for _ in 0..20 {
        match OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(SECURITY_SQOS_PRESENT.0 | SECURITY_IDENTIFICATION.0)
            .open(TB_PIPE_NAME)
        {
            Ok(opened) => {
                file = Some(opened);
                break;
            }
            Err(err) if err.raw_os_error() == Some(231) => {
                std::thread::sleep(Duration::from_millis(15));
            }
            Err(err) => return Err(format!("TransparentBar IPC unavailable: {err}")),
        }
    }
    let mut file = file.ok_or("TransparentBar IPC busy")?;
    file.write_all(request.as_bytes())
        .and_then(|_| file.flush())
        .map_err(|e| format!("Could not send TransparentBar IPC request: {e}"))?;
    let mut resp = Vec::with_capacity(512);
    let mut buf = [0u8; 512];
    loop {
        match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if resp.len() + n > TB_MAX_RESPONSE_BYTES {
                    return Err("TransparentBar IPC response too large".into());
                }
                resp.extend_from_slice(&buf[..n]);
                if multi_line {
                    if resp.ends_with(b"\nend\n") || resp == b"end\n" {
                        break;
                    }
                } else if resp.contains(&b'\n') {
                    break;
                }
            }
            Err(err) if matches!(err.raw_os_error(), Some(109 | 233)) => break,
            Err(err) => return Err(format!("Could not read TransparentBar IPC response: {err}")),
        }
    }
    String::from_utf8(resp).map_err(|_| "TransparentBar IPC returned invalid UTF-8".into())
}

#[inline]
fn target_mpv_pause(logical_pause: bool, still_image: bool) -> bool {
    logical_pause || still_image
}

#[inline]
fn is_playback_paused(
    loaded: bool,
    requested_pause: bool,
    actual_pause: bool,
    still_image: bool,
) -> bool {
    loaded && (requested_pause || (actual_pause && !still_image))
}

fn sound_button_label(audio_enabled: bool, audio_volume: u8) -> String {
    if !audio_enabled || audio_volume == 0 {
        "Sound: Off".to_owned()
    } else {
        format!("Sound: {audio_volume}%")
    }
}

fn tray_menu_items(
    manual_paused: bool,
    audio_enabled: bool,
    audio_volume: u8,
    is_store: bool,
) -> Vec<(usize, &'static str)> {
    let mut items = Vec::with_capacity(6);
    items.push((OPEN, "Open controls"));
    items.push((PAUSE, if manual_paused { "Resume" } else { "Pause" }));
    items.push((
        TRAY_AUDIO,
        if audio_enabled && audio_volume > 0 {
            "Turn sound off"
        } else {
            "Turn sound on"
        },
    ));
    items.push((STOP, "Stop wallpaper"));
    if !is_store {
        items.push((UPDATE_RELEASE, "Check for updates"));
    }
    items.push((EXIT, "Exit"));
    items
}

#[derive(Clone, Debug, Default)]
struct SlideshowClock {
    elapsed: Duration,
    last_tick: Option<Instant>,
}

impl SlideshowClock {
    fn reset(&mut self) {
        self.elapsed = Duration::ZERO;
        self.last_tick = None;
    }

    fn record(&mut self, playing: bool, now: Instant, interval: Option<Duration>) -> bool {
        let Some(interval) = interval else {
            self.reset();
            return false;
        };
        if !playing {
            self.last_tick = None;
            return false;
        }
        if let Some(prev) = self.last_tick {
            self.elapsed = self
                .elapsed
                .saturating_add(now.saturating_duration_since(prev));
        }
        self.last_tick = Some(now);
        if self.elapsed >= interval {
            self.elapsed = Duration::ZERO;
            self.last_tick = Some(now);
            true
        } else {
            false
        }
    }
}

fn pick_next_slideshow_wallpaper(
    pool: &[PathBuf],
    current: Option<&Path>,
    shuffle: bool,
    pick_random: impl FnOnce(usize) -> usize,
) -> Option<PathBuf> {
    if pool.len() < 2 {
        return None;
    }
    let current_idx = current.and_then(|cur| pool.iter().position(|p| p == cur));
    if shuffle {
        let choices = if current_idx.is_some() {
            pool.len() - 1
        } else {
            pool.len()
        };
        let chosen = pick_random(choices) % choices;
        let idx = match current_idx {
            Some(cur) if chosen >= cur => chosen + 1,
            _ => chosen,
        };
        pool.get(idx).cloned()
    } else {
        let idx = current_idx.map_or(0, |cur| (cur + 1) % pool.len());
        pool.get(idx).cloned()
    }
}

fn random_index(bound: usize) -> usize {
    if bound <= 1 {
        return 0;
    }
    let mut bytes = [0u8; 8];
    if crate::update::random_bytes(&mut bytes).is_ok() {
        (u64::from_le_bytes(bytes) as usize) % bound
    } else {
        0
    }
}

fn format_display_badge(
    displays: &[usize],
    total_monitors: usize,
    distinct_paths: usize,
) -> String {
    if total_monitors <= 1 || (distinct_paths <= 1 && displays.len() >= total_monitors) {
        return "Active".to_owned();
    }
    match displays {
        [] => "Active".to_owned(),
        [only] => format!("Display {only}"),
        [a, b] => format!("D{a}, D{b}"),
        [a, b, rest @ ..] => format!("D{a}, D{b} +{}", rest.len()),
    }
}

#[inline]
fn library_delete_shortcut_allowed(
    tab: visuals::Tab,
    is_edit_focus: bool,
    has_marked: bool,
    vk: u16,
) -> bool {
    tab == visuals::Tab::Library && !is_edit_focus && has_marked && vk == VK_DELETE.0
}

fn parse_open_file_names(buf: &[u16]) -> Vec<PathBuf> {
    let mut parts = Vec::new();
    let mut start = 0usize;
    while start < buf.len() {
        let rel_end = buf[start..]
            .iter()
            .position(|&u| u == 0)
            .unwrap_or(buf.len() - start);
        if rel_end == 0 {
            break;
        }
        parts.push(String::from_utf16_lossy(&buf[start..start + rel_end]));
        start += rel_end + 1;
    }
    match parts.as_slice() {
        [] => Vec::new(),
        [single] => vec![PathBuf::from(single)],
        [dir, files @ ..] => {
            let base = Path::new(dir);
            files.iter().map(|name| base.join(name)).collect()
        }
    }
}

fn parse_hex_color(raw: &str) -> Option<u32> {
    let trimmed = raw.trim();
    let hex = trimmed.strip_prefix('#').unwrap_or(trimmed);
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(hex, 16)
        .ok()
        .map(|value| value & 0x00FF_FFFF)
}

fn find_transparentbar_window(expected_exe: &Path) -> Option<HWND> {
    let expected = fs::canonicalize(expected_exe).ok()?;
    // SAFETY: read-only class lookup + PID image verification against canonical local exe path.
    let hwnd = unsafe { FindWindowW(w!("TransparentBar.Window"), None) }
        .ok()
        .filter(|h| !h.0.is_null())?;
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    let actual = process_image_path(pid).and_then(|p| fs::canonicalize(p).ok())?;
    actual
        .to_string_lossy()
        .eq_ignore_ascii_case(&expected.to_string_lossy())
        .then_some(hwnd)
}

fn read_hkcu_dword(subkey: PCWSTR, name: PCWSTR, fallback: bool) -> bool {
    let mut data = [0u32; 1];
    let mut bytes = std::mem::size_of_val(&data) as u32;
    // SAFETY: read-only HKCU DWORD query on static subkey/value names.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey,
            name,
            RRF_RT_REG_DWORD,
            None,
            Some(data.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    if status == ERROR_FILE_NOT_FOUND || status.is_err() {
        return fallback;
    }
    data[0] != 0
}

fn build_transparentbar_entries(
    connector: bool,
    startup: bool,
    pattern: bool,
    reduce_motion: bool,
) -> [crate::tray::MenuEntry<'static>; 8] {
    [
        crate::tray::MenuEntry {
            id: TB_CMD_CONNECTOR,
            label: "Taskbar connector",
            checked: connector,
            separator_before: false,
        },
        crate::tray::MenuEntry {
            id: TB_CMD_STARTUP,
            label: "Run at sign-in",
            checked: startup,
            separator_before: false,
        },
        crate::tray::MenuEntry {
            id: TB_CMD_PATTERN,
            label: "Connector pattern",
            checked: pattern,
            separator_before: false,
        },
        crate::tray::MenuEntry {
            id: TB_CMD_REDUCE_MOTION,
            label: "Reduce connector animation",
            checked: reduce_motion,
            separator_before: false,
        },
        crate::tray::MenuEntry {
            id: TB_CMD_UPDATE,
            label: "Check for updates",
            checked: false,
            separator_before: true,
        },
        crate::tray::MenuEntry {
            id: TB_CMD_ABOUT,
            label: "About / license",
            checked: false,
            separator_before: false,
        },
        crate::tray::MenuEntry {
            id: TB_CMD_SUPPORT,
            label: "Buy me a coffee",
            checked: false,
            separator_before: false,
        },
        crate::tray::MenuEntry {
            id: TB_CMD_EXIT,
            label: "Exit TransparentBar",
            checked: false,
            separator_before: false,
        },
    ]
}

fn transparentbar_menu_entries() -> [crate::tray::MenuEntry<'static>; 8] {
    let connector = read_hkcu_dword(w!(r"Software\TransparentBar"), w!("TaskbarConnector"), true);
    let startup = read_hkcu_string(
        w!(r"Software\Microsoft\Windows\CurrentVersion\Run"),
        w!("TransparentBar"),
    )
    .is_some();
    let pattern = read_hkcu_dword(w!(r"Software\TransparentBar"), w!("TaskbarPattern"), true);
    let reduce_motion = read_hkcu_dword(w!(r"Software\TransparentBar"), w!("ReduceMotion"), false);
    build_transparentbar_entries(connector, startup, pattern, reduce_motion)
}

fn playback_position(playback: &Playback) -> Option<f64> {
    playback
        .player
        .property(c"time-pos")
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|p| p.is_finite() && *p >= 0.0)
}
fn effective_source_fps(info: Option<&crate::cache::Prepared>, playback: &Playback) -> f64 {
    info.map(|p| p.fps)
        .filter(|f| f.is_finite() && *f > 0.0)
        .or_else(|| {
            playback
                .player
                .property(c"container-fps")
                .and_then(|s| s.parse::<f64>().ok())
                .filter(|f| f.is_finite() && *f > 0.0)
        })
        .unwrap_or(0.0)
}
fn is_page_control(id: usize) -> bool {
    (visuals::TILE_BASE..visuals::TILE_BASE + 9).contains(&id)
        || matches!(id, visuals::PREVIOUS | visuals::NEXT | visuals::PAGE)
}
fn format_codec_label(raw: &str) -> Option<String> {
    let token = raw
        .trim()
        .split(|c: char| c.is_whitespace() || c == '(' || c == ',')
        .find(|part| !part.is_empty())?;
    let label = match token.to_ascii_lowercase().as_str() {
        "h264" | "avc" | "avc1" => "H.264".into(),
        "hevc" | "h265" | "hvc1" | "hev1" => "HEVC".into(),
        "av1" | "av01" | "libaom-av1" | "dav1d" => "AV1".into(),
        "vp9" | "vp09" => "VP9".into(),
        "vp8" => "VP8".into(),
        "prores" => "ProRes".into(),
        "mjpeg" => "MJPEG".into(),
        "png" => "PNG".into(),
        "apng" => "APNG".into(),
        "webp" => "WebP".into(),
        "gif" => "GIF".into(),
        "jpg" | "jpeg" => "JPEG".into(),
        "bmp" => "BMP".into(),
        other if other.is_ascii() && other.len() <= 16 => other.to_ascii_uppercase(),
        _ => return None,
    };
    Some(label)
}
fn read_playback_specs(
    player: &Mpv,
    source_path: &Path,
    playing_path: &Path,
) -> (Option<u32>, Option<u32>, PlaybackSpecs) {
    let parse_dim = |name: &std::ffi::CStr| {
        player
            .property(name)
            .and_then(|s| s.parse::<u32>().ok())
            .filter(|&v| v > 0)
    };
    let width = parse_dim(c"video-params/w").or_else(|| parse_dim(c"video-out-params/dw"));
    let height = parse_dim(c"video-params/h").or_else(|| parse_dim(c"video-out-params/dh"));
    let track_count = player
        .property(c"track-list/count")
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0)
        .clamp(0.0, 256.0) as usize;
    let mut raw_codec = None;
    let mut has_audio = false;
    let mut still_image = false;
    let mut prop_buf = Vec::with_capacity(32);
    for i in 0..track_count {
        let mut prop = |suffix: &str| -> Option<String> {
            prop_buf.clear();
            let _ = write!(&mut prop_buf, "track-list/{i}/{suffix}\0");
            std::ffi::CStr::from_bytes_with_nul(&prop_buf)
                .ok()
                .and_then(|c| player.property(c))
        };
        match prop("type").as_deref() {
            Some("audio") => has_audio = true,
            Some("video") if prop("selected").as_deref() == Some("yes") => {
                still_image |= prop("image").as_deref() == Some("yes")
                    || prop("albumart").as_deref() == Some("yes");
                if raw_codec.is_none() {
                    raw_codec = prop("codec");
                }
            }
            _ => {}
        }
    }
    let codec = raw_codec
        .or_else(|| player.property(c"video-codec"))
        .or_else(|| {
            source_path
                .extension()
                .and_then(|s| s.to_str())
                .map(str::to_owned)
        })
        .and_then(|c| format_codec_label(&c));
    let gamma = player
        .property(c"video-out-params/gamma")
        .or_else(|| player.property(c"video-dec-params/gamma"));
    let sig_peak = player
        .property(c"video-out-params/sig-peak")
        .or_else(|| player.property(c"video-dec-params/sig-peak"))
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);
    let hdr = matches!(
        gamma.as_deref(),
        Some("pq" | "hlg" | "st2084" | "smpte2084")
    ) || (sig_peak.is_finite() && sig_peak > 1.0);
    let duration_secs = if still_image {
        None
    } else {
        player
            .property(c"duration")
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|d| d.is_finite() && *d > 0.0)
    };
    let file_bytes = fs::metadata(source_path)
        .or_else(|_| fs::metadata(playing_path))
        .ok()
        .map(|m| m.len())
        .filter(|&b| b > 0);
    (
        width,
        height,
        PlaybackSpecs {
            codec,
            duration_secs,
            file_bytes,
            has_audio,
            hdr,
            still_image,
        },
    )
}
fn format_fps_value(fps: f64) -> String {
    if !fps.is_finite() || fps <= 0.0 {
        return String::new();
    }
    if (fps - fps.round()).abs() < 0.01 {
        format!("{:.0}", fps.round())
    } else {
        let mut s = format!("{fps:.2}");
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
        s
    }
}
fn format_fps_summary(source_fps: f64, limit_fps: u32, still_image: bool) -> String {
    if still_image {
        return "Still image".into();
    }
    if !source_fps.is_finite() || source_fps <= 0.0 {
        return format!("Limit {limit_fps} FPS");
    }
    let limit = f64::from(limit_fps);
    let actual = format_fps_value(source_fps);
    if (source_fps - limit).abs() <= 0.05 {
        format!("{actual} FPS")
    } else if source_fps < limit {
        format!("{actual} FPS native (limit {limit_fps})")
    } else {
        format!("{limit_fps} FPS capped (source {actual})")
    }
}
fn format_duration(secs: f64) -> String {
    let total = secs.round().max(1.0) as u64;
    if total >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            total / 3600,
            (total % 3600) / 60,
            total % 60
        )
    } else {
        format!("{}:{:02}", total / 60, total % 60)
    }
}
fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}
fn format_playback_specs(
    info: &crate::cache::Prepared,
    specs: Option<&PlaybackSpecs>,
    limit_fps: u32,
    include_note: bool,
) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(64);
    let push_sep = |buf: &mut String| {
        if !buf.is_empty() {
            buf.push_str(", ");
        }
    };
    if info.width > 0 && info.height > 0 {
        let _ = write!(out, "{}x{}", info.width, info.height);
    }
    push_sep(&mut out);
    out.push_str(&format_fps_summary(
        info.fps,
        limit_fps,
        specs.is_some_and(|s| s.still_image),
    ));
    match (
        specs.and_then(|s| s.codec.as_deref()),
        specs.is_some_and(|s| s.hdr),
    ) {
        (Some(codec), true) => {
            push_sep(&mut out);
            let _ = write!(out, "{codec} HDR");
        }
        (Some(codec), false) => {
            push_sep(&mut out);
            out.push_str(codec);
        }
        (None, true) => {
            push_sep(&mut out);
            out.push_str("HDR");
        }
        (None, false) => {}
    }
    if let Some(secs) = specs.and_then(|s| s.duration_secs) {
        push_sep(&mut out);
        out.push_str(&format_duration(secs));
    }
    if let Some(bytes) = specs.and_then(|s| s.file_bytes) {
        push_sep(&mut out);
        out.push_str(&format_bytes(bytes));
    }
    if specs.is_some_and(|s| s.has_audio) {
        push_sep(&mut out);
        out.push_str("Audio");
    }
    if include_note && !info.note.is_empty() {
        push_sep(&mut out);
        out.push_str(&info.note);
    }
    out
}
fn dormant_grace(reasons: &PauseReasons) -> Option<Duration> {
    if reasons.locked
        || reasons.remote
        || reasons.disconnected
        || reasons.suspended
        || reasons.display_off
    {
        Some(Duration::from_secs(3))
    } else {
        None
    }
}

#[inline]
fn can_recover_while_paused(reasons: &PauseReasons) -> bool {
    dormant_grace(reasons).is_none()
}

fn monitors_match(a: &[Monitor], b: &[Monitor]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x.name == y.name
                && x.rect == y.rect
                && x.work_rect == y.work_rect
                && x.primary == y.primary
        })
}
fn is_shell_class(class: &[u16]) -> bool {
    const SHELL: [&str; 8] = [
        "Progman",
        "WorkerW",
        "Shell_TrayWnd",
        "Shell_SecondaryTrayWnd",
        "NotifyIconOverflowWindow",
        "EdgeUiInputTopWndClass",
        "Shell_InputSwitchTopLevelWindow",
        "ForegroundStaging",
    ];
    SHELL.iter().any(|name| {
        class.len() == name.len() && class.iter().copied().eq(name.bytes().map(u16::from))
    })
}

fn collect_occluding_windows_into(windows: &mut Vec<(Rect, bool)>) {
    struct EnumState<'a> {
        self_pid: u32,
        windows: &'a mut Vec<(Rect, bool)>,
    }
    unsafe extern "system" fn callback(hwnd: HWND, data: LPARAM) -> BOOL {
        // SAFETY: synchronous top-level EnumWindows callback; state lives on caller stack.
        unsafe {
            let state = &mut *(data.0 as *mut EnumState<'_>);
            if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
                return BOOL(1);
            }
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == 0 || pid == state.self_pid {
                return BOOL(1);
            }
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            if ex & (WS_EX_TOOLWINDOW.0 | WS_EX_TRANSPARENT.0 | WS_EX_NOACTIVATE.0) != 0 {
                return BOOL(1);
            }
            if ex & WS_EX_LAYERED.0 != 0 {
                let mut alpha = 0u8;
                let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS::default();
                if GetLayeredWindowAttributes(hwnd, None, Some(&mut alpha), Some(&mut flags))
                    .is_err()
                    || flags.contains(LWA_COLORKEY)
                    || (flags.contains(LWA_ALPHA) && alpha < 250)
                {
                    return BOOL(1);
                }
            }
            let mut cloaked = 0u32;
            if DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED,
                (&mut cloaked as *mut u32).cast(),
                std::mem::size_of::<u32>() as u32,
            )
            .is_ok()
                && cloaked != 0
            {
                return BOOL(1);
            }
            let mut class = [0u16; 64];
            let n = GetClassNameW(hwnd, &mut class).clamp(0, class.len() as i32) as usize;
            if is_shell_class(&class[..n]) {
                return BOOL(1);
            }
            let mut rect = RECT::default();
            let got_bounds = DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                (&mut rect as *mut RECT).cast(),
                std::mem::size_of::<RECT>() as u32,
            )
            .is_ok()
                || GetWindowRect(hwnd, &mut rect).is_ok();
            if !got_bounds || rect.right <= rect.left || rect.bottom <= rect.top {
                return BOOL(1);
            }
            let area = Rect {
                left: rect.left,
                top: rect.top,
                right: rect.right,
                bottom: rect.bottom,
            };
            state.windows.push((area, IsZoomed(hwnd).as_bool()));
            BOOL(1)
        }
    }
    windows.clear();
    let mut state = EnumState {
        self_pid: std::process::id(),
        windows,
    };
    // SAFETY: EnumWindows completes synchronously before `state` drops.
    unsafe {
        let _ = EnumWindows(
            Some(callback),
            LPARAM((&mut state as *mut EnumState<'_>) as isize),
        );
    }
}

unsafe extern "system" fn foreground_win_event_proc(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    let target = WINDOW_EVENT_TARGET.load(std::sync::atomic::Ordering::Acquire);
    if target != 0
        && !WINDOW_EVENT_PENDING.swap(true, std::sync::atomic::Ordering::AcqRel)
        // SAFETY: controller HWND outlives WinEventHookGuard and ignores invalid post on teardown.
        && unsafe { PostMessageW(HWND(target as *mut _), FOREGROUND_EVENT, WPARAM(0), LPARAM(0)) }
            .is_err()
    {
        WINDOW_EVENT_PENDING.store(false, std::sync::atomic::Ordering::Release);
    }
}

struct WindowHookGuard {
    hooks: Vec<HWINEVENTHOOK>,
}

impl WindowHookGuard {
    fn install(hwnd: HWND) -> Self {
        WINDOW_EVENT_PENDING.store(false, std::sync::atomic::Ordering::Release);
        WINDOW_EVENT_TARGET.store(hwnd.0 as isize, std::sync::atomic::Ordering::Release);
        let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
        let mut hooks = Vec::with_capacity(3);
        // SAFETY: out-of-context WinEvent hooks owned and unhooked on UI thread via Drop.
        unsafe {
            for (min_ev, max_ev) in [
                (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
                (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
                (EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND),
            ] {
                let hook = SetWinEventHook(
                    min_ev,
                    max_ev,
                    None,
                    Some(foreground_win_event_proc),
                    0,
                    0,
                    flags,
                );
                if !hook.0.is_null() {
                    hooks.push(hook);
                }
            }
        }
        Self { hooks }
    }
}

impl Drop for WindowHookGuard {
    fn drop(&mut self) {
        WINDOW_EVENT_TARGET.store(0, std::sync::atomic::Ordering::Release);
        WINDOW_EVENT_PENDING.store(false, std::sync::atomic::Ordering::Release);
        for hook in self.hooks.drain(..) {
            // SAFETY: UI thread unhooks handles registered in WindowHookGuard::install.
            unsafe {
                let _ = UnhookWinEvent(hook);
            }
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}
fn native_error(error: windows::core::Error) -> String {
    error.to_string()
}
fn copy_to_clipboard(hwnd: HWND, text: &str) -> Result<(), String> {
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
    struct ClipboardGuard;
    impl Drop for ClipboardGuard {
        fn drop(&mut self) {
            // SAFETY: balances successful OpenClipboard on all exit paths.
            unsafe {
                let _ = CloseClipboard();
            }
        }
    }
    let wide = wide(text);
    let bytes = wide.len() * std::mem::size_of::<u16>();
    unsafe {
        OpenClipboard(hwnd).map_err(native_error)?;
        let _guard = ClipboardGuard;
        let _ = EmptyClipboard();
        let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes).map_err(native_error)?;
        let ptr = GlobalLock(hmem);
        if ptr.is_null() {
            let _ = GlobalFree(hmem);
            return Err("Could not lock clipboard memory".into());
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr.cast(), wide.len());
        let _ = GlobalUnlock(hmem);
        if SetClipboardData(13, HANDLE(hmem.0)).is_err() {
            let _ = GlobalFree(hmem);
            return Err("Could not set clipboard data".into());
        }
        Ok(())
    }
}

#[derive(Debug, PartialEq, Eq)]
enum TrayEvent {
    Open,
    Menu,
    Update,
}
fn tray_event(payload: u32) -> Option<TrayEvent> {
    if payload >> 16 != 1 {
        return None;
    }
    match payload & 0xffff {
        NIN_SELECT | 1025 => Some(TrayEvent::Open),
        WM_CONTEXTMENU => Some(TrayEvent::Menu),
        NIN_BALLOONUSERCLICK => Some(TrayEvent::Update),
        _ => None,
    }
}

struct Icon(HICON);
impl Icon {
    fn load(size: i32) -> Result<Self, String> {
        // SAFETY: bundled PNG is immutable; this handle has one owner until its window is gone.
        unsafe {
            CreateIconFromResourceEx(
                include_bytes!("../assets/wallpaperlive.png"),
                true,
                0x00030000,
                size,
                size,
                LR_DEFAULTCOLOR,
            )
        }
        .map(Self)
        .map_err(native_error)
    }
}
impl Drop for Icon {
    fn drop(&mut self) {
        // SAFETY: icons outlive the panel and tray, and are not shared system resources.
        unsafe {
            let _ = DestroyIcon(self.0);
        }
    }
}

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: owned native handle, never closed by another object.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
struct PlaybackSpecs {
    codec: Option<String>,
    duration_secs: Option<f64>,
    file_bytes: Option<u64>,
    has_audio: bool,
    hdr: bool,
    still_image: bool,
}
struct Playback {
    player: Mpv,
    surface: Surface,
    path: PathBuf,
    audio_enabled: bool,
    audio_volume: u8,
    display_size: (i32, i32),
    specs: PlaybackSpecs,
}
struct Dormant {
    path: PathBuf,
    position: f64,
}
struct DisplayState {
    monitor: String,
    pause_reason: Option<&'static str>,
    playback: Option<Playback>,
    actual_pause: bool,
    requested_pause: bool,
    loaded: bool,
    load_request: u64,
    load_entry: Option<i64>,
    file_loaded: Option<i64>,
    video_ready: Option<i64>,
    loading_since: Option<Instant>,
    recovery: Option<(Instant, u8, PathBuf)>,
    preparation: Option<(PathBuf, (u32, u32), u32)>,
    preparation_thread: Option<(
        std::sync::Arc<std::sync::atomic::AtomicBool>,
        std::thread::JoinHandle<()>,
    )>,
    preparation_id: u64,
    preparation_rx: std::sync::mpsc::Receiver<(u64, Result<crate::cache::Prepared, String>)>,
    preparation_tx: std::sync::mpsc::Sender<(u64, Result<crate::cache::Prepared, String>)>,
    prepared_waiting: Option<(Instant, PathBuf, crate::cache::Prepared)>,
    playback_info: Option<crate::cache::Prepared>,
    dormant: Option<Dormant>,
    resume_position: f64,
    paused_since: Option<Instant>,
    pause_trimmed: bool,
}
impl DisplayState {
    fn new(monitor: String) -> Self {
        let (preparation_tx, preparation_rx) = std::sync::mpsc::channel();
        Self {
            monitor,
            pause_reason: None,
            playback: None,
            actual_pause: false,
            requested_pause: false,
            loaded: false,
            load_request: 0,
            load_entry: None,
            file_loaded: None,
            video_ready: None,
            loading_since: None,
            recovery: None,
            preparation: None,
            preparation_thread: None,
            preparation_id: 0,
            preparation_rx,
            preparation_tx,
            prepared_waiting: None,
            playback_info: None,
            dormant: None,
            resume_position: 0.0,
            paused_since: None,
            pause_trimmed: false,
        }
    }
    fn active(&self) -> bool {
        self.playback.is_some()
            || self.preparation.is_some()
            || self.recovery.is_some()
            || self.dormant.is_some()
            || self.preparation_thread.is_some()
            || self.prepared_waiting.is_some()
    }
}
impl Drop for DisplayState {
    fn drop(&mut self) {
        if let Some((cancelled, worker)) = self.preparation_thread.take() {
            cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
            let _ = worker.join();
        }
    }
}
struct App {
    hwnd: HWND,
    controls: Vec<(usize, HWND)>,
    font: HFONT,
    icon: Icon,
    small_icon: Icon,
    monitors: Vec<Monitor>,
    settings: Settings,
    selected: Option<PathBuf>,
    config: PathBuf,
    config_valid: bool,
    playback: Option<Playback>,
    displays: Vec<DisplayState>,
    multi_dispatch: bool,
    active_monitor: Option<String>,
    audio_monitor: Option<String>,
    cache_busy: bool,
    reasons: PauseReasons,
    actual_pause: bool,
    requested_pause: bool,
    loaded: bool,
    load_request: u64,
    load_entry: Option<i64>,
    file_loaded: Option<i64>,
    video_ready: Option<i64>,
    loading_since: Option<Instant>,
    recovery: Option<(Instant, u8, PathBuf)>,
    power: Vec<HPOWERNOTIFY>,
    tray_present: bool,
    update_tag: Option<String>,
    update_manual: bool,
    update_popup_dismissed: bool,
    #[cfg_attr(feature = "store", allow(dead_code))]
    update_tx: std::sync::mpsc::Sender<Result<Option<String>, String>>,
    update_rx: std::sync::mpsc::Receiver<Result<Option<String>, String>>,
    update_thread: Option<(
        std::sync::Arc<std::sync::atomic::AtomicBool>,
        std::thread::JoinHandle<()>,
    )>,
    #[cfg_attr(feature = "store", allow(dead_code))]
    update_download_tx: std::sync::mpsc::Sender<crate::update::DownloadEvent>,
    update_download_rx: std::sync::mpsc::Receiver<crate::update::DownloadEvent>,
    update_download_thread: Option<(
        std::sync::Arc<std::sync::atomic::AtomicBool>,
        std::thread::JoinHandle<()>,
    )>,
    #[cfg_attr(feature = "store", allow(dead_code))]
    decoder_download_tx: std::sync::mpsc::Sender<crate::update::DownloadEvent>,
    decoder_download_rx: std::sync::mpsc::Receiver<crate::update::DownloadEvent>,
    decoder_download_thread: Option<(
        std::sync::Arc<std::sync::atomic::AtomicBool>,
        std::thread::JoinHandle<()>,
    )>,
    decoder_download_status: Option<String>,
    pending_decoder_apply: Option<PathBuf>,
    error: Option<String>,
    library: Vec<PathBuf>,
    folder_filter: Option<PathBuf>,
    search: String,
    sort: crate::library::Sort,
    folder_roots: Vec<PathBuf>,
    excluded_files: Vec<PathBuf>,
    marked: Vec<PathBuf>,
    preparation: Option<(PathBuf, (u32, u32), u32)>,
    preparation_thread: Option<(
        std::sync::Arc<std::sync::atomic::AtomicBool>,
        std::thread::JoinHandle<()>,
    )>,
    preparation_id: u64,
    preparation_rx: std::sync::mpsc::Receiver<(u64, Result<crate::cache::Prepared, String>)>,
    preparation_tx: std::sync::mpsc::Sender<(u64, Result<crate::cache::Prepared, String>)>,
    prepared_waiting: Option<(Instant, PathBuf, crate::cache::Prepared)>,
    playback_info: Option<crate::cache::Prepared>,
    dormant: Option<Dormant>,
    resume_position: f64,
    paused_since: Option<Instant>,
    pause_trimmed: bool,
    window_snapshot_valid: bool,
    occluding_buf: Vec<(Rect, bool)>,
    timer_interval_ms: u32,
    wts_tick: u8,
    status_cache: std::cell::RefCell<(String, &'static str, String, Option<bool>)>,
    status_dirty: std::cell::Cell<bool>,
    slideshow_clock: SlideshowClock,
    last_folder_sync: Option<Instant>,
    display_settle_until: Option<Instant>,
    page: usize,
    tab: visuals::Tab,
    thumbnail_pending: Option<PathBuf>,
    thumbnail_thread: Option<(
        std::sync::Arc<std::sync::atomic::AtomicBool>,
        std::thread::JoinHandle<()>,
    )>,
    thumbnail_failed: std::collections::HashSet<PathBuf>,
    thumbnail_rx: std::sync::mpsc::Receiver<(PathBuf, Result<Vec<u8>, String>)>,
    thumbnail_tx: std::sync::mpsc::Sender<(PathBuf, Result<Vec<u8>, String>)>,
    last_tile_click: Option<(usize, Instant)>,
    layout_state: Option<(i32, i32, i32)>,
}
impl App {
    fn swap_display(&mut self, state: &mut DisplayState) {
        macro_rules! swap { ($($field:ident),+ $(,)?) => { $(std::mem::swap(&mut self.$field, &mut state.$field);)+ }; }
        swap!(
            playback,
            actual_pause,
            requested_pause,
            loaded,
            load_request,
            load_entry,
            file_loaded,
            video_ready,
            loading_since,
            recovery,
            preparation,
            preparation_thread,
            preparation_id,
            preparation_rx,
            preparation_tx,
            prepared_waiting,
            playback_info,
            dormant,
            resume_position,
            paused_since,
            pause_trimmed
        );
    }
    fn with_display<T>(
        &mut self,
        index: usize,
        operation: impl FnOnce(&mut Self) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut state = self.displays.remove(index);
        let monitor = self.active_monitor.replace(state.monitor.clone());
        let dispatch = self.multi_dispatch;
        let busy = self.cache_busy;
        let reasons = self.reasons;
        self.multi_dispatch = true;
        self.cache_busy = self
            .displays
            .iter()
            .any(|display| display.preparation_thread.is_some());
        self.swap_display(&mut state);
        let result = operation(self);
        state.pause_reason = self.reasons.reason();
        self.swap_display(&mut state);
        self.displays.insert(index, state);
        self.active_monitor = monitor;
        self.multi_dispatch = dispatch;
        self.cache_busy = busy;
        self.reasons = reasons;
        result
    }
    fn is_monitor_connected(&self, monitor: &str) -> bool {
        self.monitors.is_empty() || self.monitors.iter().any(|m| m.name == monitor)
    }
    fn target_monitors(&self) -> Vec<String> {
        self.monitors
            .iter()
            .filter(|monitor| self.settings.monitor == "*" || monitor.name == self.settings.monitor)
            .map(|monitor| monitor.name.clone())
            .collect()
    }
    fn active_paths(&self) -> Vec<PathBuf> {
        self.playback
            .iter()
            .map(|p| p.path.clone())
            .chain(self.dormant.iter().map(|d| d.path.clone()))
            .chain(self.displays.iter().filter_map(|d| {
                d.playback
                    .as_ref()
                    .map(|p| p.path.clone())
                    .or_else(|| d.dormant.as_ref().map(|dm| dm.path.clone()))
            }))
            .collect()
    }
    fn active_display_badges(&self) -> Vec<(PathBuf, String)> {
        if !self.displays.is_empty() {
            let mut grouped: Vec<(PathBuf, Vec<usize>)> = Vec::new();
            for (idx, display) in self.displays.iter().enumerate() {
                if !self.is_monitor_connected(&display.monitor) {
                    continue;
                }
                let Some(path) = display
                    .playback
                    .as_ref()
                    .map(|p| &p.path)
                    .or_else(|| display.dormant.as_ref().map(|dm| &dm.path))
                else {
                    continue;
                };
                let display_num = self
                    .monitors
                    .iter()
                    .position(|m| m.name == display.monitor)
                    .unwrap_or(idx)
                    + 1;
                if let Some((_, nums)) = grouped
                    .iter_mut()
                    .find(|(existing, _)| crate::library::same_path(existing, path))
                {
                    if !nums.contains(&display_num) {
                        nums.push(display_num);
                    }
                } else {
                    grouped.push((path.clone(), vec![display_num]));
                }
            }
            let total_monitors = self.monitors.len().max(1);
            let distinct_paths = grouped.len();
            return grouped
                .into_iter()
                .map(|(path, mut nums)| {
                    nums.sort_unstable();
                    let label = format_display_badge(&nums, total_monitors, distinct_paths);
                    (path, label)
                })
                .collect();
        }
        self.playback
            .as_ref()
            .map(|p| p.path.clone())
            .or_else(|| self.dormant.as_ref().map(|d| d.path.clone()))
            .into_iter()
            .map(|path| (path, "Active".to_owned()))
            .collect()
    }
    fn sync_playing_visuals(&self) {
        let entries = self.active_display_badges();
        if visuals::playing_displays(&entries)
            && self.tab == visuals::Tab::Library
            && !self.hwnd.0.is_null()
            && unsafe { IsWindowVisible(self.hwnd).as_bool() && !IsIconic(self.hwnd).as_bool() }
        {
            for i in 0..9 {
                // SAFETY: invalidates owned Library tiles when active monitor badges change.
                unsafe {
                    let _ = InvalidateRect(self.control(visuals::TILE_BASE + i), None, false);
                }
            }
        }
    }
    fn display_audio(&self) -> bool {
        self.settings.audio_enabled
            && (self.active_monitor.is_none() || self.active_monitor == self.audio_monitor)
    }
    fn sync_audio(&mut self) -> Result<(), String> {
        let has_video_display = self.displays.iter().any(|d| {
            self.is_monitor_connected(&d.monitor)
                && d.playback.as_ref().is_some_and(|p| !p.specs.still_image)
        });
        let keep_current = self.audio_monitor.as_ref().is_some_and(|name| {
            self.is_monitor_connected(name)
                && self.displays.iter().any(|d| {
                    &d.monitor == name
                        && d.playback
                            .as_ref()
                            .is_some_and(|p| !has_video_display || !p.specs.still_image)
                })
        });
        if !keep_current {
            self.audio_monitor = self
                .displays
                .iter()
                .find(|d| {
                    self.is_monitor_connected(&d.monitor)
                        && d.playback
                            .as_ref()
                            .is_some_and(|p| p.specs.has_audio && !p.specs.still_image)
                })
                .or_else(|| {
                    self.displays.iter().find(|d| {
                        self.is_monitor_connected(&d.monitor)
                            && d.playback.as_ref().is_some_and(|p| !p.specs.still_image)
                    })
                })
                .or_else(|| {
                    self.displays
                        .iter()
                        .find(|d| self.is_monitor_connected(&d.monitor) && d.playback.is_some())
                })
                .map(|d| d.monitor.clone());
        }
        for display in &mut self.displays {
            if let Some(playback) = &mut display.playback
                && playback.audio_enabled
                && (!self.settings.audio_enabled
                    || self.audio_monitor.as_ref() != Some(&display.monitor))
            {
                playback.player.set_audio(false)?;
                playback.audio_enabled = false;
            }
        }
        for display in &mut self.displays {
            if let Some(playback) = &mut display.playback {
                let enabled = self.settings.audio_enabled
                    && self.settings.audio_volume > 0
                    && self.audio_monitor.as_ref() == Some(&display.monitor);
                if playback.audio_volume != self.settings.audio_volume {
                    playback.player.set_volume(self.settings.audio_volume)?;
                    playback.audio_volume = self.settings.audio_volume;
                }
                if playback.audio_enabled != enabled {
                    playback.player.set_audio(enabled)?;
                    playback.audio_enabled = enabled;
                }
            }
        }
        Ok(())
    }
    fn start_targets(&mut self, source: &Path) -> Result<(), String> {
        let targets = self.target_monitors();
        if targets.is_empty() {
            return Err("No selected display is connected".into());
        }
        if self.settings.monitor == "*" {
            for index in 0..self.displays.len() {
                if !self.is_monitor_connected(&self.displays[index].monitor) {
                    let _ = self.with_display(index, |app| {
                        app.cancel_preparation();
                        app.recovery = None;
                        app.dormant = None;
                        app.release_playback();
                        Ok(())
                    });
                }
            }
            self.displays
                .retain(|d| self.monitors.iter().any(|m| m.name == d.monitor));
            self.settings
                .wallpapers
                .retain(|(m, _)| self.monitors.iter().any(|mon| mon.name == *m));
        }
        if self
            .settings
            .wallpapers
            .iter()
            .map(|(monitor, _)| monitor)
            .chain(targets.iter())
            .collect::<std::collections::HashSet<_>>()
            .len()
            > 64
        {
            return Err("At most 64 display wallpaper assignments can be saved".into());
        }
        if self.audio_monitor.is_none() {
            self.audio_monitor = targets.first().cloned();
        }
        let mut error = None;
        for monitor in targets {
            let index = self
                .displays
                .iter()
                .position(|d| d.monitor == monitor)
                .unwrap_or_else(|| {
                    self.displays.push(DisplayState::new(monitor));
                    self.displays.len() - 1
                });
            if let Err(failure) = self.with_display(index, |app| {
                app.dormant = None;
                app.resume_position = 0.0;
                app.start_path(source)
            }) {
                error = Some(failure);
            }
        }
        self.sync_audio()?;
        self.arm_monitor()?;
        self.refresh_library()?;
        if let Some(error) = error {
            return Err(error);
        }
        Ok(())
    }
    fn active_fallback_wallpaper(&self) -> Option<(PathBuf, f64)> {
        let primary_name = self
            .monitors
            .iter()
            .find(|m| m.primary)
            .map(|m| m.name.as_str());
        let extract = |d: &DisplayState| -> Option<(PathBuf, f64)> {
            d.playback
                .as_ref()
                .map(|p| {
                    (
                        p.path.clone(),
                        playback_position(p).unwrap_or(d.resume_position),
                    )
                })
                .or_else(|| d.dormant.as_ref().map(|dm| (dm.path.clone(), dm.position)))
                .or_else(|| {
                    d.preparation
                        .as_ref()
                        .map(|(p, _, _)| (p.clone(), d.resume_position))
                })
                .or_else(|| {
                    d.recovery
                        .as_ref()
                        .map(|(_, _, p)| (p.clone(), d.resume_position))
                })
        };
        if let Some(primary) = primary_name
            && let Some(found) = self
                .displays
                .iter()
                .find(|d| d.monitor == primary)
                .and_then(extract)
        {
            return Some(found);
        }
        if let Some(found) = self.displays.iter().find_map(extract) {
            return Some(found);
        }
        if let Some(playback) = &self.playback {
            return Some((
                playback.path.clone(),
                playback_position(playback).unwrap_or(self.resume_position),
            ));
        }
        if let Some(dormant) = &self.dormant {
            return Some((dormant.path.clone(), dormant.position));
        }
        if let Some((_, _, path)) = &self.recovery {
            return Some((path.clone(), self.resume_position));
        }
        if !self.settings.wallpapers.is_empty()
            && let Some(path) = self.settings.path.clone()
        {
            return Some((path, 0.0));
        }
        None
    }
    fn restore_displays(&mut self) -> Result<(), String> {
        self.restore_displays_with_delay(None)
    }
    fn restore_displays_with_delay(
        &mut self,
        settle_delay: Option<Duration>,
    ) -> Result<(), String> {
        let assignments = self.settings.wallpapers.clone();
        for (monitor, path) in assignments {
            if self
                .displays
                .iter()
                .any(|display| display.monitor == monitor)
            {
                continue;
            }
            self.displays.push(DisplayState::new(monitor.clone()));
            let index = self.displays.len() - 1;
            let connected = self.monitors.iter().any(|display| display.name == monitor);
            if connected && settle_delay.is_none() {
                if let Err(error) = self.with_display(index, |app| app.start_path(&path)) {
                    self.error = Some(error);
                }
            } else {
                let due = Instant::now() + settle_delay.unwrap_or_default();
                self.displays[index].recovery = Some((due, 0, path));
            }
        }
        if self.settings.monitor == "*"
            && let Some((fallback_path, resume_pos)) = self.active_fallback_wallpaper()
        {
            let connected_monitors: Vec<String> =
                self.monitors.iter().map(|m| m.name.clone()).collect();
            for monitor in connected_monitors {
                if self.displays.iter().any(|d| d.monitor == monitor) {
                    continue;
                }
                let mut state = DisplayState::new(monitor);
                state.resume_position = resume_pos;
                self.displays.push(state);
                let index = self.displays.len() - 1;
                if let Some(delay) = settle_delay {
                    self.displays[index].recovery =
                        Some((Instant::now() + delay, 0, fallback_path.clone()));
                } else if let Err(error) =
                    self.with_display(index, |app| app.start_path(&fallback_path))
                {
                    self.error = Some(error);
                }
            }
        }
        self.sync_audio()?;
        if !self.displays.is_empty() {
            self.arm_monitor()?;
        }
        Ok(())
    }
    fn tick_displays(&mut self) -> Result<(), String> {
        if !self.hwnd.0.is_null()
            && !self.monitors.is_empty()
            && self.monitors.iter().all(|m| m.name.starts_with(r"\\.\"))
            && let Ok(live_monitors) = desktop::monitors()
            && !monitors_match(&self.monitors, &live_monitors)
        {
            self.displays_changed(false)?;
        }
        if self.settings.pause_fullscreen {
            collect_occluding_windows_into(&mut self.occluding_buf);
            self.window_snapshot_valid = true;
        } else {
            self.window_snapshot_valid = false;
        }
        self.update_reasons();
        self.reasons.fullscreen = false;
        self.reasons.maximized = false;
        self.reasons.occluded = false;
        let mut error = None;
        for index in 0..self.displays.len() {
            if !self
                .monitors
                .iter()
                .any(|m| m.name == self.displays[index].monitor)
            {
                let display = &mut self.displays[index];
                if display
                    .preparation_thread
                    .as_ref()
                    .is_some_and(|(_, worker)| worker.is_finished())
                {
                    if let Some((_, worker)) = display.preparation_thread.take() {
                        let _ = worker.join();
                    }
                    while display.preparation_rx.try_recv().is_ok() {}
                }
                continue;
            }
            if let Err(failure) = self.with_display(index, |app| app.tick()) {
                error = Some(failure);
            }
        }
        self.window_snapshot_valid = false;
        self.displays.retain(DisplayState::active);
        self.sync_audio()?;
        self.sync_playing_visuals();
        if self
            .display_settle_until
            .is_some_and(|until| Instant::now() >= until)
        {
            self.display_settle_until = None;
            if self.settings.clock_enabled {
                self.sync_clock();
            }
        }
        let connected = self
            .displays
            .iter()
            .any(|d| d.active() && self.monitors.iter().any(|m| m.name == d.monitor));
        if connected
            || self
                .displays
                .iter()
                .any(|display| display.preparation_thread.is_some())
            || self.thumbnail_thread.is_some()
            || self.display_settle_until.is_some()
        {
            self.arm_monitor()?;
        } else {
            self.timer_interval_ms = 0;
            unsafe {
                let _ = KillTimer(self.hwnd, 1);
            }
        }
        if self.thumbnail_thread.is_some()
            || (!self.hwnd.0.is_null()
                && unsafe {
                    IsWindowVisible(self.hwnd).as_bool() && !IsIconic(self.hwnd).as_bool()
                })
        {
            self.request_thumbnails();
        }
        self.update_status();
        if error.is_none() {
            self.maybe_advance_slideshow()?;
        }
        if let Some(error) = error {
            return Err(error);
        }
        Ok(())
    }
    fn displays_changed(&mut self, explorer_restarted: bool) -> Result<(), String> {
        self.refresh_monitors()?;
        let settle = Duration::from_millis(700);
        let mut adjusted_surface = false;
        for index in 0..self.displays.len() {
            let monitor_rect = self
                .monitors
                .iter()
                .find(|m| m.name == self.displays[index].monitor)
                .map(|m| m.rect);
            let adjusted = self.with_display(index, |app| {
                let placement = if !explorer_restarted
                    && let Some(rect) = monitor_rect
                    && app.loaded
                {
                    let new_size = (rect.right - rect.left, rect.bottom - rect.top);
                    app.playback
                        .as_ref()
                        .filter(|p| p.display_size == new_size)
                        .map(|p| {
                            p.surface
                                .ensure_placement(rect)
                                .unwrap_or(Placement::Invalid)
                        })
                        .unwrap_or(Placement::Invalid)
                } else {
                    Placement::Invalid
                };
                if placement != Placement::Invalid {
                    return Ok(placement == Placement::Adjusted);
                }
                let path = app
                    .playback
                    .as_ref()
                    .map(|p| p.path.clone())
                    .or_else(|| app.dormant.as_ref().map(|d| d.path.clone()))
                    .or_else(|| app.preparation.as_ref().map(|(p, _, _)| p.clone()))
                    .or_else(|| app.recovery.as_ref().map(|(_, _, p)| p.clone()));
                if let Some(path) = path {
                    app.resume_position = app
                        .playback
                        .as_ref()
                        .and_then(playback_position)
                        .or_else(|| app.dormant.as_ref().map(|d| d.position))
                        .unwrap_or(app.resume_position);
                    app.cancel_preparation();
                    app.dormant = None;
                    app.release_playback();
                    app.recovery = Some((Instant::now() + settle, 0, path));
                }
                Ok(false)
            })?;
            adjusted_surface |= adjusted;
        }
        if adjusted_surface {
            crate::clock_widget::sync_zorder();
        }
        self.restore_displays_with_delay(Some(settle))?;
        self.display_settle_until = Some(Instant::now() + Duration::from_secs(3));
        self.arm_monitor()
    }
    fn control(&self, id: usize) -> HWND {
        self.controls
            .iter()
            .find(|c| c.0 == id)
            .map(|c| c.1)
            .unwrap_or_default()
    }
    fn text(&self, id: usize, text: &str) {
        if id == STATUS {
            self.status_cache.borrow_mut().0 = text.to_owned();
        } else if id == PAUSE {
            self.status_cache.borrow_mut().1 = "";
        } else if id == visuals::AUDIO {
            self.status_cache.borrow_mut().2.clear();
        }
        let text = wide(text);
        // SAFETY: synchronous native text copy into owned control.
        unsafe {
            let _ = SetWindowTextW(self.control(id), PCWSTR(text.as_ptr()));
        }
    }
    fn set_error(&mut self, error: String) {
        self.error = Some(error);
        if !self.multi_dispatch
            && !self.displays.iter().any(DisplayState::active)
            && self.playback.is_none()
            && self.preparation.is_none()
            && self.dormant.is_none()
            && self.recovery.is_none()
            && self.preparation_thread.is_none()
            && self.prepared_waiting.is_none()
            && self.thumbnail_thread.is_none()
        {
            self.timer_interval_ms = 0;
            // No wallpaper or worker remains to monitor after a failed preparation.
            unsafe {
                let _ = KillTimer(self.hwnd, 1);
            }
        }
        self.update_status();
    }
    fn screen(&self) -> &Monitor {
        self.monitors
            .iter()
            .find(|m| {
                self.active_monitor
                    .as_deref()
                    .unwrap_or(&self.settings.monitor)
                    == m.name
            })
            .unwrap_or(&self.monitors[0])
    }
    fn save(&self) -> Result<(), String> {
        if !self.config_valid {
            return Err("Existing settings could not be read and were not overwritten. Repair or move settings.ini before saving again.".into());
        }
        let parent = self.config.parent().ok_or("Invalid settings directory")?;
        fs::create_dir_all(parent)
            .map_err(|e| format!("Could not create the settings directory: {e}"))?;
        let content = self.settings.encode()?;
        let temporary = self.config.with_extension("tmp");
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&temporary)
            .map_err(|e| format!("Could not save settings: {e}"))?;
        file.write_all(content.as_bytes())
            .and_then(|_| file.sync_all())
            .map_err(|e| format!("Could not write settings: {e}"))?;
        drop(file);
        let from = wide(temporary.to_str().ok_or("Invalid settings path")?);
        let to = wide(self.config.to_str().ok_or("Invalid settings path")?);
        // SAFETY: atomic write-through replacement only targets owned application settings.
        unsafe {
            MoveFileExW(
                PCWSTR(from.as_ptr()),
                PCWSTR(to.as_ptr()),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        }
        .map_err(|e| format!("Previous settings were kept: {e}"))
    }
    fn create_controls(&mut self) -> Result<(), String> {
        // SAFETY: native widgets preserve accessibility/keyboard; GDI changes drawing only.
        unsafe {
            let instance = GetModuleHandleW(None).map_err(native_error)?;
            for (id, class, text, extra) in [
                (
                    visuals::SEARCH,
                    w!("EDIT"),
                    "",
                    ES_AUTOHSCROLL as u32 | WS_TABSTOP.0 | WS_BORDER.0,
                ),
                (
                    visuals::SORT,
                    w!("BUTTON"),
                    "Newest added",
                    BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                ),
                (
                    visuals::FIND_WALLPAPERS,
                    w!("BUTTON"),
                    "Where to find wallpapers",
                    BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                ),
                (
                    visuals::PRODUCT_WEBSITE,
                    w!("BUTTON"),
                    "Product website",
                    BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                ),
                (
                    visuals::TRANSPARENT_BAR,
                    w!("BUTTON"),
                    transparentbar_button_label(),
                    BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                ),
                (
                    visuals::SUPPORT,
                    w!("BUTTON"),
                    "Buy me a coffee",
                    BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                ),
                (
                    visuals::SAWERIA,
                    w!("BUTTON"),
                    "Saweria",
                    BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                ),
                (
                    visuals::SOURCES_BACK,
                    w!("BUTTON"),
                    "Back to Library",
                    BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                ),
                (
                    visuals::SOURCES_NOTE,
                    w!("STATIC"),
                    "WallpaperLive does not supply or download wallpapers.\r\nDownload media, not installers. Respect creator licenses and use files you trust. These third-party sites are not safety-verified.",
                    SS_LEFT.0 | SS_NOPREFIX.0,
                ),
                (
                    visuals::SETTINGS_NOTE,
                    w!("STATIC"),
                    "Session lock and display sleep always pause playback. Acrylic blur requires Windows Transparency effects to be enabled.",
                    SS_LEFT.0 | SS_NOPREFIX.0,
                ),
                (
                    visuals::SETTINGS_INFO,
                    w!("STATIC"),
                    "Clear unused cache keeps imported media and active wallpapers.",
                    SS_LEFT.0 | SS_NOPREFIX.0,
                ),
                (
                    FILE,
                    w!("STATIC"),
                    "No wallpaper selected",
                    SS_ENDELLIPSIS.0,
                ),
                (
                    PICK,
                    w!("BUTTON"),
                    "Add wallpaper",
                    BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                ),
                (
                    APPLY,
                    w!("BUTTON"),
                    "Set wallpaper",
                    BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                ),
                (
                    SCREEN,
                    w!("BUTTON"),
                    "Select display",
                    BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                ),
                (
                    FIT,
                    w!("BUTTON"),
                    "Fill (crop to screen)",
                    BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                ),
                (
                    PAUSE,
                    w!("BUTTON"),
                    "Pause",
                    BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                ),
                (
                    STOP,
                    w!("BUTTON"),
                    "Stop",
                    BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                ),
                (
                    BATTERY,
                    w!("BUTTON"),
                    "Pause on battery",
                    BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0,
                ),
                (
                    visuals::BATTERY_MODE,
                    w!("BUTTON"),
                    "Always",
                    BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                ),
                (
                    visuals::SLIDESHOW,
                    w!("BUTTON"),
                    "Slideshow: Off",
                    BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                ),
                (
                    STARTUP,
                    w!("BUTTON"),
                    "Start with Windows",
                    BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0,
                ),
                (
                    visuals::ACRYLIC,
                    w!("BUTTON"),
                    "Acrylic blur (Windows transparency On)",
                    BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0,
                ),
                (
                    visuals::AUTO_UPDATES,
                    w!("BUTTON"),
                    if cfg!(feature = "store") {
                        "Updates managed by Microsoft Store"
                    } else {
                        "Check for updates on launch"
                    },
                    BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0,
                ),
                (
                    STATUS,
                    w!("EDIT"),
                    "",
                    ES_READONLY as u32 | ES_MULTILINE as u32 | WS_TABSTOP.0,
                ),
                (
                    visuals::TAB_LIBRARY,
                    w!("BUTTON"),
                    "Library",
                    BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                ),
                (
                    visuals::TAB_SETTINGS,
                    w!("BUTTON"),
                    "Settings",
                    BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                ),
                (
                    visuals::TAB_CLOCK,
                    w!("BUTTON"),
                    "Day Clock",
                    BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                ),
                (
                    visuals::CLOCK_ENABLE,
                    w!("BUTTON"),
                    "Day clock on the desktop",
                    BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0,
                ),
                (
                    visuals::CLOCK_LOCK,
                    w!("BUTTON"),
                    "Lock position & size",
                    BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0,
                ),
                (
                    visuals::CLOCK_BEHIND_ICONS,
                    w!("BUTTON"),
                    "Behind desktop shortcuts",
                    BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0,
                ),
                (
                    visuals::CLOCK_24H,
                    w!("BUTTON"),
                    "Use 24-hour clock",
                    BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0,
                ),
                (
                    visuals::CLOCK_REPOSITION,
                    w!("BUTTON"),
                    "Reposition on desktop",
                    BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                ),
                (
                    visuals::CLOCK_RESET_POS,
                    w!("BUTTON"),
                    "Center position",
                    BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                ),
                (
                    visuals::CLOCK_PICK_COLOR,
                    w!("BUTTON"),
                    "Pick colour from screen",
                    BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                ),
                (
                    visuals::PREVIEW,
                    w!("BUTTON"),
                    "Selected wallpaper preview",
                    BS_OWNERDRAW as u32 | BS_NOTIFY as u32,
                ),
                (
                    visuals::PREVIOUS,
                    w!("BUTTON"),
                    "Previous",
                    BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                ),
                (
                    visuals::NEXT,
                    w!("BUTTON"),
                    "Next",
                    BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                ),
                (
                    visuals::AUDIO,
                    w!("BUTTON"),
                    "Sound: Off",
                    BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                ),
                (
                    visuals::REMOVE,
                    w!("BUTTON"),
                    "Remove",
                    BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                ),
                (visuals::PAGE, w!("STATIC"), "", 13),
                (
                    visuals::ADD_FOLDER,
                    w!("BUTTON"),
                    "Add folder",
                    BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                ),
                (
                    visuals::FOLDER_FILTER,
                    w!("BUTTON"),
                    "All folders",
                    BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                ),
                (
                    visuals::FPS,
                    w!("BUTTON"),
                    "FPS: 30",
                    BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                ),
                (
                    visuals::SELECT_ALL,
                    w!("BUTTON"),
                    "Select all",
                    BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                ),
                (
                    121,
                    w!("BUTTON"),
                    "Pause for fullscreen or maximized apps",
                    BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0,
                ),
                (
                    visuals::VERSION,
                    w!("STATIC"),
                    concat!("Version ", env!("CARGO_PKG_VERSION")),
                    SS_ENDELLIPSIS.0,
                ),
                (
                    visuals::CHECK_UPDATES,
                    w!("BUTTON"),
                    "Check for updates",
                    BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                ),
                (
                    visuals::CACHE_INFO,
                    w!("STATIC"),
                    "Video cache: measuring...",
                    SS_ENDELLIPSIS.0,
                ),
                (
                    visuals::CLEAR_CACHE,
                    w!("BUTTON"),
                    "Clear unused cache",
                    BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                ),
                (
                    visuals::QUALITY,
                    w!("BUTTON"),
                    "Quality: Optimize",
                    BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                ),
                (
                    visuals::GPU_PREF,
                    w!("BUTTON"),
                    "GPU: Auto",
                    BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                ),
                (
                    visuals::CLOCK_HEX_EDIT,
                    w!("EDIT"),
                    "#5D86A8",
                    ES_CENTER as u32 | ES_AUTOHSCROLL as u32 | ES_UPPERCASE as u32 | WS_TABSTOP.0,
                ),
                (
                    visuals::CLOCK_HEX_CONFIRM,
                    w!("BUTTON"),
                    "Confirm",
                    BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                ),
                (
                    EXIT,
                    w!("BUTTON"),
                    "Exit",
                    BS_OWNERDRAW as u32 | WS_TABSTOP.0,
                ),
            ] {
                let text = wide(text);
                let child = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    class,
                    PCWSTR(text.as_ptr()),
                    WS_CHILD | WS_VISIBLE | WINDOW_STYLE(extra),
                    0,
                    0,
                    0,
                    0,
                    self.hwnd,
                    HMENU(id as *mut _),
                    instance,
                    None,
                )
                .map_err(native_error)?;
                self.controls.push((id, child));
                if matches!(
                    id,
                    BATTERY
                        | STARTUP
                        | 121
                        | visuals::ACRYLIC
                        | visuals::AUTO_UPDATES
                        | visuals::CLOCK_ENABLE
                        | visuals::CLOCK_LOCK
                        | visuals::CLOCK_BEHIND_ICONS
                        | visuals::CLOCK_24H
                ) {
                    let _ = windows::Win32::UI::Controls::SetWindowTheme(child, w!(""), w!(""));
                }
            }
            for (index, (name, url)) in WALLPAPER_SITES.iter().enumerate() {
                let label = wide(&format!(
                    "{name}  -  {}",
                    url.trim_start_matches("https://")
                ));
                let child = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("BUTTON"),
                    PCWSTR(label.as_ptr()),
                    WS_CHILD | WINDOW_STYLE(BS_OWNERDRAW as u32) | WS_TABSTOP,
                    0,
                    0,
                    0,
                    0,
                    self.hwnd,
                    HMENU((visuals::SITE_BASE + index) as *mut _),
                    instance,
                    None,
                )
                .map_err(native_error)?;
                self.controls.push((visuals::SITE_BASE + index, child));
            }
            let cue = wide("Search by filename");
            SendMessageW(
                self.control(visuals::SEARCH),
                windows::Win32::UI::Controls::EM_SETCUEBANNER,
                WPARAM(1),
                LPARAM(cue.as_ptr() as isize),
            );
            SendMessageW(
                self.control(visuals::SEARCH),
                windows::Win32::UI::Controls::EM_SETLIMITTEXT,
                WPARAM(256),
                LPARAM(0),
            );
            SendMessageW(
                self.control(visuals::CLOCK_HEX_EDIT),
                windows::Win32::UI::Controls::EM_SETLIMITTEXT,
                WPARAM(16),
                LPARAM(0),
            );
            for i in 0..9 {
                let child = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("BUTTON"),
                    w!("Local wallpaper"),
                    WS_CHILD | WINDOW_STYLE(BS_OWNERDRAW as u32) | WS_TABSTOP,
                    0,
                    0,
                    0,
                    0,
                    self.hwnd,
                    HMENU((visuals::TILE_BASE + i) as *mut _),
                    instance,
                    None,
                )
                .map_err(native_error)?;
                self.controls.push((visuals::TILE_BASE + i, child));
            }
            for (_, control) in &self.controls {
                visuals::prepare_control(*control)?;
            }
            SendMessageW(
                self.hwnd,
                WM_CHANGEUISTATE,
                WPARAM(UIS_SET as usize | ((UISF_HIDEFOCUS as usize) << 16)),
                LPARAM(0),
            );
            self.text(
                FIT,
                if self.settings.fit == Fit::Contain {
                    "Fit (show full frame)"
                } else {
                    "Fill (crop to screen)"
                },
            );
            SendMessageW(
                self.control(121),
                BM_SETCHECK,
                WPARAM(self.settings.pause_fullscreen as usize),
                LPARAM(0),
            );
            SendMessageW(
                self.control(BATTERY),
                BM_SETCHECK,
                WPARAM(self.settings.pause_battery as usize),
                LPARAM(0),
            );
            self.text(
                visuals::BATTERY_MODE,
                self.settings.battery_pause().mode_label(),
            );
            let _ = EnableWindow(
                self.control(visuals::BATTERY_MODE),
                self.settings.pause_battery,
            );
            self.text(visuals::SLIDESHOW, self.settings.slideshow.label());
            SendMessageW(
                self.control(visuals::ACRYLIC),
                BM_SETCHECK,
                WPARAM(self.settings.acrylic_blur as usize),
                LPARAM(0),
            );
            if cfg!(feature = "store") {
                let ctrl = self.control(visuals::AUTO_UPDATES);
                SendMessageW(ctrl, BM_SETCHECK, WPARAM(0), LPARAM(0));
                let _ = EnableWindow(ctrl, false);
            } else {
                SendMessageW(
                    self.control(visuals::AUTO_UPDATES),
                    BM_SETCHECK,
                    WPARAM(self.settings.auto_update_check as usize),
                    LPARAM(0),
                );
            }
            self.text(visuals::QUALITY, self.settings.quality.label());
            self.text(visuals::GPU_PREF, self.settings.gpu_preference.label());
            self.sync_clock_controls();
            if let Ok(enabled) = startup_enabled() {
                SendMessageW(
                    self.control(STARTUP),
                    BM_SETCHECK,
                    WPARAM(enabled as usize),
                    LPARAM(0),
                );
            }
            self.refresh_monitors()?;
            self.refresh_library()?;
            self.layout()?;
            DragAcceptFiles(self.hwnd, true);
        }
        Ok(())
    }
    fn refresh_monitors(&mut self) -> Result<(), String> {
        let monitors = desktop::monitors()?;
        if self.settings.monitor.is_empty()
            || (self.settings.monitor != "*"
                && !self.settings.monitor_pinned
                && self.settings.wallpapers.len() <= 1)
        {
            self.settings.monitor = "*".to_owned();
        }
        if self.settings.wallpapers.is_empty()
            && let Some(path) = self.settings.path.clone()
        {
            if self.settings.monitor == "*" {
                for monitor in &monitors {
                    self.settings
                        .wallpapers
                        .push((monitor.name.clone(), path.clone()));
                }
            } else {
                self.settings
                    .wallpapers
                    .push((self.settings.monitor.clone(), path));
            }
        }
        if self.settings.monitor != "*" && !monitors.iter().any(|m| m.name == self.settings.monitor)
        {
            self.settings.monitor = if self.settings.monitor_pinned {
                monitors[0].name.clone()
            } else {
                "*".to_owned()
            };
        }
        self.monitors = monitors;
        if self.settings.monitor == "*" {
            self.text(SCREEN, &format!("All displays ({})", self.monitors.len()));
            return Ok(());
        }
        self.text(
            SCREEN,
            &format!(
                "Display {}  {} x {}{}",
                self.monitors
                    .iter()
                    .position(|m| m.name == self.settings.monitor)
                    .unwrap_or(0)
                    + 1,
                self.screen().rect.right - self.screen().rect.left,
                self.screen().rect.bottom - self.screen().rect.top,
                if self.screen().primary {
                    " (primary)"
                } else {
                    ""
                }
            ),
        );
        Ok(())
    }
    fn cache_directory(&self) -> Option<PathBuf> {
        Some(self.config.parent()?.join("video-cache"))
    }
    fn shader_cache_directory(&self) -> Option<PathBuf> {
        Some(self.config.parent()?.join("shader-cache"))
    }
    fn active_cache(&self) -> Vec<PathBuf> {
        let mut paths: Vec<PathBuf> = self
            .playback_info
            .iter()
            .filter(|p| p.cached)
            .map(|p| p.path.clone())
            .collect();
        paths.extend(self.prepared_waiting.iter().map(|(_, _, p)| p.path.clone()));
        for display in &self.displays {
            paths.extend(
                display
                    .playback_info
                    .iter()
                    .filter(|p| p.cached)
                    .map(|p| p.path.clone()),
            );
            paths.extend(
                display
                    .prepared_waiting
                    .iter()
                    .map(|(_, _, p)| p.path.clone()),
            );
        }
        paths.sort();
        paths.dedup();
        paths
    }
    // Read-only diagnostics: one directory listing per Settings visit.
    fn refresh_diagnostics(&self) {
        let cache = self
            .cache_directory()
            .map(|d| crate::cache::cache_size(&d))
            .unwrap_or(0);
        self.text(
            visuals::CACHE_INFO,
            &format!("Video cache: {:.0} MB of 2048 MB", cache as f64 / 1048576.0),
        );
        self.text(visuals::GPU_PREF, self.settings.gpu_preference.label());
        self.text(visuals::TRANSPARENT_BAR, transparentbar_button_label());
    }
    fn clear_cache(&mut self) -> Result<(), String> {
        if self.preparation.is_some()
            || self.preparation_thread.is_some()
            || self
                .displays
                .iter()
                .any(|d| d.preparation.is_some() || d.preparation_thread.is_some())
        {
            return Err("Wait for the background cache to finish before clearing cache".into());
        }
        let directory = self.cache_directory().ok_or("Invalid cache directory")?;
        let mut active = self.active_cache();
        active.extend(self.library.iter().cloned());
        active.extend(
            self.settings
                .wallpapers
                .iter()
                .map(|(_, path)| path.clone()),
        );
        active.extend(self.settings.path.iter().cloned());
        active.extend(self.active_paths());
        let prompt = wide(
            "Delete cached display copies that are not in use?\n\nOriginal media files are never touched. Caches are rebuilt automatically when needed.",
        );
        // SAFETY: modal confirmation owned by this window.
        if unsafe {
            MessageBoxW(
                self.hwnd,
                PCWSTR(prompt.as_ptr()),
                w!("Clear unused cache"),
                MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
            )
        } != IDYES
        {
            return Ok(());
        }
        let (count, freed) = crate::cache::clear_unused_cache(&directory, &active)?;
        self.refresh_diagnostics();
        self.error = None;
        self.text(
            STATUS,
            &format!(
                "Removed {count} cache file(s), freed {:.0} MB.",
                freed as f64 / 1048576.0
            ),
        );
        Ok(())
    }
    fn context_menu(&mut self, child: HWND, coord: LPARAM) -> Result<(), String> {
        let id = unsafe { GetDlgCtrlID(child) as usize };
        if !(visuals::TILE_BASE..visuals::TILE_BASE + 9).contains(&id) {
            return Ok(());
        }
        let slot = id - visuals::TILE_BASE;
        let index = self.page * 9 + slot;
        let Some(path) = self.library_view().get(index).cloned() else {
            return Ok(());
        };
        self.selected = Some(path.clone());
        self.marked = vec![path.clone()];
        self.refresh_library()?;

        let mut pt = POINT {
            x: (coord.0 as u16 as i16) as i32,
            y: ((coord.0 >> 16) as u16 as i16) as i32,
        };
        if pt.x == -1 && pt.y == -1 {
            let mut r = RECT::default();
            unsafe {
                let _ = GetWindowRect(child, &mut r);
            }
            pt.x = (r.left + r.right) / 2;
            pt.y = (r.top + r.bottom) / 2;
        }

        let chosen = crate::tray::popup_at(
            self.hwnd,
            pt,
            &[
                (CTX_SET, "Set as wallpaper"),
                (CTX_EXPLORER, "Open file location"),
                (CTX_COPY_PATH, "Copy file path"),
                (CTX_RETRY_THUMBNAIL, "Retry thumbnail"),
                (CTX_REMOVE, "Remove from library"),
            ],
            None,
        )?;
        match chosen {
            CTX_SET => {
                self.recovery = None;
                self.start()?;
            }
            CTX_EXPLORER => {
                if let Err(e) = reveal_in_explorer(&path) {
                    self.set_error(e);
                }
            }
            CTX_COPY_PATH => {
                if let Err(e) = copy_to_clipboard(self.hwnd, &path.to_string_lossy()) {
                    self.set_error(e);
                } else {
                    self.text(STATUS, "File path copied to clipboard.");
                }
            }
            CTX_RETRY_THUMBNAIL => self.retry_thumbnail(&path)?,
            CTX_REMOVE => {
                self.remove_selected()?;
                self.refresh_library()?;
                self.update_status();
            }
            _ => {}
        }
        Ok(())
    }
    fn library_view(&self) -> Vec<PathBuf> {
        crate::library::view(
            &self.library,
            self.folder_filter.as_deref(),
            &self.search,
            self.sort,
        )
    }
    fn folder_options(&self) -> Vec<PathBuf> {
        let mut folders = crate::library::folders(&self.library);
        for root in &self.folder_roots {
            if !folders.contains(root)
                && !crate::library::filtered(&self.library, Some(root)).is_empty()
            {
                folders.push(root.clone());
            }
        }
        folders
    }
    fn layout(&mut self) -> Result<(), String> {
        self.apply_layout(true)?;
        if self.status_dirty.get()
            && !self.hwnd.0.is_null()
            && unsafe { IsWindowVisible(self.hwnd).as_bool() && !IsIconic(self.hwnd).as_bool() }
        {
            self.update_status();
        }
        Ok(())
    }
    fn control_visible(&self, id: usize, view: &[PathBuf]) -> bool {
        let populated = if (visuals::TILE_BASE..visuals::TILE_BASE + 9).contains(&id) {
            view.get(self.page * 9 + id - visuals::TILE_BASE).is_some()
        } else if matches!(id, visuals::PREVIOUS | visuals::NEXT | visuals::PAGE) {
            !view.is_empty()
        } else {
            true
        };
        visuals::visible_on(self.tab, id) && populated
    }
    fn apply_layout(&mut self, repaint: bool) -> Result<(), String> {
        self.apply_layout_with_visibility(repaint, true)
    }
    fn apply_layout_with_visibility(
        &mut self,
        repaint: bool,
        sync_visibility: bool,
    ) -> Result<(), String> {
        if self.hwnd.0.is_null() {
            return Ok(());
        }
        visuals::cancel_transition(self.hwnd);
        // SAFETY: layout uses logical pixels scaled once; native control HWNDs belong to App.
        unsafe {
            let dpi = GetDpiForWindow(self.hwnd).max(96) as i32;
            let scale = |n: i32| n * dpi / 96;
            let dpi_changed = self.layout_state.is_some_and(|(d, _, _)| d != dpi);
            let font_dirty =
                self.font.0.is_null() || self.layout_state.is_none_or(|(d, _, _)| d != dpi);
            if font_dirty {
                let font = CreateFontW(
                    -scale(14),
                    0,
                    0,
                    0,
                    400,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET.0 as u32,
                    0,
                    0,
                    CLEARTYPE_QUALITY.0 as u32,
                    0,
                    w!("Segoe UI"),
                );
                if font.0.is_null() {
                    return Err("Could not create the Windows font".into());
                }
                for (_, control) in &self.controls {
                    SendMessageW(
                        *control,
                        WM_SETFONT,
                        WPARAM(font.0 as usize),
                        LPARAM(isize::from(repaint)),
                    );
                }
                if !self.font.0.is_null() {
                    let _ = DeleteObject(self.font);
                }
                self.font = font;
                if dpi_changed && self.settings.clock_enabled {
                    self.sync_clock();
                }
            }
            if IsIconic(self.hwnd).as_bool() {
                return Ok(());
            }
            let mut r = RECT::default();
            GetClientRect(self.hwnd, &mut r).map_err(native_error)?;
            if r.right <= r.left || r.bottom <= r.top {
                return Ok(());
            }
            let width = r.right * 96 / dpi;
            let height = r.bottom * 96 / dpi;
            let synced_by_wm_size =
                !font_dirty && visuals::take_synced_layout(self.hwnd, dpi, width, height);
            if synced_by_wm_size {
                self.layout_state = Some((dpi, width, height));
            }
            let size_changed = !synced_by_wm_size
                && (font_dirty || self.layout_state != Some((dpi, width, height)));
            if size_changed {
                let layout = visuals::Layout::new(width, height);
                for (id, control) in &self.controls {
                    if let Some(area) = layout.control(*id) {
                        SetWindowPos(
                            *control,
                            None,
                            scale(area.left),
                            scale(area.top),
                            scale(area.right - area.left),
                            scale(area.bottom - area.top),
                            SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW,
                        )
                        .map_err(native_error)?;
                        visuals::round_control(*control)?;
                    }
                }
                self.layout_state = Some((dpi, width, height));
            }
            let view = self.library_view();
            let _ = EnableWindow(self.control(visuals::SELECT_ALL), !view.is_empty());
            let _ = EnableWindow(self.control(visuals::PREVIOUS), self.page > 0);
            let _ = EnableWindow(
                self.control(visuals::NEXT),
                (self.page + 1) * 9 < view.len(),
            );
            if sync_visibility {
                for (id, control) in &self.controls {
                    let visible = self.control_visible(*id, &view);
                    let was_visible =
                        GetWindowLongW(*control, GWL_STYLE) as u32 & WS_VISIBLE.0 != 0;
                    if was_visible != visible {
                        visuals::sync_child_visibility(*control, visible);
                        if repaint && !size_changed {
                            let _ = InvalidateRect(
                                if visible { *control } else { self.hwnd },
                                None,
                                false,
                            );
                        }
                    }
                }
            }
            if repaint && size_changed {
                let _ = RedrawWindow(
                    self.hwnd,
                    None,
                    None,
                    RDW_INVALIDATE | RDW_FRAME | RDW_UPDATENOW | RDW_ALLCHILDREN,
                );
            }
        }
        Ok(())
    }
    fn body_clip(&self, only_library: bool) -> Option<RECT> {
        // SAFETY: read-only geometry query against the live App HWND.
        unsafe {
            if !IsWindowVisible(self.hwnd).as_bool()
                || IsIconic(self.hwnd).as_bool()
                || !visuals::animations_enabled(self.hwnd)
            {
                return None;
            }
            let mut r = RECT::default();
            if GetClientRect(self.hwnd, &mut r).is_err() || r.right <= r.left || r.bottom <= r.top {
                return None;
            }
            let dpi = GetDpiForWindow(self.hwnd).max(96) as i32;
            let scale = |n: i32| n * dpi / 96;
            let layout = visuals::Layout::new(r.right * 96 / dpi, r.bottom * 96 / dpi);
            let rect = if only_library {
                RECT {
                    left: scale(layout.library.left).max(0),
                    top: scale(layout.library.top).max(0),
                    right: scale(layout.library.right).min(r.right),
                    bottom: scale(layout.library.bottom).min(r.bottom),
                }
            } else {
                RECT {
                    left: 0,
                    top: scale(layout.header.bottom).max(0),
                    right: r.right,
                    bottom: scale(layout.footer.top).min(r.bottom),
                }
            };
            (rect.right > rect.left && rect.bottom > rect.top).then_some(rect)
        }
    }
    fn refresh_library(&mut self) -> Result<(), String> {
        self.refresh_library_with_repaint(true)
    }
    fn refresh_library_with_repaint(&mut self, repaint: bool) -> Result<(), String> {
        self.refresh_library_with_options(repaint, true)
    }
    fn refresh_library_with_options(
        &mut self,
        repaint: bool,
        sync_visibility: bool,
    ) -> Result<(), String> {
        let view = self.library_view();
        let pages = view.len().div_ceil(9).max(1);
        self.page = self.page.min(pages - 1);
        let start = self.page * 9;
        let paths: Vec<_> = view.iter().skip(start).take(9).cloned().collect();
        self.marked.retain(|p| self.library.contains(p));
        visuals::marked(&self.marked);
        self.text(visuals::REMOVE, &format!("Remove ({})", self.marked.len()));
        self.text(visuals::FPS, &format!("FPS: {}", self.settings.fps));
        self.text(visuals::QUALITY, self.settings.quality.label());
        self.text(
            visuals::FOLDER_FILTER,
            &self
                .folder_filter
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| "All folders".into()),
        );
        visuals::tiles(&paths);
        visuals::retain_thumbnails(&self.library);
        visuals::library_empty(self.library.is_empty());
        self.text(visuals::SORT, self.sort.label());
        visuals::selected(self.selected.clone());
        self.sync_playing_visuals();
        self.text(visuals::PAGE, &format!("Page {} of {pages}", self.page + 1));
        for (i, path) in paths.iter().enumerate() {
            self.text(
                visuals::TILE_BASE + i,
                &path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "Wallpaper".into()),
            );
        }
        self.text(
            FILE,
            &self
                .selected
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "No wallpaper selected".into()),
        );
        unsafe {
            let _ = EnableWindow(self.control(APPLY), self.selected.is_some());
            let _ = EnableWindow(self.control(visuals::REMOVE), !self.marked.is_empty());
            if repaint {
                let _ = InvalidateRect(self.hwnd, None, false);
                for &(id, h) in &self.controls {
                    if id != visuals::SEARCH {
                        let _ = InvalidateRect(h, None, false);
                    }
                }
            }
        }
        self.request_thumbnails();
        self.apply_layout_with_visibility(repaint, sync_visibility)
    }
    fn freeze_controls_matching(&self, include: fn(usize) -> bool) -> Vec<bool> {
        let mut frozen = Vec::with_capacity(self.controls.len());
        let view = self.library_view();
        // SAFETY: suppresses synchronous paints only on matching controls that stay visible; excludes WS_EX_LAYERED SEARCH.
        unsafe {
            for &(id, child) in &self.controls {
                let freeze = id != visuals::SEARCH
                    && include(id)
                    && !child.0.is_null()
                    && GetWindowLongW(child, GWL_STYLE) as u32 & WS_VISIBLE.0 != 0
                    && self.control_visible(id, &view);
                if freeze {
                    let _ = SendMessageW(child, WM_SETREDRAW, WPARAM(0), LPARAM(0));
                }
                frozen.push(freeze);
            }
        }
        frozen
    }
    fn unfreeze_controls_matching(&self, frozen: &[bool], include: fn(usize) -> bool) {
        if self.hwnd.0.is_null() {
            return;
        }
        let view = self.library_view();
        // SAFETY: restores WM_SETREDRAW only on frozen children and applies target visibility without toggling SEARCH.
        unsafe {
            for (&(id, child), &was_frozen) in self.controls.iter().zip(frozen.iter()) {
                if !include(id) || child.0.is_null() {
                    continue;
                }
                if was_frozen {
                    let _ = SendMessageW(child, WM_SETREDRAW, WPARAM(1), LPARAM(0));
                }
                let was_visible = GetWindowLongW(child, GWL_STYLE) as u32 & WS_VISIBLE.0 != 0;
                let visible = self.control_visible(id, &view);
                if was_visible != visible {
                    visuals::sync_child_visibility(child, visible);
                }
                if was_frozen || visible {
                    let _ = ValidateRect(child, None);
                }
            }
            let _ = ValidateRect(self.hwnd, None);
        }
    }
    fn update_page_controls(&mut self, repaint: bool, sync_visibility: bool) {
        let view = self.library_view();
        let pages = view.len().div_ceil(9).max(1);
        self.page = self.page.min(pages - 1);
        let start = self.page * 9;
        let paths: Vec<_> = view.iter().skip(start).take(9).cloned().collect();
        visuals::tiles(&paths);
        self.sync_playing_visuals();
        self.text(visuals::PAGE, &format!("Page {} of {pages}", self.page + 1));
        for (i, path) in paths.iter().enumerate() {
            self.text(
                visuals::TILE_BASE + i,
                &path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "Wallpaper".into()),
            );
        }
        self.request_thumbnails();
        // SAFETY: updates only pager and tile controls so Search keeps its layered surface undisturbed.
        unsafe {
            let _ = EnableWindow(self.control(visuals::PREVIOUS), self.page > 0);
            let _ = EnableWindow(
                self.control(visuals::NEXT),
                (self.page + 1) * 9 < view.len(),
            );
            if sync_visibility {
                let noredraw = if repaint {
                    SET_WINDOW_POS_FLAGS(0)
                } else {
                    SWP_NOREDRAW
                };
                for i in 0..9 {
                    let id = visuals::TILE_BASE + i;
                    let child = self.control(id);
                    if child.0.is_null() {
                        continue;
                    }
                    let visible = self.control_visible(id, &view);
                    let was_visible = GetWindowLongW(child, GWL_STYLE) as u32 & WS_VISIBLE.0 != 0;
                    if was_visible != visible {
                        let _ = SetWindowPos(
                            child,
                            None,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE
                                | SWP_NOSIZE
                                | SWP_NOZORDER
                                | SWP_NOACTIVATE
                                | noredraw
                                | if visible {
                                    SWP_SHOWWINDOW
                                } else {
                                    SWP_HIDEWINDOW
                                },
                        );
                    }
                }
            }
            if repaint {
                for &(id, child) in &self.controls {
                    if is_page_control(id) {
                        let _ = InvalidateRect(child, None, false);
                    }
                }
            }
        }
    }
    fn step_page(&mut self, delta: isize) -> Result<(), String> {
        let pages = self.library_view().len().div_ceil(9).max(1);
        let next_page = (self.page as isize + delta).clamp(0, (pages - 1) as isize) as usize;
        if next_page == self.page {
            return Ok(());
        }
        visuals::cancel_transition(self.hwnd);
        let clip = self.body_clip(true);
        let old_layer = clip.and_then(|c| visuals::capture_region(self.hwnd, c, &self.controls));
        let (Some(c), Some(old)) = (clip, old_layer) else {
            self.page = next_page;
            self.update_page_controls(true, true);
            // SAFETY: updates client area synchronously when page transition layer is unavailable.
            unsafe {
                let _ = UpdateWindow(self.hwnd);
            }
            return Ok(());
        };
        let mut frozen_controls = Vec::with_capacity(12);
        // SAFETY: freeze all currently visible page controls before updating text/enabled state.
        unsafe {
            for &(id, control) in &self.controls {
                if id != visuals::SEARCH
                    && is_page_control(id)
                    && !control.0.is_null()
                    && (GetWindowLongW(control, GWL_STYLE) as u32 & WS_VISIBLE.0) != 0
                {
                    let _ = SendMessageW(control, WM_SETREDRAW, WPARAM(0), LPARAM(0));
                    frozen_controls.push(control);
                }
            }
        }
        self.page = next_page;
        self.update_page_controls(false, false);
        // SAFETY: restore WM_SETREDRAW and clear accumulated dirty rects without toggling visibility before capture.
        unsafe {
            for &control in &frozen_controls {
                let _ = SendMessageW(control, WM_SETREDRAW, WPARAM(1), LPARAM(0));
                let _ = ValidateRect(control, None);
            }
        }
        let view = self.library_view();
        let mut new_controls = Vec::with_capacity(9);
        let mut hidden = Vec::with_capacity(9);
        let mut to_hide = Vec::new();
        for &(id, control) in &self.controls {
            if !(visuals::TILE_BASE..visuals::TILE_BASE + 9).contains(&id) {
                continue;
            }
            // SAFETY: child HWND belongs to this App and lives until window teardown.
            let currently_visible =
                unsafe { GetWindowLongW(control, GWL_STYLE) as u32 & WS_VISIBLE.0 != 0 };
            if self.control_visible(id, &view) {
                new_controls.push((id, control));
                hidden.push(control);
            } else if currently_visible {
                to_hide.push(control);
            }
        }
        if let Some(new) = visuals::capture_region_controls(self.hwnd, c, &new_controls) {
            let dir = if delta > 0 { -1 } else { 1 };
            visuals::begin_transition_with_hide(
                self.hwnd,
                c,
                dir,
                visuals::PAGE_ANIM_MS,
                old,
                new,
                &to_hide,
                hidden,
                None,
                false,
            );
            // SAFETY: sync pager visibility without redraw and commit pager label/button state after frame 0 starts.
            unsafe {
                for id in [visuals::PREVIOUS, visuals::NEXT, visuals::PAGE] {
                    let control = self.control(id);
                    if control.0.is_null() {
                        continue;
                    }
                    let visible = self.control_visible(id, &view);
                    let was_visible = GetWindowLongW(control, GWL_STYLE) as u32 & WS_VISIBLE.0 != 0;
                    if was_visible != visible {
                        visuals::sync_child_visibility(control, visible);
                    }
                    let _ = RedrawWindow(control, None, None, RDW_INVALIDATE | RDW_UPDATENOW);
                }
            }
            return Ok(());
        }
        self.update_page_controls(true, true);
        // SAFETY: fallback repaint when capture could not be acquired.
        unsafe {
            let _ = InvalidateRect(self.hwnd, None, true);
            let _ = UpdateWindow(self.hwnd);
        }
        Ok(())
    }
    #[cfg(test)]
    fn add_media(&mut self, path: PathBuf) -> Result<(), String> {
        self.add_media_many(vec![path])
    }
    fn add_media_many(&mut self, paths: Vec<PathBuf>) -> Result<(), String> {
        if paths.is_empty() {
            return Ok(());
        }
        let mut validated: Vec<PathBuf> = Vec::with_capacity(paths.len());
        let mut first_error = None;
        for raw in paths {
            match validate_media(&raw) {
                Ok(path) => {
                    if !validated
                        .iter()
                        .any(|existing| crate::library::same_path(existing, &path))
                    {
                        validated.push(path);
                    }
                }
                Err(err) => {
                    if first_error.is_none() {
                        first_error = Some(err);
                    }
                }
            }
        }
        if validated.is_empty() {
            return Err(first_error.unwrap_or_else(|| "Unsupported file format".into()));
        }
        let mut library = self.library.clone();
        for path in validated.iter().rev() {
            library.retain(|p| !crate::library::same_path(p, path));
            library.insert(0, path.clone());
        }
        if library.len() > crate::library::MAX_FILES {
            return Err("Library is full (4096 files); remove entries before adding more".into());
        }
        let previous_excluded = self.excluded_files.clone();
        self.excluded_files.retain(|excluded| {
            !validated
                .iter()
                .any(|added| crate::library::same_path(excluded, added))
        });
        if let Err(err) = self.save_library(&library) {
            self.excluded_files = previous_excluded;
            return Err(err);
        }
        let primary = validated[0].clone();
        self.library = library;
        self.folder_filter = None;
        self.marked = validated.clone();
        self.page = 0;
        self.selected = Some(primary);
        self.error = None;
        for path in &validated {
            self.thumbnail_failed.remove(path);
        }
        self.refresh_library()?;
        self.request_thumbnails();
        self.update_status();
        Ok(())
    }
    fn save_library(&self, paths: &[PathBuf]) -> Result<(), String> {
        if paths.len() > crate::library::MAX_FILES {
            return Err("Library exceeds 4096 files; existing entries were kept".into());
        }
        if !self.config_valid {
            return Err(
                "Existing preferences could not be read; library was not overwritten.".into(),
            );
        }
        let parent = self.config.parent().ok_or("Invalid library directory")?;
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        let mut recent = String::with_capacity(
            16 + (self.folder_roots.len() + self.excluded_files.len()) * 48 + paths.len() * 64,
        );
        recent.push_str("version=2\n");
        for root in &self.folder_roots {
            crate::core::validate_path_syntax(root)?;
            recent.push_str("folder=");
            recent.push_str(root.to_str().ok_or("Folder name is not valid Unicode")?);
            recent.push('\n');
        }
        for excluded in self.excluded_files.iter().take(crate::library::MAX_FILES) {
            let text = excluded
                .to_str()
                .ok_or("Excluded file name is not valid Unicode")?;
            crate::core::validate_path_syntax(excluded)?;
            recent.push_str("exclude=");
            recent.push_str(text);
            recent.push('\n');
        }
        for path in paths {
            let text = path.to_str().ok_or("File name is not valid Unicode")?;
            crate::core::validate_path_syntax(path)?;
            recent.push_str("file=");
            recent.push_str(text);
            recent.push('\n');
        }
        let temporary = parent.join("recent.tmp");
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&temporary)
            .map_err(|e| e.to_string())?;
        file.write_all(recent.as_bytes())
            .and_then(|_| file.sync_all())
            .map_err(|e| format!("Could not save library: {e}"))?;
        drop(file);
        let from = wide(temporary.to_str().ok_or("Invalid library path")?);
        let to = wide(
            parent
                .join("recent.txt")
                .to_str()
                .ok_or("Invalid library path")?,
        );
        unsafe {
            MoveFileExW(
                PCWSTR(from.as_ptr()),
                PCWSTR(to.as_ptr()),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        }
        .map_err(|e| format!("Previous library was kept: {e}"))
    }
    fn remove_selected(&mut self) -> Result<(), String> {
        let selected: Vec<_> = self
            .marked
            .iter()
            .filter(|p| self.library.contains(p))
            .cloned()
            .collect();
        if selected.is_empty() {
            return Err("Select wallpapers to remove".into());
        }
        let paths: Vec<_> = self
            .library
            .iter()
            .filter(|p| !selected.contains(p))
            .cloned()
            .collect();
        let previous_excluded = self.excluded_files.clone();
        for path in &selected {
            if crate::library::in_any_folder(path, &self.folder_roots)
                && !self
                    .excluded_files
                    .iter()
                    .any(|existing| crate::library::same_path(existing, path))
                && self.excluded_files.len() < crate::library::MAX_FILES
            {
                self.excluded_files.push(path.clone());
            }
        }
        if let Err(err) = self.save_library(&paths) {
            self.excluded_files = previous_excluded;
            return Err(err);
        }
        let must_stop = self
            .settings
            .path
            .as_ref()
            .is_some_and(|p| selected.contains(p))
            || self
                .playback
                .as_ref()
                .is_some_and(|p| selected.contains(&p.path))
            || self
                .recovery
                .as_ref()
                .is_some_and(|(_, _, p)| selected.contains(p))
            || self
                .preparation
                .as_ref()
                .is_some_and(|(p, _, _)| selected.contains(p))
            || self
                .dormant
                .as_ref()
                .is_some_and(|p| selected.contains(&p.path));
        self.library = paths;
        self.marked.clear();
        self.page = self
            .page
            .min(self.library_view().len().div_ceil(9).max(1) - 1);
        if self.selected.as_ref().is_some_and(|p| selected.contains(p)) {
            self.selected = self.library_view().first().cloned();
        }
        for path in &selected {
            self.thumbnail_failed.remove(path);
            visuals::remove_thumbnail(path);
        }
        if self.displays.is_empty() {
            if must_stop {
                self.stop()?;
            }
        } else {
            let previous = self.settings.clone();
            self.settings
                .wallpapers
                .retain(|(_, path)| !selected.contains(path));
            if self
                .settings
                .path
                .as_ref()
                .is_some_and(|path| selected.contains(path))
            {
                self.settings.path = self
                    .settings
                    .wallpapers
                    .first()
                    .map(|(_, path)| path.clone());
            }
            if let Err(error) = self.save() {
                self.settings = previous;
                return Err(error);
            }
            for index in 0..self.displays.len() {
                let display = &self.displays[index];
                let affected = display
                    .playback
                    .as_ref()
                    .is_some_and(|p| selected.contains(&p.path))
                    || display
                        .preparation
                        .as_ref()
                        .is_some_and(|(p, _, _)| selected.contains(p))
                    || display
                        .recovery
                        .as_ref()
                        .is_some_and(|(_, _, p)| selected.contains(p))
                    || display
                        .prepared_waiting
                        .as_ref()
                        .is_some_and(|(_, p, _)| selected.contains(p))
                    || display
                        .dormant
                        .as_ref()
                        .is_some_and(|p| selected.contains(&p.path));
                if affected {
                    self.with_display(index, |app| {
                        app.cancel_preparation();
                        app.recovery = None;
                        app.dormant = None;
                        app.release_playback();
                        Ok(())
                    })?;
                }
            }
            self.sync_audio()?;
            visuals::playing_all(&self.active_paths());
            if self.displays.iter().any(DisplayState::active) {
                self.arm_monitor()?;
            }
        }
        Ok(())
    }
    fn thumbnail_paused(&self) -> bool {
        self.reasons.locked
            || self.reasons.remote
            || self.reasons.disconnected
            || self.reasons.display_off
            || self.reasons.suspended
    }
    fn thumbnail_paths(&self) -> Vec<PathBuf> {
        self.ordered_thumbnail_paths(unsafe {
            IsWindowVisible(self.hwnd).as_bool() && !IsIconic(self.hwnd).as_bool()
        })
    }
    fn ordered_thumbnail_paths(&self, visible: bool) -> Vec<PathBuf> {
        if self.tab != visuals::Tab::Library || self.thumbnail_paused() || !visible {
            return Vec::new();
        }
        let view = self.library_view();
        let mut paths = Vec::new();
        let mut push_unique = |path: PathBuf| {
            if paths.len() < visuals::MAX_CACHED_THUMBNAILS && !paths.contains(&path) {
                paths.push(path);
            }
        };
        for path in view.iter().skip(self.page * 9).take(9) {
            push_unique(path.clone());
        }
        if let Some(path) = &self.selected {
            push_unique(path.clone());
        }
        let pages = view.len().div_ceil(9).max(1);
        for offset in 1..pages {
            if let Some(next_page) = self.page.checked_add(offset).filter(|p| *p < pages) {
                for path in view.iter().skip(next_page * 9).take(9) {
                    push_unique(path.clone());
                }
            }
            if let Some(prev_page) = self.page.checked_sub(offset) {
                for path in view.iter().skip(prev_page * 9).take(9) {
                    push_unique(path.clone());
                }
            }
        }
        paths
    }
    fn cancel_thumbnails(&mut self) {
        if let Some((cancelled, _)) = &self.thumbnail_thread {
            cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
    fn request_thumbnails(&mut self) {
        if self.multi_dispatch || unsafe { IsIconic(self.hwnd) }.as_bool() {
            return;
        }
        let paths = self.thumbnail_paths();
        let mut results: Vec<_> = self.thumbnail_rx.try_iter().collect();
        let worker_done = self
            .thumbnail_thread
            .as_ref()
            .is_some_and(|(_, worker)| worker.is_finished());
        let batch_drained = !results.is_empty() || worker_done;
        if batch_drained {
            let was_cancelled = if let Some((cancelled, worker)) = self.thumbnail_thread.take() {
                let _ = worker.join();
                self.thumbnail_pending = None;
                results.extend(self.thumbnail_rx.try_iter());
                cancelled.load(std::sync::atomic::Ordering::Relaxed)
            } else {
                false
            };
            let mut loaded = Vec::new();
            if !was_cancelled {
                for (path, result) in results {
                    if self.library.contains(&path) {
                        match result.and_then(|bytes| crate::thumbnail::bitmap(&bytes)) {
                            Ok(bitmap) => {
                                visuals::thumbnail(path.clone(), bitmap);
                                loaded.push(path);
                            }
                            Err(_) => {
                                self.thumbnail_failed.insert(path);
                            }
                        }
                    }
                }
            }
            if !loaded.is_empty() && !visuals::has_transition() && self.tab == visuals::Tab::Library
            {
                let page_paths: Vec<_> = self
                    .library_view()
                    .into_iter()
                    .skip(self.page * 9)
                    .take(9)
                    .collect();
                // SAFETY: invalidate only visible tile/preview controls matching newly cached thumbnails.
                unsafe {
                    for (slot, tile_path) in page_paths.iter().enumerate() {
                        if loaded.contains(tile_path) {
                            let _ = InvalidateRect(
                                self.control(visuals::TILE_BASE + slot),
                                None,
                                false,
                            );
                        }
                    }
                    if self
                        .selected
                        .as_ref()
                        .is_some_and(|selected| loaded.contains(selected))
                    {
                        let _ = InvalidateRect(self.control(visuals::PREVIEW), None, false);
                    }
                }
            }
        }
        if self.thumbnail_thread.is_some() {
            if paths.is_empty()
                || self
                    .thumbnail_pending
                    .as_ref()
                    .is_some_and(|pending| !paths.contains(pending))
            {
                self.cancel_thumbnails();
            }
            return;
        }
        let Some(path) = paths
            .into_iter()
            .find(|path| !visuals::has_thumbnail(path) && !self.thumbnail_failed.contains(path))
        else {
            if batch_drained && !self.hwnd.0.is_null() {
                visuals::trim_transient_caches();
                trim_working_set();
            }
            return;
        };
        self.thumbnail_pending = Some(path.clone());
        let tx = self.thumbnail_tx.clone();
        let hwnd = self.hwnd.0 as usize;
        let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let worker_cancelled = cancelled.clone();
        self.thumbnail_thread = Some((
            cancelled,
            std::thread::spawn(move || {
                let result = crate::thumbnail::capture(&path, &worker_cancelled);
                if tx.send((path, result)).is_ok() {
                    unsafe {
                        let _ = PostMessageW(HWND(hwnd as *mut _), THUMBNAIL, WPARAM(0), LPARAM(0));
                    }
                }
            }),
        ));
        if let Err(error) = self.arm_monitor() {
            self.set_error(error);
        }
    }
    fn tray(&mut self, add: bool) -> Result<(), String> {
        let mut data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            // NOTIFYICON_VERSION_4 suppresses standard tooltips unless NIF_SHOWTIP is set.
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: TRAY_EVENT,
            ..Default::default()
        };
        data.hIcon = self.small_icon.0;
        let tip = wide(concat!("WallpaperLive v", env!("CARGO_PKG_VERSION")));
        data.szTip[..tip.len()].copy_from_slice(&tip);
        if !unsafe { Shell_NotifyIconW(if add { NIM_ADD } else { NIM_DELETE }, &data) }.as_bool() {
            return Err(
                "Windows tray is unavailable. Keep this window open to control playback.".into(),
            );
        }
        self.tray_present = add;
        if add {
            data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            if !unsafe { Shell_NotifyIconW(NIM_SETVERSION, &data) }.as_bool() {
                let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &data) };
                self.tray_present = false;
                return Err(
                    "Windows could not enable tray controls. Keep this window open.".into(),
                );
            }
        }
        Ok(())
    }
    fn set_check_updates_label(&self, label: &str) {
        let ctrl = self.control(visuals::CHECK_UPDATES);
        if !ctrl.0.is_null() {
            self.text(visuals::CHECK_UPDATES, label);
            // SAFETY: redraws only the owned Check for updates button immediately after label change.
            unsafe {
                let _ = InvalidateRect(ctrl, None, false);
            }
        }
    }
    fn check_updates(&mut self, manual: bool) -> Result<(), String> {
        #[cfg(feature = "store")]
        {
            if manual && !self.hwnd.0.is_null() {
                let text =
                    wide("WallpaperLive updates are managed automatically by the Microsoft Store.");
                // SAFETY: NUL-terminated static UTF-16 message shown on owned panel HWND.
                unsafe {
                    let _ = MessageBoxW(
                        self.hwnd,
                        PCWSTR(text.as_ptr()),
                        w!("WallpaperLive"),
                        MB_OK | MB_ICONINFORMATION | MB_SETFOREGROUND,
                    );
                }
            }
            Ok(())
        }
        #[cfg(not(feature = "store"))]
        {
            self.update_manual |= manual;
            if self.update_manual {
                self.set_check_updates_label("Checking...");
            }
            if self.update_thread.is_some() {
                return Ok(());
            }
            if unsafe { SetTimer(self.hwnd, 2, 100, None) } == 0 {
                self.set_check_updates_label("Check for updates");
                return Err("Could not start the update check".into());
            }
            let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let flag = cancelled.clone();
            let tx = self.update_tx.clone();
            let hwnd = self.hwnd.0 as usize;
            self.update_thread = Some((
                cancelled,
                std::thread::spawn(move || {
                    let result = crate::update::check(&flag);
                    if !flag.load(std::sync::atomic::Ordering::Relaxed) && tx.send(result).is_ok() {
                        // SAFETY: completion targets only the owned panel, retained until the worker is joined.
                        unsafe {
                            let _ = PostMessageW(
                                HWND(hwnd as *mut _),
                                UPDATE_READY,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    }
                }),
            ));
            Ok(())
        }
    }
    fn update_ready(&mut self) -> Result<(), String> {
        if self
            .update_thread
            .as_ref()
            .is_some_and(|(_, worker)| !worker.is_finished())
        {
            return Ok(());
        }
        let finished = self
            .update_thread
            .take()
            .map(|(_, worker)| worker.join().is_err());
        let result = if finished == Some(true) {
            Err("Update checker stopped unexpectedly".into())
        } else if let Ok(result) = self.update_rx.try_recv() {
            result
        } else if finished.is_some() {
            Err("Update checker returned no result".into())
        } else {
            return Ok(());
        };
        unsafe {
            let _ = KillTimer(self.hwnd, 2);
        }
        let manual = std::mem::take(&mut self.update_manual);
        self.set_check_updates_label("Check for updates");
        if let Ok(Some(tag)) = &result {
            self.update_tag = Some(tag.clone());
            self.update_popup_dismissed = false;
            let has_window = !self.hwnd.0.is_null() && unsafe { IsWindow(self.hwnd).as_bool() };
            let visible = has_window
                && unsafe {
                    IsWindowVisible(self.hwnd).as_bool() && !IsIconic(self.hwnd).as_bool()
                };
            if manual {
                if has_window {
                    if !visible {
                        self.show();
                    }
                    crate::update_popup::show(self.hwnd, ACTION, tag);
                    return Ok(());
                }
            } else {
                if visible {
                    crate::update_popup::show(self.hwnd, ACTION, tag);
                } else {
                    self.notify_update()?;
                }
                return Ok(());
            }
        }
        if manual {
            let newer = matches!(result, Ok(Some(_)));
            let text = wide(&crate::update::message(&result));
            let flags = if newer {
                MB_YESNO | MB_ICONINFORMATION
            } else if result.is_err() {
                MB_OK | MB_ICONWARNING
            } else {
                MB_OK | MB_ICONINFORMATION
            };
            let choice = unsafe {
                MessageBoxW(
                    self.hwnd,
                    PCWSTR(text.as_ptr()),
                    w!("WallpaperLive"),
                    flags | MB_SETFOREGROUND,
                )
            };
            if choice.0 == 0 {
                return Err("Windows could not show the update result".into());
            }
            if newer && choice == IDYES {
                self.open_release()?;
            }
        }
        Ok(())
    }
    fn start_update_download(&mut self) -> Result<(), String> {
        #[cfg(feature = "store")]
        {
            Err("Updates are managed by the Microsoft Store.".into())
        }
        #[cfg(not(feature = "store"))]
        {
            let Some(tag) = self.update_tag.clone() else {
                return Ok(());
            };
            if self.update_download_thread.is_some() {
                return Ok(());
            }
            let updates_dir = self
                .config
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .map(|p| p.join("updates"))
                .unwrap_or_else(|| std::env::temp_dir().join("WallpaperLive-updates"));
            crate::update_popup::set_progress(self.hwnd, Some(0));
            let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let flag = cancelled.clone();
            let tx = self.update_download_tx.clone();
            let hwnd = self.hwnd.0 as usize;
            self.update_download_thread = Some((
                cancelled,
                std::thread::spawn(move || {
                    let post_event = |event: crate::update::DownloadEvent| {
                        if !flag.load(std::sync::atomic::Ordering::Relaxed)
                            && tx.send(event).is_ok()
                        {
                            // SAFETY: completion targets only the owned panel HWND until the worker joins on Drop.
                            unsafe {
                                let _ = PostMessageW(
                                    HWND(hwnd as *mut _),
                                    UPDATE_DOWNLOAD,
                                    WPARAM(0),
                                    LPARAM(0),
                                );
                            }
                        }
                    };
                    let result = crate::update::download_verified_installer(
                        &tag,
                        &updates_dir,
                        &flag,
                        |pct| {
                            if pct == Some(100) {
                                post_event(crate::update::DownloadEvent::Verifying);
                            } else {
                                post_event(crate::update::DownloadEvent::Progress(pct));
                            }
                        },
                    );
                    match result {
                        Ok((path, sha)) => {
                            post_event(crate::update::DownloadEvent::Ready(path, sha))
                        }
                        Err(err) => post_event(crate::update::DownloadEvent::Failed(err)),
                    }
                }),
            ));
            Ok(())
        }
    }
    fn update_download_event(&mut self) -> Result<bool, String> {
        let mut launch_target: Option<(PathBuf, [u8; 32])> = None;
        let mut finished_err: Option<String> = None;
        while let Ok(ev) = self.update_download_rx.try_recv() {
            match ev {
                crate::update::DownloadEvent::Progress(pct) => {
                    crate::update_popup::set_progress(self.hwnd, pct);
                }
                crate::update::DownloadEvent::Verifying => {
                    crate::update_popup::set_verifying(self.hwnd);
                }
                crate::update::DownloadEvent::Ready(path, sha) => {
                    launch_target = Some((path, sha));
                }
                crate::update::DownloadEvent::Failed(err) => {
                    finished_err = Some(err);
                }
            }
        }
        if launch_target.is_some() || finished_err.is_some() {
            if let Some((_, worker)) = self.update_download_thread.take() {
                let _ = worker.join();
            }
        } else if self
            .update_download_thread
            .as_ref()
            .is_some_and(|(_, worker)| worker.is_finished())
            && let Some((_, worker)) = self.update_download_thread.take()
            && worker.join().is_err()
        {
            finished_err = Some("Update downloader stopped unexpectedly".into());
        }
        if let Some(err) = finished_err {
            crate::update_popup::set_error(self.hwnd, &err);
            return Ok(false);
        }
        if let Some((path, sha)) = launch_target {
            if let Err(err) = crate::update::launch_verified_installer(&path, sha) {
                crate::update_popup::set_error(self.hwnd, &err);
                return Ok(false);
            }
            crate::update_popup::dismiss(self.hwnd);
            self.error = None;
            return Ok(true);
        }
        Ok(false)
    }
    fn start_decoder_download(&mut self, pending_path: PathBuf) -> Result<(), String> {
        #[cfg(feature = "store")]
        {
            let _ = pending_path;
            Err(
                "Bundled native video decoder is missing. Reinstall WallpaperLive from the Microsoft Store."
                    .into(),
            )
        }
        #[cfg(not(feature = "store"))]
        {
            if self.decoder_download_thread.is_some() {
                self.pending_decoder_apply = Some(pending_path);
                return Ok(());
            }
            let runtime_dir = std::env::current_exe()
                .map_err(|e| e.to_string())?
                .parent()
                .ok_or("Application directory not found")?
                .join("runtime");
            self.pending_decoder_apply = Some(pending_path);
            self.error = None;
            self.decoder_download_status = Some("Downloading native decoder... 0%".into());
            self.update_status();
            crate::update_popup::set_decoder_progress(self.hwnd, Some(0));

            let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let flag = cancelled.clone();
            let tx = self.decoder_download_tx.clone();
            let hwnd = self.hwnd.0 as usize;
            self.decoder_download_thread = Some((
                cancelled,
                std::thread::spawn(move || {
                    let post_event = |event: crate::update::DownloadEvent| {
                        if !flag.load(std::sync::atomic::Ordering::Relaxed)
                            && tx.send(event).is_ok()
                        {
                            // SAFETY: completion targets only the owned panel HWND until the worker joins on Drop.
                            unsafe {
                                let _ = PostMessageW(
                                    HWND(hwnd as *mut _),
                                    DECODER_DOWNLOAD,
                                    WPARAM(0),
                                    LPARAM(0),
                                );
                            }
                        }
                    };
                    let result =
                        crate::update::download_verified_decoder(&runtime_dir, &flag, |pct| {
                            if pct == Some(100) {
                                post_event(crate::update::DownloadEvent::Verifying);
                            } else {
                                post_event(crate::update::DownloadEvent::Progress(pct));
                            }
                        });
                    match result {
                        Ok((path, sha)) => {
                            post_event(crate::update::DownloadEvent::Ready(path, sha))
                        }
                        Err(err) => post_event(crate::update::DownloadEvent::Failed(err)),
                    }
                }),
            ));
            Ok(())
        }
    }
    fn ensure_decoder_for(&mut self, source: &Path) -> Result<bool, String> {
        if decoder_path().is_ok() {
            return Ok(true);
        }
        #[cfg(feature = "store")]
        {
            let _ = source;
            let _ = decoder_path()?;
            Ok(true)
        }
        #[cfg(not(feature = "store"))]
        {
            if self.hwnd.0.is_null() {
                let _ = decoder_path()?;
                return Ok(true);
            }
            self.pending_decoder_apply = Some(source.to_path_buf());
            if self.decoder_download_thread.is_some() {
                return Ok(false);
            }
            crate::update_popup::show_decoder(self.hwnd, ACTION);
            Ok(false)
        }
    }
    fn decoder_download_event(&mut self) -> Result<bool, String> {
        let mut ready_path: Option<PathBuf> = None;
        let mut finished_err: Option<String> = None;
        let mut status_changed = false;
        while let Ok(ev) = self.decoder_download_rx.try_recv() {
            match ev {
                crate::update::DownloadEvent::Progress(Some(pct)) => {
                    self.decoder_download_status =
                        Some(format!("Downloading native decoder... {pct}%"));
                    crate::update_popup::set_decoder_progress(self.hwnd, Some(pct));
                    status_changed = true;
                }
                crate::update::DownloadEvent::Progress(None) => {
                    self.decoder_download_status = Some("Downloading native decoder...".into());
                    crate::update_popup::set_decoder_progress(self.hwnd, None);
                    status_changed = true;
                }
                crate::update::DownloadEvent::Verifying => {
                    self.decoder_download_status =
                        Some("Verifying and extracting native decoder...".into());
                    crate::update_popup::set_decoder_verifying(self.hwnd);
                    status_changed = true;
                }
                crate::update::DownloadEvent::Ready(path, _sha) => {
                    ready_path = Some(path);
                }
                crate::update::DownloadEvent::Failed(err) => {
                    finished_err = Some(err);
                }
            }
        }
        if ready_path.is_some() || finished_err.is_some() {
            if let Some((_, worker)) = self.decoder_download_thread.take() {
                let _ = worker.join();
            }
            self.decoder_download_status = None;
        } else if self
            .decoder_download_thread
            .as_ref()
            .is_some_and(|(_, worker)| worker.is_finished())
            && let Some((_, worker)) = self.decoder_download_thread.take()
            && worker.join().is_err()
        {
            self.decoder_download_status = None;
            finished_err = Some("Decoder downloader stopped unexpectedly".into());
        }
        if let Some(err) = finished_err {
            crate::update_popup::set_decoder_error(self.hwnd, &err);
            return Err(err);
        }
        if ready_path.is_some() {
            self.error = None;
            crate::update_popup::dismiss_decoder(self.hwnd);
            if let Some(pending) = self.pending_decoder_apply.take() {
                return self.start_path(&pending).map(|_| false);
            }
            self.update_status();
            return Ok(false);
        }
        if status_changed {
            self.update_status();
        }
        Ok(false)
    }
    fn notify_update(&self) -> Result<(), String> {
        if !self.tray_present || self.update_tag.is_none() {
            return Ok(());
        }
        let mut data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            uFlags: NIF_INFO,
            dwInfoFlags: NIIF_INFO,
            ..Default::default()
        };
        let title = wide("WallpaperLive update available");
        let info = wide(&format!(
            "A newer version is available ({}). Open WallpaperLive to update, or click to view the GitHub release.",
            self.update_tag.as_deref().unwrap_or_default()
        ));
        let title_len = title.len().min(data.szInfoTitle.len() - 1);
        data.szInfoTitle[..title_len].copy_from_slice(&title[..title_len]);
        let info_len = info.len().min(data.szInfo.len() - 1);
        data.szInfo[..info_len].copy_from_slice(&info[..info_len]);
        // SAFETY: modifies only this application's existing tray icon with fixed-size terminated text.
        if !unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) }.as_bool() {
            return Err(
                "Windows could not show the update notification; use the tray release menu".into(),
            );
        }
        Ok(())
    }
    fn open_release(&self) -> Result<(), String> {
        let url = wide(&crate::update::release_page_url(self.update_tag.as_deref()));
        // SAFETY: tag was validated by the update checker; no response-provided URL or command is executed.
        let result = unsafe {
            ShellExecuteW(
                self.hwnd,
                w!("open"),
                PCWSTR(url.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        if result.0 as isize <= 32 {
            return Err("Windows could not open the GitHub release page".into());
        }
        Ok(())
    }
    fn open_website(&self, url: &'static str) -> Result<(), String> {
        if url != PRODUCT_URL
            && url != TRANSPARENT_BAR_URL
            && url != SUPPORT_URL
            && url != SAWERIA_URL
            && !WALLPAPER_SITES.iter().any(|(_, site)| *site == url)
        {
            return Err("Website is not in the recommendation list".into());
        }
        let url = wide(url);
        // SAFETY: fixed HTTPS allowlist, only dispatched after a user's button click.
        let result = unsafe {
            ShellExecuteW(
                self.hwnd,
                w!("open"),
                PCWSTR(url.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        if result.0 as isize <= 32 {
            return Err("Windows could not open the website in your default browser".into());
        }
        Ok(())
    }
    fn open_or_get_transparentbar(&self) -> Result<(), String> {
        let Some(exe) = find_transparentbar_exe() else {
            return self.open_website(TRANSPARENT_BAR_URL);
        };
        let mut tb_hwnd = find_transparentbar_window(&exe);
        let mut cached_list: Option<String> = None;
        let spawned = tb_hwnd.is_none();
        if spawned {
            let mut cmd = std::process::Command::new(&exe);
            if let Some(dir) = exe.parent()
                && !dir.as_os_str().is_empty()
            {
                cmd.current_dir(dir);
            }
            cmd.spawn()
                .map_err(|e| format!("Could not launch TransparentBar: {e}"))?;
            let deadline = Instant::now() + Duration::from_millis(1500);
            while Instant::now() < deadline {
                if tb_hwnd.is_none() {
                    tb_hwnd = find_transparentbar_window(&exe);
                }
                if tb_hwnd.is_some()
                    && let Ok(raw) = query_transparentbar_pipe("LIST\n", true)
                {
                    cached_list = Some(raw);
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        let mut anchor = RECT::default();
        // SAFETY: read-only screen bounds of owned button child.
        unsafe {
            GetWindowRect(self.control(visuals::TRANSPARENT_BAR), &mut anchor)
                .map_err(native_error)?;
        }
        if tb_hwnd.is_some()
            && let Some(raw_list) =
                cached_list.or_else(|| query_transparentbar_pipe("LIST\n", true).ok())
            && let Ok(dynamic_items) = parse_dynamic_menu(&raw_list)
        {
            let entries: Vec<crate::tray::MenuEntry<'_>> = dynamic_items
                .iter()
                .map(|item| crate::tray::MenuEntry {
                    id: item.id,
                    label: item.label.as_str(),
                    checked: item.checked,
                    separator_before: item.separator_before,
                })
                .collect();
            let chosen = crate::tray::menu_at(self.hwnd, anchor, &entries)?;
            if chosen == 0 {
                return Ok(());
            }
            let reply = query_transparentbar_pipe(&format!("EXEC\t{chosen}\n"), false)?;
            let line = reply.lines().next().unwrap_or("");
            if line == "ok" || line == "quit" {
                return Ok(());
            }
            if let Some(msg) = line.strip_prefix("err\t") {
                return Err(format!("TransparentBar: {msg}"));
            }
            return Err("TransparentBar did not acknowledge the selected action.".into());
        }
        let entries = transparentbar_menu_entries();
        let chosen = crate::tray::menu_at(self.hwnd, anchor, &entries)?;
        if chosen == 0 {
            return Ok(());
        }
        if chosen == TB_CMD_SUPPORT {
            return self.open_website(SUPPORT_URL);
        }
        if tb_hwnd.is_none() {
            tb_hwnd = find_transparentbar_window(&exe);
        }
        let Some(hwnd) = tb_hwnd else {
            return Err("TransparentBar is still starting. Click again in a moment.".into());
        };
        // SAFETY: legacy fallback for pre-v0.2.8 TransparentBar installs without IPC pipe.
        unsafe {
            let _ = PostMessageW(hwnd, WM_COMMAND, WPARAM(chosen), LPARAM(0));
        }
        Ok(())
    }
    fn find_wallpapers(&mut self) -> Result<(), String> {
        self.switch_tab(visuals::Tab::Sources)
    }
    fn retry_thumbnail(&mut self, path: &Path) -> Result<(), String> {
        if !self.library.iter().any(|entry| entry == path) {
            return Err("Wallpaper is not in your library".into());
        }
        validate_media(path)?;
        self.cancel_thumbnails();
        if let Some((_, worker)) = self.thumbnail_thread.take() {
            let _ = worker.join();
            self.thumbnail_pending = None;
            while self.thumbnail_rx.try_recv().is_ok() {}
        }
        self.thumbnail_failed.remove(path);
        visuals::remove_thumbnail(path);
        self.request_thumbnails();
        self.refresh_library()
    }
    fn sync_imported_folders(&mut self) {
        if !self.config_valid || (self.library.is_empty() && self.folder_roots.is_empty()) {
            return;
        }
        let now = Instant::now();
        if self
            .last_folder_sync
            .is_some_and(|prev| now.saturating_duration_since(prev) < Duration::from_secs(5))
        {
            return;
        }
        self.last_folder_sync = Some(now);
        if crate::library::sync_folders(
            &mut self.library,
            &self.folder_roots,
            &mut self.excluded_files,
        ) {
            self.marked.retain(|p| self.library.contains(p));
            if self
                .selected
                .as_ref()
                .is_some_and(|p| !self.library.contains(p))
            {
                self.selected = self.library_view().first().cloned();
            }
            let max_page = self.library_view().len().div_ceil(9).max(1) - 1;
            self.page = self.page.min(max_page);
            let _ = self.save_library(&self.library);
            let _ = self.refresh_library();
        }
    }
    fn maybe_advance_slideshow(&mut self) -> Result<(), String> {
        if self.multi_dispatch {
            return Ok(());
        }
        let is_target =
            |monitor: &str| self.settings.monitor == "*" || monitor == self.settings.monitor;
        let actively_playing = if !self.displays.is_empty() {
            self.reasons.reason().is_none()
                && self.displays.iter().any(|d| {
                    self.is_monitor_connected(&d.monitor)
                        && is_target(&d.monitor)
                        && d.loaded
                        && d.playback.is_some()
                        && !d.requested_pause
                        && d.pause_reason.is_none()
                        && d.dormant.is_none()
                })
        } else {
            self.loaded
                && self.playback.is_some()
                && !self.requested_pause
                && self.reasons.reason().is_none()
                && self.dormant.is_none()
        };
        if !self.slideshow_clock.record(
            actively_playing,
            Instant::now(),
            self.settings.slideshow.interval(),
        ) {
            return Ok(());
        }
        let filtered_pool: Vec<PathBuf> =
            crate::library::view(&self.library, self.folder_filter.as_deref(), "", self.sort)
                .into_iter()
                .filter(|p| p.is_file())
                .collect();
        let pool = if filtered_pool.len() >= 2 {
            filtered_pool
        } else {
            self.library
                .iter()
                .filter(|p| p.is_file())
                .cloned()
                .collect()
        };
        let current = self
            .playback
            .as_ref()
            .map(|p| p.path.as_path())
            .or_else(|| {
                self.displays
                    .iter()
                    .filter(|d| self.is_monitor_connected(&d.monitor) && is_target(&d.monitor))
                    .find_map(|d| d.playback.as_ref().map(|p| p.path.as_path()))
            })
            .or(self.settings.path.as_deref());
        let Some(next) = pick_next_slideshow_wallpaper(
            &pool,
            current,
            self.settings.slideshow.is_shuffle(),
            random_index,
        ) else {
            return Ok(());
        };
        self.selected = Some(next.clone());
        self.dormant = None;
        self.resume_position = 0.0;
        self.start_path(&next)
    }
    fn show(&mut self) {
        set_background_efficiency(false);
        // SAFETY: own panel only; showing a hidden maximized window preserves its state.
        unsafe {
            let _ = visuals::enable_backdrop(self.hwnd);
            let iconic = IsIconic(self.hwnd).as_bool();
            let was_hidden = !IsWindowVisible(self.hwnd).as_bool();
            let animate_backdrop = visuals::os_window_animations_enabled();
            if animate_backdrop {
                if iconic || was_hidden {
                    visuals::begin_backdrop_transition(self.hwnd);
                }
            } else {
                let _ = KillTimer(self.hwnd, RESTORE_BACKDROP_TIMER_ID);
                visuals::clear_backdrop_transition(self.hwnd);
            }
            let _ = ShowWindow(self.hwnd, if iconic { SW_RESTORE } else { SW_SHOW });
            if (iconic || was_hidden) && animate_backdrop {
                let _ = SetTimer(
                    self.hwnd,
                    RESTORE_BACKDROP_TIMER_ID,
                    RESTORE_BACKDROP_MS,
                    None,
                );
            }
            if self.status_dirty.get() {
                self.update_status();
            }
            let _ = SetForegroundWindow(self.hwnd);
            SendMessageW(
                self.hwnd,
                WM_CHANGEUISTATE,
                WPARAM(UIS_SET as usize | ((UISF_HIDEFOCUS as usize) << 16)),
                LPARAM(0),
            );
            let _ = SetFocus(self.control(PICK));
            let _ = RedrawWindow(
                self.hwnd,
                None,
                None,
                RDW_INVALIDATE | RDW_UPDATENOW | RDW_ALLCHILDREN,
            );
        }
        if let Some(tag) = self.update_tag.as_deref()
            && !self.update_popup_dismissed
        {
            crate::update_popup::show(self.hwnd, ACTION, tag);
        }
        self.sync_imported_folders();
        self.request_thumbnails();
    }
    fn tray_menu(&mut self, anchor: WPARAM) -> Result<bool, String> {
        let items = tray_menu_items(
            self.reasons.manual,
            self.settings.audio_enabled,
            self.settings.audio_volume,
            cfg!(feature = "store"),
        );
        let id = crate::tray::popup(self.hwnd, anchor, &items)?;
        self.action(id, 0)
    }
    fn release_playback(&mut self) {
        self.playback = None;
        self.playback_info = None;
        visuals::playing(None);
        self.loaded = false;
        self.load_request = 0;
        self.load_entry = None;
        self.file_loaded = None;
        self.video_ready = None;
        self.loading_since = None;
        self.paused_since = None;
        self.pause_trimmed = false;
        self.actual_pause = false;
        self.requested_pause = false;
        // SAFETY: teardown cancels only the timer owned by this controller.
        if !self.multi_dispatch {
            self.timer_interval_ms = 0;
            unsafe {
                let _ = KillTimer(self.hwnd, 1);
            }
        }
    }
    fn start(&mut self) -> Result<(), String> {
        let path = self
            .selected
            .clone()
            .ok_or("Select a wallpaper file first")?;
        self.dormant = None;
        self.resume_position = 0.0;
        self.slideshow_clock.reset();
        self.start_path(&path)
    }
    fn start_path(&mut self, source: &Path) -> Result<(), String> {
        let path = validate_media(source)?;
        let root = wide(&format!(
            "{}\\",
            &path.to_str().ok_or("Invalid file name")?[..2]
        ));
        // SAFETY: read-only local drive check; no remote media or command execution.
        if !matches!(unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) }, 2 | 3 | 5) {
            return Err("Media must be on a local drive, not a network drive".into());
        }
        if !self.ensure_decoder_for(&path)? {
            return Ok(());
        }
        if !self.multi_dispatch && !self.monitors.is_empty() {
            return self.start_targets(&path);
        }
        self.recovery = None;
        let rect = self.screen().rect;
        let display = (
            (rect.right - rect.left) as u32,
            (rect.bottom - rect.top) as u32,
        );
        self.cancel_preparation();
        self.dormant = None;
        self.paused_since = None;
        self.pause_trimmed = false;
        self.update_reasons();
        let is_image = crate::core::image_extension(&path);
        let prepared = crate::cache::Prepared {
            path: path.clone(),
            width: 0,
            height: 0,
            fps: 0.0,
            cached: false,
            note: if self.settings.quality == crate::core::Quality::Native {
                "Native quality (original media)".into()
            } else if is_image {
                "Original image (video cache only)".into()
            } else {
                "Original media".into()
            },
        };
        self.load_prepared(path.clone(), prepared, self.resume_position)?;
        if self.settings.quality != crate::core::Quality::Native && !is_image {
            self.preparation = Some((path, display, crate::cache::CACHE_FPS));
            self.launch_preparation()?;
        }
        self.update_status();
        Ok(())
    }
    fn cancel_preparation(&mut self) {
        if let Some((cancelled, _)) = &self.preparation_thread {
            cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.preparation_id = self.preparation_id.wrapping_add(1);
        self.preparation = None;
        self.prepared_waiting = None;
        while self.preparation_rx.try_recv().is_ok() {}
    }
    fn launch_preparation(&mut self) -> Result<(), String> {
        if self
            .preparation_thread
            .as_ref()
            .is_some_and(|(_, worker)| worker.is_finished())
        {
            if let Some((_, worker)) = self.preparation_thread.take() {
                let _ = worker.join();
            }
            self.prepared()?;
        }
        if self.cache_busy || self.preparation_thread.is_some() || self.reasons.reason().is_some() {
            return Ok(());
        }
        let Some((path, display, fps)) = self.preparation.clone() else {
            return Ok(());
        };
        let dll = decoder_path()?;
        let directory = self
            .config
            .parent()
            .ok_or("Invalid cache directory")?
            .join("video-cache");
        let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = cancelled.clone();
        let tx = self.preparation_tx.clone();
        let id = self.preparation_id;
        let quality = self.settings.quality;
        let gpu_preference = self.settings.gpu_preference;
        let hwnd = self.hwnd.0 as usize;
        let worker = std::thread::spawn(move || {
            let result = crate::cache::prepare(
                &dll,
                &path,
                &directory,
                display,
                fps,
                quality,
                gpu_preference,
                &flag,
            );
            if tx.send((id, result)).is_ok() {
                // SAFETY: worker only posts completion; App owns and joins its lifetime on exit.
                unsafe {
                    let _ = PostMessageW(HWND(hwnd as *mut _), PREPARED, WPARAM(0), LPARAM(0));
                }
            }
        });
        self.preparation_thread = Some((cancelled, worker));
        Ok(())
    }
    fn prepared(&mut self) -> Result<(), String> {
        while let Ok((id, result)) = self.preparation_rx.try_recv() {
            if id != self.preparation_id {
                continue;
            }
            let Some((path, display, _)) = self.preparation.take() else {
                continue;
            };
            let prepared = match result {
                Ok(prepared) => prepared,
                Err(error) => {
                    self.error = Some(format!(
                        "Original playback kept; display cache unavailable: {error}"
                    ));
                    continue;
                }
            };
            let rect = self.screen().rect;
            if display
                != (
                    (rect.right - rect.left) as u32,
                    (rect.bottom - rect.top) as u32,
                )
            {
                return self.start_path(&path);
            }
            if !prepared.cached {
                if self.playback.as_ref().is_some_and(|p| p.path == path) {
                    self.playback_info = Some(prepared);
                }
                continue;
            }
            self.prepared_waiting = Some((Instant::now(), path, prepared));
        }
        self.update_status();
        Ok(())
    }
    fn load_prepared(
        &mut self,
        path: PathBuf,
        prepared: crate::cache::Prepared,
        position: f64,
    ) -> Result<(), String> {
        let rect = self.screen().rect;
        let display_size = (rect.right - rect.left, rect.bottom - rect.top);
        let monitor_name = self.screen().name.clone();
        let audio_enabled = self.display_audio() && self.settings.audio_volume > 0;
        let audio_volume = self.settings.audio_volume;
        let request;
        if let Some(playback) = &mut self.playback {
            playback.surface.place(rect)?;
            playback.player.pause(true)?;
            let _ = playback.player.poll();
            playback.player.set_volume(audio_volume)?;
            playback.player.set_audio(audio_enabled)?;
            playback.audio_enabled = audio_enabled;
            playback.audio_volume = audio_volume;
            playback.display_size = display_size;
            playback.specs = PlaybackSpecs::default();
            request = playback.player.load(&prepared.path)?;
            playback.path = path;
        } else {
            #[cfg(not(test))]
            let surface = Surface::create(rect)?;
            #[cfg(test)]
            let surface = Surface::isolated(self.hwnd, rect)?;
            let shader_cache_dir = self.shader_cache_directory();
            let player = Mpv::open_at_with_options(
                &decoder_path()?,
                surface.hwnd,
                self.hwnd,
                mpv::OpenOptions {
                    fit: self.settings.fit,
                    quality: self.settings.quality,
                    gpu_preference: self.settings.gpu_preference,
                    monitor: Some(&monitor_name),
                    d3d11_flip: false,
                    shader_cache_dir: shader_cache_dir.as_deref(),
                },
            )?;
            player.pause(true)?;
            player.set_volume(audio_volume)?;
            player.set_audio(audio_enabled)?;
            request = player.load(&prepared.path)?;
            self.playback = Some(Playback {
                player,
                surface,
                path,
                audio_enabled,
                audio_volume,
                display_size,
                specs: PlaybackSpecs::default(),
            });
        }
        crate::clock_widget::sync_zorder();
        self.playback_info = Some(prepared);
        self.resume_position = position;
        self.requested_pause = true;
        self.loaded = false;
        self.load_request = request;
        self.load_entry = None;
        self.file_loaded = None;
        self.video_ready = None;
        self.loading_since = Some(Instant::now());
        self.error = None;
        self.arm_monitor()?;
        self.request_thumbnails();
        self.update_status();
        Ok(())
    }
    fn stop(&mut self) -> Result<(), String> {
        if !self.multi_dispatch && !self.displays.is_empty() {
            let previous = self.settings.clone();
            self.settings.path = None;
            self.settings.wallpapers.clear();
            if let Err(error) = self.save() {
                self.settings = previous;
                return Err(error);
            }
            for index in 0..self.displays.len() {
                self.with_display(index, |app| {
                    app.cancel_preparation();
                    app.recovery = None;
                    app.dormant = None;
                    app.release_playback();
                    Ok(())
                })?;
            }
            self.displays
                .retain(|display| display.preparation_thread.is_some());
            self.reasons.manual = false;
            self.audio_monitor = None;
            visuals::playing_displays(&[]);
            self.error = None;
            if !self.displays.is_empty() || self.thumbnail_thread.is_some() {
                self.arm_monitor()?;
            }
            self.refresh_library()?;
            self.update_status();
            return Ok(());
        }
        self.cancel_preparation();
        self.dormant = None;
        self.recovery = None;
        self.release_playback();
        self.reasons.manual = false;
        self.settings.path = None;
        self.timer_interval_ms = 0;
        unsafe {
            let _ = KillTimer(self.hwnd, 1);
        }
        if self.preparation_thread.is_some() || self.thumbnail_thread.is_some() {
            self.arm_monitor()?;
        }
        self.save()?;
        self.error = None;
        self.update_status();
        Ok(())
    }
    fn update_reasons(&mut self) {
        if self.monitors.is_empty() {
            return;
        }
        // SAFETY: read-only system and window queries; never injects into other processes.
        unsafe {
            if !self.multi_dispatch {
                let mut status = SYSTEM_POWER_STATUS::default();
                if GetSystemPowerStatus(&mut status).is_ok() {
                    let mode = self.settings.battery_pause();
                    let on_battery = status.ACLineStatus == 0;
                    let saver_on = status.SystemStatusFlag != 0;
                    self.reasons.battery_saver = mode == crate::core::BatteryPause::SaverOnly
                        && mode.should_pause(on_battery, saver_on);
                    self.reasons.battery = mode == crate::core::BatteryPause::Always
                        && mode.should_pause(on_battery, saver_on);
                }
                self.reasons.remote = GetSystemMetrics(SM_REMOTESESSION) != 0;
                if self.wts_tick == 0 || self.reasons.remote || self.reasons.disconnected {
                    let mut protocol = windows::core::PWSTR::null();
                    let mut bytes = 0;
                    if WTSQuerySessionInformationW(
                        WTS_CURRENT_SERVER_HANDLE,
                        WTS_CURRENT_SESSION,
                        WTSClientProtocolType,
                        &mut protocol,
                        &mut bytes,
                    )
                    .is_ok()
                    {
                        if bytes >= 2 && !protocol.0.is_null() {
                            self.reasons.remote |= std::ptr::read_unaligned(protocol.0) != 0;
                        }
                        WTSFreeMemory(protocol.0.cast());
                    }
                    let mut state = windows::core::PWSTR::null();
                    bytes = 0;
                    if WTSQuerySessionInformationW(
                        WTS_CURRENT_SERVER_HANDLE,
                        WTS_CURRENT_SESSION,
                        WTSConnectState,
                        &mut state,
                        &mut bytes,
                    )
                    .is_ok()
                    {
                        if bytes >= 4 && !state.0.is_null() {
                            self.reasons.disconnected =
                                std::ptr::read_unaligned(state.0.cast::<u32>()) != 0;
                        }
                        WTSFreeMemory(state.0.cast());
                    }
                }
                self.wts_tick = (self.wts_tick + 1) % 10;
            }
            if !self.settings.pause_fullscreen {
                self.reasons.fullscreen = false;
                self.reasons.maximized = false;
                self.reasons.occluded = false;
            } else {
                if !self.window_snapshot_valid {
                    collect_occluding_windows_into(&mut self.occluding_buf);
                }
                let screen = self.screen();
                let (fullscreen, maximized, occluded) = crate::core::evaluate_display_windows(
                    &self.occluding_buf,
                    screen.rect,
                    screen.work_rect,
                );
                self.reasons.fullscreen = fullscreen;
                self.reasons.maximized = maximized;
                self.reasons.occluded = occluded;
            }
        }
    }
    fn needs_fast_monitor(&self) -> bool {
        let self_fast = (self.playback.is_some() && !self.loaded)
            || self.recovery.is_some()
            || self.preparation.is_some()
            || self.prepared_waiting.is_some()
            || self.paused_since.is_some();
        let display_fast = self
            .displays
            .iter()
            .filter(|d| self.is_monitor_connected(&d.monitor))
            .any(|d| {
                (d.playback.is_some() && !d.loaded)
                    || d.recovery.is_some()
                    || d.preparation.is_some()
                    || d.prepared_waiting.is_some()
                    || d.paused_since.is_some()
            });
        let settling = self
            .display_settle_until
            .is_some_and(|until| Instant::now() < until);
        self_fast || display_fast || self.thumbnail_thread.is_some() || settling
    }
    fn arm_monitor(&mut self) -> Result<(), String> {
        // When hidden in tray and steady, WinEventHook + power/session notifications fire immediately,
        // so the fallback poll only needs a low-frequency 4000ms cadence.
        let panel_hidden = !self.hwnd.0.is_null()
            && unsafe { !IsWindowVisible(self.hwnd).as_bool() || IsIconic(self.hwnd).as_bool() };
        let interval = if self.needs_fast_monitor() {
            500
        } else if panel_hidden {
            4000
        } else {
            2000
        };
        if self.timer_interval_ms == interval {
            return Ok(());
        }
        // SAFETY: timer belongs to controller, never drives video or thumbnail redraw.
        if unsafe { SetTimer(self.hwnd, 1, interval, None) } == 0 {
            return Err("Could not start the playback monitor".into());
        }
        self.timer_interval_ms = interval;
        Ok(())
    }
    fn tick(&mut self) -> Result<(), String> {
        if !self.multi_dispatch && !self.displays.is_empty() {
            return self.tick_displays();
        }
        self.update_reasons();
        self.prepared()?;
        self.events()?;
        let paused = self.reasons.reason().is_some();
        let can_recover = !paused || can_recover_while_paused(&self.reasons);
        if can_recover {
            if let Some(dormant) = self.dormant.take() {
                self.resume_position = dormant.position;
                self.start_path(&dormant.path)?;
            }
            if self
                .recovery
                .as_ref()
                .is_some_and(|(due, _, _)| Instant::now() >= *due)
                && let Some((_, tries, path)) = self.recovery.take()
            {
                match self.start_path(&path) {
                    Ok(()) => {}
                    Err(error) if tries < 2 => {
                        self.recovery = Some((
                            Instant::now() + Duration::from_millis(1200),
                            tries + 1,
                            path,
                        ));
                        self.error = Some(error);
                        self.arm_monitor()?;
                    }
                    Err(error) => {
                        self.timer_interval_ms = 0;
                        unsafe {
                            let _ = KillTimer(self.hwnd, 1);
                        }
                        return Err(format!(
                            "Desktop recovery failed after 3 attempts. Set the wallpaper again when Explorer is ready. {error}"
                        ));
                    }
                }
            }
            if let Some(playback) = self.playback.as_ref() {
                let placement = if self.loaded && !self.monitors.is_empty() {
                    playback
                        .surface
                        .ensure_placement(self.screen().rect)
                        .unwrap_or(Placement::Invalid)
                } else if playback.surface.valid() {
                    Placement::Valid
                } else {
                    Placement::Invalid
                };
                if placement == Placement::Adjusted {
                    crate::clock_widget::sync_zorder();
                } else if placement == Placement::Invalid {
                    let path = playback.path.clone();
                    self.resume_position =
                        playback_position(playback).unwrap_or(self.resume_position);
                    self.release_playback();
                    self.recovery = Some((Instant::now() + Duration::from_millis(500), 0, path));
                    self.arm_monitor()?;
                    self.update_status();
                    return Ok(());
                }
            }
            if self
                .loading_since
                .is_some_and(|s| s.elapsed() > Duration::from_secs(15))
            {
                self.cancel_preparation();
                self.release_playback();
                self.arm_monitor()?;
                return Err("Media did not finish loading. Try another file or decoder.".into());
            }
        }
        let still_image = self.playback.as_ref().is_some_and(|p| p.specs.still_image);
        if self.loaded && self.requested_pause != paused {
            if !paused && let Some((due, _, _)) = &mut self.prepared_waiting {
                *due = Instant::now() + Duration::from_secs(2);
            }
            if let Some(playback) = &self.playback {
                playback
                    .player
                    .pause(target_mpv_pause(paused, still_image))?;
            }
            self.requested_pause = paused;
        }
        if paused {
            if let Some((_, path, _)) = self.prepared_waiting.take() {
                self.cancel_preparation();
                let rect = self.screen().rect;
                self.preparation = Some((
                    path,
                    (
                        (rect.right - rect.left) as u32,
                        (rect.bottom - rect.top) as u32,
                    ),
                    crate::cache::CACHE_FPS,
                ));
            }
            if self.preparation.is_some()
                && self
                    .preparation_thread
                    .as_ref()
                    .is_some_and(|(cancelled, _)| {
                        !cancelled.load(std::sync::atomic::Ordering::Relaxed)
                    })
            {
                let preparation = self.preparation.take();
                self.cancel_preparation();
                self.preparation = preparation;
            }
            if !self.multi_dispatch && self.thumbnail_paused() {
                self.cancel_thumbnails();
            }
            self.launch_preparation()?;
            self.request_thumbnails();
            if self.loaded && self.requested_pause && self.dormant.is_none() {
                let since = *self.paused_since.get_or_insert_with(Instant::now);
                let entered = if let Some(grace) = dormant_grace(&self.reasons)
                    && since.elapsed() >= grace
                    && let Some(playback) = &self.playback
                {
                    let path = playback.path.clone();
                    let position = playback_position(playback).unwrap_or(0.0);
                    self.release_playback();
                    self.dormant = Some(Dormant { path, position });
                    trim_working_set();
                    true
                } else {
                    false
                };
                if !entered && !self.pause_trimmed && since.elapsed() >= Duration::from_secs(1) {
                    self.pause_trimmed = true;
                    trim_working_set();
                }
            } else {
                self.paused_since = None;
                self.pause_trimmed = false;
            }
            if !self.multi_dispatch {
                let _ = self.arm_monitor();
            }
            self.update_status();
            return Ok(());
        }
        self.paused_since = None;
        self.pause_trimmed = false;
        if (self.playback.is_none() || self.loaded)
            && !self.requested_pause
            && self
                .prepared_waiting
                .as_ref()
                .is_some_and(|(due, _, _)| Instant::now() >= *due)
            && let Some((_, path, prepared)) = self.prepared_waiting.take()
        {
            let position = self
                .playback
                .as_ref()
                .and_then(playback_position)
                .unwrap_or(0.0);
            self.load_prepared(path, prepared, position)?;
        }
        self.launch_preparation()?;
        self.request_thumbnails();
        self.update_status();
        self.maybe_advance_slideshow()?;
        if !self.multi_dispatch
            && self
                .display_settle_until
                .is_some_and(|until| Instant::now() >= until)
        {
            self.display_settle_until = None;
            if self.settings.clock_enabled {
                self.sync_clock();
            }
        }
        if self.playback.is_none()
            && self.dormant.is_none()
            && self.preparation.is_none()
            && self.recovery.is_none()
            && self.preparation_thread.is_none()
            && self.prepared_waiting.is_none()
            && self.thumbnail_thread.is_none()
            && self.display_settle_until.is_none()
        {
            self.timer_interval_ms = 0;
            unsafe {
                let _ = KillTimer(self.hwnd, 1);
            }
        } else if !self.multi_dispatch {
            self.arm_monitor()?;
        }
        Ok(())
    }
    fn events(&mut self) -> Result<(), String> {
        let events = self
            .playback
            .as_ref()
            .map(|p| p.player.poll())
            .unwrap_or_default();
        for event in events {
            self.event(event)?;
        }
        self.finish_load()?;
        self.update_status();
        Ok(())
    }
    fn event(&mut self, event: Event) -> Result<(), String> {
        match event {
            Event::LoadAccepted { request, entry } if request == self.load_request => {
                self.load_entry = Some(entry)
            }
            Event::LoadAccepted { .. } => {}
            Event::Started(entry) => {
                if self.load_entry == Some(entry) || self.load_entry.is_none() {
                    self.file_loaded = None;
                    self.video_ready = None;
                }
            }
            Event::Loaded(entry) => self.file_loaded = entry,
            Event::Ready(entry) => self.video_ready = entry,
            Event::FileFailed { entry, error } if self.load_entry == Some(entry) => {
                self.cancel_preparation();
                self.release_playback();
                self.arm_monitor()?;
                return Err(error);
            }
            Event::FileFailed { .. } => {}
            Event::Failed(error) => {
                self.cancel_preparation();
                self.release_playback();
                self.arm_monitor()?;
                return Err(error);
            }
            Event::FrameRateFailed(error) => {
                self.error = Some(format!("Frame-rate change failed; wallpaper kept: {error}"))
            }
            Event::Pause(paused) => {
                if paused && !self.actual_pause && self.loaded && self.reasons.reason().is_some() {
                    // Compacts heap and trims resident pages while retaining last frame for fast resume.
                    trim_working_set();
                }
                self.actual_pause = paused;
            }
        }
        Ok(())
    }
    fn finish_load(&mut self) -> Result<(), String> {
        if self.loaded
            || self.load_entry.is_none()
            || self.file_loaded != self.load_entry
            || self.video_ready != self.load_entry
        {
            return Ok(());
        }
        let Some(playback) = self.playback.as_ref() else {
            return Ok(());
        };
        if playback.player.property(c"video-format").is_none()
            || self.playback_info.as_ref().is_none_or(|info| {
                playback
                    .player
                    .property(c"path")
                    .is_none_or(|path| Path::new(&path) != info.path)
            })
        {
            return Ok(());
        }
        if let Err(error) = playback.surface.prepare_renderer() {
            self.release_playback();
            return Err(error);
        }
        if self.resume_position > 0.0 {
            playback.player.seek(self.resume_position)?;
            self.resume_position = 0.0;
        }
        let info_path = self
            .playback_info
            .as_ref()
            .map(|info| info.path.clone())
            .unwrap_or_else(|| playback.path.clone());
        let (width, height, specs) =
            read_playback_specs(&playback.player, &playback.path, &info_path);
        let source_fps = effective_source_fps(self.playback_info.as_ref(), playback);
        if !specs.still_image {
            playback.player.set_fps(self.settings.fps, source_fps)?;
        }
        let paused = self.reasons.reason().is_some();
        playback
            .player
            .pause(target_mpv_pause(paused, specs.still_image))?;
        self.requested_pause = paused;
        playback.surface.show();
        crate::clock_widget::sync_zorder();
        let playing_path = playback.path.clone();
        self.settings.path = Some(playing_path.clone());
        if let Some(monitor) = &self.active_monitor {
            self.settings.wallpapers.retain(|(name, _)| name != monitor);
            self.settings
                .wallpapers
                .push((monitor.clone(), playing_path.clone()));
        }
        if let Some(playback) = &mut self.playback {
            playback.specs = specs;
        }
        if let Some(info) = &mut self.playback_info {
            info.fps = source_fps;
            if let Some(width) = width {
                info.width = width;
            }
            if let Some(height) = height {
                info.height = height;
            }
        }
        self.loaded = true;
        if !self.multi_dispatch {
            visuals::playing(Some(playing_path));
        }
        visuals::invalidate_backdrop_cache();
        for i in 0..9 {
            unsafe {
                let _ = InvalidateRect(self.control(visuals::TILE_BASE + i), None, false);
            }
        }
        self.loading_since = None;
        // ponytail: trim one-off decoder and startup allocations now that playback is active and steady.
        trim_working_set();
        if let Err(error) = self.save() {
            self.error = Some(format!("Playing, but settings were not saved: {error}"));
        }
        Ok(())
    }
    fn format_display_specs(&self) -> Option<String> {
        let mut entries = Vec::new();
        for (idx, display) in self.displays.iter().enumerate() {
            if !self.is_monitor_connected(&display.monitor) {
                continue;
            }
            let Some(info) = display.playback_info.as_ref() else {
                continue;
            };
            let specs = display.playback.as_ref().map(|p| &p.specs);
            let display_number = self
                .monitors
                .iter()
                .position(|m| m.name == display.monitor)
                .unwrap_or(idx)
                + 1;
            entries.push((display_number, info, specs));
        }
        let (first_num, first_info, first_specs) = entries.first()?;
        let single_line = format_playback_specs(first_info, *first_specs, self.settings.fps, true);
        if entries.len() == 1 {
            let _ = first_num;
            return Some(format!("Wallpaper: {single_line}."));
        }
        let first_key = (
            first_info.width,
            first_info.height,
            first_info.fps.to_bits(),
            first_info.cached,
            first_info.note.as_str(),
            *first_specs,
        );
        let all_same = entries[1..].iter().all(|(_, info, specs)| {
            (
                info.width,
                info.height,
                info.fps.to_bits(),
                info.cached,
                info.note.as_str(),
                *specs,
            ) == first_key
        });
        if all_same {
            Some(format!("Wallpaper: {single_line}."))
        } else {
            let mut per_display = Vec::with_capacity(entries.len());
            for (display_number, info, specs) in entries {
                let compact = format_playback_specs(info, specs, self.settings.fps, false);
                per_display.push(format!("D{display_number}: {compact}"));
            }
            Some(per_display.join(" | "))
        }
    }
    fn update_status(&self) {
        if self.multi_dispatch {
            return;
        }
        if !self.hwnd.0.is_null()
            && unsafe { !IsWindowVisible(self.hwnd).as_bool() || IsIconic(self.hwnd).as_bool() }
        {
            self.status_dirty.set(true);
            return;
        }
        self.status_dirty.set(false);
        let status = if let Some(error) = &self.error {
            format!("Error: {error}")
        } else if let Some(msg) = &self.decoder_download_status {
            msg.clone()
        } else if self
            .displays
            .iter()
            .any(|d| self.is_monitor_connected(&d.monitor) && d.active())
        {
            let ready = self
                .displays
                .iter()
                .filter(|d| {
                    self.is_monitor_connected(&d.monitor) && d.loaded && d.playback.is_some()
                })
                .count();
            let paused = self
                .displays
                .iter()
                .filter(|d| {
                    if !self.is_monitor_connected(&d.monitor) {
                        return false;
                    }
                    let still = d.playback.as_ref().is_some_and(|p| p.specs.still_image);
                    is_playback_paused(d.loaded, d.requested_pause, d.actual_pause, still)
                        || d.dormant.is_some()
                })
                .count();
            let loading = self
                .displays
                .iter()
                .filter(|d| {
                    self.is_monitor_connected(&d.monitor) && d.playback.is_some() && !d.loaded
                })
                .count();
            let waiting = self
                .displays
                .iter()
                .filter(|d| {
                    self.is_monitor_connected(&d.monitor)
                        && d.recovery.is_some()
                        && d.playback.is_none()
                })
                .count();
            let preparation = if self.displays.iter().any(|d| {
                self.is_monitor_connected(&d.monitor)
                    && (d.preparation.is_some() || d.prepared_waiting.is_some())
            }) {
                " Preparing display cache in background; temporary RAM may be higher."
            } else {
                ""
            };
            let reason = self
                .reasons
                .reason()
                .or_else(|| {
                    self.displays
                        .iter()
                        .filter(|d| self.is_monitor_connected(&d.monitor))
                        .find_map(|d| d.pause_reason)
                })
                .unwrap_or("Auto-pause per display");
            let spec_line = self.format_display_specs();
            let limit_note = if spec_line.is_none() {
                format!(" Limit {} FPS.", self.settings.fps)
            } else {
                String::new()
            };
            let sound_status = if self.settings.audio_enabled && self.settings.audio_volume > 0 {
                format!("{}% (one display)", self.settings.audio_volume)
            } else {
                "Off".to_owned()
            };
            let line1 = format!(
                "{} playing, {paused} paused, {loading} loading, {waiting} waiting.{limit_note} Sound: {sound_status}. {reason}.{preparation}",
                ready.saturating_sub(paused),
            );
            match spec_line {
                Some(line2) => format!("{line1}\r\n{line2}"),
                None => line1,
            }
        } else if self.recovery.is_some() {
            "Desktop changed. Restoring wallpaper...".into()
        } else if self.reasons.reason().is_some() && self.playback.is_some() {
            format!(
                "{}. Last frame kept; resume does not reload.",
                self.reasons.reason().unwrap_or("Paused")
            )
        } else if self.preparation.is_some() {
            "Playing original; preparing display cache in background. Temporary RAM may be higher."
                .into()
        } else if self.dormant.is_some() {
            format!(
                "{}. Decoder released; resume reloads wallpaper.",
                self.reasons.reason().unwrap_or("Waiting to resume")
            )
        } else if self.playback.is_none() {
            "Choose a file from your library, then Set wallpaper.".into()
        } else if !self.loaded {
            "Loading media...".into()
        } else if let Some(reason) = self.reasons.reason() {
            reason.into()
        } else if self.actual_pause && !self.playback.as_ref().is_some_and(|p| p.specs.still_image)
        {
            "Resuming playback...".into()
        } else {
            let sound_status = if self.settings.audio_enabled && self.settings.audio_volume > 0 {
                format!("{}%", self.settings.audio_volume)
            } else {
                "Off".to_owned()
            };
            let line1 = format!(
                "Sound: {sound_status}. Auto-pause: {}.",
                if self.settings.pause_fullscreen {
                    "On"
                } else {
                    "Off"
                }
            );
            match self.playback_info.as_ref() {
                Some(info) => format!(
                    "{line1}\r\nWallpaper: {}.",
                    format_playback_specs(
                        info,
                        self.playback.as_ref().map(|p| &p.specs),
                        self.settings.fps,
                        true,
                    )
                ),
                None => line1,
            }
        };
        if self.status_cache.borrow().0 != status {
            self.text(STATUS, &status);
        }
        let label = if self.reasons.manual {
            "Resume"
        } else {
            "Pause"
        };
        if self.status_cache.borrow().1 != label {
            self.text(PAUSE, label);
            self.status_cache.borrow_mut().1 = label;
        }
        let sound = sound_button_label(self.settings.audio_enabled, self.settings.audio_volume);
        if self.status_cache.borrow().2 != sound {
            self.text(visuals::AUDIO, &sound);
            self.status_cache.borrow_mut().2 = sound;
        }
        let active = self.playback.is_some()
            || self.recovery.is_some()
            || self.preparation.is_some()
            || self.dormant.is_some()
            || self.displays.iter().any(DisplayState::active);
        if self.status_cache.borrow().3 != Some(active) {
            unsafe {
                let _ = EnableWindow(self.control(PAUSE), active);
                let _ = EnableWindow(self.control(STOP), active);
            }
            self.status_cache.borrow_mut().3 = Some(active);
        }
    }
    fn pick(&mut self) -> Result<(), String> {
        let mut file = vec![0u16; 65536];
        let filter = wide(
            "Wallpaper media\0*.mp4;*.gif;*.mkv;*.webm;*.mov;*.avi;*.mpg;*.mpeg;*.m4v;*.apng;*.png;*.jpg;*.jpeg;*.bmp;*.webp\0\0",
        );
        let mut dialog = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: self.hwnd,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: windows::core::PWSTR(file.as_mut_ptr()),
            nMaxFile: file.len() as u32,
            Flags: OFN_FILEMUSTEXIST
                | OFN_PATHMUSTEXIST
                | OFN_NOCHANGEDIR
                | OFN_EXPLORER
                | OFN_ALLOWMULTISELECT,
            ..Default::default()
        };
        if unsafe { GetOpenFileNameW(&mut dialog) }.as_bool() {
            let paths = parse_open_file_names(&file);
            self.add_media_many(paths)?;
        } else {
            let error = unsafe { CommDlgExtendedError() };
            if error.0 != 0 {
                return Err(format!("File picker failed ({})", error.0));
            }
        }
        Ok(())
    }
    fn import_folder(&mut self, source: &Path) -> Result<(), String> {
        let files = crate::library::scan_folder(source)?;
        if files.is_empty() {
            return Err("No supported wallpaper files found in this folder".into());
        }
        let added: Vec<_> = files
            .iter()
            .filter(|file| !self.library.contains(file))
            .cloned()
            .collect();
        let mut library = added;
        library.extend(self.library.iter().cloned());
        if library.len() > crate::library::MAX_FILES {
            return Err("Library would exceed 4096 files; existing entries were kept".into());
        }
        let root = source.canonicalize().map_err(|e| e.to_string())?;
        let root = root.to_str().ok_or("Folder name is not valid Unicode")?;
        let root = PathBuf::from(root.strip_prefix(r"\\?\").unwrap_or(root));
        let previous = self.folder_roots.clone();
        let previous_excluded = self.excluded_files.clone();
        if !self.folder_roots.contains(&root) {
            self.folder_roots.push(root.clone());
        }
        self.excluded_files.retain(|excluded| {
            !crate::library::in_any_folder(excluded, std::slice::from_ref(&root))
        });
        if let Err(error) = self.save_library(&library) {
            self.folder_roots = previous;
            self.excluded_files = previous_excluded;
            return Err(error);
        }
        self.library = library;
        self.folder_filter = Some(root);
        self.marked.clear();
        self.selected = files.first().cloned();
        self.page = 0;
        self.error = None;
        self.refresh_library()?;
        self.update_status();
        Ok(())
    }
    fn pick_folder(&mut self) -> Result<(), String> {
        let folder = unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED)
                .ok()
                .map_err(native_error)?;
            let result = (|| -> Result<Option<PathBuf>, String> {
                let dialog: IFileOpenDialog =
                    CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)
                        .map_err(native_error)?;
                dialog
                    .SetOptions(
                        FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR,
                    )
                    .map_err(native_error)?;
                dialog
                    .SetTitle(w!("Add wallpaper folder"))
                    .map_err(native_error)?;
                if let Err(error) = dialog.Show(self.hwnd) {
                    if error.code().0 == 0x800704c7u32 as i32 {
                        return Ok(None);
                    }
                    return Err(native_error(error));
                }
                let item = dialog.GetResult().map_err(native_error)?;
                let path = item
                    .GetDisplayName(SIGDN_FILESYSPATH)
                    .map_err(native_error)?;
                let text = path.to_string().map_err(|e| e.to_string());
                CoTaskMemFree(Some(path.0.cast()));
                Ok(Some(PathBuf::from(text?)))
            })();
            CoUninitialize();
            result?
        };
        if let Some(folder) = folder {
            self.import_folder(&folder)?;
        }
        Ok(())
    }
    fn selector(
        &self,
        id: usize,
        labels: &[String],
        selected: usize,
    ) -> Result<Option<usize>, String> {
        let mut rect = RECT::default();
        // SAFETY: read-only screen bounds of owned child selector button.
        unsafe {
            GetWindowRect(self.control(id), &mut rect).map_err(native_error)?;
        }
        let items: Vec<(usize, &str)> = labels
            .iter()
            .enumerate()
            .map(|(index, label)| (index + 1, label.as_str()))
            .collect();
        let choice = crate::tray::dropdown_at(self.hwnd, rect, &items, Some(selected + 1))?;
        Ok(choice.checked_sub(1))
    }
    fn change_fps(&mut self, fps: u32) -> Result<(), String> {
        if !crate::core::FPS_OPTIONS.contains(&fps) {
            return Err("Invalid frame-rate limit".into());
        }
        if self.settings.fps == fps {
            return Ok(());
        }
        let old = self.settings.fps;
        self.settings.fps = fps;
        if let Err(error) = self.save() {
            self.settings.fps = old;
            return Err(error);
        }
        self.text(visuals::FPS, &format!("FPS: {fps}"));
        for display in &self.displays {
            if display.loaded
                && let Some(playback) = &display.playback
                && !playback.specs.still_image
            {
                let source_fps = effective_source_fps(display.playback_info.as_ref(), playback);
                playback.player.set_fps(fps, source_fps)?;
            }
        }
        if self.loaded
            && let Some(playback) = &self.playback
            && !playback.specs.still_image
        {
            let source_fps = effective_source_fps(self.playback_info.as_ref(), playback);
            playback.player.set_fps(fps, source_fps)?;
        }
        self.update_status();
        Ok(())
    }
    fn restart_active_wallpapers(&mut self) -> Result<(), String> {
        if !self.multi_dispatch && !self.displays.is_empty() {
            for index in 0..self.displays.len() {
                let connected = self.is_monitor_connected(&self.displays[index].monitor);
                if !connected {
                    self.with_display(index, |app| {
                        app.cancel_preparation();
                        Ok(())
                    })?;
                    continue;
                }
                let d = &self.displays[index];
                let active_source = d
                    .playback
                    .as_ref()
                    .map(|p| p.path.clone())
                    .or_else(|| d.dormant.as_ref().map(|dm| dm.path.clone()))
                    .or_else(|| d.preparation.as_ref().map(|(p, _, _)| p.clone()))
                    .or_else(|| d.recovery.as_ref().map(|(_, _, p)| p.clone()))
                    .or_else(|| {
                        self.settings
                            .wallpapers
                            .iter()
                            .find(|(m, _)| m.eq_ignore_ascii_case(&d.monitor))
                            .map(|(_, p)| p.clone())
                    });
                if let Some(path) = active_source {
                    self.with_display(index, |app| {
                        app.cancel_preparation();
                        app.recovery = None;
                        app.dormant = None;
                        app.release_playback();
                        app.start_path(&path)
                    })?;
                }
            }
            self.sync_audio()?;
            self.arm_monitor()?;
        } else if (self.playback.is_some()
            || self.preparation.is_some()
            || self.dormant.is_some()
            || self.recovery.is_some())
            && let Some(path) = self.settings.path.clone()
        {
            self.cancel_preparation();
            self.recovery = None;
            self.dormant = None;
            self.release_playback();
            self.start_path(&path)?;
        }
        Ok(())
    }
    fn change_quality(&mut self, quality: crate::core::Quality) -> Result<(), String> {
        if self.settings.quality == quality {
            return Ok(());
        }
        let old = self.settings.quality;
        self.settings.quality = quality;
        if let Err(error) = self.save() {
            self.settings.quality = old;
            return Err(error);
        }
        self.text(visuals::QUALITY, quality.label());
        self.restart_active_wallpapers()?;
        self.update_status();
        Ok(())
    }
    fn change_gpu_preference(
        &mut self,
        gpu_preference: crate::core::GpuPreference,
    ) -> Result<(), String> {
        if self.settings.gpu_preference == gpu_preference {
            return Ok(());
        }
        let old = self.settings.gpu_preference;
        self.settings.gpu_preference = gpu_preference;
        if let Err(error) = self.save() {
            self.settings.gpu_preference = old;
            return Err(error);
        }
        self.text(visuals::GPU_PREF, gpu_preference.label());
        self.restart_active_wallpapers()?;
        self.update_status();
        Ok(())
    }
    fn action(&mut self, id: usize, notification: u32) -> Result<bool, String> {
        if id == visuals::SEARCH && notification == EN_CHANGE {
            let search = window_text(self.control(visuals::SEARCH));
            if search != self.search {
                self.search = search;
                self.marked.clear();
                self.last_tile_click = None;
                self.page = 0;
                self.refresh_library()?;
            }
            return Ok(false);
        }
        if id == visuals::CLOCK_HEX_EDIT {
            if notification == EN_CHANGE {
                let raw = window_text(self.control(visuals::CLOCK_HEX_EDIT));
                if let Some(color) = parse_hex_color(&raw)
                    && color != (self.settings.clock_color & 0x00FF_FFFF)
                {
                    self.settings.clock_color = color;
                    HEX_EDIT_SYNC.with(|s| s.set(true));
                    let res = self.save_and_sync_clock();
                    HEX_EDIT_SYNC.with(|s| s.set(false));
                    res?;
                }
            } else if notification == EN_KILLFOCUS {
                let raw = window_text(self.control(visuals::CLOCK_HEX_EDIT));
                if let Some(color) = parse_hex_color(&raw) {
                    self.settings.clock_color = color;
                }
                self.save_and_sync_clock()?;
            }
            return Ok(false);
        }
        if notification != BN_CLICKED {
            return Ok(false);
        }
        visuals::cancel_transition(self.hwnd);
        match id {
            visuals::FIND_WALLPAPERS => self.find_wallpapers()?,
            visuals::SOURCES_BACK => self.switch_tab(visuals::Tab::Library)?,
            id if (visuals::SITE_BASE..visuals::SITE_BASE + WALLPAPER_SITES.len())
                .contains(&id) =>
            {
                self.open_website(WALLPAPER_SITES[id - visuals::SITE_BASE].1)?;
            }
            visuals::PRODUCT_WEBSITE => self.open_website(PRODUCT_URL)?,
            visuals::TRANSPARENT_BAR => self.open_or_get_transparentbar()?,
            visuals::SUPPORT => self.open_website(SUPPORT_URL)?,
            visuals::SAWERIA => self.open_website(SAWERIA_URL)?,
            visuals::SORT => {
                let options = crate::library::Sort::OPTIONS;
                let labels: Vec<_> = options.iter().map(|sort| sort.label().to_owned()).collect();
                let selected = options
                    .iter()
                    .position(|sort| *sort == self.sort)
                    .unwrap_or(0);
                if let Some(index) = self.selector(visuals::SORT, &labels, selected)?
                    && let Some(sort) = options.get(index)
                {
                    self.sort = *sort;
                    self.last_tile_click = None;
                    self.page = 0;
                    self.refresh_library()?;
                }
            }
            UPDATE_RELEASE => self.check_updates(true)?,
            visuals::TAB_LIBRARY => self.switch_tab(visuals::Tab::Library)?,
            visuals::TAB_SETTINGS => self.switch_tab(visuals::Tab::Settings)?,
            visuals::TAB_CLOCK => self.switch_tab(visuals::Tab::Clock)?,
            visuals::CLEAR_CACHE => self.clear_cache()?,
            visuals::ADD_FOLDER => self.pick_folder()?,
            visuals::FOLDER_FILTER => {
                let folders = self.folder_options();
                let labels: Vec<_> = std::iter::once("All folders".to_owned())
                    .chain(folders.iter().map(|p| p.to_string_lossy().into_owned()))
                    .collect();
                let selected = self
                    .folder_filter
                    .as_ref()
                    .and_then(|p| folders.iter().position(|f| f == p))
                    .map(|i| i + 1)
                    .unwrap_or(0);
                if let Some(index) = self.selector(visuals::FOLDER_FILTER, &labels, selected)? {
                    self.folder_filter = index.checked_sub(1).and_then(|i| folders.get(i)).cloned();
                    self.marked.clear();
                    self.page = 0;
                    self.selected = self.library_view().first().cloned();
                    self.refresh_library()?;
                }
            }
            visuals::SELECT_ALL => {
                let view = self.library_view();
                if view.iter().all(|p| self.marked.contains(p)) {
                    self.marked.clear();
                } else {
                    self.marked = view;
                }
                self.refresh_library()?;
            }
            visuals::FPS => {
                let labels: Vec<_> = crate::core::FPS_OPTIONS
                    .iter()
                    .map(|fps| format!("{fps} FPS"))
                    .collect();
                let selected = crate::core::FPS_OPTIONS
                    .iter()
                    .position(|fps| *fps == self.settings.fps)
                    .unwrap_or(1);
                if let Some(index) = self.selector(visuals::FPS, &labels, selected)?
                    && let Some(fps) = crate::core::FPS_OPTIONS.get(index)
                {
                    self.change_fps(*fps)?;
                }
            }
            visuals::PREVIOUS => self.step_page(-1)?,
            visuals::NEXT => self.step_page(1)?,
            id if (visuals::TILE_BASE..visuals::TILE_BASE + 9).contains(&id) => {
                if let Some(path) = self
                    .library_view()
                    .get(self.page * 9 + id - visuals::TILE_BASE)
                    .cloned()
                {
                    let double_click =
                        self.last_tile_click
                            .as_ref()
                            .is_some_and(|(prev_id, time)| {
                                *prev_id == id
                                    && time.elapsed()
                                        <= Duration::from_millis(
                                            unsafe { GetDoubleClickTime() } as u64
                                        )
                            });
                    if double_click {
                        self.last_tile_click = None;
                        self.selected = Some(path.clone());
                        self.marked = vec![path];
                        self.error = None;
                        self.refresh_library()?;
                        self.recovery = None;
                        self.start()?;
                        return Ok(false);
                    }
                    self.last_tile_click = Some((id, Instant::now()));

                    if unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0 {
                        if let Some(index) = self.marked.iter().position(|p| p == &path) {
                            self.marked.remove(index);
                        } else {
                            self.marked.push(path.clone());
                        }
                    } else {
                        self.marked = vec![path.clone()];
                    }
                    self.selected = Some(path);
                    self.error = None;
                    self.refresh_library()?;
                }
            }
            PICK => self.pick()?,
            APPLY => {
                self.recovery = None;
                self.start()?;
            }
            PAUSE => {
                self.reasons.manual = !self.reasons.manual;
                self.tick()?;
            }
            visuals::AUDIO => {
                let labels: Vec<String> = crate::core::VOLUME_OPTIONS
                    .iter()
                    .map(|&v| {
                        if v == 0 {
                            "Off (Muted)".to_owned()
                        } else {
                            format!("{v}%")
                        }
                    })
                    .collect();
                let selected = if !self.settings.audio_enabled || self.settings.audio_volume == 0 {
                    0
                } else {
                    crate::core::VOLUME_OPTIONS
                        .iter()
                        .position(|&v| v == self.settings.audio_volume)
                        .unwrap_or(crate::core::VOLUME_OPTIONS.len() - 1)
                };
                if let Some(index) = self.selector(visuals::AUDIO, &labels, selected)?
                    && let Some(&vol) = crate::core::VOLUME_OPTIONS.get(index)
                {
                    let old_enabled = self.settings.audio_enabled;
                    let old_vol = self.settings.audio_volume;
                    if vol == 0 {
                        self.settings.audio_enabled = false;
                    } else {
                        self.settings.audio_enabled = true;
                        self.settings.audio_volume = vol;
                    }
                    if let Err(error) = self.save() {
                        self.settings.audio_enabled = old_enabled;
                        self.settings.audio_volume = old_vol;
                        return Err(error);
                    }
                    let active = self.settings.audio_enabled && self.settings.audio_volume > 0;
                    if let Some(playback) = &mut self.playback {
                        playback.player.set_volume(self.settings.audio_volume)?;
                        playback.audio_volume = self.settings.audio_volume;
                        playback.player.set_audio(active)?;
                        playback.audio_enabled = active;
                    }
                    self.sync_audio()?;
                    self.update_status();
                }
            }
            TRAY_AUDIO => {
                let old_enabled = self.settings.audio_enabled;
                let old_vol = self.settings.audio_volume;
                let turning_on = !old_enabled || old_vol == 0;
                self.settings.audio_enabled = turning_on;
                if turning_on && self.settings.audio_volume == 0 {
                    self.settings.audio_volume = 100;
                }
                if let Err(error) = self.save() {
                    self.settings.audio_enabled = old_enabled;
                    self.settings.audio_volume = old_vol;
                    return Err(error);
                }
                let active = self.settings.audio_enabled && self.settings.audio_volume > 0;
                if let Some(playback) = &mut self.playback {
                    playback.player.set_volume(self.settings.audio_volume)?;
                    playback.audio_volume = self.settings.audio_volume;
                    playback.player.set_audio(active)?;
                    playback.audio_enabled = active;
                }
                self.sync_audio()?;
                self.update_status();
            }
            visuals::REMOVE => {
                if self.marked.is_empty() {
                    return Ok(false);
                }
                let prompt = wide(&format!(
                    "Remove {} selected wallpaper(s) from the library?\n\nOriginal media files will not be deleted. Any selected active or preparing wallpaper will be stopped.",
                    self.marked.len()
                ));
                if unsafe {
                    MessageBoxW(
                        self.hwnd,
                        PCWSTR(prompt.as_ptr()),
                        w!("Remove wallpaper"),
                        MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
                    )
                } == IDYES
                {
                    self.remove_selected()?;
                    self.refresh_library()?;
                    self.update_status();
                }
            }
            121 => {
                self.settings.pause_fullscreen =
                    unsafe { SendMessageW(self.control(121), BM_GETCHECK, WPARAM(0), LPARAM(0)).0 }
                        == BST_CHECKED.0 as isize;
                self.save()?;
                self.tick()?;
            }
            STOP => self.stop()?,
            OPEN => self.show(),
            EXIT => return Ok(true),
            HIDE => {
                if self.tray_present {
                    if crate::clock_widget::is_repositioning() {
                        crate::clock_widget::end_reposition(self.hwnd, ACTION, self.clock_config());
                        self.sync_clock_controls();
                    }
                    unsafe {
                        let _ = KillTimer(self.hwnd, RESTORE_BACKDROP_TIMER_ID);
                        visuals::clear_backdrop_transition(self.hwnd);
                        visuals::invalidate_backdrop_cache();
                        let _ = ShowWindow(self.hwnd, SW_HIDE);
                        crate::update_popup::sync(self.hwnd);
                    }
                    crate::clock_widget::ensure_desktop_visible();
                    self.cancel_thumbnails();
                    visuals::trim_for_tray();
                    crate::clock_widget::trim_transient_caches();
                    self.occluding_buf.clear();
                    self.occluding_buf.shrink_to_fit();
                    self.window_snapshot_valid = false;
                    // Trim panel GDI/heap memory, step down fallback timer, and shift to EcoQoS in tray.
                    if self.timer_interval_ms != 0 {
                        let _ = self.arm_monitor();
                    }
                    trim_working_set();
                    set_background_efficiency(true);
                } else {
                    return Ok(true);
                }
            }
            SCREEN => {
                let mut labels: Vec<_> = self
                    .monitors
                    .iter()
                    .enumerate()
                    .map(|(i, monitor)| {
                        format!(
                            "Display {}  {} x {}{}",
                            i + 1,
                            monitor.rect.right - monitor.rect.left,
                            monitor.rect.bottom - monitor.rect.top,
                            if monitor.primary { " (primary)" } else { "" }
                        )
                    })
                    .collect();
                labels.insert(0, format!("All displays ({})", self.monitors.len()));
                let selected = if self.settings.monitor == "*" {
                    0
                } else {
                    self.monitors
                        .iter()
                        .position(|m| m.name == self.settings.monitor)
                        .map(|index| index + 1)
                        .unwrap_or(1)
                };
                if let Some(index) = self.selector(SCREEN, &labels, selected)? {
                    let (monitor, pinned) = if index == 0 {
                        ("*".to_owned(), false)
                    } else {
                        (
                            self.monitors
                                .get(index - 1)
                                .ok_or("Display selection changed")?
                                .name
                                .clone(),
                            true,
                        )
                    };
                    let old = std::mem::replace(&mut self.settings.monitor, monitor);
                    let old_pinned = std::mem::replace(&mut self.settings.monitor_pinned, pinned);
                    if let Err(error) = self.save() {
                        self.settings.monitor = old;
                        self.settings.monitor_pinned = old_pinned;
                        return Err(error);
                    }
                    self.text(SCREEN, &labels[index]);
                    self.update_status();
                }
            }
            FIT => {
                let labels = [
                    "Fill (crop to screen)".to_owned(),
                    "Fit (show full frame)".to_owned(),
                ];
                if let Some(index) =
                    self.selector(FIT, &labels, usize::from(self.settings.fit == Fit::Contain))?
                {
                    let fit = if index == 0 { Fit::Fill } else { Fit::Contain };
                    let old = self.settings.fit;
                    self.settings.fit = fit;
                    if let Err(error) = self.save() {
                        self.settings.fit = old;
                        return Err(error);
                    }
                    let can_wake = can_recover_while_paused(&self.reasons);
                    for index in 0..self.displays.len() {
                        if let Some(playback) = &self.displays[index].playback {
                            playback.player.set_fit(fit)?;
                        } else if can_wake
                            && self.is_monitor_connected(&self.displays[index].monitor)
                            && self.displays[index].dormant.is_some()
                        {
                            self.with_display(index, |app| {
                                if let Some(dormant) = app.dormant.take() {
                                    app.resume_position = dormant.position;
                                    app.start_path(&dormant.path)?;
                                }
                                Ok(())
                            })?;
                        }
                    }
                    if let Some(playback) = &self.playback {
                        playback.player.set_fit(fit)?;
                    } else if can_wake && let Some(dormant) = self.dormant.take() {
                        self.resume_position = dormant.position;
                        self.start_path(&dormant.path)?;
                    }
                    self.text(FIT, &labels[index]);
                }
            }
            BATTERY => {
                self.settings.pause_battery = unsafe {
                    SendMessageW(self.control(BATTERY), BM_GETCHECK, WPARAM(0), LPARAM(0)).0
                } == BST_CHECKED.0 as isize;
                let _ = unsafe {
                    EnableWindow(
                        self.control(visuals::BATTERY_MODE),
                        self.settings.pause_battery,
                    )
                };
                self.text(
                    visuals::BATTERY_MODE,
                    self.settings.battery_pause().mode_label(),
                );
                self.save()?;
                self.tick()?;
            }
            visuals::BATTERY_MODE => {
                let labels = [
                    "Always (on battery)".to_owned(),
                    "Battery Saver only".to_owned(),
                ];
                let selected = usize::from(self.settings.battery_saver_only);
                if let Some(index) = self.selector(visuals::BATTERY_MODE, &labels, selected)? {
                    let old = self.settings.battery_saver_only;
                    self.settings.battery_saver_only = index == 1;
                    if let Err(error) = self.save() {
                        self.settings.battery_saver_only = old;
                        return Err(error);
                    }
                    self.text(
                        visuals::BATTERY_MODE,
                        self.settings.battery_pause().mode_label(),
                    );
                    self.tick()?;
                }
            }
            visuals::SLIDESHOW => {
                let labels: Vec<String> = crate::core::SLIDESHOW_OPTIONS
                    .iter()
                    .map(|mode| mode.option_label().to_owned())
                    .collect();
                let selected = crate::core::SLIDESHOW_OPTIONS
                    .iter()
                    .position(|mode| *mode == self.settings.slideshow)
                    .unwrap_or(0);
                if let Some(index) = self.selector(visuals::SLIDESHOW, &labels, selected)?
                    && let Some(&mode) = crate::core::SLIDESHOW_OPTIONS.get(index)
                {
                    let old = self.settings.slideshow;
                    self.settings.slideshow = mode;
                    if let Err(error) = self.save() {
                        self.settings.slideshow = old;
                        return Err(error);
                    }
                    self.slideshow_clock.reset();
                    self.text(visuals::SLIDESHOW, mode.label());
                }
            }
            STARTUP => {
                let enabled = unsafe {
                    SendMessageW(self.control(STARTUP), BM_GETCHECK, WPARAM(0), LPARAM(0)).0
                } == 1;
                if let Err(error) = set_startup(enabled) {
                    unsafe {
                        SendMessageW(
                            self.control(STARTUP),
                            BM_SETCHECK,
                            WPARAM(!enabled as usize),
                            LPARAM(0),
                        );
                    }
                    return Err(error);
                }
            }
            visuals::ACRYLIC => {
                let enabled = unsafe {
                    SendMessageW(
                        self.control(visuals::ACRYLIC),
                        BM_GETCHECK,
                        WPARAM(0),
                        LPARAM(0),
                    )
                    .0
                } == BST_CHECKED.0 as isize;
                self.settings.acrylic_blur = enabled;
                self.save()?;
                visuals::set_user_acrylic(enabled);
                let _ = visuals::enable_backdrop(self.hwnd);
                crate::update_popup::refresh_theme(self.hwnd);
                unsafe {
                    let _ = RedrawWindow(
                        self.hwnd,
                        None,
                        None,
                        RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_UPDATENOW,
                    );
                }
            }
            visuals::AUTO_UPDATES => {
                if !cfg!(feature = "store") {
                    let enabled = unsafe {
                        SendMessageW(
                            self.control(visuals::AUTO_UPDATES),
                            BM_GETCHECK,
                            WPARAM(0),
                            LPARAM(0),
                        )
                        .0
                    } == BST_CHECKED.0 as isize;
                    self.settings.auto_update_check = enabled;
                    if !self.config.as_os_str().is_empty() {
                        self.save()?;
                    }
                }
            }
            visuals::QUALITY => {
                let labels: Vec<_> = crate::core::QUALITY_OPTIONS
                    .iter()
                    .map(|q| q.option_label().to_owned())
                    .collect();
                let selected = crate::core::QUALITY_OPTIONS
                    .iter()
                    .position(|q| *q == self.settings.quality)
                    .unwrap_or(2);
                if let Some(index) = self.selector(visuals::QUALITY, &labels, selected)?
                    && let Some(quality) = crate::core::QUALITY_OPTIONS.get(index)
                {
                    self.change_quality(*quality)?;
                }
            }
            visuals::GPU_PREF => {
                let labels: Vec<_> = crate::core::GPU_OPTIONS
                    .iter()
                    .map(|g| g.option_label().to_owned())
                    .collect();
                let selected = crate::core::GPU_OPTIONS
                    .iter()
                    .position(|g| *g == self.settings.gpu_preference)
                    .unwrap_or(0);
                if let Some(index) = self.selector(visuals::GPU_PREF, &labels, selected)?
                    && let Some(gpu_pref) = crate::core::GPU_OPTIONS.get(index)
                {
                    self.change_gpu_preference(*gpu_pref)?;
                }
            }
            visuals::UPDATE_NOW => {
                self.start_update_download()?;
            }
            visuals::UPDATE_WHATS_NEW => {
                self.open_release()?;
            }
            visuals::UPDATE_DISABLE => {
                self.settings.auto_update_check = false;
                if !self.config.as_os_str().is_empty() {
                    self.save()?;
                }
                let ctrl = self.control(visuals::AUTO_UPDATES);
                if !ctrl.0.is_null() {
                    unsafe {
                        SendMessageW(ctrl, BM_SETCHECK, WPARAM(0), LPARAM(0));
                    }
                }
                self.update_popup_dismissed = true;
                crate::update_popup::dismiss(self.hwnd);
            }
            visuals::UPDATE_DISMISS => {
                self.update_popup_dismissed = true;
                crate::update_popup::dismiss(self.hwnd);
            }
            visuals::DECODER_NOW => {
                if let Some(pending) = self.pending_decoder_apply.clone() {
                    self.start_decoder_download(pending)?;
                }
            }
            visuals::DECODER_DISMISS => {
                self.pending_decoder_apply = None;
                self.decoder_download_status = None;
                if let Some((cancelled, _)) = &self.decoder_download_thread {
                    cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                crate::update_popup::dismiss_decoder(self.hwnd);
                self.update_status();
            }
            visuals::CLOCK_ENABLE => {
                let ctrl = self.control(visuals::CLOCK_ENABLE);
                self.settings.clock_enabled =
                    unsafe { SendMessageW(ctrl, BM_GETCHECK, WPARAM(0), LPARAM(0)).0 }
                        == BST_CHECKED.0 as isize;
                self.save_and_sync_clock()?;
            }
            visuals::CLOCK_LOCK => {
                let ctrl = self.control(visuals::CLOCK_LOCK);
                self.settings.clock_locked =
                    unsafe { SendMessageW(ctrl, BM_GETCHECK, WPARAM(0), LPARAM(0)).0 }
                        == BST_CHECKED.0 as isize;
                self.save_and_sync_clock()?;
            }
            visuals::CLOCK_BEHIND_ICONS => {
                let ctrl = self.control(visuals::CLOCK_BEHIND_ICONS);
                self.settings.clock_behind_icons =
                    unsafe { SendMessageW(ctrl, BM_GETCHECK, WPARAM(0), LPARAM(0)).0 }
                        == BST_CHECKED.0 as isize;
                self.save_and_sync_clock()?;
            }
            visuals::CLOCK_24H => {
                let ctrl = self.control(visuals::CLOCK_24H);
                self.settings.clock_24h =
                    unsafe { SendMessageW(ctrl, BM_GETCHECK, WPARAM(0), LPARAM(0)).0 }
                        == BST_CHECKED.0 as isize;
                self.save_and_sync_clock()?;
            }
            visuals::CLOCK_REPOSITION => {
                if !self.settings.clock_enabled {
                    self.settings.clock_enabled = true;
                    self.save_and_sync_clock()?;
                }
                if crate::clock_widget::is_repositioning() {
                    crate::clock_widget::end_reposition(self.hwnd, ACTION, self.clock_config());
                } else {
                    crate::clock_widget::begin_reposition(self.hwnd, ACTION, self.clock_config());
                }
                self.sync_clock_controls();
            }
            visuals::CLOCK_RESET_POS => {
                self.settings.clock_pos = None;
                self.save_and_sync_clock()?;
            }
            visuals::CLOCK_PICK_COLOR => {
                crate::clock_widget::begin_color_pick(self.hwnd, ACTION, self.settings.clock_color);
            }
            visuals::CLOCK_HEX_CONFIRM => {
                let raw = window_text(self.control(visuals::CLOCK_HEX_EDIT));
                if let Some(color) = parse_hex_color(&raw) {
                    self.settings.clock_color = color;
                }
                self.save_and_sync_clock()?;
                if !self.hwnd.0.is_null() {
                    // SAFETY: move keyboard focus out of the hex edit box after confirming.
                    unsafe {
                        let _ = SetFocus(self.hwnd);
                    }
                }
            }
            visuals::CLOCK_CTX_PICK_COLOR => {
                if let Some(color) = crate::clock_widget::take_picked_color() {
                    self.settings.clock_color = color & 0x00FF_FFFF;
                    self.save_and_sync_clock()?;
                    if !self.hwnd.0.is_null() && unsafe { IsWindowVisible(self.hwnd).as_bool() } {
                        unsafe {
                            let _ = SetForegroundWindow(self.hwnd);
                        }
                    }
                }
            }
            visuals::CLOCK_STYLE_CHANGED => {
                let st = visuals::clock_ui_state();
                self.settings.clock_size = st.size_pct;
                self.settings.clock_opacity = st.opacity_pct;
                self.settings.clock_color = st.color;
                self.sync_clock_live_preview();
            }
            visuals::CLOCK_STYLE_COMMIT => {
                let st = visuals::clock_ui_state();
                self.settings.clock_size = st.size_pct;
                self.settings.clock_opacity = st.opacity_pct;
                self.settings.clock_color = st.color;
                self.save_and_sync_clock()?;
            }
            visuals::CLOCK_CTX_POS_SAVED => {
                if let Some(pos) = crate::clock_widget::take_saved_position() {
                    self.settings.clock_pos = Some(pos);
                    self.save_and_sync_clock()?;
                }
            }
            visuals::CLOCK_CTX_SIZE_DELTA => {
                let steps = crate::clock_widget::take_wheel_steps();
                if steps != 0 {
                    let next = (self.settings.clock_size as i32 + steps * 5).clamp(50, 200) as u32;
                    self.settings.clock_size = next;
                    self.save_and_sync_clock()?;
                }
            }
            visuals::CLOCK_CTX_24H => {
                self.settings.clock_24h = !self.settings.clock_24h;
                self.save_and_sync_clock()?;
            }
            visuals::CLOCK_CTX_LOCK => {
                self.settings.clock_locked = !self.settings.clock_locked;
                self.save_and_sync_clock()?;
            }
            visuals::CLOCK_CTX_BEHIND_ICONS => {
                self.settings.clock_behind_icons = !self.settings.clock_behind_icons;
                self.save_and_sync_clock()?;
            }
            visuals::CLOCK_CTX_OPEN_SETTINGS => {
                self.show();
                self.switch_tab(visuals::Tab::Clock)?;
            }
            visuals::CLOCK_CTX_REMOVE => {
                self.settings.clock_enabled = false;
                self.save_and_sync_clock()?;
            }
            _ => {}
        }
        Ok(false)
    }
    fn clock_config(&self) -> crate::clock_widget::ClockConfig {
        crate::clock_widget::ClockConfig {
            enabled: self.settings.clock_enabled,
            locked: self.settings.clock_locked,
            behind_icons: self.settings.clock_behind_icons,
            use_24h: self.settings.clock_24h,
            size_pct: self.settings.clock_size,
            opacity_pct: self.settings.clock_opacity,
            color: self.settings.clock_color,
            pos: self.settings.clock_pos,
        }
    }
    fn sync_clock_controls(&self) {
        visuals::sync_clock_ui(
            self.settings.clock_size,
            self.settings.clock_opacity,
            self.settings.clock_color,
        );
        for (id, checked) in [
            (visuals::CLOCK_ENABLE, self.settings.clock_enabled),
            (visuals::CLOCK_LOCK, self.settings.clock_locked),
            (
                visuals::CLOCK_BEHIND_ICONS,
                self.settings.clock_behind_icons,
            ),
            (visuals::CLOCK_24H, self.settings.clock_24h),
        ] {
            let ctrl = self.control(id);
            if !ctrl.0.is_null() {
                unsafe {
                    SendMessageW(ctrl, BM_SETCHECK, WPARAM(checked as usize), LPARAM(0));
                }
            }
        }
        let hex_ctrl = self.control(visuals::CLOCK_HEX_EDIT);
        if !hex_ctrl.0.is_null() && !HEX_EDIT_SYNC.with(std::cell::Cell::get) {
            let formatted = format!("#{:06X}", self.settings.clock_color & 0x00FF_FFFF);
            if window_text(hex_ctrl) != formatted {
                let wide_hex = wide(&formatted);
                unsafe {
                    let _ = SetWindowTextW(hex_ctrl, PCWSTR(wide_hex.as_ptr()));
                }
            }
        }
        let repo_ctrl = self.control(visuals::CLOCK_REPOSITION);
        if !repo_ctrl.0.is_null() {
            let text = if crate::clock_widget::is_repositioning() {
                w!("Done positioning")
            } else {
                w!("Reposition on desktop")
            };
            unsafe {
                let _ = SetWindowTextW(repo_ctrl, text);
                let _ = InvalidateRect(repo_ctrl, None, false);
            }
        }
        if self.tab == visuals::Tab::Clock
            && !self.hwnd.0.is_null()
            && unsafe { IsWindow(self.hwnd).as_bool() }
        {
            unsafe {
                let _ = InvalidateRect(self.hwnd, None, false);
            }
        }
    }
    fn sync_clock(&self) {
        self.sync_clock_controls();
        if !self.hwnd.0.is_null() && unsafe { IsWindow(self.hwnd).as_bool() } {
            crate::clock_widget::sync(self.hwnd, ACTION, self.clock_config());
        }
    }
    fn sync_clock_live_preview(&self) {
        self.sync_clock_controls();
        if !self.hwnd.0.is_null() && unsafe { IsWindow(self.hwnd).as_bool() } {
            crate::clock_widget::sync_live_preview(self.hwnd, ACTION, self.clock_config());
        }
    }
    fn apply_focused_tile(&mut self, id: usize) -> Result<(), String> {
        if let Some(path) = self
            .library_view()
            .get(self.page * 9 + id - visuals::TILE_BASE)
            .cloned()
        {
            self.last_tile_click = None;
            self.selected = Some(path.clone());
            self.marked = vec![path];
            self.error = None;
            self.refresh_library()?;
            self.recovery = None;
            self.start()?;
        }
        Ok(())
    }
    fn save_and_sync_clock(&self) -> Result<(), String> {
        if !self.config.as_os_str().is_empty() {
            self.save()?;
        }
        self.sync_clock();
        Ok(())
    }
    fn switch_tab(&mut self, tab: visuals::Tab) -> Result<(), String> {
        let previous = self.tab;
        if previous != tab {
            visuals::cancel_transition(self.hwnd);
        }
        let clip = if previous != tab {
            self.body_clip(false)
        } else {
            None
        };
        let old_layer = clip.and_then(|c| visuals::capture_region(self.hwnd, c, &self.controls));
        let repaint_now = old_layer.is_none();

        if previous != tab {
            if previous == visuals::Tab::Clock && crate::clock_widget::is_repositioning() {
                crate::clock_widget::end_reposition(self.hwnd, ACTION, self.clock_config());
                self.sync_clock_controls();
            }
            visuals::start_tab_pill_anim(self.hwnd, previous, tab);
        }
        self.tab = tab;
        visuals::set_tab(tab);
        let frozen = if repaint_now {
            None
        } else {
            Some(self.freeze_controls_matching(|id| !visuals::is_body_control(id)))
        };
        let update_result = if tab == visuals::Tab::Library {
            self.refresh_library_with_options(repaint_now, repaint_now)
        } else {
            if tab == visuals::Tab::Settings {
                self.refresh_diagnostics();
            }
            self.apply_layout_with_visibility(repaint_now, repaint_now)
        };
        if let Some(frozen) = frozen.as_deref() {
            self.unfreeze_controls_matching(frozen, |id| !visuals::is_body_control(id));
        }
        update_result?;
        if previous == visuals::Tab::Library && tab != visuals::Tab::Library {
            let mut keep: Vec<PathBuf> = self
                .library_view()
                .into_iter()
                .skip(self.page * 9)
                .take(9)
                .collect();
            if let Some(selected) = &self.selected
                && !keep.contains(selected)
            {
                keep.push(selected.clone());
            }
            visuals::retain_thumbnails(&keep);
        }
        let focus = match tab {
            visuals::Tab::Sources => visuals::SOURCES_BACK,
            visuals::Tab::Settings => visuals::TAB_SETTINGS,
            visuals::Tab::Clock => visuals::TAB_CLOCK,
            visuals::Tab::Library if previous == visuals::Tab::Sources => visuals::FIND_WALLPAPERS,
            visuals::Tab::Library => visuals::TAB_LIBRARY,
        };
        if let (Some(c), Some(old)) = (clip, old_layer) {
            let view = self.library_view();
            let mut new_controls = Vec::with_capacity(self.controls.len());
            let mut hidden = Vec::new();
            let mut to_hide = Vec::new();
            for &(id, control) in &self.controls {
                let currently_visible =
                    unsafe { GetWindowLongW(control, GWL_STYLE) as u32 & WS_VISIBLE.0 != 0 };
                if visuals::is_body_control(id) {
                    if self.control_visible(id, &view) {
                        new_controls.push((id, control));
                        hidden.push(control);
                    } else if currently_visible {
                        to_hide.push(control);
                    }
                } else if currently_visible {
                    new_controls.push((id, control));
                }
            }
            // SAFETY: keep focus on a non-hidden HWND during the 200ms body slide, then restore target focus.
            unsafe {
                let holder = if visuals::is_body_control(focus) {
                    self.hwnd
                } else {
                    self.control(focus)
                };
                let _ = SetFocus(holder);
            }
            if let Some(new) = visuals::capture_region_controls(self.hwnd, c, &new_controls) {
                let dir = visuals::tab_slide_direction(previous, tab);
                visuals::begin_transition_with_hide(
                    self.hwnd,
                    c,
                    dir,
                    visuals::TAB_TRANSITION_MS,
                    old,
                    new,
                    &to_hide,
                    hidden,
                    Some(self.control(focus)),
                    true,
                );
                // SAFETY: invalidate header tab pills and Settings-toggled Add buttons after frame 0 starts.
                unsafe {
                    let _ = InvalidateRect(self.control(visuals::TAB_LIBRARY), None, false);
                    let _ = InvalidateRect(self.control(visuals::TAB_SETTINGS), None, false);
                    let _ = InvalidateRect(self.control(visuals::TAB_CLOCK), None, false);
                    if matches!(previous, visuals::Tab::Settings | visuals::Tab::Clock)
                        != matches!(tab, visuals::Tab::Settings | visuals::Tab::Clock)
                    {
                        let mut client = RECT::default();
                        if GetClientRect(self.hwnd, &mut client).is_ok() {
                            let header_clip = RECT {
                                left: 0,
                                top: 0,
                                right: client.right,
                                bottom: c.top,
                            };
                            let _ = RedrawWindow(
                                self.hwnd,
                                Some(&header_clip),
                                None,
                                RDW_INVALIDATE | RDW_ALLCHILDREN,
                            );
                        }
                    }
                }
                return Ok(());
            }
        }
        if !repaint_now {
            self.apply_layout_with_visibility(false, true)?;
        }
        if !self.hwnd.0.is_null() {
            // SAFETY: move focus off controls hidden by this tab change and force clean repaint.
            unsafe {
                let _ = SetFocus(self.control(focus));
                let _ = InvalidateRect(self.hwnd, None, false);
                let _ = UpdateWindow(self.hwnd);
            }
        }
        Ok(())
    }
}
impl Drop for App {
    fn drop(&mut self) {
        if let Some((cancelled, _)) = &self.update_thread {
            cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        if let Some((cancelled, _)) = &self.update_download_thread {
            cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        if let Some((cancelled, _)) = &self.decoder_download_thread {
            cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        crate::update_popup::dismiss(self.hwnd);
        crate::clock_widget::hide_all();
        self.cancel_preparation();
        if let Some((_, worker)) = self.preparation_thread.take() {
            let _ = worker.join();
        }
        if let Some((cancelled, worker)) = self.thumbnail_thread.take() {
            cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
            let _ = worker.join();
        }
        self.displays.clear();
        self.release_playback();
        if let Some((_, worker)) = self.update_thread.take() {
            let _ = worker.join();
        }
        if let Some((_, worker)) = self.update_download_thread.take() {
            let _ = worker.join();
        }
        if let Some((_, worker)) = self.decoder_download_thread.take() {
            let _ = worker.join();
        }
        // SAFETY: unregister only notifications/timer/tray and HWND owned by this App.
        unsafe {
            let _ = KillTimer(self.hwnd, 1);
            let _ = KillTimer(self.hwnd, 2);
            let _ = KillTimer(self.hwnd, visuals::ANIM_TIMER_ID);
            let _ = KillTimer(self.hwnd, RESTORE_BACKDROP_TIMER_ID);
            let _ = WTSUnRegisterSessionNotification(self.hwnd);
            for notification in self.power.drain(..) {
                let _ = UnregisterPowerSettingNotification(notification);
            }
            if self.tray_present {
                let _ = self.tray(false);
            }
            if IsWindow(self.hwnd).as_bool() {
                let _ = DestroyWindow(self.hwnd);
            }
            if !self.font.0.is_null() {
                let _ = DeleteObject(self.font);
            }
            visuals::clear();
        }
    }
}
fn window_text(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd).clamp(0, 32768) as usize;
        let mut text = vec![0u16; len + 1];
        let n = GetWindowTextW(hwnd, &mut text).max(0) as usize;
        String::from_utf16_lossy(&text[..n])
    }
}
fn decoder_path() -> Result<PathBuf, String> {
    crate::mpv::trusted_runtime_decoder_path()
}
struct RegKey(HKEY);
impl Drop for RegKey {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}
#[cfg(not(feature = "store"))]
fn startup_command() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    Ok(format!("\"{}\" --background", exe.display()))
}
#[cfg(not(feature = "store"))]
fn startup_key() -> Result<RegKey, String> {
    let mut key = HKEY::default();
    unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
            0,
            KEY_QUERY_VALUE | KEY_SET_VALUE,
            &mut key,
        )
    }
    .ok()
    .map_err(native_error)?;
    Ok(RegKey(key))
}
#[cfg(not(feature = "store"))]
fn startup_value(key: &RegKey) -> Result<Option<String>, String> {
    let mut size = 0;
    let mut kind = REG_VALUE_TYPE::default();
    let result = unsafe {
        RegQueryValueExW(
            key.0,
            w!("WallpaperLive"),
            None,
            Some(&mut kind),
            None,
            Some(&mut size),
        )
    };
    if result == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    result.ok().map_err(native_error)?;
    if kind != REG_SZ || size > 65536 {
        return Err(
            "The existing WallpaperLive startup entry has an unknown type and was not overwritten"
                .into(),
        );
    }
    let mut bytes = vec![0u8; size as usize];
    unsafe {
        RegQueryValueExW(
            key.0,
            w!("WallpaperLive"),
            None,
            None,
            Some(bytes.as_mut_ptr()),
            Some(&mut size),
        )
    }
    .ok()
    .map_err(native_error)?;
    let units: Vec<_> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| u16::from_le_bytes(*p))
        .take_while(|u| *u != 0)
        .collect();
    Ok(Some(String::from_utf16_lossy(&units)))
}
#[cfg(not(feature = "store"))]
fn startup_enabled() -> Result<bool, String> {
    let key = startup_key()?;
    Ok(startup_value(&key)?.as_deref() == Some(&startup_command()?))
}
#[cfg(not(feature = "store"))]
fn set_startup(enabled: bool) -> Result<(), String> {
    let key = startup_key()?;
    let expected = startup_command()?;
    if startup_value(&key)?.is_some_and(|current| current != expected) {
        return Err(
            "A WallpaperLive startup entry belongs to another installation and was not overwritten"
                .into(),
        );
    }
    if enabled {
        let value = wide(&expected);
        let bytes: Vec<_> = value.iter().flat_map(|n| n.to_le_bytes()).collect();
        unsafe { RegSetValueExW(key.0, w!("WallpaperLive"), 0, REG_SZ, Some(&bytes)) }
            .ok()
            .map_err(native_error)?;
    } else {
        let status = unsafe { RegDeleteValueW(key.0, w!("WallpaperLive")) };
        if status != ERROR_FILE_NOT_FOUND {
            status.ok().map_err(native_error)?;
        }
    }
    Ok(())
}

#[cfg(feature = "store")]
fn startup_enabled() -> Result<bool, String> {
    use windows::ApplicationModel::{StartupTask, StartupTaskState};
    let task = StartupTask::GetAsync(&windows::core::HSTRING::from("WallpaperLiveStartup"))
        .map_err(native_error)?
        .get()
        .map_err(native_error)?;
    let state = task.State().map_err(native_error)?;
    Ok(matches!(
        state,
        StartupTaskState::Enabled | StartupTaskState::EnabledByPolicy
    ))
}

#[cfg(feature = "store")]
fn set_startup(enabled: bool) -> Result<(), String> {
    use windows::ApplicationModel::{StartupTask, StartupTaskState};
    let task = StartupTask::GetAsync(&windows::core::HSTRING::from("WallpaperLiveStartup"))
        .map_err(native_error)?
        .get()
        .map_err(native_error)?;
    if enabled {
        let state = task
            .RequestEnableAsync()
            .map_err(native_error)?
            .get()
            .map_err(native_error)?;
        match state {
            StartupTaskState::Enabled | StartupTaskState::EnabledByPolicy => Ok(()),
            StartupTaskState::DisabledByUser => Err(
                "Windows startup is disabled in Settings -> Apps -> Startup. Enable WallpaperLive there."
                    .into(),
            ),
            StartupTaskState::DisabledByPolicy => {
                Err("Windows startup is disabled by system policy.".into())
            }
            _ => Err("Could not enable Windows startup for WallpaperLive.".into()),
        }
    } else {
        task.Disable().map_err(native_error)
    }
}

#[cfg(feature = "store")]
fn launched_by_startup_task() -> bool {
    use windows::ApplicationModel::{Activation::ActivationKind, AppInstance};
    AppInstance::GetActivatedEventArgs()
        .ok()
        .and_then(|args| args.Kind().ok())
        == Some(ActivationKind::StartupTask)
}

#[cfg(not(feature = "store"))]
fn launched_by_startup_task() -> bool {
    false
}

pub fn cleanup_uninstall() {
    let _ = set_startup(false);
}

fn trim_working_set() {
    // SAFETY: compacts process heap before best-effort working-set trim of cold/freed pages.
    unsafe {
        if let Ok(heap) = GetProcessHeap()
            && !heap.is_invalid()
        {
            let _ = HeapCompact(heap, windows::Win32::System::Memory::HEAP_FLAGS(0));
        }
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

fn set_background_efficiency(enabled: bool) {
    // SAFETY: self-throttling EcoQoS + BelowNormal priority when minimized/hidden in tray.
    unsafe {
        let process = GetCurrentProcess();
        let mask = if enabled {
            PROCESS_POWER_THROTTLING_EXECUTION_SPEED
        } else {
            0
        };
        let state = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            StateMask: mask,
        };
        let _ = SetProcessInformation(
            process,
            ProcessPowerThrottling,
            (&state as *const PROCESS_POWER_THROTTLING_STATE).cast(),
            std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        );
        let priority = if enabled {
            BELOW_NORMAL_PRIORITY_CLASS
        } else {
            NORMAL_PRIORITY_CLASS
        };
        let _ = SetPriorityClass(process, priority);
    }
}

fn read_hkcu_string(subkey: PCWSTR, name: PCWSTR) -> Option<String> {
    let mut raw = HKEY::default();
    // SAFETY: read-only HKCU query on static subkey/value names; closed via RegKey RAII wrapper.
    unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey, 0, KEY_QUERY_VALUE, &mut raw) }
        .ok()
        .ok()?;
    let key = RegKey(raw);
    let mut size = 0u32;
    let mut kind = REG_VALUE_TYPE::default();
    unsafe { RegQueryValueExW(key.0, name, None, Some(&mut kind), None, Some(&mut size)) }
        .ok()
        .ok()?;
    if kind != REG_SZ || size == 0 || size > 65536 {
        return None;
    }
    let mut bytes = vec![0u8; size as usize];
    unsafe {
        RegQueryValueExW(
            key.0,
            name,
            None,
            None,
            Some(bytes.as_mut_ptr()),
            Some(&mut size),
        )
    }
    .ok()
    .ok()?;
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| u16::from_le_bytes(*p))
        .take_while(|u| *u != 0)
        .collect();
    let val = String::from_utf16_lossy(&units);
    (!val.trim().is_empty()).then_some(val)
}

fn parse_transparentbar_run_command(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    let exe_str = if let Some(rest) = trimmed.strip_prefix('"') {
        rest.split('"').next()?
    } else {
        let lower = trimmed.to_ascii_lowercase();
        let idx = lower.find(".exe")?;
        &trimmed[..idx + 4]
    };
    let path = PathBuf::from(exe_str);
    let file = path.file_name()?.to_str()?;
    file.eq_ignore_ascii_case("transparentbar.exe")
        .then_some(path)
}

fn find_transparentbar_exe() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.join("transparentbar.exe"));
        candidates.push(dir.join("TransparentBar").join("transparentbar.exe"));
        if let Some(parent) = dir.parent() {
            candidates.push(parent.join("TransparentBar").join("transparentbar.exe"));
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        candidates.push(
            PathBuf::from(local)
                .join("Programs")
                .join("TransparentBar")
                .join("transparentbar.exe"),
        );
    }
    if let Some(pf) = std::env::var_os("ProgramFiles") {
        candidates.push(
            PathBuf::from(pf)
                .join("TransparentBar")
                .join("transparentbar.exe"),
        );
    }
    if let Some(loc) = read_hkcu_string(
        w!(
            "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{C38347CB-7CD0-4D9F-BEE5-05204A3B269F}_is1"
        ),
        w!("InstallLocation"),
    ) {
        candidates.push(PathBuf::from(loc.trim()).join("transparentbar.exe"));
    }
    if let Some(cmd) = read_hkcu_string(
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
        w!("TransparentBar"),
    ) && let Some(path) = parse_transparentbar_run_command(&cmd)
    {
        candidates.push(path);
    }
    candidates
        .into_iter()
        .find(|p| is_safe_local_exe(p, "transparentbar.exe"))
}

fn transparentbar_button_label() -> &'static str {
    if find_transparentbar_exe().is_some() {
        "Open TransparentBar"
    } else {
        "Get TransparentBar"
    }
}

fn register_control_class(
    instance: HINSTANCE,
    icon: HICON,
    small_icon: HICON,
) -> Result<(), String> {
    // SAFETY: called on the UI thread; icon owners outlive windows of this class.
    unsafe {
        SetCurrentProcessExplicitAppUserModelID(APP_ID).map_err(native_error)?;
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: CLASS,
            hIcon: icon,
            hIconSm: small_icon,
            hCursor: LoadCursorW(None, IDC_ARROW).map_err(native_error)?,
            hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
            ..Default::default()
        };
        if RegisterClassExW(&wc) == 0 {
            return Err("Could not register the control window".into());
        }
    }
    Ok(())
}

pub fn run() -> Result<(), String> {
    // SAFETY: all GUI work below belongs to this UI thread; no Rust pointers shared through WndProc.
    unsafe {
        let mutex =
            CreateMutexW(None, false, w!("Local\\Raflyf.WallpaperLive")).map_err(native_error)?;
        let duplicate = GetLastError() == ERROR_ALREADY_EXISTS;
        let _instance = Handle(mutex);
        if duplicate {
            if let Ok(window) = FindWindowW(CLASS, None) {
                let _ = PostMessageW(window, ACTION, WPARAM(OPEN), LPARAM(0));
            }
            return Ok(());
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = InitCommonControlsEx(&INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_STANDARD_CLASSES,
        });
        let instance = GetModuleHandleW(None).map_err(native_error)?;
        let icon = Icon::load(GetSystemMetrics(SM_CXICON))?;
        let small_icon = Icon::load(GetSystemMetrics(SM_CXSMICON))?;
        register_control_class(instance.into(), icon.0, small_icon.0)?;
        let dpi = GetDpiForSystem() as i32;
        let hwnd = CreateWindowExW(
            WS_EX_CONTROLPARENT,
            CLASS,
            w!("WallpaperLive"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1040 * dpi / 96,
            720 * dpi / 96,
            None,
            None,
            instance,
            None,
        )
        .map_err(native_error)?;
        let data = resolve_data_dir_from(
            std::env::var_os("WALLPAPERLIVE_DATA_DIR"),
            std::env::var_os("LOCALAPPDATA"),
        )?;
        let config = data.join("settings.ini");
        let (settings, error, config_valid) = match read_bounded_utf8(&config, MAX_DATA_FILE_BYTES)
        {
            Ok(text) => match Settings::decode(&text) {
                Ok(settings) => (settings, None, true),
                Err(e) => (Settings::default(), Some(e), false),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Settings::default(), None, true),
            Err(e) => (
                Settings::default(),
                Some(format!("Could not read settings: {e}")),
                false,
            ),
        };
        let selected = settings.path.clone();
        let (library, folder_roots, excluded_files, library_error) =
            match read_bounded_utf8(&config.with_file_name("recent.txt"), MAX_DATA_FILE_BYTES) {
                Ok(text) => match crate::library::decode(&text) {
                    Ok(decoded) => (decoded.files, decoded.roots, decoded.excluded, None),
                    Err(error) => (
                        Vec::new(),
                        Vec::new(),
                        Vec::new(),
                        Some(format!("Existing library was kept: {error}")),
                    ),
                },
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    (Vec::new(), Vec::new(), Vec::new(), None)
                }
                Err(error) => (
                    Vec::new(),
                    Vec::new(),
                    Vec::new(),
                    Some(format!(
                        "Could not read library; existing data was kept: {error}"
                    )),
                ),
            };
        let config_valid = config_valid && library_error.is_none();
        let error = error.or(library_error);
        let (thumbnail_tx, thumbnail_rx) = std::sync::mpsc::channel();
        let (preparation_tx, preparation_rx) = std::sync::mpsc::channel();
        let (update_tx, update_rx) = std::sync::mpsc::channel();
        let (update_download_tx, update_download_rx) = std::sync::mpsc::channel();
        let (decoder_download_tx, decoder_download_rx) = std::sync::mpsc::channel();
        let mut app = App {
            hwnd,
            controls: vec![],
            font: HFONT::default(),
            icon,
            small_icon,
            monitors: desktop::monitors()?,
            settings,
            selected,
            config,
            config_valid,
            playback: None,
            displays: Vec::new(),
            multi_dispatch: false,
            active_monitor: None,
            audio_monitor: None,
            cache_busy: false,
            reasons: PauseReasons::default(),
            actual_pause: false,
            requested_pause: false,
            loaded: false,
            load_request: 0,
            load_entry: None,
            file_loaded: None,
            video_ready: None,
            loading_since: None,
            recovery: None,
            power: vec![],
            tray_present: false,
            update_tag: None,
            update_manual: false,
            update_popup_dismissed: false,
            update_tx: update_tx.clone(),
            update_rx,
            update_thread: None,
            update_download_tx,
            update_download_rx,
            update_download_thread: None,
            decoder_download_tx,
            decoder_download_rx,
            decoder_download_thread: None,
            decoder_download_status: None,
            pending_decoder_apply: None,
            error,
            library,
            folder_filter: None,
            search: String::new(),
            sort: crate::library::Sort::default(),
            folder_roots,
            excluded_files,
            marked: vec![],
            preparation: None,
            preparation_thread: None,
            preparation_id: 0,
            preparation_rx,
            preparation_tx,
            prepared_waiting: None,
            playback_info: None,
            dormant: None,
            resume_position: 0.0,
            paused_since: None,
            pause_trimmed: false,
            window_snapshot_valid: false,
            occluding_buf: Vec::new(),
            timer_interval_ms: 0,
            wts_tick: 0,
            status_cache: std::cell::RefCell::new((String::new(), "", String::new(), None)),
            status_dirty: std::cell::Cell::new(false),
            slideshow_clock: SlideshowClock::default(),
            last_folder_sync: None,
            display_settle_until: None,
            page: 0,
            tab: visuals::Tab::Library,
            thumbnail_pending: None,
            thumbnail_thread: None,
            thumbnail_failed: std::collections::HashSet::new(),
            thumbnail_tx,
            thumbnail_rx,
            last_tile_click: None,
            layout_state: None,
        };
        SendMessageW(
            hwnd,
            WM_SETICON,
            WPARAM(ICON_BIG as usize),
            LPARAM(app.icon.0.0 as isize),
        );
        SendMessageW(
            hwnd,
            WM_SETICON,
            WPARAM(ICON_SMALL as usize),
            LPARAM(app.small_icon.0.0 as isize),
        );
        visuals::set_user_acrylic(app.settings.acrylic_blur);
        let _ = visuals::enable_backdrop(hwnd);
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        app.create_controls()?;
        if let Err(e) = app.tray(true) {
            app.set_error(e);
        }
        if let Err(e) = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) {
            app.set_error(format!("Session notifications are unavailable: {e}"));
        }
        for guid in [
            &GUID_SESSION_DISPLAY_STATUS,
            &GUID_ACDC_POWER_SOURCE,
            &POWER_SAVING_STATUS_GUID,
        ] {
            match RegisterPowerSettingNotification(hwnd, guid, DEVICE_NOTIFY_WINDOW_HANDLE) {
                Ok(handle) => app.power.push(handle),
                Err(e) => app.set_error(format!("Power notifications are unavailable: {e}")),
            }
        }
        TASKBAR.store(
            RegisterWindowMessageW(w!("TaskbarCreated")),
            std::sync::atomic::Ordering::Relaxed,
        );
        let _window_hooks = WindowHookGuard::install(hwnd);
        let args: Vec<_> = std::env::args_os().skip(1).collect();
        let background = args.iter().any(|a| a == "--background") || launched_by_startup_task();
        if let Some(path) = args.iter().find(|a| *a != "--background") {
            app.selected = Some(PathBuf::from(path));
        }
        if !app.settings.wallpapers.is_empty() {
            app.restore_displays()?;
        }
        if app.selected.is_some()
            && (app.settings.wallpapers.is_empty() || args.iter().any(|a| a != "--background"))
            && let Err(e) = app.start()
        {
            app.set_error(e);
        }
        if !background || app.error.is_some() || !app.tray_present {
            app.show();
        } else {
            set_background_efficiency(true);
            trim_working_set();
        }
        app.update_status();
        app.sync_clock();
        if !cfg!(feature = "store")
            && app.settings.auto_update_check
            && let Err(error) = app.check_updates(false)
        {
            app.set_error(error);
        }
        let app = Rc::new(RefCell::new(app));
        let _active_app = ActiveAppGuard::install(hwnd, Rc::clone(&app));
        let mut message = MSG::default();
        loop {
            let result = GetMessageW(&mut message, None, 0, 0).0;
            if result == 0 {
                break;
            }
            if result < 0 {
                return Err("Windows message loop failed".into());
            }
            if is_disallowed_queued_pointer_msg(message.message) {
                continue;
            }
            if message.message == WM_KEYDOWN {
                let vk = message.wParam.0 as u16;
                let focus = GetFocus();
                let focused_id = GetDlgCtrlID(focus) as usize;
                let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
                if vk == VK_ESCAPE.0 && crate::update_popup::is_open(hwnd) {
                    if let Some((_, dismiss_act)) = crate::update_popup::dismiss_action_for(hwnd) {
                        let mut app_ref = app.borrow_mut();
                        if let Err(error) = app_ref.action(dismiss_act, 0) {
                            app_ref.set_error(error);
                        }
                    }
                    drain_deferred_app_messages(hwnd);
                    continue;
                }
                if vk == VK_F6.0 && crate::update_popup::is_open(hwnd) {
                    crate::update_popup::focus_popup(hwnd);
                    continue;
                }
                let (is_edit_focus, tab) = {
                    let app_ref = app.borrow();
                    let is_edit = focus == app_ref.control(visuals::SEARCH)
                        || focus == app_ref.control(visuals::CLOCK_HEX_EDIT);
                    (is_edit, app_ref.tab)
                };
                if is_edit_focus {
                    if vk == VK_TAB.0 && tab == visuals::Tab::Clock && !shift {
                        if visuals::step_clock_focus(hwnd, false) {
                            let _ = SetFocus(hwnd);
                            continue;
                        }
                    } else if matches!(
                        vk,
                        x if x == VK_SPACE.0
                            || x == VK_LEFT.0
                            || x == VK_RIGHT.0
                            || x == VK_UP.0
                            || x == VK_DOWN.0
                            || x == VK_RETURN.0
                    ) {
                        let _ = TranslateMessage(&message);
                        DispatchMessageW(&message);
                        drain_deferred_app_messages(hwnd);
                        continue;
                    }
                } else if tab == visuals::Tab::Sources && vk == VK_ESCAPE.0 {
                    let mut app_ref = app.borrow_mut();
                    if let Err(error) = app_ref.switch_tab(visuals::Tab::Library) {
                        app_ref.set_error(error);
                    }
                    drop(app_ref);
                    drain_deferred_app_messages(hwnd);
                    continue;
                } else if tab == visuals::Tab::Clock {
                    if vk == VK_ESCAPE.0 {
                        if crate::clock_widget::is_repositioning() {
                            let mut app_ref = app.borrow_mut();
                            if let Err(error) = app_ref.action(visuals::CLOCK_REPOSITION, 0) {
                                app_ref.set_error(error);
                            }
                            drop(app_ref);
                            drain_deferred_app_messages(hwnd);
                            continue;
                        }
                        if visuals::clock_focus().is_some() {
                            visuals::set_clock_focus(hwnd, None);
                            continue;
                        }
                    } else if vk == VK_TAB.0 {
                        if visuals::clock_focus().is_some() {
                            if visuals::step_clock_focus(hwnd, shift) {
                                continue;
                            }
                        } else if shift
                            && focused_id == visuals::CLOCK_ENABLE
                            && visuals::step_clock_focus(hwnd, true)
                        {
                            let _ = SetFocus(hwnd);
                            continue;
                        }
                    } else if visuals::clock_focus().is_some()
                        && matches!(
                            vk,
                            x if x == VK_LEFT.0
                                || x == VK_RIGHT.0
                                || x == VK_UP.0
                                || x == VK_DOWN.0
                                || x == VK_SPACE.0
                                || x == VK_RETURN.0
                        )
                    {
                        if visuals::adjust_clock_focused(hwnd, vk, shift).is_some() {
                            let mut app_ref = app.borrow_mut();
                            if let Err(error) = app_ref.action(visuals::CLOCK_STYLE_COMMIT, 0) {
                                app_ref.set_error(error);
                            }
                            drop(app_ref);
                            drain_deferred_app_messages(hwnd);
                        }
                        continue;
                    }
                } else if tab == visuals::Tab::Library {
                    if vk == VK_SPACE.0 && focus == hwnd {
                        let mut app_ref = app.borrow_mut();
                        app_ref.reasons.manual = !app_ref.reasons.manual;
                        if let Err(error) = app_ref.tick() {
                            app_ref.set_error(error);
                        }
                        drop(app_ref);
                        drain_deferred_app_messages(hwnd);
                        continue;
                    } else if vk == VK_RETURN.0
                        && (visuals::TILE_BASE..visuals::TILE_BASE + 9).contains(&focused_id)
                    {
                        let mut app_ref = app.borrow_mut();
                        if let Err(error) = app_ref.apply_focused_tile(focused_id) {
                            app_ref.set_error(error);
                        }
                        drop(app_ref);
                        drain_deferred_app_messages(hwnd);
                        continue;
                    } else if (vk == VK_LEFT.0 || vk == VK_RIGHT.0)
                        && (focus == hwnd
                            || (visuals::TILE_BASE..visuals::TILE_BASE + 9).contains(&focused_id)
                            || matches!(focused_id, visuals::PREVIOUS | visuals::NEXT))
                    {
                        let delta = if vk == VK_LEFT.0 { -1 } else { 1 };
                        let _ = app.borrow_mut().step_page(delta);
                        drain_deferred_app_messages(hwnd);
                        continue;
                    } else if library_delete_shortcut_allowed(
                        tab,
                        is_edit_focus,
                        !app.borrow().marked.is_empty(),
                        vk,
                    ) {
                        let _ = PostMessageW(
                            hwnd,
                            ACTION,
                            WPARAM(visuals::REMOVE),
                            LPARAM(internal_action_token()),
                        );
                        continue;
                    }
                }
            }
            if (WM_KEYFIRST..=WM_KEYLAST).contains(&message.message)
                && IsDialogMessageW(hwnd, &message).as_bool()
            {
                drain_deferred_app_messages(hwnd);
                if APP_SHOULD_QUIT.with(Cell::get) {
                    break;
                }
                continue;
            }
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
            drain_deferred_app_messages(hwnd);
            if APP_SHOULD_QUIT.with(Cell::get) {
                break;
            }
        }
    }
    Ok(())
}

struct ActiveAppGuard;
impl ActiveAppGuard {
    fn install(hwnd: HWND, app: Rc<RefCell<App>>) -> Self {
        APP_SHOULD_QUIT.with(|q| q.set(false));
        DEFERRED_APP_MSGS.with(|q| q.borrow_mut().clear());
        PENDING_DROPS.with(|q| q.borrow_mut().clear());
        ACTIVE_APP.with(|slot| *slot.borrow_mut() = Some((hwnd, app)));
        Self
    }
}
impl Drop for ActiveAppGuard {
    fn drop(&mut self) {
        ACTIVE_APP.with(|slot| *slot.borrow_mut() = None);
        DEFERRED_APP_MSGS.with(|q| q.borrow_mut().clear());
        PENDING_DROPS.with(|q| q.borrow_mut().clear());
        APP_SHOULD_QUIT.with(|q| q.set(false));
    }
}

fn is_coalescable_app_message(message: u32, wparam: WPARAM) -> bool {
    matches!(
        message,
        FOREGROUND_EVENT
            | LAYOUT
            | mpv::WM_MPV
            | THUMBNAIL
            | PREPARED
            | UPDATE_READY
            | UPDATE_DOWNLOAD
            | DECODER_DOWNLOAD
            | DISPLAY
    ) || (message == WM_TIMER && matches!(wparam.0, 1 | 2))
}

fn handle_app_message(
    app: &mut App,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> Result<bool, String> {
    match message {
        CONTEXT_MENU => {
            app.context_menu(HWND(wparam.0 as *mut _), lparam)?;
            Ok(false)
        }
        ACTION => app.action(wparam.0 & 0xffff, ((wparam.0 >> 16) & 0xffff) as u32),
        THUMBNAIL => {
            app.request_thumbnails();
            Ok(false)
        }
        PREPARED => app.tick().map(|_| false),
        UPDATE_READY => app.update_ready().map(|_| false),
        UPDATE_DOWNLOAD => app.update_download_event(),
        DECODER_DOWNLOAD => app.decoder_download_event(),
        LAYOUT => {
            app.request_thumbnails();
            app.layout().map(|_| false)
        }
        mpv::WM_MPV => app.tick().map(|_| false),
        FOREGROUND_EVENT => {
            WINDOW_EVENT_PENDING.store(false, std::sync::atomic::Ordering::Release);
            app.tick().map(|_| false)
        }
        WM_TIMER if wparam.0 == 2 => app.update_ready().map(|_| false),
        WM_TIMER => app.tick().map(|_| false),
        POWER => {
            app.wts_tick = 0;
            let woke = match wparam.0 {
                1 => {
                    app.update_reasons();
                    false
                }
                2 => {
                    app.reasons.display_off = lparam.0 == 0;
                    lparam.0 != 0
                }
                3 => {
                    app.reasons.suspended = lparam.0 != 0;
                    lparam.0 == 0
                }
                _ => false,
            };
            if woke && app.settings.clock_enabled {
                crate::clock_widget::ensure_desktop_visible();
            }
            app.tick().map(|_| false)
        }
        SESSION => {
            app.wts_tick = 0;
            app.reasons.session_event(wparam.0 as u32);
            if matches!(wparam.0, 1 | 8) && app.settings.clock_enabled {
                crate::clock_widget::ensure_desktop_visible();
            }
            app.tick().map(|_| false)
        }
        DISPLAY => {
            if app.tray_present {
                let _ = app.tray(true);
            }
            app.displays_changed(wparam.0 != 0)?;
            app.sync_clock();
            Ok(false)
        }
        TRAY => match tray_event(lparam.0 as u32) {
            Some(TrayEvent::Update) => app.open_release().map(|_| false),
            Some(TrayEvent::Menu) => app.tray_menu(wparam),
            Some(TrayEvent::Open) => {
                app.show();
                Ok(false)
            }
            None => Ok(false),
        },
        DROP => {
            let batch: Vec<Option<PathBuf>> =
                PENDING_DROPS.with(|q| q.borrow_mut().drain(..).collect());
            if batch.is_empty() {
                return Ok(false);
            }
            let mut files = Vec::new();
            let mut dirs = Vec::new();
            let mut had_read_error = false;
            for item in batch {
                match item {
                    Some(path) if path.is_dir() => dirs.push(path),
                    Some(path) => files.push(path),
                    None => had_read_error = true,
                }
            }
            let mut imported_any = false;
            let mut first_error = None;
            for dir in dirs {
                match app.import_folder(&dir) {
                    Ok(()) => imported_any = true,
                    Err(err) if first_error.is_none() => first_error = Some(err),
                    Err(_) => {}
                }
            }
            if !files.is_empty() {
                match app.add_media_many(files) {
                    Ok(()) => imported_any = true,
                    Err(err) if first_error.is_none() => first_error = Some(err),
                    Err(_) => {}
                }
            }
            if !imported_any {
                if let Some(err) = first_error {
                    return Err(err);
                }
                if had_read_error {
                    return Err("Could not read the dropped file".into());
                }
            }
            Ok(false)
        }
        _ => Ok(false),
    }
}

fn drain_deferred_app_messages(window: HWND) {
    let target = ACTIVE_APP.with(|slot| {
        slot.borrow()
            .as_ref()
            .filter(|(h, _)| *h == window)
            .map(|(_, app)| Rc::clone(app))
    });
    let Some(app_rc) = target else {
        return;
    };
    while !APP_SHOULD_QUIT.with(Cell::get) {
        let next = DEFERRED_APP_MSGS.with(|q| q.borrow_mut().pop_front());
        let Some((message, wparam, lparam)) = next else {
            break;
        };
        let Ok(mut app) = app_rc.try_borrow_mut() else {
            DEFERRED_APP_MSGS.with(|q| q.borrow_mut().push_front((message, wparam, lparam)));
            break;
        };
        let outcome = handle_app_message(&mut app, message, wparam, lparam);
        match outcome {
            Ok(true) => {
                APP_SHOULD_QUIT.with(|q| q.set(true));
                // SAFETY: terminates the panel's message loop on the UI thread.
                unsafe { PostQuitMessage(0) };
            }
            Ok(false) => {}
            Err(error) => app.set_error(error),
        }
    }
}

fn dispatch_or_defer_app_message(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) {
    if message == FOREGROUND_EVENT {
        WINDOW_EVENT_PENDING.store(false, std::sync::atomic::Ordering::Release);
    }
    if message == ACTION && !action_allowed(wparam, lparam) {
        return;
    }
    let target = ACTIVE_APP.with(|slot| {
        slot.borrow()
            .as_ref()
            .filter(|(h, _)| *h == window)
            .map(|(_, app)| Rc::clone(app))
    });
    let Some(app_rc) = target else {
        return;
    };
    let Ok(mut app) = app_rc.try_borrow_mut() else {
        DEFERRED_APP_MSGS.with(|queue| {
            let mut q = queue.borrow_mut();
            if is_coalescable_app_message(message, wparam)
                && q.iter().any(|(m, w, _)| *m == message && *w == wparam)
            {
                return;
            }
            if q.len() < MAX_DEFERRED_APP_MSGS {
                q.push_back((message, wparam, lparam));
            }
        });
        return;
    };
    let outcome = handle_app_message(&mut app, message, wparam, lparam);
    match outcome {
        Ok(true) => {
            APP_SHOULD_QUIT.with(|q| q.set(true));
            // SAFETY: terminates the panel's message loop on the UI thread.
            unsafe { PostQuitMessage(0) };
        }
        Ok(false) => {}
        Err(error) => app.set_error(error),
    }
    drop(app);
    drain_deferred_app_messages(window);
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: UI-thread dispatch; ActiveApp borrows are non-overlapping via RefCell::try_borrow_mut.
    unsafe {
        let post = |message: u32, wparam: WPARAM, lparam: LPARAM| {
            let _ = PostMessageW(window, message, wparam, lparam);
        };
        let post_action = |wparam: WPARAM| {
            let _ = PostMessageW(window, ACTION, wparam, LPARAM(internal_action_token()));
        };
        const WM_NCMOUSELEAVE: u32 = 0x02A2;
        const WM_MOUSELEAVE: u32 = 0x02A3;
        match message {
            CONTEXT_MENU
            | ACTION
            | THUMBNAIL
            | PREPARED
            | UPDATE_READY
            | UPDATE_DOWNLOAD
            | DECODER_DOWNLOAD
            | LAYOUT
            | mpv::WM_MPV
            | FOREGROUND_EVENT
            | POWER
            | SESSION
            | DISPLAY
            | TRAY
            | DROP => {
                dispatch_or_defer_app_message(window, message, wparam, lparam);
                LRESULT(0)
            }
            WM_NCCALCSIZE if wparam.0 != 0 && is_valid_lparam_ptr::<NCCALCSIZE_PARAMS>(lparam) => {
                let params = &mut *(lparam.0 as *mut NCCALCSIZE_PARAMS);
                let saved_top = params.rgrc[0].top;
                let _ = DefWindowProcW(window, message, wparam, lparam);
                params.rgrc[0].top = saved_top;
                if IsZoomed(window).as_bool() {
                    let dpi = GetDpiForWindow(window).max(96);
                    let frame = GetSystemMetricsForDpi(SM_CYFRAME, dpi)
                        + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
                    params.rgrc[0].top += frame;
                }
                LRESULT(0)
            }
            WM_NCACTIVATE => {
                if IsIconic(window).as_bool() {
                    DefWindowProcW(window, message, wparam, lparam)
                } else {
                    LRESULT(1)
                }
            }
            WM_ACTIVATE => {
                if let Some(area) = visuals::caption_cluster_rect(window) {
                    let _ = InvalidateRect(window, Some(&area), false);
                }
                DefWindowProcW(window, message, wparam, lparam)
            }
            WM_NCHITTEST => {
                let def = DefWindowProcW(window, message, wparam, lparam);
                if matches!(
                    def.0 as u32,
                    HTLEFT
                        | HTRIGHT
                        | HTTOP
                        | HTTOPLEFT
                        | HTTOPRIGHT
                        | HTBOTTOM
                        | HTBOTTOMLEFT
                        | HTBOTTOMRIGHT
                ) {
                    return def;
                }
                let mut pt = POINT {
                    x: (lparam.0 & 0xffff) as i16 as i32,
                    y: ((lparam.0 >> 16) & 0xffff) as i16 as i32,
                };
                if !ScreenToClient(window, &mut pt).as_bool() {
                    return def;
                }
                let mut client = RECT::default();
                let _ = GetClientRect(window, &mut client);
                let dpi = GetDpiForWindow(window).max(96) as i32;
                if !IsZoomed(window).as_bool() {
                    let edge = (6 * dpi / 96).max(4);
                    let corner = 12 * dpi / 96;
                    if pt.y >= 0 && pt.y < edge {
                        return LRESULT(if pt.x < corner {
                            HTTOPLEFT
                        } else if pt.x >= client.right - corner {
                            HTTOPRIGHT
                        } else {
                            HTTOP
                        } as isize);
                    }
                }
                if let Some(btn) = visuals::caption_button_hit(window, pt.x, pt.y) {
                    return LRESULT(if btn == visuals::CaptionButton::Maximize {
                        HTMAXBUTTON
                    } else {
                        HTCLIENT
                    } as isize);
                }
                let header_px = visuals::HEADER_HEIGHT * dpi / 96;
                if pt.y >= 0 && pt.y < header_px {
                    return LRESULT(HTCAPTION as isize);
                }
                def
            }
            WM_NCMOUSEMOVE => {
                if wparam.0 as u32 == HTMAXBUTTON {
                    if visuals::set_caption_hover(window, Some(visuals::CaptionButton::Maximize)) {
                        let mut track = TRACKMOUSEEVENT {
                            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE | TME_NONCLIENT,
                            hwndTrack: window,
                            dwHoverTime: 0,
                        };
                        let _ = TrackMouseEvent(&mut track);
                    }
                    LRESULT(0)
                } else {
                    if wparam.0 as u32 != HTCLIENT {
                        visuals::set_caption_hover(window, None);
                    }
                    DefWindowProcW(window, message, wparam, lparam)
                }
            }
            WM_NCMOUSELEAVE => {
                visuals::set_caption_hover(window, None);
                if visuals::caption_down() == Some(visuals::CaptionButton::Maximize) {
                    visuals::set_caption_down(window, None);
                }
                LRESULT(0)
            }
            WM_NCLBUTTONDOWN if wparam.0 as u32 == HTMAXBUTTON => {
                visuals::set_caption_down(window, Some(visuals::CaptionButton::Maximize));
                LRESULT(0)
            }
            WM_NCLBUTTONUP if wparam.0 as u32 == HTMAXBUTTON => {
                if visuals::caption_down() == Some(visuals::CaptionButton::Maximize) {
                    visuals::set_caption_down(window, None);
                    let cmd = if IsZoomed(window).as_bool() {
                        SC_RESTORE
                    } else {
                        SC_MAXIMIZE
                    };
                    post(WM_SYSCOMMAND, WPARAM(cmd as usize), LPARAM(0));
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let x = (lparam.0 & 0xffff) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;
                if let Some(target) = CLOCK_DRAG.with(Cell::get) {
                    let _ = visuals::apply_clock_pointer(window, target, x, y);
                    post_action(WPARAM(visuals::CLOCK_STYLE_CHANGED));
                    return LRESULT(0);
                }
                let hot = visuals::caption_button_hit(window, x, y);
                if visuals::set_caption_hover(window, hot) && hot.is_some() {
                    let mut track = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: window,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut track);
                }
                DefWindowProcW(window, message, wparam, lparam)
            }
            WM_MOUSELEAVE => {
                visuals::set_caption_hover(window, None);
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let focused = GetFocus();
                if !focused.0.is_null()
                    && focused != window
                    && matches!(
                        GetDlgCtrlID(focused) as usize,
                        visuals::CLOCK_HEX_EDIT | visuals::SEARCH
                    )
                {
                    let _ = SetFocus(window);
                }
                let x = (lparam.0 & 0xffff) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;
                if let Some(target) = visuals::clock_control_hit(window, x, y) {
                    visuals::set_clock_focus(window, None);
                    let _ = visuals::apply_clock_pointer(window, target, x, y);
                    if matches!(target, visuals::ClockDragTarget::Swatch(_)) {
                        post_action(WPARAM(visuals::CLOCK_STYLE_COMMIT));
                    } else {
                        CLOCK_DRAG.with(|c| c.set(Some(target)));
                        let _ = SetCapture(window);
                        post_action(WPARAM(visuals::CLOCK_STYLE_CHANGED));
                    }
                    LRESULT(0)
                } else if let Some(btn) = visuals::caption_button_hit(window, x, y) {
                    let _ = SetCapture(window);
                    visuals::set_caption_down(window, Some(btn));
                    LRESULT(0)
                } else {
                    DefWindowProcW(window, message, wparam, lparam)
                }
            }
            WM_LBUTTONUP => {
                if let Some(target) = CLOCK_DRAG.with(|c| c.take()) {
                    let _ = ReleaseCapture();
                    let x = (lparam.0 & 0xffff) as i16 as i32;
                    let y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;
                    let _ = visuals::apply_clock_pointer(window, target, x, y);
                    post_action(WPARAM(visuals::CLOCK_STYLE_COMMIT));
                    LRESULT(0)
                } else if let Some(pressed) = visuals::caption_down() {
                    visuals::set_caption_down(window, None);
                    let _ = ReleaseCapture();
                    let x = (lparam.0 & 0xffff) as i16 as i32;
                    let y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;
                    if visuals::caption_button_hit(window, x, y) == Some(pressed) {
                        match pressed {
                            visuals::CaptionButton::Minimize => {
                                post(WM_SYSCOMMAND, WPARAM(SC_MINIMIZE as usize), LPARAM(0));
                            }
                            visuals::CaptionButton::Maximize => {
                                let cmd = if IsZoomed(window).as_bool() {
                                    SC_RESTORE
                                } else {
                                    SC_MAXIMIZE
                                };
                                post(WM_SYSCOMMAND, WPARAM(cmd as usize), LPARAM(0));
                            }
                            visuals::CaptionButton::Close => {
                                post(WM_CLOSE, WPARAM(0), LPARAM(0));
                            }
                        }
                    }
                    LRESULT(0)
                } else {
                    DefWindowProcW(window, message, wparam, lparam)
                }
            }
            WM_CAPTURECHANGED => {
                CLOCK_DRAG.with(|c| c.set(None));
                visuals::set_caption_down(window, None);
                DefWindowProcW(window, message, wparam, lparam)
            }
            WM_PAINT => {
                visuals::paint(window);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_DRAWITEM if is_valid_lparam_ptr::<DRAWITEMSTRUCT>(lparam) => {
                let item = &*(lparam.0 as *const DRAWITEMSTRUCT);
                if !crate::tray::draw(item) {
                    visuals::draw_item(item);
                }
                LRESULT(1)
            }
            WM_MEASUREITEM
                if is_valid_lparam_ptr::<windows::Win32::UI::Controls::MEASUREITEMSTRUCT>(
                    lparam,
                ) =>
            {
                if crate::tray::measure(
                    &mut *(lparam.0 as *mut windows::Win32::UI::Controls::MEASUREITEMSTRUCT),
                ) {
                    LRESULT(1)
                } else {
                    DefWindowProcW(window, message, wparam, lparam)
                }
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORBTN => {
                visuals::control_colors(message, HDC(wparam.0 as *mut _), HWND(lparam.0 as *mut _))
                    .unwrap_or_else(|| DefWindowProcW(window, message, wparam, lparam))
            }
            WM_COMMAND => {
                if lparam.0 != 0 && IsChild(window, HWND(lparam.0 as *mut _)).as_bool() {
                    post_action(wparam);
                }
                LRESULT(0)
            }
            WM_CONTEXTMENU => {
                post(CONTEXT_MENU, wparam, lparam);
                LRESULT(0)
            }
            WM_CLOSE => {
                post_action(WPARAM(HIDE));
                LRESULT(0)
            }
            WM_QUERYENDSESSION => LRESULT(1),
            WM_ENDSESSION => {
                if wparam.0 != 0 {
                    post_action(WPARAM(EXIT));
                }
                LRESULT(0)
            }
            WM_ENTERSIZEMOVE => {
                let _ = SetPropW(window, SIZE_MOVE_PROPERTY, HANDLE(std::ptr::dangling_mut()));
                DefWindowProcW(window, message, wparam, lparam)
            }
            WM_EXITSIZEMOVE => {
                let _ = RemovePropW(window, SIZE_MOVE_PROPERTY);
                visuals::end_drag_move_backdrop(window);
                DefWindowProcW(window, message, wparam, lparam)
            }
            WM_DESTROY => {
                let _ = KillTimer(window, RESTORE_BACKDROP_TIMER_ID);
                crate::update_popup::dismiss(window);
                crate::clock_widget::hide_all();
                visuals::clear_backdrop_transition(window);
                visuals::invalidate_theme_cache();
                let _ = RemovePropW(window, ICONIC_PROPERTY);
                let _ = RemovePropW(window, SIZE_MOVE_PROPERTY);
                PostQuitMessage(0);
                LRESULT(0)
            }
            WM_NCDESTROY => {
                let _ = KillTimer(window, RESTORE_BACKDROP_TIMER_ID);
                visuals::clear_backdrop_transition(window);
                visuals::invalidate_theme_cache();
                let _ = RemovePropW(window, ICONIC_PROPERTY);
                let _ = RemovePropW(window, SIZE_MOVE_PROPERTY);
                DefWindowProcW(window, message, wparam, lparam)
            }
            WM_SYSCOMMAND => {
                let cmd = (wparam.0 & 0xfff0) as u32;
                if matches!(cmd, SC_MINIMIZE | SC_MAXIMIZE | SC_RESTORE) {
                    if visuals::os_window_animations_enabled() {
                        visuals::begin_backdrop_transition(window);
                        let _ =
                            SetTimer(window, RESTORE_BACKDROP_TIMER_ID, RESTORE_BACKDROP_MS, None);
                    } else {
                        let _ = KillTimer(window, RESTORE_BACKDROP_TIMER_ID);
                        visuals::clear_backdrop_transition(window);
                    }
                }
                DefWindowProcW(window, message, wparam, lparam)
            }
            WM_QUERYOPEN => {
                if visuals::os_window_animations_enabled() {
                    if !visuals::backdrop_transition_active(window)
                        || visuals::backdrop_captured_while_visible(window)
                        || visuals::backdrop_fading(window)
                    {
                        visuals::begin_backdrop_transition(window);
                    }
                    let _ = SetTimer(window, RESTORE_BACKDROP_TIMER_ID, RESTORE_BACKDROP_MS, None);
                } else {
                    let _ = KillTimer(window, RESTORE_BACKDROP_TIMER_ID);
                    visuals::clear_backdrop_transition(window);
                }
                DefWindowProcW(window, message, wparam, lparam)
            }
            WM_WINDOWPOSCHANGING if is_valid_lparam_ptr::<WINDOWPOS>(lparam) => {
                let pos = &mut *(lparam.0 as *mut WINDOWPOS);
                let iconic = IsIconic(window).as_bool();
                let mut cur_rect = RECT::default();
                let has_cur_rect = !iconic && GetWindowRect(window, &mut cur_rect).is_ok();
                let cur_w = cur_rect.right - cur_rect.left;
                let cur_h = cur_rect.bottom - cur_rect.top;
                let same_size = (pos.flags.0 & SWP_NOSIZE.0) != 0
                    || (has_cur_rect && pos.cx == cur_w && pos.cy == cur_h);
                if !iconic && same_size && pos.x > -30000 {
                    pos.flags |= SWP_NOSIZE;
                    if (pos.flags.0 & (SWP_NOMOVE.0 | SWP_HIDEWINDOW.0)) == 0
                        && !GetPropW(window, SIZE_MOVE_PROPERTY).0.is_null()
                    {
                        let _ = visuals::begin_drag_move_backdrop(window);
                    }
                    return DefWindowProcW(window, message, wparam, lparam);
                }
                visuals::cancel_drag_move_backdrop(window);
                let animate_backdrop = visuals::os_window_animations_enabled();
                if !iconic && pos.x <= -30000 && pos.y <= -30000 {
                    if animate_backdrop {
                        if !visuals::backdrop_transition_active(window)
                            || visuals::backdrop_fading(window)
                        {
                            visuals::begin_backdrop_transition(window);
                        }
                        let _ =
                            SetTimer(window, RESTORE_BACKDROP_TIMER_ID, RESTORE_BACKDROP_MS, None);
                    }
                } else if iconic
                    && (pos.flags.0 & SWP_HIDEWINDOW.0 == 0)
                    && (pos.flags.0 & SWP_SHOWWINDOW.0 != 0
                        || (pos.x > -30000 && (pos.flags.0 & SWP_NOMOVE.0) == 0))
                {
                    if animate_backdrop {
                        if !visuals::backdrop_transition_active(window)
                            || visuals::backdrop_captured_while_visible(window)
                            || visuals::backdrop_fading(window)
                        {
                            visuals::begin_backdrop_transition(window);
                        }
                        let _ =
                            SetTimer(window, RESTORE_BACKDROP_TIMER_ID, RESTORE_BACKDROP_MS, None);
                    }
                    if (pos.flags.0 & SWP_NOSIZE.0) == 0 {
                        pos.flags |= SWP_NOCOPYBITS;
                    }
                } else if !iconic && (pos.flags.0 & SWP_NOSIZE.0) == 0 {
                    if animate_backdrop
                        && (pos.flags.0 & SWP_HIDEWINDOW.0) == 0
                        && GetPropW(window, SIZE_MOVE_PROPERTY).0.is_null()
                    {
                        let mut rect = RECT::default();
                        if GetWindowRect(window, &mut rect).is_ok() {
                            let cur_w = rect.right - rect.left;
                            let cur_h = rect.bottom - rect.top;
                            if (pos.cx != cur_w || pos.cy != cur_h)
                                && (!visuals::backdrop_transition_active(window)
                                    || visuals::backdrop_fading(window))
                            {
                                visuals::begin_backdrop_transition(window);
                                let _ = SetTimer(
                                    window,
                                    RESTORE_BACKDROP_TIMER_ID,
                                    RESTORE_BACKDROP_MS,
                                    None,
                                );
                            }
                        }
                    }
                    pos.flags |= SWP_NOCOPYBITS;
                }
                DefWindowProcW(window, message, wparam, lparam)
            }
            WM_MOVE => {
                crate::update_popup::sync(window);
                DefWindowProcW(window, message, wparam, lparam)
            }
            WM_SIZE => {
                visuals::cancel_transition(window);
                let animate_backdrop = visuals::os_window_animations_enabled();
                if !animate_backdrop && visuals::backdrop_transition_active(window) {
                    let _ = KillTimer(window, RESTORE_BACKDROP_TIMER_ID);
                    visuals::clear_backdrop_transition(window);
                }
                if wparam.0 == SIZE_MINIMIZED as usize {
                    let _ = SetPropW(window, ICONIC_PROPERTY, HANDLE(std::ptr::dangling_mut()));
                    if crate::clock_widget::is_repositioning() {
                        post_action(WPARAM(visuals::CLOCK_REPOSITION));
                    }
                    crate::clock_widget::ensure_desktop_visible();
                    crate::update_popup::sync(window);
                    visuals::trim_transient_caches();
                    trim_working_set();
                    set_background_efficiency(true);
                    return LRESULT(0);
                }
                visuals::sync_child_positions(window);
                crate::update_popup::sync(window);
                if matches!(wparam.0 as u32, SIZE_MAXIMIZED | SIZE_RESTORED) {
                    set_background_efficiency(false);
                    let was_iconic = !GetPropW(window, ICONIC_PROPERTY).0.is_null();
                    if was_iconic {
                        let _ = RemovePropW(window, ICONIC_PROPERTY);
                    }
                    visuals::refresh_acrylic_backdrop(window);
                    let _ = RedrawWindow(
                        window,
                        None,
                        None,
                        RDW_INVALIDATE | RDW_UPDATENOW | RDW_ALLCHILDREN,
                    );
                    if was_iconic
                        && animate_backdrop
                        && !visuals::backdrop_transition_active(window)
                    {
                        visuals::begin_backdrop_transition(window);
                        let _ =
                            SetTimer(window, RESTORE_BACKDROP_TIMER_ID, RESTORE_BACKDROP_MS, None);
                    }
                }
                post(LAYOUT, WPARAM(0), LPARAM(0));
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == visuals::ANIM_TIMER_ID => {
                if !visuals::tick_animations(window) {
                    visuals::trim_transient_caches();
                    trim_working_set();
                }
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == RESTORE_BACKDROP_TIMER_ID => {
                let _ = KillTimer(window, RESTORE_BACKDROP_TIMER_ID);
                visuals::begin_backdrop_fade(window);
                LRESULT(0)
            }
            WM_TIMER => {
                dispatch_or_defer_app_message(window, message, wparam, lparam);
                LRESULT(0)
            }
            WM_DWMCOMPOSITIONCHANGED
            | WM_DWMCOLORIZATIONCOLORCHANGED
            | WM_THEMECHANGED
            | WM_SYSCOLORCHANGE
            | WM_SETTINGCHANGE => {
                visuals::invalidate_os_settings_cache();
                if matches!(
                    message,
                    WM_DWMCOMPOSITIONCHANGED | WM_THEMECHANGED | WM_SYSCOLORCHANGE
                ) {
                    visuals::invalidate_theme_cache();
                }
                let was_glass = visuals::glass_enabled(window);
                let is_glass = visuals::enable_backdrop(window);
                crate::update_popup::refresh_theme(window);
                if !visuals::os_window_animations_enabled()
                    && visuals::backdrop_transition_active(window)
                {
                    let _ = KillTimer(window, RESTORE_BACKDROP_TIMER_ID);
                    visuals::finish_backdrop_transition(window);
                } else if message != WM_SETTINGCHANGE || is_glass != was_glass {
                    let _ = RedrawWindow(
                        window,
                        None,
                        None,
                        RDW_INVALIDATE | RDW_UPDATENOW | RDW_ALLCHILDREN,
                    );
                }
                LRESULT(0)
            }
            WM_DPICHANGED => {
                visuals::invalidate_theme_cache();
                visuals::clear_font_cache();
                crate::clock_widget::clear_font_cache();
                if is_valid_lparam_ptr::<RECT>(lparam) {
                    let rect = *(lparam.0 as *const RECT);
                    let _ = SetWindowPos(
                        window,
                        None,
                        rect.left,
                        rect.top,
                        rect.right - rect.left,
                        rect.bottom - rect.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                let _ = visuals::enable_backdrop(window);
                post(LAYOUT, WPARAM(0), LPARAM(0));
                LRESULT(0)
            }
            WM_GETMINMAXINFO => {
                if is_valid_lparam_ptr::<MINMAXINFO>(lparam) {
                    let info = &mut *(lparam.0 as *mut MINMAXINFO);
                    let dpi = GetDpiForWindow(window).max(96) as i32;
                    let mut rect = RECT {
                        left: 0,
                        top: 0,
                        right: visuals::MIN_CLIENT_WIDTH * dpi / 96,
                        bottom: visuals::MIN_CLIENT_HEIGHT * dpi / 96,
                    };
                    let _ = AdjustWindowRectExForDpi(
                        &mut rect,
                        WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                        false,
                        WS_EX_CONTROLPARENT,
                        dpi as u32,
                    );
                    // WM_NCCALCSIZE removes the native top OS caption while keeping resize frames.
                    rect.top = 0;
                    info.ptMinTrackSize = POINT {
                        x: rect.right - rect.left,
                        y: rect.bottom - rect.top,
                    };
                }
                LRESULT(0)
            }
            WM_DISPLAYCHANGE => {
                post(DISPLAY, WPARAM(0), LPARAM(0));
                LRESULT(0)
            }
            WM_DROPFILES => {
                if wparam.0 != 0 {
                    let drop = HDROP(wparam.0 as *mut _);
                    let count = DragQueryFileW(drop, u32::MAX, None).min(64);
                    let mut name = vec![0u16; 32768];
                    PENDING_DROPS.with(|q| {
                        let mut q = q.borrow_mut();
                        for idx in 0..count {
                            if q.len() >= 64 {
                                break;
                            }
                            let n = DragQueryFileW(drop, idx, Some(&mut name));
                            let path = (n > 0).then(|| {
                                PathBuf::from(String::from_utf16_lossy(&name[..n as usize]))
                            });
                            q.push_back(path);
                        }
                    });
                    DragFinish(drop);
                    if count > 0 {
                        dispatch_or_defer_app_message(window, DROP, WPARAM(0), LPARAM(0));
                    }
                }
                LRESULT(0)
            }
            TRAY_EVENT => {
                if tray_event(lparam.0 as u32).is_some() {
                    post(TRAY, wparam, lparam);
                }
                LRESULT(0)
            }
            WM_WTSSESSION_CHANGE => {
                post(SESSION, wparam, lparam);
                LRESULT(0)
            }
            WM_POWERBROADCAST => {
                match wparam.0 as u32 {
                    PBT_POWERSETTINGCHANGE
                        if is_valid_lparam_ptr::<POWERBROADCAST_SETTING>(lparam) =>
                    {
                        let setting = &*(lparam.0 as *const POWERBROADCAST_SETTING);
                        if setting.DataLength == 4 {
                            let value =
                                std::ptr::read_unaligned(setting.Data.as_ptr().cast::<u32>());
                            if setting.PowerSetting == GUID_SESSION_DISPLAY_STATUS {
                                post(POWER, WPARAM(2), LPARAM(value as isize));
                            } else if setting.PowerSetting == GUID_ACDC_POWER_SOURCE
                                || setting.PowerSetting == POWER_SAVING_STATUS_GUID
                            {
                                post(POWER, WPARAM(1), LPARAM(0));
                            }
                        }
                    }
                    PBT_APMSUSPEND => post(POWER, WPARAM(3), LPARAM(1)),
                    PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND => {
                        post(POWER, WPARAM(3), LPARAM(0))
                    }
                    PBT_APMPOWERSTATUSCHANGE => post(POWER, WPARAM(1), LPARAM(0)),
                    _ => {}
                }
                LRESULT(1)
            }
            _ if message == TASKBAR.load(std::sync::atomic::Ordering::Relaxed) && message != 0 => {
                post(DISPLAY, WPARAM(1), LPARAM(0));
                LRESULT(0)
            }
            _ => DefWindowProcW(window, message, wparam, lparam),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_hover_and_popup_notifications_do_not_open_controls() {
        let event = |message| (1 << 16) | message;
        for message in [
            WM_MOUSEMOVE,
            WM_LBUTTONDOWN,
            WM_RBUTTONDOWN,
            NIN_POPUPOPEN,
            NIN_POPUPCLOSE,
        ] {
            assert_eq!(tray_event(event(message)), None);
        }
        assert_eq!(tray_event(event(NIN_SELECT)), Some(TrayEvent::Open));
        assert_eq!(
            tray_event(event(NIN_SELECT | NINF_KEY)),
            Some(TrayEvent::Open)
        );
        assert_eq!(tray_event(event(WM_CONTEXTMENU)), Some(TrayEvent::Menu));
        assert_eq!(tray_event((2 << 16) | NIN_SELECT), None);
        assert_eq!(
            tray_event(event(NIN_BALLOONUSERCLICK)),
            Some(TrayEvent::Update)
        );
    }

    #[test]
    fn embedded_brand_icon_decodes_at_windows_sizes() {
        for size in [16, 20, 24, 32, 48, 64, 256] {
            let icon = Icon::load(size).expect("bundled logo must decode as a Windows icon");
            assert!(!icon.0.0.is_null());
        }
    }

    #[test]
    fn taskbar_identity_and_class_icons_are_set_before_window_creation() {
        let icon = Icon::load(32).expect("large icon");
        let small_icon = Icon::load(16).expect("small icon");
        // SAFETY: isolated test process registers then removes an unused class; no app window opens.
        unsafe {
            let instance: HINSTANCE = GetModuleHandleW(None).expect("module").into();
            register_control_class(instance, icon.0, small_icon.0).expect("control class");
            let mut registered = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                ..Default::default()
            };
            let class_result = GetClassInfoExW(instance, CLASS, &mut registered);
            let identity = GetCurrentProcessExplicitAppUserModelID().expect("taskbar identity");
            let text = identity.to_string();
            CoTaskMemFree(Some(identity.0.cast()));
            UnregisterClassW(CLASS, instance).expect("remove test class");
            class_result.expect("read registered class");
            assert_eq!(registered.hIcon, icon.0);
            assert_eq!(registered.hIconSm, small_icon.0);
            let id = text.expect("taskbar identity text");
            assert_eq!(id, "Raflyf.WallpaperLive");
            let wxs = include_str!("../installer/WallpaperLive.wxs");
            assert!(wxs.contains("Key=\"System.AppUserModel.ID\""));
            assert!(wxs.contains(&format!("Value=\"{id}\"")));
        }
    }

    fn fixture() -> App {
        let (thumbnail_tx, thumbnail_rx) = std::sync::mpsc::channel();
        let (preparation_tx, preparation_rx) = std::sync::mpsc::channel();
        let (update_tx, update_rx) = std::sync::mpsc::channel();
        let (update_download_tx, update_download_rx) = std::sync::mpsc::channel();
        let (decoder_download_tx, decoder_download_rx) = std::sync::mpsc::channel();
        App {
            hwnd: HWND::default(),
            controls: vec![],
            font: HFONT::default(),
            icon: Icon(HICON::default()),
            small_icon: Icon(HICON::default()),
            monitors: vec![],
            settings: Settings::default(),
            selected: None,
            config: PathBuf::new(),
            config_valid: true,
            playback: None,
            displays: Vec::new(),
            multi_dispatch: false,
            active_monitor: None,
            audio_monitor: None,
            cache_busy: false,
            reasons: PauseReasons::default(),
            actual_pause: false,
            requested_pause: false,
            loaded: false,
            load_request: 0,
            load_entry: None,
            file_loaded: None,
            video_ready: None,
            loading_since: None,
            recovery: None,
            power: vec![],
            tray_present: false,
            update_tag: None,
            update_manual: false,
            update_popup_dismissed: false,
            update_tx,
            update_rx,
            update_thread: None,
            update_download_tx,
            update_download_rx,
            update_download_thread: None,
            decoder_download_tx,
            decoder_download_rx,
            decoder_download_thread: None,
            decoder_download_status: None,
            pending_decoder_apply: None,
            error: None,
            library: vec![],
            folder_filter: None,
            search: String::new(),
            sort: crate::library::Sort::default(),
            folder_roots: vec![],
            excluded_files: vec![],
            marked: vec![],
            preparation: None,
            preparation_thread: None,
            preparation_id: 0,
            preparation_rx,
            preparation_tx,
            prepared_waiting: None,
            playback_info: None,
            dormant: None,
            resume_position: 0.0,
            paused_since: None,
            pause_trimmed: false,
            window_snapshot_valid: false,
            occluding_buf: Vec::new(),
            timer_interval_ms: 0,
            wts_tick: 0,
            status_cache: std::cell::RefCell::new((String::new(), "", String::new(), None)),
            status_dirty: std::cell::Cell::new(false),
            slideshow_clock: SlideshowClock::default(),
            last_folder_sync: None,
            display_settle_until: None,
            page: 0,
            tab: visuals::Tab::Library,
            thumbnail_pending: None,
            thumbnail_thread: None,
            thumbnail_failed: std::collections::HashSet::new(),
            thumbnail_rx,
            thumbnail_tx,
            last_tile_click: None,
            layout_state: None,
        }
    }
    unsafe fn proof_thumbnail() -> Result<HBITMAP, String> {
        let mut bits = std::ptr::null_mut();
        let bitmap = unsafe {
            CreateDIBSection(
                None,
                &BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: 320,
                        biHeight: -180,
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
            .map_err(native_error)?
        };
        let pixels = unsafe { std::slice::from_raw_parts_mut(bits as *mut u32, 320 * 180) };
        for y in 0..180 {
            for x in 0..320 {
                pixels[y * 320 + x] = match x / 80 {
                    0 => 0x00e53935,
                    1 => 0x0043a047,
                    2 => 0x001e88e5,
                    _ => 0x00fdd835,
                };
            }
        }
        Ok(bitmap)
    }
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum ProofFocus {
        FocusedGlass,
        UnfocusedGlass,
        FocusedOpaque,
    }

    struct DesktopProof {
        backdrop: HWND,
        previous: HWND,
        instance: HINSTANCE,
    }
    impl DesktopProof {
        unsafe fn new() -> Result<Self, String> {
            // SAFETY: fixture owns this window and class; no desktop or app settings change.
            unsafe {
                let instance: HINSTANCE = GetModuleHandleW(None).map_err(native_error)?.into();
                let class = w!("WallpaperLive.DesktopProofBackdrop");
                if RegisterClassW(&WNDCLASSW {
                    lpfnWndProc: Some(proof_backdrop_proc),
                    hInstance: instance,
                    lpszClassName: class,
                    ..Default::default()
                }) == 0
                {
                    return Err("Could not register desktop proof backdrop".into());
                }
                let backdrop = match CreateWindowExW(
                    WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    class,
                    w!("UI proof backdrop"),
                    WS_POPUP,
                    0,
                    0,
                    1,
                    1,
                    None,
                    None,
                    instance,
                    None,
                ) {
                    Ok(window) => window,
                    Err(error) => {
                        let _ = UnregisterClassW(class, instance);
                        return Err(native_error(error));
                    }
                };
                Ok(Self {
                    backdrop,
                    previous: GetForegroundWindow(),
                    instance,
                })
            }
        }
        unsafe fn capture(
            &self,
            window: HWND,
            mode: isize,
            focus: ProofFocus,
            dc: HDC,
            width: i32,
            height: i32,
        ) -> Result<(), String> {
            use windows::Win32::Graphics::Dwm::DwmFlush;
            let focused = focus != ProofFocus::UnfocusedGlass;
            let require_glass = focus != ProofFocus::FocusedOpaque;
            unsafe {
                let mut origin = POINT::default();
                MapWindowPoints(window, None, std::slice::from_mut(&mut origin));
                SetWindowPos(
                    self.backdrop,
                    window,
                    origin.x,
                    origin.y,
                    width,
                    height,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                )
                .map_err(native_error)?;
                SetWindowLongPtrW(self.backdrop, GWLP_USERDATA, mode);
                let _ = ShowWindow(window, SW_SHOWNORMAL);
                if focused {
                    let _ = SetForegroundWindow(window);
                    if GetForegroundWindow() != window {
                        return Err("Desktop proof could not activate its own window".into());
                    }
                } else {
                    let _ = SetForegroundWindow(self.backdrop);
                    if GetForegroundWindow() == window {
                        return Err("Desktop proof could not unfocus its own window".into());
                    }
                    let _ = SetWindowPos(
                        self.backdrop,
                        window,
                        origin.x,
                        origin.y,
                        width,
                        height,
                        SWP_NOACTIVATE,
                    );
                    let _ = SetWindowPos(
                        window,
                        HWND_TOP,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
                for _ in 0..6 {
                    let _ = RedrawWindow(self.backdrop, None, None, RDW_INVALIDATE | RDW_UPDATENOW);
                    let _ = RedrawWindow(
                        window,
                        None,
                        None,
                        RDW_INVALIDATE | RDW_UPDATENOW | RDW_ALLCHILDREN,
                    );
                    DwmFlush().map_err(native_error)?;
                }
                // Exercise native direct repaint after the buffered paint, without a forced redraw.
                if focused {
                    let focus = GetFocus();
                    let id = GetDlgCtrlID(focus) as usize;
                    if id == visuals::SEARCH {
                        SendMessageW(
                            focus,
                            windows::Win32::UI::Controls::EM_SETSEL,
                            WPARAM(1),
                            LPARAM(1),
                        );
                        SendMessageW(focus, WM_CHAR, WPARAM('x' as usize), LPARAM(1));
                        SendMessageW(focus, WM_CHAR, WPARAM(8), LPARAM(1));
                        SendMessageW(
                            focus,
                            windows::Win32::UI::Controls::EM_SETSEL,
                            WPARAM(0),
                            LPARAM(1),
                        );
                        assert_eq!(window_text(focus), "z");
                    } else if id == BATTERY {
                        let checked = SendMessageW(focus, BM_GETCHECK, WPARAM(0), LPARAM(0));
                        SendMessageW(focus, WM_KEYDOWN, WPARAM(VK_SPACE.0 as usize), LPARAM(1));
                        SendMessageW(focus, WM_KEYUP, WPARAM(VK_SPACE.0 as usize), LPARAM(1));
                        assert_ne!(
                            SendMessageW(focus, BM_GETCHECK, WPARAM(0), LPARAM(0)),
                            checked
                        );
                        SendMessageW(focus, WM_KEYDOWN, WPARAM(VK_SPACE.0 as usize), LPARAM(1));
                        SendMessageW(focus, WM_KEYUP, WPARAM(VK_SPACE.0 as usize), LPARAM(1));
                        assert_eq!(
                            SendMessageW(focus, BM_GETCHECK, WPARAM(0), LPARAM(0)),
                            checked
                        );
                    }
                }
                DwmFlush().map_err(native_error)?;
                if require_glass && !visuals::glass_enabled(window) {
                    return Err("Desktop proof fell back to opaque rendering".into());
                }
                let screen = GetDC(None);
                if screen.0.is_null() {
                    return Err("Desktop capture DC unavailable".into());
                }
                let copied = BitBlt(
                    dc,
                    0,
                    0,
                    width,
                    height,
                    screen,
                    origin.x,
                    origin.y,
                    SRCCOPY | CAPTUREBLT,
                );
                let _ = ReleaseDC(None, screen);
                copied.map_err(native_error)?;
                if !GdiFlush().as_bool() {
                    return Err("Desktop capture GDI flush failed".into());
                }
                Ok(())
            }
        }
    }
    impl Drop for DesktopProof {
        fn drop(&mut self) {
            unsafe {
                let _ = DestroyWindow(self.backdrop);
                let _ = UnregisterClassW(w!("WallpaperLive.DesktopProofBackdrop"), self.instance);
                if IsWindow(self.previous).as_bool() {
                    let _ = SetForegroundWindow(self.previous);
                }
            }
        }
    }
    unsafe extern "system" fn proof_backdrop_proc(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        unsafe {
            if message != WM_PAINT {
                return DefWindowProcW(window, message, wparam, lparam);
            }
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(window, &mut ps);
            let mut area = RECT::default();
            let _ = GetClientRect(window, &mut area);
            let mode = GetWindowLongPtrW(window, GWLP_USERDATA);
            visuals::fill(dc, area, if mode == 1 { 0xffffff } else { 0 });
            if mode == 2 {
                visuals::fill(
                    dc,
                    RECT {
                        top: area.bottom / 2,
                        ..area
                    },
                    0xffffff,
                );
            }
            let _ = EndPaint(window, &ps);
            LRESULT(0)
        }
    }
    fn proof_bmp(pixels: &[u8], width: i32, height: i32) -> Vec<u8> {
        let mut bmp = Vec::with_capacity(54 + pixels.len());
        bmp.extend_from_slice(b"BM");
        bmp.extend_from_slice(&(54 + pixels.len() as u32).to_le_bytes());
        bmp.extend_from_slice(&[0; 4]);
        bmp.extend_from_slice(&54u32.to_le_bytes());
        bmp.extend_from_slice(&40u32.to_le_bytes());
        bmp.extend_from_slice(&width.to_le_bytes());
        bmp.extend_from_slice(&(-height).to_le_bytes());
        bmp.extend_from_slice(&1u16.to_le_bytes());
        bmp.extend_from_slice(&32u16.to_le_bytes());
        bmp.extend_from_slice(&[0; 24]);
        bmp.extend_from_slice(pixels);
        bmp
    }

    #[test]
    fn native_tabs_keep_library_state_and_capture_layouts() -> Result<(), String> {
        // SAFETY: hidden test-owned window only; no app run(), tray, media decoder or desktop attachment.
        unsafe {
            let instance = GetModuleHandleW(None).map_err(native_error)?;
            let class = w!("WallpaperLive.UiProof");
            assert_ne!(
                RegisterClassW(&WNDCLASSW {
                    lpfnWndProc: Some(window_proc),
                    hInstance: instance.into(),
                    lpszClassName: class,
                    ..Default::default()
                }),
                0
            );
            let mut app = fixture();
            app.hwnd = CreateWindowExW(
                WS_EX_CONTROLPARENT,
                class,
                w!("UI proof"),
                WS_POPUP | WS_CLIPCHILDREN,
                0,
                0,
                1080,
                740,
                None,
                None,
                instance,
                None,
            )
            .map_err(native_error)?;
            app.reasons.manual = true;
            app.config =
                Path::new(env!("CARGO_MANIFEST_DIR")).join("scratch/ui-proof/settings.ini");
            app.create_controls()?;
            let folder = PathBuf::from(r"C:\UI-proof");
            app.library = (0..18)
                .map(|i| folder.join(format!("Wallpaper {i:02}.mp4")))
                .collect();
            app.selected = Some(app.library[10].clone());
            app.marked = vec![app.library[10].clone()];
            app.folder_filter = Some(folder);
            app.search = "Wallpaper".into();
            app.sort = crate::library::Sort::NameAsc;
            app.page = 1;
            app.refresh_library()?;
            let settings = app.settings.encode()?;
            let selected = app.selected.clone();
            let marked = app.marked.clone();
            let filter = app.folder_filter.clone();
            let visible =
                |id| GetWindowLongW(app.control(id), GWL_STYLE) as u32 & WS_VISIBLE.0 != 0;
            assert!(visible(visuals::PREVIEW) && visible(FILE));
            app.action(visuals::FIND_WALLPAPERS, BN_CLICKED)?;
            assert_eq!(app.tab, visuals::Tab::Sources);
            for id in visuals::SITE_BASE..visuals::SITE_BASE + WALLPAPER_SITES.len() {
                assert!(GetWindowLongW(app.control(id), GWL_STYLE) as u32 & WS_VISIBLE.0 != 0);
            }
            for id in [visuals::PREVIEW, FILE, visuals::SEARCH, SCREEN] {
                assert_eq!(
                    GetWindowLongW(app.control(id), GWL_STYLE) as u32 & WS_VISIBLE.0,
                    0
                );
            }
            app.action(visuals::TAB_SETTINGS, BN_CLICKED)?;
            assert_eq!(app.tab, visuals::Tab::Settings);
            assert_eq!(
                GetWindowLongW(app.control(visuals::PREVIEW), GWL_STYLE) as u32 & WS_VISIBLE.0,
                0
            );
            assert_eq!(
                GetWindowLongW(app.control(FILE), GWL_STYLE) as u32 & WS_VISIBLE.0,
                0
            );
            assert_eq!(
                window_text(app.control(visuals::SUPPORT)),
                "Buy me a coffee"
            );
            assert_eq!(window_text(app.control(visuals::SAWERIA)), "Saweria");
            assert_ne!(
                GetWindowLongW(app.control(visuals::SAWERIA), GWL_STYLE) as u32 & WS_VISIBLE.0,
                0
            );
            assert_eq!(
                window_text(app.control(visuals::CHECK_UPDATES)),
                "Check for updates"
            );
            assert_ne!(
                GetWindowLongW(app.control(visuals::CHECK_UPDATES), GWL_STYLE) as u32
                    & WS_VISIBLE.0,
                0
            );
            assert_eq!(
                window_text(app.control(visuals::TRANSPARENT_BAR)),
                transparentbar_button_label()
            );
            assert_ne!(
                GetWindowLongW(app.control(visuals::TRANSPARENT_BAR), GWL_STYLE) as u32
                    & WS_VISIBLE.0,
                0
            );
            assert_eq!(
                parse_transparentbar_run_command(
                    r#""C:\Users\u\AppData\Local\Programs\TransparentBar\transparentbar.exe" --minimized"#
                ),
                Some(PathBuf::from(
                    r"C:\Users\u\AppData\Local\Programs\TransparentBar\transparentbar.exe"
                ))
            );
            assert_eq!(
                parse_transparentbar_run_command(r#"C:\Windows\System32\cmd.exe /c foo"#),
                None
            );
            app.action(visuals::FIND_WALLPAPERS, BN_CLICKED)?;
            app.action(visuals::SOURCES_BACK, BN_CLICKED)?;
            assert_eq!(app.tab, visuals::Tab::Library);
            assert_eq!(app.page, 1);
            assert_eq!(app.selected, selected);
            assert_eq!(app.marked, marked);
            assert_eq!(app.folder_filter, filter);
            assert_eq!(app.search, "Wallpaper");
            assert_eq!(app.sort, crate::library::Sort::NameAsc);
            assert_eq!(app.settings.encode()?, settings);
            assert!(app.displays.is_empty() && app.playback.is_none());
            assert!(app.open_website("https://invalid.example/").is_err());
            assert_eq!(PRODUCT_URL, "https://livelydesk.vercel.app");
            assert_eq!(SUPPORT_URL, "https://yapp.ink/raflyf");
            let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("scratch/ui-proof");
            fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
            let desktop_requested = std::env::var_os("WALLPAPERLIVE_UI_PROOF_DESKTOP")
                .is_some_and(|value| value == "1");
            let desktop = if desktop_requested {
                Some(DesktopProof::new()?)
            } else {
                None
            };
            for (logical_width, logical_height) in [(920, 640), (1080, 740)] {
                let dpi = GetDpiForWindow(app.hwnd).max(96) as i32;
                let width = logical_width * dpi / 96;
                let height = logical_height * dpi / 96;
                SetWindowPos(
                    app.hwnd,
                    None,
                    0,
                    0,
                    width,
                    height,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                )
                .map_err(native_error)?;
                for (tab, name) in [
                    (visuals::Tab::Library, "library"),
                    (visuals::Tab::Settings, "settings"),
                    (visuals::Tab::Sources, "sources"),
                ] {
                    app.switch_tab(tab)?;
                    if tab == visuals::Tab::Library {
                        visuals::thumbnail(
                            app.selected.clone().expect("selected fixture wallpaper"),
                            proof_thumbnail()?,
                        );
                    }
                    let dc = CreateCompatibleDC(None);
                    assert!(!dc.0.is_null());
                    let mut bits = std::ptr::null_mut();
                    let bitmap = CreateDIBSection(
                        dc,
                        &BITMAPINFO {
                            bmiHeader: BITMAPINFOHEADER {
                                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                                biWidth: width,
                                biHeight: -height,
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
                    .map_err(native_error)?;
                    let previous = SelectObject(dc, bitmap);
                    visuals::paint_into(app.hwnd, dc);
                    let _ = GdiFlush();
                    let pixels = std::slice::from_raw_parts(
                        bits as *const u8,
                        (width * height * 4) as usize,
                    );
                    let pixel = |x: i32, y: i32| {
                        let i = ((y * width + x) * 4) as usize;
                        u32::from(pixels[i + 2]) << 16
                            | u32::from(pixels[i + 1]) << 8
                            | u32::from(pixels[i])
                    };
                    let header_height =
                        visuals::HEADER_HEIGHT * GetDpiForWindow(app.hwnd).max(96) as i32 / 96;
                    assert_eq!(pixel(8, 8), visuals::BODY, "header fallback must be Ink");
                    assert_eq!(
                        pixel(8, header_height + 8),
                        visuals::BODY,
                        "body fallback must be Ink"
                    );
                    visuals::paint_children_into(app.hwnd, dc, &app.controls, None, None);
                    let _ = GdiFlush();
                    let pixels = std::slice::from_raw_parts(
                        bits as *const u8,
                        (width * height * 4) as usize,
                    );
                    let bmp = proof_bmp(pixels, width, height);
                    fs::write(directory.join(format!("{name}-{logical_width}.bmp")), bmp)
                        .map_err(|e| e.to_string())?;
                    if desktop.is_some() {
                        if tab == visuals::Tab::Library {
                            let search = app.control(visuals::SEARCH);
                            let _ = ShowWindow(app.hwnd, SW_SHOWNORMAL);
                            SetFocus(search).map_err(native_error)?;
                            SendMessageW(search, WM_CHAR, WPARAM('z' as usize), LPARAM(1));
                            assert_eq!(window_text(search), "z");
                            SendMessageW(
                                search,
                                windows::Win32::UI::Controls::EM_SETSEL,
                                WPARAM(0),
                                LPARAM(1),
                            );
                            let mut start = 0u32;
                            let mut end = 0u32;
                            SendMessageW(
                                search,
                                windows::Win32::UI::Controls::EM_GETSEL,
                                WPARAM((&mut start as *mut u32) as usize),
                                LPARAM((&mut end as *mut u32) as isize),
                            );
                            assert_eq!((start, end), (0, 1));
                        } else if tab == visuals::Tab::Settings {
                            let checkbox = app.control(BATTERY);
                            let checked = SendMessageW(checkbox, BM_GETCHECK, WPARAM(0), LPARAM(0));
                            let _ = ShowWindow(app.hwnd, SW_SHOWNORMAL);
                            SetFocus(checkbox).map_err(native_error)?;
                            SendMessageW(
                                checkbox,
                                WM_KEYDOWN,
                                WPARAM(VK_SPACE.0 as usize),
                                LPARAM(1),
                            );
                            SendMessageW(
                                checkbox,
                                WM_KEYUP,
                                WPARAM(VK_SPACE.0 as usize),
                                LPARAM(1),
                            );
                            assert_ne!(
                                SendMessageW(checkbox, BM_GETCHECK, WPARAM(0), LPARAM(0)),
                                checked
                            );
                            SendMessageW(
                                checkbox,
                                BM_SETCHECK,
                                WPARAM(checked.0 as usize),
                                LPARAM(0),
                            );
                        }
                    }
                    // Exercise composited alpha even when CI has no interactive foreground.
                    if visuals::enable_backdrop(app.hwnd) {
                        visuals::paint_into(app.hwnd, dc);
                        assert!(GdiFlush().as_bool());
                        let glass_pixels = std::slice::from_raw_parts(
                            bits as *const u8,
                            (width * height * 4) as usize,
                        );
                        let canvas_pixel = |x: i32, y: i32| {
                            let i = ((y * width + x) * 4) as usize;
                            u32::from_le_bytes(
                                glass_pixels[i..i + 4].try_into().expect("BGRA pixel"),
                            )
                        };
                        let bg_channel = (17u32 * u32::from(visuals::PANEL_ALPHA) + 127) / 255;
                        let expected_acrylic = (u32::from(visuals::PANEL_ALPHA) << 24)
                            | (bg_channel << 16)
                            | (bg_channel << 8)
                            | bg_channel;
                        let card_b =
                            ((visuals::CARD & 255) * u32::from(visuals::CARD_ALPHA) + 127) / 255;
                        let card_g =
                            (((visuals::CARD >> 8) & 255) * u32::from(visuals::CARD_ALPHA) + 127)
                                / 255;
                        let card_r =
                            (((visuals::CARD >> 16) & 255) * u32::from(visuals::CARD_ALPHA) + 127)
                                / 255;
                        let expected_card = (u32::from(visuals::CARD_ALPHA) << 24)
                            | (card_r << 16)
                            | (card_g << 8)
                            | card_b;
                        let layout = visuals::Layout::new(logical_width, logical_height);
                        assert_eq!(
                            canvas_pixel(8, 8),
                            expected_acrylic,
                            "header must transmit acrylic Ink backdrop"
                        );
                        assert_eq!(
                            canvas_pixel(8, height / 2),
                            expected_acrylic,
                            "canvas must transmit acrylic Ink backdrop"
                        );
                        assert_eq!(
                            canvas_pixel(8, height - 40 * dpi / 96),
                            expected_acrylic,
                            "footer must transmit acrylic Ink backdrop"
                        );
                        match tab {
                            visuals::Tab::Library => assert_eq!(
                                canvas_pixel(
                                    (layout.sidebar.left + 8) * dpi / 96,
                                    (layout.sidebar.top + 8) * dpi / 96,
                                ),
                                expected_card,
                                "library sidebar must use frosted Card acrylic"
                            ),
                            visuals::Tab::Settings | visuals::Tab::Clock => {
                                assert_eq!(
                                    canvas_pixel(
                                        (layout.settings_preferences_panel.left + 6) * dpi / 96,
                                        (layout.settings_preferences_panel.top + 6) * dpi / 96,
                                    ),
                                    expected_card,
                                    "settings card must use frosted Card acrylic"
                                );
                                assert_eq!(
                                    canvas_pixel(
                                        layout.settings_preferences_panel.left * dpi / 96,
                                        layout.settings_preferences_panel.top * dpi / 96,
                                    ),
                                    expected_acrylic,
                                    "settings rounded card corners must match acrylic canvas"
                                );
                            }
                            visuals::Tab::Sources => {
                                assert_eq!(
                                    canvas_pixel(
                                        (layout.sources_panel.left + 6) * dpi / 96,
                                        (layout.sources_panel.top + 6) * dpi / 96,
                                    ),
                                    expected_card,
                                    "sources card must use frosted Card acrylic"
                                );
                                assert_eq!(
                                    canvas_pixel(
                                        layout.sources_panel.left * dpi / 96,
                                        layout.sources_panel.top * dpi / 96,
                                    ),
                                    expected_acrylic,
                                    "sources rounded card corners must match acrylic canvas"
                                );
                            }
                        }
                        // All non-premultiplied channel invariants still apply below regardless of PANEL_ALPHA.
                        assert!(
                            glass_pixels
                                .as_chunks::<4>()
                                .0
                                .iter()
                                .all(|pixel| pixel[..3].iter().all(|channel| *channel <= pixel[3])),
                            "glass pixels must be premultiplied"
                        );
                        for (_, child) in &app.controls {
                            if GetWindowLongW(*child, GWL_STYLE) as u32 & WS_VISIBLE.0 == 0 {
                                continue;
                            }
                            let mut area = RECT::default();
                            GetClientRect(*child, &mut area).map_err(native_error)?;
                            SendMessageW(
                                *child,
                                WM_PRINTCLIENT,
                                WPARAM(dc.0 as usize),
                                LPARAM(PRF_CLIENT as isize),
                            );
                            assert!(GdiFlush().as_bool());
                            let control_pixels = std::slice::from_raw_parts(
                                bits as *const u8,
                                (width * height * 4) as usize,
                            );
                            let mut max_alpha = 0u8;
                            for y in 0..area.bottom {
                                for x in 0..area.right {
                                    let i = ((y * width + x) * 4) as usize;
                                    let pixel = &control_pixels[i..i + 4];
                                    max_alpha = max_alpha.max(pixel[3]);
                                    assert!(
                                        pixel[..3].iter().all(|channel| *channel <= pixel[3]),
                                        "control {} must preserve premultiplied alpha: {pixel:?} at ({x}, {y})",
                                        GetDlgCtrlID(*child)
                                    );
                                }
                            }
                            let ctrl_id = GetDlgCtrlID(*child);
                            if ctrl_id != STATUS as i32 && ctrl_id != visuals::PREVIEW as i32 {
                                assert!(
                                    max_alpha >= 42,
                                    "control {ctrl_id} must render visible alpha (got max {max_alpha})"
                                );
                            }
                        }
                    }
                    if let Some(desktop) = &desktop {
                        let sample_rgb = |pixels: &[u8], lx: i32, ly: i32| -> [u8; 3] {
                            let i = (((ly * dpi / 96) * width + lx * dpi / 96) * 4) as usize;
                            [pixels[i], pixels[i + 1], pixels[i + 2]]
                        };
                        let mut black_footer = None;
                        let mut white_footer = None;
                        let mut unfocused_black_footer = None;
                        let mut unfocused_white_footer = None;
                        for (mode, focus, label) in [
                            (0, ProofFocus::FocusedGlass, "black"),
                            (1, ProofFocus::FocusedGlass, "white"),
                            (2, ProofFocus::FocusedGlass, "edge"),
                            (0, ProofFocus::UnfocusedGlass, "unfocused-black"),
                            (1, ProofFocus::UnfocusedGlass, "unfocused-white"),
                        ] {
                            let focused = focus == ProofFocus::FocusedGlass;
                            desktop.capture(app.hwnd, mode, focus, dc, width, height)?;
                            let pixels = std::slice::from_raw_parts(
                                bits as *const u8,
                                (width * height * 4) as usize,
                            );
                            let status_rgb = sample_rgb(pixels, 32, logical_height - 40);
                            let footer_rgb = sample_rgb(pixels, 12, logical_height - 40);
                            let header_rgb = sample_rgb(pixels, 12, 8);
                            for c in 0..3 {
                                assert!(
                                    status_rgb[c].abs_diff(footer_rgb[c]) <= 1,
                                    "empty status must match acrylic Ink footer"
                                );
                            }
                            if focused && mode == 0 {
                                black_footer = Some((footer_rgb, header_rgb));
                            } else if focused && mode == 1 {
                                white_footer = Some((footer_rgb, header_rgb));
                            } else if !focused && mode == 0 {
                                unfocused_black_footer = Some((footer_rgb, header_rgb));
                            } else if !focused && mode == 1 {
                                unfocused_white_footer = Some((footer_rgb, header_rgb));
                            }
                            if focused && tab == visuals::Tab::Library {
                                let [b, g, r] = sample_rgb(pixels, 150, 172);
                                assert!(
                                    r <= 0x48 && g <= 0x48 && b <= 0x48,
                                    "native typing must not wash out the search background: ({r}, {g}, {b})"
                                );
                            }
                            fs::write(
                                directory
                                    .join(format!("{name}-{logical_width}-desktop-{label}.bmp")),
                                proof_bmp(pixels, width, height),
                            )
                            .map_err(|e| e.to_string())?;
                        }
                        if let (Some((bf, bh)), Some((wf, wh))) = (black_footer, white_footer) {
                            let footer_delta = (0..3)
                                .map(|c| wf[c].saturating_sub(bf[c]))
                                .max()
                                .unwrap_or(0);
                            let header_delta = (0..3)
                                .map(|c| wh[c].saturating_sub(bh[c]))
                                .max()
                                .unwrap_or(0);
                            assert!(
                                footer_delta >= 12 && header_delta >= 12,
                                "focused acrylic must transmit behind-window luminance (footer black={bf:?} white={wf:?}, header black={bh:?} white={wh:?})"
                            );
                        }
                        if let (Some((bf, bh)), Some((wf, wh))) =
                            (unfocused_black_footer, unfocused_white_footer)
                        {
                            let footer_delta = (0..3)
                                .map(|c| wf[c].saturating_sub(bf[c]))
                                .max()
                                .unwrap_or(0);
                            let header_delta = (0..3)
                                .map(|c| wh[c].saturating_sub(bh[c]))
                                .max()
                                .unwrap_or(0);
                            assert!(
                                footer_delta >= 12 && header_delta >= 12,
                                "unfocused acrylic must keep transmitting behind-window luminance instead of turning #2B2B2B grey (footer black={bf:?} white={wf:?}, header black={bh:?} white={wh:?})"
                            );
                        }
                        if tab == visuals::Tab::Library && logical_width == 920 {
                            visuals::disable_backdrop(app.hwnd);
                            desktop.capture(
                                app.hwnd,
                                1,
                                ProofFocus::FocusedOpaque,
                                dc,
                                width,
                                height,
                            )?;
                            let pixels = std::slice::from_raw_parts(
                                bits as *const u8,
                                (width * height * 4) as usize,
                            );
                            let header_off = sample_rgb(pixels, 12, 8);
                            let footer_off = sample_rgb(pixels, 12, logical_height - 40);
                            assert!(
                                header_off.iter().all(|c| c.abs_diff(0x11) <= 2)
                                    && footer_off.iter().all(|c| c.abs_diff(0x11) <= 2),
                                "disabled transparency fallback must stay solid #111111, got header={header_off:?} footer={footer_off:?}"
                            );
                        }
                        if tab == visuals::Tab::Library {
                            app.text(visuals::SEARCH, "");
                        }
                        let _ = ShowWindow(app.hwnd, SW_HIDE);
                    }
                    if visuals::glass_enabled(app.hwnd) {
                        let _ = ShowWindow(app.hwnd, SW_SHOWNA);
                        let _ = ShowWindow(app.hwnd, SW_MINIMIZE);
                        visuals::paint_into(app.hwnd, dc);
                        assert!(
                            visuals::glass_enabled(app.hwnd),
                            "minimizing must preserve acrylic backdrop"
                        );
                        let _ = ShowWindow(app.hwnd, SW_RESTORE);
                        assert!(
                            visuals::glass_enabled(app.hwnd),
                            "restoring from minimize must preserve acrylic backdrop"
                        );
                        let _ = ShowWindow(app.hwnd, SW_HIDE);
                    }
                    visuals::disable_backdrop(app.hwnd);
                    SelectObject(dc, previous);
                    let _ = DeleteObject(bitmap);
                    let _ = DeleteDC(dc);
                }
            }
            drop(app);
            UnregisterClassW(class, instance).map_err(native_error)?;
        }
        Ok(())
    }

    #[test]
    fn display_target_and_state_survive_switching_and_errors() {
        let mut app = fixture();
        for (name, left, width) in [("first", -1920, 1920), ("second", 0, 2712)] {
            let rect = Rect {
                left,
                top: 0,
                right: left + width,
                bottom: 1080,
            };
            app.monitors.push(Monitor {
                name: name.into(),
                rect,
                work_rect: Rect {
                    bottom: 1040,
                    ..rect
                },
                primary: left < 0,
            });
            app.displays.push(DisplayState::new(name.into()));
        }
        app.settings.monitor = "*".into();
        assert_eq!(app.target_monitors(), ["first", "second"]);
        app.settings.monitor = "second".into();
        assert_eq!(app.target_monitors(), ["second"]);
        app.load_request = 99;
        app.displays[0].load_request = 10;
        app.displays[1].load_request = 20;
        app.displays[1].loaded = true;
        app.reasons.manual = true;
        let source = PathBuf::from(r"C:\media\pending.mp4");
        app.displays[0]
            .preparation_tx
            .send((7, Err("first-only".into())))
            .unwrap();
        let result: Result<(), String> = app.with_display(0, |app| {
            assert_eq!(app.screen().name, "first");
            assert_eq!(app.load_request, 10);
            assert_eq!(app.preparation_rx.try_recv().unwrap().0, 7);
            assert!(app.reasons.manual);
            app.load_request = 11;
            app.recovery = Some((Instant::now(), 1, source.clone()));
            Err("expected failure".into())
        });
        assert!(result.is_err());
        assert_eq!(app.displays[0].load_request, 11);
        assert_eq!(app.displays[0].recovery.as_ref().unwrap().2, source);
        assert_eq!(app.displays[1].load_request, 20);
        assert!(app.displays[1].loaded && app.displays[1].preparation_rx.try_recv().is_err());
        assert_eq!(app.load_request, 99);
        assert!(app.recovery.is_none() && app.active_monitor.is_none() && !app.multi_dispatch);
        assert_eq!(app.settings.monitor, "second");
        assert!(app.reasons.manual);
    }

    #[test]
    fn removing_queued_wallpaper_keeps_other_display() {
        let mut app = fixture();
        let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("scratch")
            .join(format!(
                "queued-remove-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
        fs::create_dir_all(&directory).unwrap();
        app.config = directory.join("settings.ini");
        let removed = PathBuf::from(r"C:\media\removed.mp4");
        let keep = PathBuf::from(r"C:\media\keep.mp4");
        app.library = vec![removed.clone(), keep.clone()];
        app.marked = vec![removed.clone()];
        app.settings.wallpapers = vec![
            ("first".into(), removed.clone()),
            ("second".into(), keep.clone()),
        ];
        let mut first = DisplayState::new("first".into());
        first.prepared_waiting = Some((
            Instant::now(),
            removed,
            crate::cache::Prepared {
                path: directory.join("cache.mp4"),
                width: 1920,
                height: 1080,
                fps: 30.0,
                cached: true,
                note: "test".into(),
            },
        ));
        let mut second = DisplayState::new("second".into());
        second.load_request = 20;
        second.recovery = Some((Instant::now(), 0, keep.clone()));
        app.displays = vec![first, second];
        app.remove_selected().unwrap();
        assert!(app.displays[0].prepared_waiting.is_none() && app.displays[0].dormant.is_none());
        assert_eq!(app.displays[1].load_request, 20);
        assert_eq!(app.displays[1].recovery.as_ref().unwrap().2, keep);
        assert_eq!(app.settings.wallpapers.len(), 1);
        assert_eq!(app.library.len(), 1);
    }

    #[test]
    fn active_cache_protects_current_and_waiting_files() {
        let mut app = fixture();
        let current = PathBuf::from(r"C:\test\cache-playing.mp4");
        let waiting = PathBuf::from(r"C:\test\cache-waiting.mp4");
        app.playback_info = Some(crate::cache::Prepared {
            path: current.clone(),
            width: 1920,
            height: 1080,
            fps: 60.0,
            cached: true,
            note: "test".into(),
        });
        app.prepared_waiting = Some((
            Instant::now(),
            PathBuf::from(r"C:\test\source.mp4"),
            crate::cache::Prepared {
                path: waiting.clone(),
                width: 1920,
                height: 1080,
                fps: 60.0,
                cached: true,
                note: "test".into(),
            },
        ));
        let other = PathBuf::from(r"C:\test\cache-second-display.mp4");
        let mut second = DisplayState::new("second".into());
        second.playback_info = Some(crate::cache::Prepared {
            path: other.clone(),
            width: 2712,
            height: 1220,
            fps: 60.0,
            cached: true,
            note: "test".into(),
        });
        app.displays.push(second);
        let active = app.active_cache();
        assert_eq!(active.len(), 3);
        assert!(active.contains(&other));
        assert!(active.contains(&current));
        assert!(active.contains(&waiting));
    }

    #[test]
    fn manual_update_clicks_share_one_running_check() {
        let mut app = fixture();
        let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
        app.update_thread = Some((
            std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            std::thread::spawn(move || {
                let _ = done_rx.recv();
            }),
        ));
        let id = app.update_thread.as_ref().unwrap().1.thread().id();
        app.check_updates(true).unwrap();
        app.check_updates(true).unwrap();
        assert!(app.update_manual);
        assert_eq!(app.update_thread.as_ref().unwrap().1.thread().id(), id);
        app.update_ready().unwrap();
        assert!(app.update_thread.is_some());
        app.update_manual = false;
        app.update_tx.send(Ok(None)).unwrap();
        done_tx.send(()).unwrap();
        let (_, worker) = app.update_thread.take().unwrap();
        worker.join().unwrap();
        app.update_ready().unwrap();
        assert!(app.update_tag.is_none());
    }
    #[test]
    fn obsolete_decoder_entries_cannot_fail_a_new_load() {
        let mut app = fixture();
        app.load_request = 18;
        app.event(Event::LoadAccepted {
            request: 17,
            entry: 2,
        })
        .unwrap();
        app.event(Event::Started(2)).unwrap();
        app.event(Event::Loaded(Some(2))).unwrap();
        app.event(Event::Ready(Some(2))).unwrap();
        app.event(Event::FileFailed {
            entry: 2,
            error: "obsolete source".into(),
        })
        .unwrap();
        assert!(app.load_entry.is_none() && app.error.is_none());
        app.event(Event::LoadAccepted {
            request: 18,
            entry: 3,
        })
        .unwrap();
        app.event(Event::Started(3)).unwrap();
        app.event(Event::Loaded(Some(3))).unwrap();
        app.event(Event::Ready(Some(3))).unwrap();
        app.event(Event::FileFailed {
            entry: 2,
            error: "late old error".into(),
        })
        .unwrap();
        assert_eq!(app.load_entry, Some(3));
        assert_eq!(app.file_loaded, Some(3));
        assert_eq!(app.video_ready, Some(3));
        assert_eq!(app.load_request, 18);
    }
    #[test]
    fn cancellation_is_nonblocking_and_stale_cache_is_ignored() {
        let mut app = fixture();
        let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = cancelled.clone();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        app.preparation_thread = Some((
            cancelled,
            std::thread::spawn(move || {
                let _ = release_rx.recv();
                assert!(flag.load(std::sync::atomic::Ordering::Relaxed));
            }),
        ));
        app.preparation = Some((
            PathBuf::from(r"C:\test\original.mp4"),
            (1920, 1080),
            crate::cache::CACHE_FPS,
        ));
        let stale = app.preparation_id;
        let started = Instant::now();
        app.cancel_preparation();
        assert!(started.elapsed() < Duration::from_millis(100));
        assert!(app.preparation_thread.is_some());
        app.preparation_tx
            .send((stale, Err("obsolete worker".into())))
            .unwrap();
        app.prepared().unwrap();
        assert!(app.error.is_none() && app.preparation.is_none());
        release_tx.send(()).unwrap();
        if let Some((_, worker)) = app.preparation_thread.take() {
            worker.join().unwrap();
        }
        let rect = Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        app.monitors.push(Monitor {
            name: "owned-test".into(),
            rect,
            work_rect: Rect {
                bottom: 1040,
                ..rect
            },
            primary: true,
        });
        app.reasons.manual = true;
        let original = PathBuf::from(r"C:\test\original.mp4");
        app.preparation = Some((original.clone(), (1920, 1080), crate::cache::CACHE_FPS));
        app.preparation_tx
            .send((
                app.preparation_id,
                Ok(crate::cache::Prepared {
                    path: PathBuf::from(r"C:\test\cache.mp4"),
                    width: 1920,
                    height: 1080,
                    fps: 60.0,
                    cached: true,
                    note: "Screen-sized cache".into(),
                }),
            ))
            .unwrap();
        app.prepared().unwrap();
        assert!(app.preparation.is_none());
        assert_eq!(app.prepared_waiting.as_ref().unwrap().1, original);
        app.tick().unwrap();
        assert!(app.prepared_waiting.is_none() && app.preparation_thread.is_none());
        assert_eq!(app.preparation.as_ref().unwrap().0, original);
        drop(app);
    }
    #[test]
    #[ignore = "Requires pinned decoder and owned fixtures; isolated HWND only, no app/tray/desktop interaction"]
    fn native_switch_fps_and_retained_pause() -> Result<(), String> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let source = root.join("scratch/media/sample.mp4");
        let source_bytes = fs::read(&source).map_err(|e| e.to_string())?;
        let directory = root.join(format!(
            "scratch/switch-proof-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
        let mut app = fixture();
        app.multi_dispatch = true;
        app.config = directory.join("settings.ini");
        app.settings.pause_battery = false;
        app.settings.pause_fullscreen = false;
        let rect = Rect {
            left: 0,
            top: 0,
            right: 640,
            bottom: 360,
        };
        app.monitors.push(Monitor {
            name: "owned-test".into(),
            rect,
            work_rect: Rect {
                bottom: 320,
                ..rect
            },
            primary: true,
        });
        // SAFETY: owned test HWND; never enters run(), mutex, startup, tray or Explorer discovery.
        app.hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!("WallpaperLive isolated switch proof"),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                680,
                420,
                None,
                None,
                GetModuleHandleW(None).map_err(|e| e.to_string())?,
                None,
            )
        }
        .map_err(|e| e.to_string())?;
        let surface = Surface::isolated(app.hwnd, app.screen().rect)?;
        let surface_hwnd = surface.hwnd;
        let player = Mpv::open_at_with_quality(
            &root.join("runtime/libmpv-2.dll"),
            surface_hwnd,
            app.hwnd,
            Fit::Fill,
            crate::core::Quality::Optimize,
        )?;
        app.playback = Some(Playback {
            player,
            surface,
            path: source.clone(),
            audio_enabled: false,
            audio_volume: 100,
            display_size: (640, 360),
            specs: PlaybackSpecs::default(),
        });
        let original = || crate::cache::Prepared {
            path: source.clone(),
            width: 640,
            height: 360,
            fps: 30.0,
            cached: false,
            note: "Original media".into(),
        };
        app.load_prepared(source.clone(), original(), 0.0)?;
        let pump = |app: &mut App, duration: Duration| -> Result<(), String> {
            let end = Instant::now() + duration;
            while Instant::now() < end {
                let mut msg = MSG::default();
                unsafe {
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
                app.events()?;
                std::thread::park_timeout(Duration::from_millis(5));
            }
            Ok(())
        };
        let deadline = Instant::now() + Duration::from_secs(5);
        while !app.loaded {
            pump(&mut app, Duration::from_millis(20))?;
            assert!(Instant::now() < deadline, "First owned video did not load");
        }
        let position = |app: &App| {
            app.playback
                .as_ref()
                .unwrap()
                .player
                .property(c"time-pos")
                .unwrap()
                .parse::<f64>()
                .unwrap()
        };
        for fps in crate::core::FPS_OPTIONS {
            let started = Instant::now();
            app.change_fps(fps)?;
            assert!(started.elapsed() < Duration::from_millis(500));
            assert!(app.preparation.is_none() && app.preparation_thread.is_none());
            assert_eq!(app.playback.as_ref().unwrap().surface.hwnd, surface_hwnd);
            pump(&mut app, Duration::from_millis(50))?;
            assert!(app.error.is_none(), "{:?}", app.error);
        }
        app.reasons.manual = true;
        app.tick()?;
        pump(&mut app, Duration::from_millis(150))?;
        let paused_position = position(&app);
        pump(&mut app, Duration::from_millis(300))?;
        assert!((position(&app) - paused_position).abs() < 0.01);
        assert!(app.actual_pause && app.playback.is_some());
        assert!(unsafe { IsWindow(surface_hwnd) }.as_bool());
        app.reasons.manual = false;
        let resumed = Instant::now();
        app.tick()?;
        pump(&mut app, Duration::from_millis(180))?;
        assert!(!app.actual_pause && position(&app) > paused_position);
        assert!(resumed.elapsed() < Duration::from_millis(500));
        assert!(app.preparation.is_none());
        app.reasons.manual = true;
        app.tick()?;
        pump(&mut app, Duration::from_millis(100))?;
        let old_request = app.load_request;
        app.prepared_waiting = Some((Instant::now(), source.clone(), original()));
        app.reasons.manual = false;
        app.tick()?;
        assert_eq!(app.load_request, old_request);
        assert!(app.prepared_waiting.as_ref().unwrap().0 > Instant::now());
        pump(&mut app, Duration::from_millis(150))?;
        assert!(!app.actual_pause);
        app.prepared_waiting = None;
        app.load_prepared(source.clone(), original(), 0.0)?;
        let deadline = Instant::now() + Duration::from_secs(5);
        while !app.loaded {
            pump(&mut app, Duration::from_millis(20))?;
            assert!(Instant::now() < deadline);
        }
        assert_eq!(app.playback.as_ref().unwrap().surface.hwnd, surface_hwnd);
        let bad = directory.join("bad.mp4");
        fs::write(&bad, b"owned malformed media fixture").map_err(|e| e.to_string())?;
        for _ in 0..3 {
            let mut broken = original();
            broken.path = bad.clone();
            app.load_prepared(bad.clone(), broken, 0.0)?;
            app.load_prepared(source.clone(), original(), 0.0)?;
            let deadline = Instant::now() + Duration::from_secs(5);
            while !app.loaded {
                pump(&mut app, Duration::from_millis(20))?;
                assert!(Instant::now() < deadline, "Rapid bad A/good B did not load");
            }
            assert!(app.error.is_none(), "{:?}", app.error);
        }
        let gif = root.join("scratch/media/sample.gif");
        let video_4k = root.join("scratch/media/cache-proof-4k60.mp4");
        let gif_bytes = fs::read(&gif).map_err(|e| e.to_string())?;
        let video_4k_bytes = fs::read(&video_4k).map_err(|e| e.to_string())?;
        let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = cancelled.clone();
        let (finish_tx, finish_rx) = std::sync::mpsc::channel::<()>();
        app.preparation_thread = Some((
            cancelled,
            std::thread::spawn(move || {
                let _ = finish_rx.recv();
                assert!(flag.load(std::sync::atomic::Ordering::Relaxed));
            }),
        ));
        app.preparation = Some((source.clone(), (640, 360), crate::cache::CACHE_FPS));
        let request_id = app.preparation_id;
        let started = Instant::now();
        app.change_fps(24)?;
        assert!(started.elapsed() < Duration::from_millis(500));
        assert_eq!(app.preparation_id, request_id);
        app.reasons.manual = true;
        let started = Instant::now();
        app.tick()?;
        assert!(started.elapsed() < Duration::from_millis(500));
        assert!(app.playback.is_some() && app.preparation_thread.is_some());
        app.cancel_preparation();
        finish_tx.send(()).unwrap();
        if let Some((_, worker)) = app.preparation_thread.take() {
            worker.join().unwrap();
        }
        app.reasons.manual = false;
        for (media, width, height, fps) in [
            (&gif, 320, 180, 10.0),
            (&video_4k, 3840, 2160, 60.0),
            (&source, 640, 360, 30.0),
        ] {
            let started = Instant::now();
            app.load_prepared(
                media.clone(),
                crate::cache::Prepared {
                    path: media.clone(),
                    width,
                    height,
                    fps,
                    cached: false,
                    note: "Owned original".into(),
                },
                0.0,
            )?;
            assert!(started.elapsed() < Duration::from_millis(500));
            let deadline = Instant::now() + Duration::from_secs(5);
            while !app.loaded {
                pump(&mut app, Duration::from_millis(20))?;
                assert!(Instant::now() < deadline, "{:?}", media);
            }
            assert_eq!(app.playback.as_ref().unwrap().surface.hwnd, surface_hwnd);
            assert!(app.error.is_none(), "{:?}", app.error);
        }
        let bad_bytes = fs::read(&bad).map_err(|e| e.to_string())?;
        let final_cache = directory.join("finalized-cache.mp4");
        fs::write(&final_cache, &source_bytes).map_err(|e| e.to_string())?;
        let mut broken = original();
        broken.path = bad.clone();
        app.load_prepared(bad.clone(), broken, 0.0)?;
        app.preparation = Some((bad.clone(), (640, 360), crate::cache::CACHE_FPS));
        let deadline = Instant::now() + Duration::from_secs(5);
        let error = loop {
            match pump(&mut app, Duration::from_millis(20)) {
                Ok(()) => assert!(
                    Instant::now() < deadline,
                    "Malformed original was not rejected"
                ),
                Err(error) => break error,
            }
        };
        app.set_error(error);
        assert!(app.playback.is_none());
        app.reasons.manual = true;
        let mut cached = original();
        cached.path = final_cache.clone();
        cached.cached = true;
        app.preparation_tx
            .send((app.preparation_id, Ok(cached)))
            .unwrap();
        app.tick()?;
        assert!(app.playback.is_none() && app.prepared_waiting.is_some());
        app.reasons.manual = false;
        app.tick()?;
        assert!(app.playback.is_some() && app.prepared_waiting.is_none());
        let deadline = Instant::now() + Duration::from_secs(5);
        while !app.loaded {
            pump(&mut app, Duration::from_millis(20))?;
            assert!(
                Instant::now() < deadline,
                "Finalized cache was stranded after original failure"
            );
        }
        assert_eq!(
            app.playback
                .as_ref()
                .unwrap()
                .player
                .property(c"path")
                .map(PathBuf::from),
            Some(final_cache.clone())
        );
        assert_eq!(fs::read(&bad).map_err(|e| e.to_string())?, bad_bytes);
        assert_eq!(fs::read(&gif).map_err(|e| e.to_string())?, gif_bytes);
        assert_eq!(
            fs::read(&video_4k).map_err(|e| e.to_string())?,
            video_4k_bytes
        );
        assert_eq!(fs::read(&source).map_err(|e| e.to_string())?, source_bytes);
        println!(
            "Owned renderer reused across GIF/4K/video; FPS, pause/cancel and resume below500ms without blocking worker; original files unchanged"
        );
        Ok(())
    }
    #[test]
    fn invalid_media_preserves_preview_and_last_good_recovery() {
        let active = PathBuf::from(r"C:\wallpaperlive-missing-regression-87b81342\active.mp4");
        let preview = PathBuf::from(r"C:\wallpaperlive-missing-regression-87b81342\preview.mp4");
        let settings = Settings {
            path: Some(active.clone()),
            ..Settings::default()
        };
        let (thumbnail_tx, thumbnail_rx) = std::sync::mpsc::channel();
        let (preparation_tx, preparation_rx) = std::sync::mpsc::channel();
        // No windows or decoder are created: every exercised path fails validation first.
        let (update_tx, update_rx) = std::sync::mpsc::channel();
        let (update_download_tx, update_download_rx) = std::sync::mpsc::channel();
        let (decoder_download_tx, decoder_download_rx) = std::sync::mpsc::channel();
        let mut app = App {
            hwnd: HWND::default(),
            controls: vec![],
            font: HFONT::default(),
            icon: Icon(HICON::default()),
            small_icon: Icon(HICON::default()),
            monitors: vec![],
            settings: settings.clone(),
            selected: Some(preview.clone()),
            config: PathBuf::new(),
            config_valid: true,
            playback: None,
            displays: Vec::new(),
            multi_dispatch: false,
            active_monitor: None,
            audio_monitor: None,
            cache_busy: false,
            reasons: PauseReasons::default(),
            actual_pause: false,
            requested_pause: false,
            loaded: false,
            load_request: 0,
            load_entry: None,
            file_loaded: None,
            video_ready: None,
            loading_since: None,
            recovery: None,
            power: vec![],
            tray_present: false,
            update_tag: None,
            update_manual: false,
            update_popup_dismissed: false,
            update_tx: update_tx.clone(),
            update_rx,
            update_thread: None,
            update_download_tx,
            update_download_rx,
            update_download_thread: None,
            decoder_download_tx,
            decoder_download_rx,
            decoder_download_thread: None,
            decoder_download_status: None,
            pending_decoder_apply: None,
            error: None,
            library: vec![],
            folder_filter: None,
            search: String::new(),
            sort: crate::library::Sort::default(),
            folder_roots: vec![],
            excluded_files: vec![],
            marked: vec![],
            preparation: None,
            preparation_thread: None,
            preparation_id: 0,
            preparation_rx,
            preparation_tx,
            prepared_waiting: None,
            playback_info: None,
            dormant: None,
            resume_position: 0.0,
            paused_since: None,
            pause_trimmed: false,
            window_snapshot_valid: false,
            occluding_buf: Vec::new(),
            timer_interval_ms: 0,
            wts_tick: 0,
            status_cache: std::cell::RefCell::new((String::new(), "", String::new(), None)),
            status_dirty: std::cell::Cell::new(false),
            slideshow_clock: SlideshowClock::default(),
            last_folder_sync: None,
            display_settle_until: None,
            page: 0,
            tab: visuals::Tab::Library,
            thumbnail_pending: None,
            thumbnail_thread: None,
            thumbnail_failed: std::collections::HashSet::new(),
            thumbnail_rx,
            thumbnail_tx,
            last_tile_click: None,
            layout_state: None,
        };
        update_tx.send(Ok(Some("v0.1.2".into()))).unwrap();
        app.update_ready().unwrap();
        assert!(!app.update_manual);
        assert_eq!(app.update_tag.as_deref(), Some("v0.1.2"));
        assert!(app.update_thread.is_none());
        assert!(
            app.add_media(PathBuf::from("https://example.invalid/file.mp4"))
                .is_err()
        );
        assert!(app.start_path(&active).is_err());
        assert!(app.library.is_empty());
        assert_eq!(app.selected.as_ref(), Some(&preview));
        assert_eq!(app.settings, settings);
        app.recovery = Some((Instant::now(), 2, active));
        let error = app.tick().unwrap_err();
        assert!(error.contains("3 attempts"));
        assert!(app.recovery.is_none());
        assert_eq!(app.selected.as_ref(), Some(&preview));
        assert_eq!(app.settings, settings);
        let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("scratch")
            .join(format!(
                "library-regression-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
        fs::create_dir_all(&directory).unwrap();
        let original = directory.join("original.mp4");
        fs::write(&original, b"owned regression fixture, not decoder media").unwrap();
        app.config = directory.join("settings.ini");
        app.library = vec![original.clone(), preview.clone()];
        app.selected = Some(original.clone());
        app.marked = vec![original.clone()];
        app.page = 2;
        app.settings.path = None;
        app.save_library(&app.library).unwrap();
        app.remove_selected().unwrap();
        assert_eq!(
            fs::read(&original).unwrap(),
            b"owned regression fixture, not decoder media"
        );
        assert_eq!(app.library.as_slice(), std::slice::from_ref(&preview));
        assert_eq!(app.selected.as_ref(), Some(&preview));
        assert_eq!(app.page, 0);
        let saved = fs::read(directory.join("recent.txt")).unwrap();
        assert!(!String::from_utf8_lossy(&saved).contains("original.mp4"));
        app.config_valid = false;
        app.selected = Some(preview.clone());
        app.marked = vec![preview.clone()];
        assert!(app.remove_selected().is_err());
        assert_eq!(fs::read(directory.join("recent.txt")).unwrap(), saved);
        assert_eq!(app.library.as_slice(), std::slice::from_ref(&preview));
        assert!(!app.settings.audio_enabled);
        assert!(!app.action(visuals::AUDIO, BN_SETFOCUS).unwrap());
        assert!(!app.settings.audio_enabled);
        app.config_valid = true;
        app.library = vec![
            original.clone(),
            preview.clone(),
            directory.join("third.mp4"),
        ];
        app.folder_filter = Some(directory.clone());
        app.marked = app.library_view();
        assert_eq!(app.marked.len(), 2);
        app.remove_selected().unwrap();
        assert_eq!(app.library.as_slice(), std::slice::from_ref(&preview));
        assert_eq!(
            fs::read(&original).unwrap(),
            b"owned regression fixture, not decoder media"
        );
        app.reasons.manual = true;
        app.preparation = Some((preview.clone(), (1920, 1080), 30));
        app.resume_position = 1.25;
        app.tick().unwrap();
        assert!(app.preparation.is_some() && app.playback.is_none() && app.playback_info.is_none());
        assert!(app.dormant.is_none());
        assert_eq!(app.resume_position, 1.25);
        let preparation_id = app.preparation_id;
        app.change_fps(45).unwrap();
        assert_eq!(app.settings.fps, 45);
        assert_eq!(app.preparation_id, preparation_id);
        assert_eq!(app.preparation.as_ref().unwrap().0, preview);
        assert_eq!(app.resume_position, 1.25);
        let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let worker_cancelled = cancelled.clone();
        let (finished_tx, finished_rx) = std::sync::mpsc::channel();
        app.thumbnail_thread = Some((
            cancelled,
            std::thread::spawn(move || {
                while !worker_cancelled.load(std::sync::atomic::Ordering::Relaxed) {
                    std::thread::park_timeout(Duration::from_millis(10));
                }
                finished_tx.send(()).unwrap();
            }),
        ));
        let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let worker_cancelled = cancelled.clone();
        let (prepare_finished_tx, prepare_finished_rx) = std::sync::mpsc::channel();
        app.preparation_thread = Some((
            cancelled,
            std::thread::spawn(move || {
                while !worker_cancelled.load(std::sync::atomic::Ordering::Relaxed) {
                    std::thread::park_timeout(Duration::from_millis(10));
                }
                prepare_finished_tx.send(()).unwrap();
            }),
        ));
        drop(app);
        assert_eq!(prepare_finished_rx.try_recv(), Ok(()));
        assert_eq!(finished_rx.try_recv(), Ok(()));
    }

    #[test]
    fn dormant_grace_and_shell_class_rules() {
        let mut reasons = PauseReasons::default();
        assert_eq!(dormant_grace(&reasons), None);

        reasons.battery = true;
        assert_eq!(dormant_grace(&reasons), None);

        reasons = PauseReasons {
            fullscreen: true,
            ..PauseReasons::default()
        };
        assert_eq!(dormant_grace(&reasons), None);

        reasons = PauseReasons {
            maximized: true,
            ..PauseReasons::default()
        };
        assert_eq!(dormant_grace(&reasons), None);

        reasons = PauseReasons {
            occluded: true,
            ..PauseReasons::default()
        };
        assert_eq!(dormant_grace(&reasons), None);

        reasons = PauseReasons {
            manual: true,
            ..PauseReasons::default()
        };
        assert_eq!(dormant_grace(&reasons), None);

        reasons = PauseReasons {
            locked: true,
            ..PauseReasons::default()
        };
        assert_eq!(dormant_grace(&reasons), Some(Duration::from_secs(3)));

        reasons = PauseReasons {
            display_off: true,
            ..PauseReasons::default()
        };
        assert_eq!(dormant_grace(&reasons), Some(Duration::from_secs(3)));

        reasons = PauseReasons {
            suspended: true,
            ..PauseReasons::default()
        };
        assert_eq!(dormant_grace(&reasons), Some(Duration::from_secs(3)));

        reasons = PauseReasons {
            remote: true,
            ..PauseReasons::default()
        };
        assert_eq!(dormant_grace(&reasons), Some(Duration::from_secs(3)));

        reasons = PauseReasons {
            disconnected: true,
            ..PauseReasons::default()
        };
        assert_eq!(dormant_grace(&reasons), Some(Duration::from_secs(3)));

        reasons.manual = true;
        assert_eq!(dormant_grace(&reasons), Some(Duration::from_secs(3)));

        let progman: Vec<u16> = "Progman".encode_utf16().collect();
        let tray: Vec<u16> = "Shell_SecondaryTrayWnd".encode_utf16().collect();
        let overflow: Vec<u16> = "NotifyIconOverflowWindow".encode_utf16().collect();
        let staging: Vec<u16> = "ForegroundStaging".encode_utf16().collect();
        let app_win: Vec<u16> = "Notepad".encode_utf16().collect();
        assert!(is_shell_class(&progman));
        assert!(is_shell_class(&tray));
        assert!(is_shell_class(&overflow));
        assert!(is_shell_class(&staging));
        assert!(!is_shell_class(&app_win));
    }

    #[test]
    fn ordered_thumbnail_paths_prioritizes_current_selected_and_adjacent_pages() {
        let mut app = fixture();
        app.tab = visuals::Tab::Library;
        app.sort = crate::library::Sort::Newest;
        app.library = (0..30)
            .map(|i| PathBuf::from(format!(r"C:\wallpapers\clip-{i:02}.mp4")))
            .collect();
        app.page = 1;
        app.selected = Some(app.library[28].clone());

        assert!(app.ordered_thumbnail_paths(false).is_empty());

        let ordered = app.ordered_thumbnail_paths(true);
        assert_eq!(ordered.len(), 30);
        // First 9 items match current page 1 (`9..18`).
        assert_eq!(&ordered[0..9], &app.library[9..18]);
        // Selected item outside page 1 is queued immediately after the visible page.
        assert_eq!(ordered[9], app.library[28]);
        // Next and previous adjacent pages (`page + 1` = `18..27`, `page - 1` = `0..9`) follow.
        assert_eq!(&ordered[10..19], &app.library[18..27]);
        assert_eq!(&ordered[19..28], &app.library[0..9]);
        // Remaining page 3 items (`27`, `29`) complete without duplicating `selected` (`28`).
        assert_eq!(ordered[28], app.library[27]);
        assert_eq!(ordered[29], app.library[29]);

        // Cap respects `visuals::MAX_CACHED_THUMBNAILS` when library exceeds cache capacity.
        app.library = (0..visuals::MAX_CACHED_THUMBNAILS + 25)
            .map(|i| PathBuf::from(format!(r"C:\wallpapers\extra-{i:03}.mp4")))
            .collect();
        app.page = 0;
        app.selected = None;
        let capped = app.ordered_thumbnail_paths(true);
        assert_eq!(capped.len(), visuals::MAX_CACHED_THUMBNAILS);

        app.tab = visuals::Tab::Settings;
        assert!(app.ordered_thumbnail_paths(true).is_empty());
        // Leaving Library prunes off-page thumbnails while preserving visible page + selected item.
        visuals::clear();
        app.tab = visuals::Tab::Library;
        app.library = (0..12)
            .map(|i| PathBuf::from(format!(r"C:\wallpapers\tab-{i:02}.mp4")))
            .collect();
        app.page = 0;
        app.selected = Some(app.library[11].clone());
        for p in &app.library {
            let bmp = unsafe { CreateBitmap(1, 1, 1, 32, None) };
            assert!(!bmp.0.is_null());
            visuals::thumbnail(p.clone(), bmp);
        }
        app.switch_tab(visuals::Tab::Settings).unwrap();
        assert!(visuals::has_thumbnail(&app.library[0]));
        assert!(visuals::has_thumbnail(&app.library[8]));
        assert!(visuals::has_thumbnail(&app.library[11]));
        assert!(!visuals::has_thumbnail(&app.library[9]));
        assert!(!visuals::has_thumbnail(&app.library[10]));
        visuals::clear();
    }

    #[test]
    fn ordered_thumbnail_paths_allows_playback_pauses_and_stops_when_offscreen() {
        let mut app = fixture();
        app.tab = visuals::Tab::Library;
        app.library = vec![PathBuf::from(r"C:\wallpapers\clip.mp4")];
        app.reasons.battery = true;
        app.reasons.manual = true;
        app.reasons.maximized = true;
        app.reasons.fullscreen = true;
        app.preparation = Some((app.library[0].clone(), (1920, 1080), 30));
        assert_eq!(app.ordered_thumbnail_paths(true), app.library);

        for pause in [
            |r: &mut PauseReasons, v| r.locked = v,
            |r: &mut PauseReasons, v| r.remote = v,
            |r: &mut PauseReasons, v| r.disconnected = v,
            |r: &mut PauseReasons, v| r.display_off = v,
            |r: &mut PauseReasons, v| r.suspended = v,
        ] {
            pause(&mut app.reasons, true);
            assert!(app.ordered_thumbnail_paths(true).is_empty());
            pause(&mut app.reasons, false);
        }
        assert_eq!(app.ordered_thumbnail_paths(true), app.library);
    }

    #[test]
    fn custom_frame_window_proc_preserves_top_and_routes_caption_hittest() {
        // SAFETY: isolated test window class registered and destroyed solely within this test.
        unsafe {
            let instance = GetModuleHandleW(None).expect("module handle");
            let class_name = w!("WallpaperLive.CustomFrameTest");
            let atom = RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: instance.into(),
                lpszClassName: class_name,
                ..Default::default()
            });
            assert!(atom != 0 || GetLastError() == ERROR_CLASS_ALREADY_EXISTS);
            let hwnd = CreateWindowExW(
                WS_EX_CONTROLPARENT | WS_EX_NOACTIVATE,
                class_name,
                w!("WallpaperLive Frame Test"),
                WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                100,
                100,
                1040,
                720,
                None,
                None,
                instance,
                None,
            )
            .expect("custom frame test window");

            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );

            // WM_NCCALCSIZE preserves rgrc[0].top while keeping native side/bottom resize insets.
            let initial = RECT {
                left: 100,
                top: 100,
                right: 1140,
                bottom: 820,
            };
            let mut wp = windows::Win32::UI::WindowsAndMessaging::WINDOWPOS {
                hwnd,
                hwndInsertAfter: HWND::default(),
                x: initial.left,
                y: initial.top,
                cx: initial.right - initial.left,
                cy: initial.bottom - initial.top,
                flags: SWP_FRAMECHANGED,
            };
            let mut params = NCCALCSIZE_PARAMS {
                rgrc: [initial, RECT::default(), RECT::default()],
                lppos: &mut wp,
            };
            assert_eq!(
                SendMessageW(
                    hwnd,
                    WM_NCCALCSIZE,
                    WPARAM(1),
                    LPARAM((&mut params as *mut NCCALCSIZE_PARAMS) as isize),
                ),
                LRESULT(0)
            );
            assert_eq!(params.rgrc[0].top, initial.top);
            assert!(params.rgrc[0].bottom < initial.bottom);
            assert!(params.rgrc[0].left > initial.left);
            assert!(params.rgrc[0].right < initial.right);

            // WM_NCACTIVATE keeps the custom dark frame stable across inactive/active transitions.
            assert_eq!(
                SendMessageW(hwnd, WM_NCACTIVATE, WPARAM(0), LPARAM(0)),
                LRESULT(1)
            );
            assert_eq!(
                SendMessageW(hwnd, WM_NCACTIVATE, WPARAM(1), LPARAM(0)),
                LRESULT(1)
            );

            // WM_GETMINMAXINFO excludes OS titlebar height from ptMinTrackSize.y.
            let dpi = GetDpiForWindow(hwnd).max(96) as i32;
            let mut full_frame = RECT {
                left: 0,
                top: 0,
                right: visuals::MIN_CLIENT_WIDTH * dpi / 96,
                bottom: visuals::MIN_CLIENT_HEIGHT * dpi / 96,
            };
            let _ = AdjustWindowRectExForDpi(
                &mut full_frame,
                WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                false,
                WS_EX_CONTROLPARENT,
                dpi as u32,
            );
            let mut minmax = MINMAXINFO::default();
            assert_eq!(
                SendMessageW(
                    hwnd,
                    WM_GETMINMAXINFO,
                    WPARAM(0),
                    LPARAM((&mut minmax as *mut MINMAXINFO) as isize),
                ),
                LRESULT(0)
            );
            assert!(minmax.ptMinTrackSize.y >= visuals::MIN_CLIENT_HEIGHT * dpi / 96);
            assert!(minmax.ptMinTrackSize.y < full_frame.bottom - full_frame.top);

            // WM_NCHITTEST routes top border -> HTTOP, caption button center -> HTCLIENT, drag strip -> HTCAPTION.
            let mut client = RECT::default();
            let _ = GetClientRect(hwnd, &mut client);
            let send_hittest = |x: i32, y: i32| -> LRESULT {
                let mut pt = POINT { x, y };
                assert!(ClientToScreen(hwnd, &mut pt).as_bool());
                let packed =
                    ((pt.x as i16 as u16) as usize) | (((pt.y as i16 as u16) as usize) << 16);
                SendMessageW(hwnd, WM_NCHITTEST, WPARAM(0), LPARAM(packed as isize))
            };
            assert_eq!(send_hittest(client.right / 2, 1), LRESULT(HTTOP as isize));

            let layout =
                visuals::Layout::new(client.right * 96 / dpi, client.bottom.max(1) * 96 / dpi);
            let (_, max_rect) = layout.caption_buttons[1];
            let max_x = ((max_rect.left + max_rect.right) / 2) * dpi / 96;
            let max_y = ((max_rect.top + max_rect.bottom) / 2) * dpi / 96;
            assert_eq!(send_hittest(max_x, max_y), LRESULT(HTMAXBUTTON as isize));

            let (_, close_rect) = layout.caption_buttons[2];
            let close_x = ((close_rect.left + close_rect.right) / 2) * dpi / 96;
            let close_y = ((close_rect.top + close_rect.bottom) / 2) * dpi / 96;
            assert_eq!(send_hittest(close_x, close_y), LRESULT(HTCLIENT as isize));

            let header_mid_y = (visuals::HEADER_HEIGHT * dpi / 96) / 2;
            assert_eq!(
                send_hittest(client.right / 2, header_mid_y),
                LRESULT(HTCAPTION as isize)
            );

            let _ = DestroyWindow(hwnd);
            if atom != 0 {
                let _ = UnregisterClassW(class_name, instance);
            }
        }
    }

    #[test]
    fn window_pos_changing_sets_nocopybits_for_non_iconic_resize_only() {
        // SAFETY: isolated hidden test window registered and destroyed solely within this test.
        unsafe {
            let instance = GetModuleHandleW(None).expect("module handle");
            let class_name = w!("WallpaperLive.WindowPosChangingTest");
            let atom = RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: instance.into(),
                lpszClassName: class_name,
                ..Default::default()
            });
            assert!(atom != 0 || GetLastError() == ERROR_CLASS_ALREADY_EXISTS);
            let hwnd = CreateWindowExW(
                WS_EX_CONTROLPARENT | WS_EX_NOACTIVATE,
                class_name,
                w!("WallpaperLive WindowPosChanging Test"),
                WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                100,
                100,
                1040,
                720,
                None,
                None,
                instance,
                None,
            )
            .expect("windowposchanging test window");

            let send_pos = |x, y, cx, cy, flags| -> SET_WINDOW_POS_FLAGS {
                let mut pos = WINDOWPOS {
                    hwnd,
                    hwndInsertAfter: HWND::default(),
                    x,
                    y,
                    cx,
                    cy,
                    flags,
                };
                assert_eq!(
                    SendMessageW(
                        hwnd,
                        WM_WINDOWPOSCHANGING,
                        WPARAM(0),
                        LPARAM((&mut pos as *mut WINDOWPOS) as isize),
                    ),
                    LRESULT(0)
                );
                pos.flags
            };

            let resize_flags = send_pos(120, 120, 1200, 800, SWP_NOZORDER | SWP_NOACTIVATE);
            assert_ne!(resize_flags.0 & SWP_NOCOPYBITS.0, 0);

            let move_flags = send_pos(160, 160, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            assert_eq!(move_flags.0 & SWP_NOCOPYBITS.0, 0);

            let minimize_flags = send_pos(-32000, -32000, 160, 28, SWP_NOZORDER | SWP_NOACTIVATE);
            assert_eq!(minimize_flags.0 & SWP_NOCOPYBITS.0, 0);
            visuals::clear_backdrop_transition(hwnd);

            let _ = DestroyWindow(hwnd);
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, WM_QUIT, WM_QUIT, PM_REMOVE).as_bool() {}
            if atom != 0 {
                let _ = UnregisterClassW(class_name, instance);
            }
        }
    }

    #[test]
    fn backdrop_transition_stays_active_across_state_changes_and_clears_on_timer() {
        struct ResetOsAnim;
        impl Drop for ResetOsAnim {
            fn drop(&mut self) {
                visuals::set_os_animations_for_test(None);
            }
        }
        let _guard = ResetOsAnim;
        assert_eq!(RESTORE_BACKDROP_MS, 320);
        // SAFETY: isolated hidden test window registered and destroyed solely within this test.
        unsafe {
            let instance = GetModuleHandleW(None).expect("module handle");
            let class_name = w!("WallpaperLive.BackdropTransitionCoordTest");
            let atom = RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: instance.into(),
                lpszClassName: class_name,
                ..Default::default()
            });
            assert!(atom != 0 || GetLastError() == ERROR_CLASS_ALREADY_EXISTS);
            let hwnd = CreateWindowExW(
                WS_EX_CONTROLPARENT | WS_EX_NOACTIVATE,
                class_name,
                w!("WallpaperLive Backdrop Transition Coord Test"),
                WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                100,
                100,
                1040,
                720,
                None,
                None,
                instance,
                None,
            )
            .expect("backdrop transition test window");

            let send_pos = |x, y, cx, cy, flags| {
                let mut pos = WINDOWPOS {
                    hwnd,
                    hwndInsertAfter: HWND::default(),
                    x,
                    y,
                    cx,
                    cy,
                    flags,
                };
                assert_eq!(
                    SendMessageW(
                        hwnd,
                        WM_WINDOWPOSCHANGING,
                        WPARAM(0),
                        LPARAM((&mut pos as *mut WINDOWPOS) as isize),
                    ),
                    LRESULT(0)
                );
            };

            assert!(GetPropW(hwnd, SIZE_MOVE_PROPERTY).0.is_null());
            let _ = SendMessageW(hwnd, WM_ENTERSIZEMOVE, WPARAM(0), LPARAM(0));
            assert!(!GetPropW(hwnd, SIZE_MOVE_PROPERTY).0.is_null());
            let _ = SendMessageW(hwnd, WM_EXITSIZEMOVE, WPARAM(0), LPARAM(0));
            assert!(GetPropW(hwnd, SIZE_MOVE_PROPERTY).0.is_null());

            if visuals::enable_backdrop(hwnd) {
                // With OS window animations disabled, keep live Acrylic immediately at 0ms.
                visuals::set_os_animations_for_test(Some(false));
                send_pos(0, 0, 1400, 900, SWP_NOZORDER | SWP_NOACTIVATE);
                assert!(!visuals::backdrop_transition_active(hwnd));
                let _ = SendMessageW(hwnd, WM_SYSCOMMAND, WPARAM(SC_MAXIMIZE as usize), LPARAM(0));
                assert!(!visuals::backdrop_transition_active(hwnd));
                let _ = SendMessageW(hwnd, WM_QUERYOPEN, WPARAM(0), LPARAM(0));
                assert!(!visuals::backdrop_transition_active(hwnd));
                send_pos(-32000, -32000, 160, 28, SWP_NOZORDER | SWP_NOACTIVATE);
                assert!(!visuals::backdrop_transition_active(hwnd));
                let _ = SendMessageW(hwnd, WM_SIZE, WPARAM(SIZE_MINIMIZED as usize), LPARAM(0));
                assert!(!GetPropW(hwnd, ICONIC_PROPERTY).0.is_null());
                assert!(!visuals::backdrop_transition_active(hwnd));
                let _ = SendMessageW(hwnd, WM_SIZE, WPARAM(SIZE_RESTORED as usize), LPARAM(0));
                assert!(GetPropW(hwnd, ICONIC_PROPERTY).0.is_null());
                assert!(!visuals::backdrop_transition_active(hwnd));

                // With OS window animations enabled: interactive drag keeps live Acrylic.
                visuals::set_os_animations_for_test(Some(true));
                let _ = SendMessageW(hwnd, WM_ENTERSIZEMOVE, WPARAM(0), LPARAM(0));
                send_pos(100, 100, 1180, 780, SWP_NOZORDER | SWP_NOACTIVATE);
                assert!(!visuals::backdrop_transition_active(hwnd));
                let _ = SendMessageW(hwnd, WM_EXITSIZEMOVE, WPARAM(0), LPARAM(0));

                let finish_restore_on_timer = || {
                    let _ =
                        SendMessageW(hwnd, WM_TIMER, WPARAM(RESTORE_BACKDROP_TIMER_ID), LPARAM(0));
                    if visuals::backdrop_fading(hwnd) {
                        assert!(visuals::backdrop_transition_active(hwnd));
                        visuals::expire_backdrop_fade_for_test(hwnd);
                        let _ =
                            SendMessageW(hwnd, WM_TIMER, WPARAM(visuals::ANIM_TIMER_ID), LPARAM(0));
                    }
                    assert!(!visuals::backdrop_fading(hwnd));
                    assert!(!visuals::backdrop_transition_active(hwnd));
                    assert!(!visuals::backdrop_captured_while_visible(hwnd));
                };

                // Non-drag size change activates transition backdrop; WM_SIZE preserves it
                // until RESTORE_BACKDROP_TIMER_ID starts fade-out and ANIM_TIMER_ID completes it.
                send_pos(0, 0, 1400, 900, SWP_NOZORDER | SWP_NOACTIVATE);
                assert!(visuals::backdrop_transition_active(hwnd));
                let _ = SendMessageW(hwnd, WM_SIZE, WPARAM(SIZE_MAXIMIZED as usize), LPARAM(0));
                assert!(visuals::backdrop_transition_active(hwnd));
                let _ = SendMessageW(hwnd, WM_SIZE, WPARAM(SIZE_RESTORED as usize), LPARAM(0));
                assert!(visuals::backdrop_transition_active(hwnd));
                finish_restore_on_timer();

                let _ = SendMessageW(hwnd, WM_QUERYOPEN, WPARAM(0), LPARAM(0));
                assert!(visuals::backdrop_transition_active(hwnd));
                finish_restore_on_timer();

                // Minimize keeps transition backdrop active across SIZE_MINIMIZED and
                // subsequent SIZE_RESTORED until RESTORE_BACKDROP_TIMER_ID + fade complete.
                send_pos(-32000, -32000, 160, 28, SWP_NOZORDER | SWP_NOACTIVATE);
                assert!(visuals::backdrop_transition_active(hwnd));
                let _ = SendMessageW(hwnd, WM_SIZE, WPARAM(SIZE_MINIMIZED as usize), LPARAM(0));
                assert!(!GetPropW(hwnd, ICONIC_PROPERTY).0.is_null());
                assert!(visuals::backdrop_transition_active(hwnd));
                let _ = SendMessageW(hwnd, WM_SIZE, WPARAM(SIZE_RESTORED as usize), LPARAM(0));
                assert!(GetPropW(hwnd, ICONIC_PROPERTY).0.is_null());
                assert!(visuals::backdrop_transition_active(hwnd));
                finish_restore_on_timer();

                let _ = SendMessageW(hwnd, WM_QUERYOPEN, WPARAM(0), LPARAM(0));
                assert!(visuals::backdrop_transition_active(hwnd));
                finish_restore_on_timer();

                visuals::disable_backdrop(hwnd);
            }

            let _ = DestroyWindow(hwnd);
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, WM_QUIT, WM_QUIT, PM_REMOVE).as_bool() {}
            if atom != 0 {
                let _ = UnregisterClassW(class_name, instance);
            }
        }
    }

    #[test]
    fn update_status_skips_hidden_window_and_marks_dirty() {
        // SAFETY: isolated hidden HWND without controls testing status_dirty skip fast-path.
        unsafe {
            let instance = GetModuleHandleW(None).expect("module handle");
            let class_name = w!("WallpaperLive.HiddenStatusTest");
            let atom = RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: instance.into(),
                lpszClassName: class_name,
                ..Default::default()
            });
            assert!(atom != 0 || GetLastError() == ERROR_CLASS_ALREADY_EXISTS);
            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE,
                class_name,
                w!("Hidden Status Test"),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                640,
                480,
                None,
                None,
                instance,
                None,
            )
            .expect("hidden status test window");
            let mut app = fixture();
            app.hwnd = hwnd;
            app.settings.fps = 60;
            assert!(!app.status_dirty.get());
            app.update_status();
            assert!(app.status_dirty.get());
            assert!(app.status_cache.borrow().0.is_empty());

            let _ = DestroyWindow(hwnd);
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, WM_QUIT, WM_QUIT, PM_REMOVE).as_bool() {}
            if atom != 0 {
                let _ = UnregisterClassW(class_name, instance);
            }
        }
    }

    #[test]
    fn drag_move_backdrop_engages_on_move_and_restores_on_snap_or_exit() {
        struct ResetOsAnim;
        impl Drop for ResetOsAnim {
            fn drop(&mut self) {
                visuals::set_os_animations_for_test(None);
            }
        }
        let _guard = ResetOsAnim;
        // SAFETY: isolated tool-window HWND created and destroyed within this test thread.
        unsafe {
            let instance = GetModuleHandleW(None).expect("module handle");
            let class_name = w!("WallpaperLive.DragMoveBackdropTest");
            let atom = RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: instance.into(),
                lpszClassName: class_name,
                ..Default::default()
            });
            assert!(atom != 0 || GetLastError() == ERROR_CLASS_ALREADY_EXISTS);
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class_name,
                w!("WallpaperLive Drag Backdrop Test"),
                WS_POPUP | WS_CLIPCHILDREN,
                100,
                100,
                240,
                160,
                None,
                None,
                instance,
                None,
            )
            .expect("drag backdrop test window");
            let _ = ShowWindow(hwnd, SW_SHOWNA);

            let send_pos = |x, y, cx, cy, flags| -> SET_WINDOW_POS_FLAGS {
                let mut pos = WINDOWPOS {
                    hwnd,
                    hwndInsertAfter: HWND::default(),
                    x,
                    y,
                    cx,
                    cy,
                    flags,
                };
                assert_eq!(
                    SendMessageW(
                        hwnd,
                        WM_WINDOWPOSCHANGING,
                        WPARAM(0),
                        LPARAM((&mut pos as *mut WINDOWPOS) as isize),
                    ),
                    LRESULT(0)
                );
                pos.flags
            };

            if visuals::enable_backdrop(hwnd) {
                visuals::set_os_animations_for_test(Some(true));
                let _ = SendMessageW(hwnd, WM_ENTERSIZEMOVE, WPARAM(0), LPARAM(0));
                let _ = send_pos(120, 120, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                assert!(visuals::drag_move_backdrop_active(hwnd));
                assert!(visuals::backdrop_transition_active(hwnd));

                // Native SC_MOVE modal drag sends unchanged (cx, cy) without SWP_NOSIZE: must stay in fast drag mode without SWP_NOCOPYBITS.
                let move_flags = send_pos(130, 130, 240, 160, SWP_NOZORDER | SWP_NOACTIVATE);
                assert!(visuals::drag_move_backdrop_active(hwnd));
                assert_ne!(move_flags.0 & SWP_NOSIZE.0, 0);
                assert_eq!(move_flags.0 & SWP_NOCOPYBITS.0, 0);

                // Aero Snap / resize mid-drag cancels the cached drag-move backdrop cleanly.
                let _ = send_pos(0, 0, 320, 240, SWP_NOZORDER | SWP_NOACTIVATE);
                assert!(!visuals::drag_move_backdrop_active(hwnd));
                assert!(!visuals::backdrop_transition_active(hwnd));
                let _ = SendMessageW(hwnd, WM_EXITSIZEMOVE, WPARAM(0), LPARAM(0));

                // Subsequent drag moves keep drag_move_backdrop_active until WM_EXITSIZEMOVE fades out.
                let _ = SendMessageW(hwnd, WM_ENTERSIZEMOVE, WPARAM(0), LPARAM(0));
                let _ = send_pos(140, 140, 240, 160, SWP_NOZORDER | SWP_NOACTIVATE);
                assert!(visuals::drag_move_backdrop_active(hwnd));
                let _ = SendMessageW(hwnd, WM_EXITSIZEMOVE, WPARAM(0), LPARAM(0));
                assert!(!visuals::drag_move_backdrop_active(hwnd));
                assert!(visuals::backdrop_fading(hwnd));
                visuals::expire_backdrop_fade_for_test(hwnd);
                let _ = SendMessageW(hwnd, WM_TIMER, WPARAM(visuals::ANIM_TIMER_ID), LPARAM(0));
                assert!(!visuals::backdrop_transition_active(hwnd));

                // Even with OS animations disabled, drag-move uses the fast backdrop and finishes at 0ms.
                visuals::set_os_animations_for_test(Some(false));
                let _ = SendMessageW(hwnd, WM_ENTERSIZEMOVE, WPARAM(0), LPARAM(0));
                let _ = send_pos(160, 160, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                assert!(visuals::drag_move_backdrop_active(hwnd));
                let _ = SendMessageW(hwnd, WM_EXITSIZEMOVE, WPARAM(0), LPARAM(0));
                assert!(!visuals::drag_move_backdrop_active(hwnd));
                assert!(!visuals::backdrop_transition_active(hwnd));

                visuals::set_os_animations_for_test(None);
                visuals::disable_backdrop(hwnd);
            }

            let _ = DestroyWindow(hwnd);
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, WM_QUIT, WM_QUIT, PM_REMOVE).as_bool() {}
            if atom != 0 {
                let _ = UnregisterClassW(class_name, instance);
            }
        }
    }

    #[test]
    fn visible_window_transitions_preserve_tab_and_page_control_visibility() -> Result<(), String> {
        // SAFETY: isolated visible off-DOM test window verifying WM_SETREDRAW-free slide transitions on all tabs/pages.
        unsafe {
            let instance = GetModuleHandleW(None).map_err(native_error)?;
            let class = w!("WallpaperLive.TabVisibilityTransitionTest");
            let atom = RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: instance.into(),
                lpszClassName: class,
                ..Default::default()
            });
            assert_ne!(atom, 0);
            let mut app = fixture();
            app.hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_CONTROLPARENT,
                class,
                w!("Visibility transition test"),
                WS_POPUP | WS_CLIPCHILDREN,
                0,
                0,
                1080,
                740,
                None,
                None,
                instance,
                None,
            )
            .map_err(native_error)?;
            app.reasons.manual = true;
            app.create_controls()?;
            let folder = PathBuf::from(r"C:\Transition-test");
            app.library = (0..12)
                .map(|i| folder.join(format!("Wall {i:02}.mp4")))
                .collect();
            app.selected = Some(app.library[0].clone());
            app.refresh_library()?;
            let _ = ShowWindow(app.hwnd, SW_SHOWNA);

            let assert_settled_visibility = |app: &App, label: &str| {
                assert_ne!(
                    GetWindowLongW(app.hwnd, GWL_STYLE) as u32 & WS_VISIBLE.0,
                    0,
                    "{label}: main HWND lost WS_VISIBLE"
                );
                let view = app.library_view();
                for &(id, child) in &app.controls {
                    let actual = GetWindowLongW(child, GWL_STYLE) as u32 & WS_VISIBLE.0 != 0;
                    let expected = app.control_visible(id, &view);
                    assert_eq!(
                        actual, expected,
                        "{label}: control {id} on {:?} page {} had WS_VISIBLE={actual}, expected {expected}",
                        app.tab, app.page
                    );
                }
            };

            assert_settled_visibility(&app, "initial Library p0");
            assert!(!is_page_control(visuals::SEARCH));
            let initial_font = app.font;
            let search_hwnd = app.control(visuals::SEARCH);
            let search_font = SendMessageW(search_hwnd, WM_GETFONT, WPARAM(0), LPARAM(0)).0;

            // Page 0 (9 tiles) -> Page 1 (3 tiles) while window is visible so body slide capture runs.
            app.action(visuals::NEXT, BN_CLICKED)?;
            assert!(
                visuals::has_transition(),
                "expected active page slide transition on visible HWND"
            );
            assert_eq!(app.page, 1);
            assert_eq!(
                app.font, initial_font,
                "step_page must not recreate fonts or relayout unchanged controls"
            );
            assert_eq!(
                SendMessageW(search_hwnd, WM_GETFONT, WPARAM(0), LPARAM(0)).0,
                search_font
            );
            assert_ne!(
                GetWindowLongW(search_hwnd, GWL_STYLE) as u32 & WS_VISIBLE.0,
                0,
                "Search bar must stay visible and undisturbed mid page slide"
            );
            // Non-body controls must keep exact tab visibility even mid-slide.
            let mid_view = app.library_view();
            for &(id, child) in &app.controls {
                if visuals::is_body_control(id)
                    && !(visuals::TILE_BASE..visuals::TILE_BASE + 9).contains(&id)
                {
                    let actual = GetWindowLongW(child, GWL_STYLE) as u32 & WS_VISIBLE.0 != 0;
                    assert_eq!(
                        actual,
                        app.control_visible(id, &mid_view),
                        "mid page-slide non-tile {id}"
                    );
                }
            }
            visuals::cancel_transition(app.hwnd);
            assert_settled_visibility(&app, "Library p1 partial page");

            // Library -> Sources
            app.action(visuals::FIND_WALLPAPERS, BN_CLICKED)?;
            assert_eq!(app.tab, visuals::Tab::Sources);
            assert!(visuals::has_transition());
            assert_ne!(
                GetWindowLongW(app.control(PICK), GWL_STYLE) as u32 & WS_VISIBLE.0,
                0,
                "Add wallpaper stays visible on Sources"
            );
            assert_ne!(
                GetWindowLongW(app.control(visuals::ADD_FOLDER), GWL_STYLE) as u32 & WS_VISIBLE.0,
                0,
                "Add folder stays visible on Sources"
            );
            visuals::cancel_transition(app.hwnd);
            assert_settled_visibility(&app, "Sources");

            // Sources -> Settings (must hide Add wallpaper, Add folder, Sources, and Library controls)
            app.action(visuals::TAB_SETTINGS, BN_CLICKED)?;
            assert_eq!(app.tab, visuals::Tab::Settings);
            assert!(visuals::has_transition());
            assert_eq!(
                GetWindowLongW(app.control(PICK), GWL_STYLE) as u32 & WS_VISIBLE.0,
                0,
                "Add wallpaper must be hidden on Settings mid-slide"
            );
            assert_eq!(
                GetWindowLongW(app.control(visuals::ADD_FOLDER), GWL_STYLE) as u32 & WS_VISIBLE.0,
                0,
                "Add folder must be hidden on Settings mid-slide"
            );
            visuals::cancel_transition(app.hwnd);
            assert_settled_visibility(&app, "Settings");

            // Rapid mid-transition interruptions: Settings -> Library -> Sources -> Settings
            app.action(visuals::TAB_LIBRARY, BN_CLICKED)?;
            app.action(visuals::FIND_WALLPAPERS, BN_CLICKED)?;
            app.action(visuals::TAB_SETTINGS, BN_CLICKED)?;
            visuals::cancel_transition(app.hwnd);
            assert_settled_visibility(&app, "Settings after interrupted chain");

            // Back to Library p0
            app.action(visuals::TAB_LIBRARY, BN_CLICKED)?;
            visuals::cancel_transition(app.hwnd);
            app.action(visuals::PREVIOUS, BN_CLICKED)?;
            visuals::cancel_transition(app.hwnd);
            assert_eq!(app.page, 0);
            assert_eq!(
                app.font, initial_font,
                "tab/page transitions at fixed size must preserve font handle"
            );
            assert_eq!(
                SendMessageW(search_hwnd, WM_GETFONT, WPARAM(0), LPARAM(0)).0,
                search_font
            );
            assert_settled_visibility(&app, "Library p0 restored");

            let _ = DestroyWindow(app.hwnd);
            if atom != 0 {
                let _ = UnregisterClassW(class, instance);
            }
            Ok(())
        }
    }

    #[test]
    fn playback_specs_and_fps_summary_formatting() {
        assert_eq!(
            format_fps_summary(30.0, 60, false),
            "30 FPS native (limit 60)"
        );
        assert_eq!(
            format_fps_summary(29.97, 60, false),
            "29.97 FPS native (limit 60)"
        );
        assert_eq!(
            format_fps_summary(60.0, 30, false),
            "30 FPS capped (source 60)"
        );
        assert_eq!(format_fps_summary(60.0, 60, false), "60 FPS");
        assert_eq!(format_fps_summary(1.0, 60, true), "Still image");

        let info = crate::cache::Prepared {
            path: PathBuf::from(r"C:\Walls\black-hole.mp4"),
            width: 1920,
            height: 1080,
            fps: 30.0,
            cached: false,
            note: "Original media".into(),
        };
        let specs = PlaybackSpecs {
            codec: Some("HEVC".into()),
            duration_secs: Some(15.0),
            file_bytes: Some(18 * 1024 * 1024),
            has_audio: true,
            hdr: true,
            still_image: false,
        };
        assert_eq!(
            format_playback_specs(&info, Some(&specs), 60, true),
            "1920x1080, 30 FPS native (limit 60), HEVC HDR, 0:15, 18.0 MB, Audio, Original media"
        );
    }

    #[test]
    fn update_status_reports_wallpaper_specs_and_native_fps() {
        let mut app = fixture();
        app.settings.fps = 60;
        let mut first = DisplayState::new("\\\\.\\DISPLAY1".into());
        first.recovery = Some((Instant::now(), 0, PathBuf::from(r"C:\Walls\a.mp4")));
        first.playback_info = Some(crate::cache::Prepared {
            path: PathBuf::from(r"C:\Walls\a.mp4"),
            width: 1920,
            height: 1080,
            fps: 30.0,
            cached: false,
            note: "Original media".into(),
        });
        app.displays = vec![first];
        app.update_status();
        let single_status = app.status_cache.borrow().0.clone();
        assert!(single_status.contains("Sound: Off. Auto-pause per display."));
        assert!(
            single_status
                .contains("\r\nWallpaper: 1920x1080, 30 FPS native (limit 60), Original media."),
            "unexpected single-display status: {single_status}"
        );

        let mut second_same = DisplayState::new("\\\\.\\DISPLAY2".into());
        second_same.recovery = Some((Instant::now(), 0, PathBuf::from(r"C:\Walls\a.mp4")));
        second_same.playback_info = Some(crate::cache::Prepared {
            path: PathBuf::from(r"C:\Walls\a.mp4"),
            width: 1920,
            height: 1080,
            fps: 30.0,
            cached: false,
            note: "Original media".into(),
        });
        app.displays.push(second_same);
        app.update_status();
        let shared_status = app.status_cache.borrow().0.clone();
        assert!(
            shared_status
                .contains("\r\nWallpaper: 1920x1080, 30 FPS native (limit 60), Original media."),
            "identical multi-display specs should deduplicate: {shared_status}"
        );

        app.displays[1].playback_info = Some(crate::cache::Prepared {
            path: PathBuf::from(r"C:\Walls\b.mp4"),
            width: 2560,
            height: 1440,
            fps: 60.0,
            cached: true,
            note: "Display cache".into(),
        });
        app.update_status();
        let distinct_status = app.status_cache.borrow().0.clone();
        assert!(
            distinct_status
                .contains("\r\nD1: 1920x1080, 30 FPS native (limit 60) | D2: 2560x1440, 60 FPS"),
            "distinct multi-display specs should show per-display details: {distinct_status}"
        );
    }

    #[test]
    fn query_and_end_session_enqueue_exit_only_when_ending() {
        // SAFETY: isolated hidden test window registered and destroyed solely within this test.
        unsafe {
            let instance = GetModuleHandleW(None).expect("module handle");
            let class_name = w!("WallpaperLive.EndSessionTest");
            let atom = RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: instance.into(),
                lpszClassName: class_name,
                ..Default::default()
            });
            assert!(atom != 0 || GetLastError() == ERROR_CLASS_ALREADY_EXISTS);
            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE,
                class_name,
                w!("WallpaperLive EndSession Test"),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                320,
                200,
                None,
                None,
                instance,
                None,
            )
            .expect("endsession test window");

            assert_eq!(
                SendMessageW(hwnd, WM_QUERYENDSESSION, WPARAM(0), LPARAM(1)),
                LRESULT(1)
            );
            assert_eq!(
                SendMessageW(hwnd, WM_ENDSESSION, WPARAM(0), LPARAM(1)),
                LRESULT(0)
            );
            let mut msg = MSG::default();
            assert!(!PeekMessageW(&mut msg, hwnd, ACTION, ACTION, PM_REMOVE).as_bool());

            assert_eq!(
                SendMessageW(hwnd, WM_ENDSESSION, WPARAM(1), LPARAM(1)),
                LRESULT(0)
            );
            assert!(PeekMessageW(&mut msg, hwnd, ACTION, ACTION, PM_REMOVE).as_bool());
            assert_eq!(msg.wParam, WPARAM(EXIT));

            let _ = DestroyWindow(hwnd);
            while PeekMessageW(&mut msg, None, WM_QUIT, WM_QUIT, PM_REMOVE).as_bool() {}
            if atom != 0 {
                let _ = UnregisterClassW(class_name, instance);
            }
        }
    }

    #[test]
    fn update_popup_actions_dismiss_disable_and_handle_download_errors() {
        let mut app = fixture();
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("scratch")
            .join(format!("update-popup-actions-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        app.config = dir.join("settings.ini");
        app.update_tag = Some("v0.2.2".into());

        // Dismiss hides the prompt for the session while keeping auto_update_check intact.
        assert!(!app.action(visuals::UPDATE_DISMISS, 0).unwrap());
        assert!(app.update_popup_dismissed);
        assert!(app.settings.auto_update_check);

        // Selecting "Don't check for updates" persists auto_update_check = false.
        app.update_popup_dismissed = false;
        assert!(!app.action(visuals::UPDATE_DISABLE, 0).unwrap());
        assert!(!app.settings.auto_update_check);
        assert!(app.update_popup_dismissed);
        let saved = fs::read_to_string(&app.config).unwrap();
        assert!(
            !crate::core::Settings::decode(&saved)
                .unwrap()
                .auto_update_check
        );

        // Failed download events report cleanly without exiting the application.
        app.update_download_tx
            .send(crate::update::DownloadEvent::Failed(
                "Network unavailable".into(),
            ))
            .unwrap();
        assert!(!app.update_download_event().unwrap());
        let _ = fs::remove_file(&app.config);
        let _ = fs::remove_dir(&dir);
    }

    #[test]
    fn clock_widget_actions_and_style_commits_persist_settings() {
        let mut app = fixture();
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("scratch")
            .join(format!("clock-widget-actions-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        app.config = dir.join("settings.ini");

        assert!(!app.settings.clock_enabled);
        assert!(app.settings.clock_behind_icons);
        assert!(!app.settings.clock_locked);

        // Toggle via context actions cleanly updates and persists settings.
        assert!(!app.action(visuals::CLOCK_CTX_LOCK, 0).unwrap());
        assert!(app.settings.clock_locked);
        assert!(!app.action(visuals::CLOCK_CTX_BEHIND_ICONS, 0).unwrap());
        assert!(!app.settings.clock_behind_icons);
        assert!(!app.action(visuals::CLOCK_CTX_24H, 0).unwrap());
        assert!(!app.settings.clock_24h);

        visuals::sync_clock_ui(155, 70, 0xD9541E);
        assert!(!app.action(visuals::CLOCK_STYLE_COMMIT, 0).unwrap());
        assert_eq!(app.settings.clock_size, 155);
        assert_eq!(app.settings.clock_opacity, 70);
        assert_eq!(app.settings.clock_color, 0xD9541E);

        let saved = fs::read_to_string(&app.config).unwrap();
        let decoded = crate::core::Settings::decode(&saved).unwrap();
        assert!(decoded.clock_locked);
        assert!(!decoded.clock_behind_icons);
        assert!(!decoded.clock_24h);
        assert_eq!(decoded.clock_size, 155);
        assert_eq!(decoded.clock_opacity, 70);
        assert_eq!(decoded.clock_color, 0xD9541E);

        let _ = fs::remove_file(&app.config);
        let _ = fs::remove_dir(&dir);
    }

    #[test]
    fn parse_hex_color_accepts_hash_bare_and_rejects_incomplete() {
        assert_eq!(parse_hex_color("#5D86A8"), Some(0x005D_86A8));
        assert_eq!(parse_hex_color("5d86a8"), Some(0x005D_86A8));
        assert_eq!(parse_hex_color("  #ff00aa \r\n"), Some(0x00FF_00AA));
        assert_eq!(parse_hex_color("#000000"), Some(0x0000_0000));
        assert_eq!(parse_hex_color("#5D86A"), None);
        assert_eq!(parse_hex_color("5D86A89"), None);
        assert_eq!(parse_hex_color("#GGGGGG"), None);
        assert_eq!(parse_hex_color(""), None);
    }

    #[test]
    fn clock_hex_edit_en_change_updates_color_and_killfocus_normalizes() {
        let mut app = fixture();
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("scratch")
            .join(format!("clock-hex-edit-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        app.config = dir.join("settings.ini");

        // SAFETY: self-contained child EDIT control owned by test and destroyed before exit.
        unsafe {
            let host = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                0,
                0,
                160,
                60,
                None,
                None,
                None,
                None,
            )
            .expect("host");
            let hex = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("EDIT"),
                w!("#5D86A8"),
                WS_CHILD
                    | WINDOW_STYLE(ES_CENTER as u32 | ES_AUTOHSCROLL as u32 | ES_UPPERCASE as u32),
                8,
                8,
                84,
                20,
                host,
                HMENU(visuals::CLOCK_HEX_EDIT as *mut _),
                None,
                None,
            )
            .expect("hex edit");
            app.controls.push((visuals::CLOCK_HEX_EDIT, hex));

            let pasted = w!("12ab34");
            let _ = SetWindowTextW(hex, PCWSTR(pasted.as_ptr()));
            assert!(!app.action(visuals::CLOCK_HEX_EDIT, EN_CHANGE).unwrap());
            assert_eq!(app.settings.clock_color, 0x0012_AB34);
            // Live EN_CHANGE preserves raw text while typing until blur/Enter.
            assert_eq!(window_text(hex).to_ascii_uppercase(), "12AB34");

            assert!(!app.action(visuals::CLOCK_HEX_EDIT, EN_KILLFOCUS).unwrap());
            assert_eq!(window_text(hex), "#12AB34");

            let bad = w!("#ZZZ");
            let _ = SetWindowTextW(hex, PCWSTR(bad.as_ptr()));
            assert!(!app.action(visuals::CLOCK_HEX_EDIT, EN_KILLFOCUS).unwrap());
            assert_eq!(app.settings.clock_color, 0x0012_AB34);
            assert_eq!(window_text(hex), "#12AB34");

            let confirm_hex = w!("abcdef");
            let _ = SetWindowTextW(hex, PCWSTR(confirm_hex.as_ptr()));
            assert!(!app.action(visuals::CLOCK_HEX_CONFIRM, BN_CLICKED).unwrap());
            assert_eq!(app.settings.clock_color, 0x00AB_CDEF);
            assert_eq!(window_text(hex), "#ABCDEF");

            let _ = DestroyWindow(host);
        }

        let _ = fs::remove_file(&app.config);
        let _ = fs::remove_dir(&dir);
    }

    #[test]
    fn transparentbar_menu_entries_map_ids_checkmarks_and_separator() {
        let entries = build_transparentbar_entries(true, false, true, true);
        assert_eq!(entries.len(), 8);
        assert_eq!(entries[0].id, TB_CMD_CONNECTOR);
        assert!(entries[0].checked);
        assert_eq!(entries[1].id, TB_CMD_STARTUP);
        assert!(!entries[1].checked);
        assert_eq!(entries[2].id, TB_CMD_PATTERN);
        assert!(entries[2].checked);
        assert_eq!(entries[3].id, TB_CMD_REDUCE_MOTION);
        assert!(entries[3].checked);
        assert_eq!(entries[4].id, TB_CMD_UPDATE);
        assert!(entries[4].separator_before);
        assert_eq!(entries[7].id, TB_CMD_EXIT);
    }

    #[test]
    fn decoder_download_event_tracks_progress_and_resets_on_failure() {
        let mut app = fixture();
        app.pending_decoder_apply = Some(PathBuf::from("demo.mp4"));
        app.decoder_download_tx
            .send(crate::update::DownloadEvent::Progress(Some(42)))
            .unwrap();
        assert!(!app.decoder_download_event().unwrap());
        assert_eq!(
            app.decoder_download_status.as_deref(),
            Some("Downloading native decoder... 42%")
        );

        app.decoder_download_tx
            .send(crate::update::DownloadEvent::Verifying)
            .unwrap();
        assert!(!app.decoder_download_event().unwrap());
        assert_eq!(
            app.decoder_download_status.as_deref(),
            Some("Verifying and extracting native decoder...")
        );

        app.decoder_download_tx
            .send(crate::update::DownloadEvent::Failed("network down".into()))
            .unwrap();
        let err = app.decoder_download_event().unwrap_err();
        assert_eq!(err, "network down");
        assert!(app.decoder_download_status.is_none());
        assert!(app.pending_decoder_apply.is_some());

        assert!(!app.action(visuals::DECODER_DISMISS, 0).unwrap());
        assert!(app.pending_decoder_apply.is_none());
    }

    #[test]
    fn change_quality_updates_setting_and_persists() {
        let mut app = fixture();
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("scratch")
            .join(format!("quality-change-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        app.config = dir.join("settings.ini");
        app.change_quality(crate::core::Quality::Native).unwrap();
        assert_eq!(app.settings.quality, crate::core::Quality::Native);
        let decoded =
            crate::core::Settings::decode(&fs::read_to_string(&app.config).unwrap()).unwrap();
        assert_eq!(decoded.quality, crate::core::Quality::Native);
        app.change_quality(crate::core::Quality::High).unwrap();
        assert_eq!(app.settings.quality, crate::core::Quality::High);
        let _ = fs::remove_file(&app.config);
        let _ = fs::remove_dir(&dir);
    }

    #[test]
    fn change_gpu_preference_updates_setting_and_persists() {
        let mut app = fixture();
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("scratch")
            .join(format!("gpu-change-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        app.config = dir.join("settings.ini");
        app.change_gpu_preference(crate::core::GpuPreference::PowerSaving)
            .unwrap();
        assert_eq!(
            app.settings.gpu_preference,
            crate::core::GpuPreference::PowerSaving
        );
        let decoded =
            crate::core::Settings::decode(&fs::read_to_string(&app.config).unwrap()).unwrap();
        assert_eq!(
            decoded.gpu_preference,
            crate::core::GpuPreference::PowerSaving
        );
        app.change_gpu_preference(crate::core::GpuPreference::HighPerformance)
            .unwrap();
        assert_eq!(
            app.settings.gpu_preference,
            crate::core::GpuPreference::HighPerformance
        );
        app.change_gpu_preference(crate::core::GpuPreference::Auto)
            .unwrap();
        assert_eq!(
            app.settings.gpu_preference,
            crate::core::GpuPreference::Auto
        );
        let _ = fs::remove_file(&app.config);
        let _ = fs::remove_dir(&dir);
    }

    #[test]
    fn dormant_wallpapers_stay_protected_in_active_paths_and_status() {
        let mut app = fixture();
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("scratch")
            .join(format!("dormant-status-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let video_path = dir.join("clip.mp4");
        let second_path = dir.join("second.mp4");
        fs::write(&video_path, b"video").unwrap();
        fs::write(&second_path, b"video2").unwrap();

        let rect = Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        app.monitors = vec![
            Monitor {
                name: "DISP1".into(),
                rect,
                work_rect: rect,
                primary: true,
            },
            Monitor {
                name: "DISP2".into(),
                rect,
                work_rect: rect,
                primary: false,
            },
        ];
        app.displays = vec![
            DisplayState::new("DISP1".into()),
            DisplayState::new("DISP2".into()),
        ];
        app.displays[0].dormant = Some(Dormant {
            path: video_path.clone(),
            position: 4.5,
        });
        app.displays[0].pause_reason = Some("Paused: locked");
        app.displays[1].dormant = Some(Dormant {
            path: second_path.clone(),
            position: 1.0,
        });

        let paths = app.active_paths();
        assert!(paths.contains(&video_path));
        assert!(paths.contains(&second_path));

        app.update_status();
        let status_text = app.status_cache.borrow().0.clone();
        assert!(!status_text.is_empty());
        assert!(status_text.contains("paused"));

        let _ = fs::remove_file(&video_path);
        let _ = fs::remove_file(&second_path);
        let _ = fs::remove_dir(&dir);
    }

    #[test]
    fn action_message_requires_internal_token_except_open() {
        let token = internal_action_token();
        assert_ne!(token, 0);
        assert!(action_allowed(WPARAM(OPEN), LPARAM(0)));
        assert!(!action_allowed(WPARAM(EXIT), LPARAM(0)));
        assert!(!action_allowed(WPARAM(visuals::UPDATE_NOW), LPARAM(0)));
        assert!(!action_allowed(WPARAM(STARTUP), LPARAM(12345)));
        assert!(action_allowed(WPARAM(EXIT), LPARAM(token)));
        assert!(action_allowed(WPARAM(visuals::UPDATE_NOW), LPARAM(token)));
    }

    #[test]
    fn resolve_data_dir_rejects_relative_and_unc_paths() {
        let fallback = Some(std::ffi::OsString::from(r"C:\Users\Demo\AppData\Local"));
        assert!(
            resolve_data_dir_from(
                Some(std::ffi::OsString::from(r"relative\dir")),
                fallback.clone()
            )
            .is_err()
        );
        assert!(
            resolve_data_dir_from(
                Some(std::ffi::OsString::from(r"\\server\share\dir")),
                fallback.clone(),
            )
            .is_err()
        );
        let resolved = resolve_data_dir_from(None, fallback).unwrap();
        assert_eq!(
            resolved,
            PathBuf::from(r"C:\Users\Demo\AppData\Local\WallpaperLive")
        );
    }

    #[test]
    fn read_bounded_utf8_rejects_oversized_file() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("scratch")
            .join(format!("bounded-read-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("big.ini");
        fs::write(&file, vec![b'a'; 128]).unwrap();
        assert!(read_bounded_utf8(&file, 64).is_err());
        assert_eq!(read_bounded_utf8(&file, 128).unwrap().len(), 128);
        let _ = fs::remove_file(&file);
        let _ = fs::remove_dir(&dir);
    }

    #[test]
    fn safe_local_exe_rejects_unc_and_wrong_name() {
        assert!(!is_safe_local_exe(
            Path::new(r"\\attacker\share\transparentbar.exe"),
            "transparentbar.exe",
        ));
        assert!(!is_safe_local_exe(
            Path::new(r"C:\Windows\System32\cmd.exe"),
            "transparentbar.exe",
        ));
    }

    #[test]
    fn disallowed_queued_pointer_messages_are_filtered() {
        assert!(is_disallowed_queued_pointer_msg(WM_NCCALCSIZE));
        assert!(is_disallowed_queued_pointer_msg(WM_WINDOWPOSCHANGING));
        assert!(is_disallowed_queued_pointer_msg(WM_POWERBROADCAST));
        assert!(is_disallowed_queued_pointer_msg(WM_DRAWITEM));
        assert!(is_disallowed_queued_pointer_msg(WM_MEASUREITEM));
        assert!(!is_disallowed_queued_pointer_msg(WM_PAINT));
        assert!(!is_disallowed_queued_pointer_msg(ACTION));
    }

    #[test]
    fn store_tray_menu_omits_update_check_item() {
        let standard = tray_menu_items(false, false, 100, false);
        assert!(standard.iter().any(|(id, _)| *id == UPDATE_RELEASE));
        assert!(
            standard
                .iter()
                .any(|(id, label)| *id == TRAY_AUDIO && *label == "Turn sound on")
        );

        let store = tray_menu_items(true, true, 50, true);
        assert!(!store.iter().any(|(id, _)| *id == UPDATE_RELEASE));
        assert!(
            store
                .iter()
                .any(|(id, label)| *id == PAUSE && *label == "Resume")
        );
        assert!(
            store
                .iter()
                .any(|(id, label)| *id == TRAY_AUDIO && *label == "Turn sound off")
        );
    }

    #[test]
    fn dynamic_transparentbar_menu_parses_strips_mnemonics_and_rejects_malformed() {
        let wire = "v1\n12\t1\t0\tPaus&e transparency\n11\t0\t0\tSolid on &maximized window\n1\t1\t1\tRun at &sign-in\n3\t0\t1\tE&xit\nend\n";
        let items = parse_dynamic_menu(wire).unwrap();
        assert_eq!(items.len(), 4);
        assert_eq!(items[0].id, 12);
        assert!(items[0].checked);
        assert!(!items[0].separator_before);
        assert_eq!(items[0].label, "Pause transparency");
        assert_eq!(items[1].label, "Solid on maximized window");
        assert!(items[2].separator_before);
        assert_eq!(items[3].label, "Exit");
        assert_eq!(strip_win32_mnemonic("Save && &Quit"), "Save & Quit");

        for bad in [
            "",
            "v2\n1\t0\t0\tItem\nend\n",
            "v1\nend\n",
            "v1\n0\t0\t0\tZero\nend\n",
            "v1\n1\t2\t0\tBadCheck\nend\n",
            "v1\n1\t0\t2\tBadSep\nend\n",
            "v1\n1\t0\t0\t& \nend\n",
            "v1\n1\t0\t0\tDup\n1\t0\t0\tDup2\nend\n",
            "v1\n1\t0\t0\tCtrl\x07Char\nend\n",
        ] {
            assert!(parse_dynamic_menu(bad).is_err(), "accepted {bad:?}");
        }
        let oversized = format!("v1\n1\t0\t0\t{}\nend\n", "x".repeat(TB_MAX_RESPONSE_BYTES));
        assert!(parse_dynamic_menu(&oversized).is_err());
    }

    #[test]
    fn still_image_pauses_mpv_transport_without_reporting_paused_status() {
        assert!(target_mpv_pause(false, true));
        assert!(target_mpv_pause(true, true));
        assert!(!target_mpv_pause(false, false));
        assert!(target_mpv_pause(true, false));

        // Still image logically playing (requested_pause=false, actual_pause=true) is NOT paused in UI.
        assert!(!is_playback_paused(true, false, true, true));
        // Still image explicitly paused by user/auto-pause IS paused.
        assert!(is_playback_paused(true, true, true, true));
        // Video with actual_pause=true IS paused / resuming.
        assert!(is_playback_paused(true, false, true, false));
        assert!(!is_playback_paused(true, false, false, false));
    }

    #[test]
    fn slideshow_clock_pauses_when_inactive_and_picker_avoids_repeats() {
        let mut clock = SlideshowClock::default();
        let base = Instant::now();
        let interval = Some(Duration::from_secs(300));
        assert!(!clock.record(true, base, interval));
        assert!(!clock.record(true, base + Duration::from_secs(180), interval));
        // Paused for 2 hours must NOT advance elapsed time or fire immediately on resume.
        assert!(!clock.record(false, base + Duration::from_secs(7200), interval));
        assert!(!clock.record(true, base + Duration::from_secs(7205), interval));
        // Another 120s of active playback completes the remaining 120s of 300s interval.
        assert!(clock.record(true, base + Duration::from_secs(7325), interval));

        let pool = [
            PathBuf::from(r"C:\w\a.mp4"),
            PathBuf::from(r"C:\w\b.mp4"),
            PathBuf::from(r"C:\w\c.mp4"),
        ];
        assert_eq!(
            pick_next_slideshow_wallpaper(&pool, Some(&pool[0]), false, |_| 0),
            Some(pool[1].clone())
        );
        assert_eq!(
            pick_next_slideshow_wallpaper(&pool, Some(&pool[2]), false, |_| 0),
            Some(pool[0].clone())
        );
        // Shuffle must never repeat the currently playing wallpaper for any random index.
        for cur in 0..pool.len() {
            for r in 0..5 {
                let picked =
                    pick_next_slideshow_wallpaper(&pool, Some(&pool[cur]), true, |_| r).unwrap();
                assert_ne!(picked, pool[cur]);
            }
        }
        assert_eq!(
            pick_next_slideshow_wallpaper(&pool[..1], Some(&pool[0]), false, |_| 0),
            None
        );
    }

    #[test]
    fn sound_button_label_formats_muted_and_percent_levels() {
        assert_eq!(sound_button_label(false, 100), "Sound: Off");
        assert_eq!(sound_button_label(true, 0), "Sound: Off");
        assert_eq!(sound_button_label(true, 50), "Sound: 50%");
        assert_eq!(sound_button_label(true, 100), "Sound: 100%");
    }

    #[test]
    fn recovery_runs_while_soft_paused_on_maximized_app_and_waits_when_locked() {
        let missing = PathBuf::from(r"C:\wallpaperlive-paused-recovery-test\clip.mp4");
        let mut app = fixture();
        app.reasons.locked = true;
        app.recovery = Some((Instant::now(), 2, missing.clone()));
        // While session is locked (hard dormant pause), recovery stays queued without erroring.
        assert!(app.tick().is_ok());
        assert!(app.recovery.is_some());

        // When unlocked with a maximized window open (soft pause), recovery executes immediately
        // instead of waiting for Show Desktop.
        app.reasons.locked = false;
        app.reasons.maximized = true;
        let err = app.tick().unwrap_err();
        assert!(err.contains("3 attempts"));
        assert!(app.recovery.is_none());
    }

    #[test]
    fn all_displays_default_auto_extends_active_wallpaper_to_new_monitor() {
        let rect1 = Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let rect2 = Rect {
            left: 1920,
            top: 0,
            right: 3840,
            bottom: 1080,
        };
        let wall = PathBuf::from(r"C:\wallpaperlive-extend-test\main.mp4");
        let mut app = fixture();
        assert_eq!(app.settings.monitor, "*");
        app.monitors = vec![
            Monitor {
                name: "DISP1".into(),
                rect: rect1,
                work_rect: rect1,
                primary: true,
            },
            Monitor {
                name: "DISP2".into(),
                rect: rect2,
                work_rect: rect2,
                primary: false,
            },
        ];
        // Stopped state must not auto-start anything on newly connected monitors.
        app.restore_displays_with_delay(Some(Duration::from_millis(500)))
            .unwrap();
        assert!(app.displays.is_empty());

        // Active wallpaper on DISP1 automatically extends to newly connected DISP2 under "*".
        let mut d1 = DisplayState::new("DISP1".into());
        d1.recovery = Some((Instant::now() + Duration::from_secs(1), 0, wall.clone()));
        d1.resume_position = 12.5;
        app.displays.push(d1);
        app.restore_displays_with_delay(Some(Duration::from_millis(500)))
            .unwrap();
        assert_eq!(app.displays.len(), 2);
        assert_eq!(app.displays[1].monitor, "DISP2");
        assert_eq!(app.displays[1].recovery.as_ref().unwrap().2, wall);
        assert_eq!(app.displays[1].resume_position, 12.5);

        // Pinned single display must NOT auto-extend to DISP3.
        app.settings.monitor = "DISP1".into();
        app.settings.monitor_pinned = true;
        app.monitors.push(Monitor {
            name: "DISP3".into(),
            rect: rect2,
            work_rect: rect2,
            primary: false,
        });
        app.restore_displays_with_delay(Some(Duration::from_millis(500)))
            .unwrap();
        assert_eq!(app.displays.len(), 2);
    }

    #[test]
    fn disconnected_display_skips_fast_poll_status_waiting_and_restart() {
        let rect1 = Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let wall1 = PathBuf::from(r"C:\wallpaperlive-disconnect-test\a.mp4");
        let wall2 = PathBuf::from(r"C:\wallpaperlive-disconnect-test\b.mp4");
        let mut app = fixture();
        app.monitors = vec![Monitor {
            name: "DISP1".into(),
            rect: rect1,
            work_rect: rect1,
            primary: true,
        }];
        let mut d1 = DisplayState::new("DISP1".into());
        d1.dormant = Some(Dormant {
            path: wall1.clone(),
            position: 2.0,
        });
        let mut d2 = DisplayState::new("DISP2".into());
        d2.recovery = Some((Instant::now() + Duration::from_secs(1), 0, wall2.clone()));
        app.displays = vec![d1, d2];
        app.settings.wallpapers = vec![("DISP1".into(), wall1), ("DISP2".into(), wall2)];

        // Disconnected DISP2 recovery must NOT lock timer into 500ms fast polling.
        assert!(!app.needs_fast_monitor());

        // Status must report connected displays only (0 waiting, not 1 waiting).
        app.update_status();
        let status = app.status_cache.borrow().0.clone();
        assert!(status.contains("0 waiting"), "unexpected status: {status}");

        // Restarting when only DISP2 exists (disconnected) must skip it instead of spawning on DISP1.
        app.displays.remove(0);
        assert!(app.restart_active_wallpapers().is_ok());
        assert!(app.displays[0].playback.is_none());
        assert!(app.displays[0].recovery.is_some());
    }

    #[test]
    fn removed_file_in_tracked_folder_does_not_reimport_until_explicitly_readded() {
        let root = std::env::temp_dir().join(format!(
            "wl-exclude-app-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let keep = root.join("keep.mp4");
        let drop_me = root.join("drop.mp4");
        fs::write(&keep, b"keep").unwrap();
        fs::write(&drop_me, b"drop").unwrap();
        let canon_keep = validate_media(&keep).unwrap();
        let canon_drop = validate_media(&drop_me).unwrap();

        let mut app = fixture();
        app.config = root.join("settings.ini");
        app.import_folder(&root).unwrap();
        assert_eq!(app.library.len(), 2);

        app.marked = vec![canon_drop.clone()];
        app.remove_selected().unwrap();
        assert_eq!(app.library, vec![canon_keep.clone()]);
        assert_eq!(app.excluded_files, vec![canon_drop.clone()]);

        // Re-syncing tracked folder must NOT bring the removed file back.
        app.last_folder_sync = None;
        app.sync_imported_folders();
        assert_eq!(app.library, vec![canon_keep.clone()]);

        // Persisted recent.txt round-trips the exclusion cleanly.
        let text = fs::read_to_string(root.join("recent.txt")).unwrap();
        let decoded = crate::library::decode(&text).unwrap();
        assert_eq!(decoded.files, vec![canon_keep.clone()]);
        assert_eq!(decoded.roots.len(), 1);
        assert_eq!(decoded.excluded, vec![canon_drop.clone()]);

        // Explicitly adding the file back clears its exclusion.
        app.add_media(canon_drop.clone()).unwrap();
        assert!(app.excluded_files.is_empty());
        assert!(app.library.contains(&canon_drop));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn open_file_names_and_image_extension_classification() {
        let single: Vec<u16> = "C:\\media\\one.mp4\0\0".encode_utf16().collect();
        assert_eq!(
            parse_open_file_names(&single),
            vec![PathBuf::from(r"C:\media\one.mp4")]
        );
        let multi: Vec<u16> = "C:\\media\0one.mp4\0two.png\0\0".encode_utf16().collect();
        assert_eq!(
            parse_open_file_names(&multi),
            vec![
                PathBuf::from(r"C:\media\one.mp4"),
                PathBuf::from(r"C:\media\two.png"),
            ]
        );
        assert!(parse_open_file_names(&[0, 0]).is_empty());

        for img in ["a.png", "b.JPG", "c.webp", "d.gif", "e.apng", "f.bmp"] {
            assert!(crate::core::image_extension(Path::new(img)), "{img}");
        }
        for vid in ["a.mp4", "b.MKV", "c.webm", "d.mov"] {
            assert!(!crate::core::image_extension(Path::new(vid)), "{vid}");
        }
    }

    #[test]
    fn library_delete_shortcut_requires_library_tab_non_edit_and_marked_items() {
        assert!(library_delete_shortcut_allowed(
            visuals::Tab::Library,
            false,
            true,
            VK_DELETE.0
        ));
        assert!(!library_delete_shortcut_allowed(
            visuals::Tab::Library,
            true,
            true,
            VK_DELETE.0
        ));
        assert!(!library_delete_shortcut_allowed(
            visuals::Tab::Library,
            false,
            false,
            VK_DELETE.0
        ));
        assert!(!library_delete_shortcut_allowed(
            visuals::Tab::Settings,
            false,
            true,
            VK_DELETE.0
        ));
        assert!(!library_delete_shortcut_allowed(
            visuals::Tab::Clock,
            false,
            true,
            VK_DELETE.0
        ));
        assert!(!library_delete_shortcut_allowed(
            visuals::Tab::Library,
            false,
            true,
            VK_SPACE.0
        ));
    }

    #[test]
    fn per_display_badges_collapse_for_all_displays_and_distinguish_mixed_monitors() {
        assert_eq!(format_display_badge(&[1], 1, 1), "Active");
        assert_eq!(format_display_badge(&[1, 2], 2, 1), "Active");
        assert_eq!(format_display_badge(&[1], 2, 2), "Display 1");
        assert_eq!(format_display_badge(&[2], 2, 2), "Display 2");
        assert_eq!(format_display_badge(&[2], 2, 1), "Display 2");
        assert_eq!(format_display_badge(&[1, 3], 3, 2), "D1, D3");
        assert_eq!(format_display_badge(&[1, 2, 4], 4, 2), "D1, D2 +1");

        let rect = Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let wall_a = PathBuf::from(r"C:\wallpaperlive-badge-test\a.mp4");
        let wall_b = PathBuf::from(r"C:\wallpaperlive-badge-test\b.mp4");
        let mut app = fixture();
        app.monitors = vec![
            Monitor {
                name: "DISP1".into(),
                rect,
                work_rect: rect,
                primary: true,
            },
            Monitor {
                name: "DISP2".into(),
                rect,
                work_rect: rect,
                primary: false,
            },
        ];
        let mut d1 = DisplayState::new("DISP1".into());
        d1.dormant = Some(Dormant {
            path: wall_a.clone(),
            position: 0.0,
        });
        let mut d2 = DisplayState::new("DISP2".into());
        d2.dormant = Some(Dormant {
            path: wall_a.clone(),
            position: 0.0,
        });
        app.displays = vec![d1, d2];
        assert_eq!(
            app.active_display_badges(),
            vec![(wall_a.clone(), "Active".to_owned())]
        );

        app.displays[1].dormant = Some(Dormant {
            path: wall_b.clone(),
            position: 0.0,
        });
        assert_eq!(
            app.active_display_badges(),
            vec![
                (wall_a.clone(), "Display 1".to_owned()),
                (wall_b.clone(), "Display 2".to_owned()),
            ]
        );
    }
}
