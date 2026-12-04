use std::path::{Path, PathBuf};

pub const FPS_OPTIONS: [u32; 4] = [24, 30, 45, 60];
pub const VOLUME_OPTIONS: [u8; 6] = [0, 15, 30, 50, 75, 100];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BatteryPause {
    Off,
    #[default]
    Always,
    SaverOnly,
}

impl BatteryPause {
    pub fn should_pause(self, on_battery: bool, battery_saver: bool) -> bool {
        match self {
            Self::Off => false,
            Self::Always => on_battery,
            Self::SaverOnly => on_battery && battery_saver,
        }
    }

    pub fn mode_label(self) -> &'static str {
        match self {
            Self::Off | Self::Always => "Always",
            Self::SaverOnly => "Saver only",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Slideshow {
    #[default]
    Off,
    Min5,
    Min15,
    Min30,
    Min60,
    Shuffle5,
    Shuffle15,
    Shuffle30,
    Shuffle60,
}

pub const SLIDESHOW_OPTIONS: [Slideshow; 9] = [
    Slideshow::Off,
    Slideshow::Min5,
    Slideshow::Min15,
    Slideshow::Min30,
    Slideshow::Min60,
    Slideshow::Shuffle5,
    Slideshow::Shuffle15,
    Slideshow::Shuffle30,
    Slideshow::Shuffle60,
];

impl Slideshow {
    pub fn key(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Min5 => "5m",
            Self::Min15 => "15m",
            Self::Min30 => "30m",
            Self::Min60 => "60m",
            Self::Shuffle5 => "shuffle-5m",
            Self::Shuffle15 => "shuffle-15m",
            Self::Shuffle30 => "shuffle-30m",
            Self::Shuffle60 => "shuffle-60m",
        }
    }

    pub fn from_key(value: &str) -> Option<Self> {
        match value {
            "off" => Some(Self::Off),
            "5m" => Some(Self::Min5),
            "15m" => Some(Self::Min15),
            "30m" => Some(Self::Min30),
            "60m" => Some(Self::Min60),
            "shuffle-5m" => Some(Self::Shuffle5),
            "shuffle-15m" => Some(Self::Shuffle15),
            "shuffle-30m" => Some(Self::Shuffle30),
            "shuffle-60m" => Some(Self::Shuffle60),
            _ => None,
        }
    }

    pub fn interval(self) -> Option<std::time::Duration> {
        let mins = match self {
            Self::Off => return None,
            Self::Min5 | Self::Shuffle5 => 5,
            Self::Min15 | Self::Shuffle15 => 15,
            Self::Min30 | Self::Shuffle30 => 30,
            Self::Min60 | Self::Shuffle60 => 60,
        };
        Some(std::time::Duration::from_secs(mins * 60))
    }

    pub fn is_shuffle(self) -> bool {
        match self {
            Self::Off | Self::Min5 | Self::Min15 | Self::Min30 | Self::Min60 => false,
            Self::Shuffle5 | Self::Shuffle15 | Self::Shuffle30 | Self::Shuffle60 => true,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Slideshow: Off",
            Self::Min5 => "Slideshow: Every 5 min",
            Self::Min15 => "Slideshow: Every 15 min",
            Self::Min30 => "Slideshow: Every 30 min",
            Self::Min60 => "Slideshow: Every 1 hour",
            Self::Shuffle5 => "Slideshow: 5m (Shuffle)",
            Self::Shuffle15 => "Slideshow: 15m (Shuffle)",
            Self::Shuffle30 => "Slideshow: 30m (Shuffle)",
            Self::Shuffle60 => "Slideshow: 1h (Shuffle)",
        }
    }

    pub fn option_label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Min5 => "Every 5 min (In order)",
            Self::Min15 => "Every 15 min (In order)",
            Self::Min30 => "Every 30 min (In order)",
            Self::Min60 => "Every 1 hour (In order)",
            Self::Shuffle5 => "Every 5 min (Shuffle)",
            Self::Shuffle15 => "Every 15 min (Shuffle)",
            Self::Shuffle30 => "Every 30 min (Shuffle)",
            Self::Shuffle60 => "Every 1 hour (Shuffle)",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Quality {
    Native,
    High,
    #[default]
    Optimize,
    Medium,
    Low,
}

pub const QUALITY_OPTIONS: [Quality; 5] = [
    Quality::Native,
    Quality::High,
    Quality::Optimize,
    Quality::Medium,
    Quality::Low,
];

impl Quality {
    pub fn key(self) -> &'static str {
        match self {
            Self::Native => "native",
            Self::High => "high",
            Self::Optimize => "optimize",
            Self::Medium => "medium",
            Self::Low => "low",
        }
    }

    pub fn from_key(value: &str) -> Option<Self> {
        match value {
            "native" => Some(Self::Native),
            "high" => Some(Self::High),
            "optimize" => Some(Self::Optimize),
            "medium" => Some(Self::Medium),
            "low" => Some(Self::Low),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Native => "Quality: Native",
            Self::High => "Quality: High",
            Self::Optimize => "Quality: Optimize",
            Self::Medium => "Quality: Medium",
            Self::Low => "Quality: Low",
        }
    }

    pub fn option_label(self) -> &'static str {
        match self {
            Self::Native => "Native (Original, sharpest)",
            Self::High => "High (Near-lossless)",
            Self::Optimize => "Optimize (Balanced, clean)",
            Self::Medium => "Medium (Lighter GPU)",
            Self::Low => "Low (Battery / 720p)",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum GpuPreference {
    #[default]
    Auto,
    PowerSaving,
    HighPerformance,
}

pub const GPU_OPTIONS: [GpuPreference; 3] = [
    GpuPreference::Auto,
    GpuPreference::PowerSaving,
    GpuPreference::HighPerformance,
];

impl GpuPreference {
    pub fn key(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::PowerSaving => "igpu",
            Self::HighPerformance => "dgpu",
        }
    }

    pub fn from_key(value: &str) -> Option<Self> {
        match value {
            "auto" => Some(Self::Auto),
            "igpu" => Some(Self::PowerSaving),
            "dgpu" => Some(Self::HighPerformance),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "GPU: Auto",
            Self::PowerSaving => "GPU: Power Saving (iGPU)",
            Self::HighPerformance => "GPU: High Performance (dGPU)",
        }
    }

    pub fn option_label(self) -> &'static str {
        match self {
            Self::Auto => "Auto (Dedicated GPU, else iGPU)",
            Self::PowerSaving => "Power Saving (Integrated GPU)",
            Self::HighPerformance => "High Performance (Dedicated GPU)",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Fit {
    #[default]
    Fill,
    Contain,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub path: Option<PathBuf>,
    pub monitor: String,
    pub monitor_pinned: bool,
    pub wallpapers: Vec<(String, PathBuf)>,
    pub fit: Fit,
    pub pause_battery: bool,
    pub battery_saver_only: bool,
    pub audio_enabled: bool,
    pub audio_volume: u8,
    pub pause_fullscreen: bool,
    pub fps: u32,
    pub quality: Quality,
    pub gpu_preference: GpuPreference,
    pub slideshow: Slideshow,
    pub acrylic_blur: bool,
    pub auto_update_check: bool,
    pub clock_enabled: bool,
    pub clock_locked: bool,
    pub clock_behind_icons: bool,
    pub clock_24h: bool,
    pub clock_size: u32,
    pub clock_opacity: u32,
    pub clock_color: u32,
    pub clock_pos: Option<(i32, i32)>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            path: None,
            monitor: "*".into(),
            monitor_pinned: false,
            wallpapers: Vec::new(),
            fit: Fit::Fill,
            pause_battery: true,
            battery_saver_only: false,
            audio_enabled: false,
            audio_volume: 100,
            pause_fullscreen: true,
            fps: 30,
            quality: Quality::Optimize,
            gpu_preference: GpuPreference::Auto,
            slideshow: Slideshow::Off,
            acrylic_blur: false,
            auto_update_check: true,
            clock_enabled: false,
            clock_locked: false,
            clock_behind_icons: true,
            clock_24h: true,
            clock_size: 100,
            clock_opacity: 100,
            clock_color: 0x00FF_FFFF,
            clock_pos: None,
        }
    }
}

impl Settings {
    pub fn battery_pause(&self) -> BatteryPause {
        if !self.pause_battery {
            BatteryPause::Off
        } else if self.battery_saver_only {
            BatteryPause::SaverOnly
        } else {
            BatteryPause::Always
        }
    }

    pub fn encode(&self) -> Result<String, String> {
        let path = self
            .path
            .as_ref()
            .map(|p| p.to_str().ok_or("File name is not valid Unicode"))
            .transpose()?
            .unwrap_or("");
        if [path, &self.monitor]
            .iter()
            .any(|s| s.chars().any(char::is_control))
        {
            return Err("Configuration contains control characters".into());
        }
        if !FPS_OPTIONS.contains(&self.fps) {
            return Err("Invalid frame-rate limit".into());
        }
        if self.audio_volume > 100 {
            return Err("Invalid audio volume".into());
        }
        if self.wallpapers.len() > 64 {
            return Err("Too many display wallpaper assignments".into());
        }
        use std::fmt::Write as _;
        let mut content = String::with_capacity(256 + self.wallpapers.len() * 96);
        let _ = writeln!(
            content,
            "version=4\nfit={}\nbattery={}\nmonitor={}\npath={}\naudio={}\nfullscreen={}\nfps={}",
            if self.fit == Fit::Fill {
                "fill"
            } else {
                "contain"
            },
            self.pause_battery,
            self.monitor,
            path,
            self.audio_enabled,
            self.pause_fullscreen,
            self.fps
        );
        let mut monitors = std::collections::HashSet::with_capacity(self.wallpapers.len());
        for (monitor, path) in &self.wallpapers {
            if monitor.is_empty()
                || monitor == "*"
                || monitor.chars().any(char::is_control)
                || !monitors.insert(monitor.to_lowercase())
            {
                return Err("Invalid or duplicate display wallpaper assignment".into());
            }
            validate_path_syntax(path)?;
            if !supported_extension(path) {
                return Err("Invalid display wallpaper format".into());
            }
            let _ = writeln!(content, "display={monitor}\nwallpaper={}", path.display());
        }
        if self.acrylic_blur {
            content.push_str("acrylic=true\n");
        }
        if self.monitor_pinned {
            content.push_str("monitor_pinned=true\n");
        }
        if self.quality != Quality::Optimize {
            let _ = writeln!(content, "quality={}", self.quality.key());
        }
        if self.gpu_preference != GpuPreference::Auto {
            let _ = writeln!(content, "gpu={}", self.gpu_preference.key());
        }
        if self.audio_volume != 100 {
            let _ = writeln!(content, "volume={}", self.audio_volume);
        }
        if self.battery_saver_only {
            content.push_str("battery_saver=true\n");
        }
        if self.slideshow != Slideshow::Off {
            let _ = writeln!(content, "slideshow={}", self.slideshow.key());
        }
        if !self.auto_update_check {
            content.push_str("updates=false\n");
        }
        if self.clock_enabled {
            content.push_str("clock=true\n");
        }
        if self.clock_locked {
            content.push_str("clock_lock=true\n");
        }
        if !self.clock_behind_icons {
            content.push_str("clock_icons=false\n");
        }
        if !self.clock_24h {
            content.push_str("clock_24h=false\n");
        }
        if self.clock_size != 100 {
            let _ = writeln!(content, "clock_size={}", self.clock_size.clamp(50, 200));
        }
        if self.clock_opacity != 100 {
            let _ = writeln!(
                content,
                "clock_opacity={}",
                self.clock_opacity.clamp(20, 100)
            );
        }
        if (self.clock_color & 0x00FF_FFFF) != 0x00FF_FFFF {
            let _ = writeln!(
                content,
                "clock_color={:06X}",
                self.clock_color & 0x00FF_FFFF
            );
        }
        if let Some((cx, cy)) = self.clock_pos {
            let _ = writeln!(content, "clock_pos={cx},{cy}");
        }
        Ok(content)
    }
    pub fn decode(text: &str) -> Result<Self, String> {
        if text.len() > 4 * 1024 * 1024 {
            return Err("Configuration is too large".into());
        }
        let mut lines: Vec<_> = text.lines().collect();
        let mut acrylic = None;
        let mut monitor_pinned = None;
        let mut quality = None;
        let mut gpu_preference = None;
        let mut audio_volume = None;
        let mut battery_saver_only = None;
        let mut slideshow = None;
        let mut auto_update_check = None;
        let mut clock_enabled = None;
        let mut clock_locked = None;
        let mut clock_behind_icons = None;
        let mut clock_24h = None;
        let mut clock_size = None;
        let mut clock_opacity = None;
        let mut clock_color = None;
        let mut clock_pos = None;
        let parse_bool = |v: &str, err: &str| match v {
            "true" => Ok(true),
            "false" => Ok(false),
            _ => Err(err.to_string()),
        };
        if lines.first() == Some(&"version=4") {
            while let Some(last) = lines.last().copied() {
                if let Some(v) = last.strip_prefix("acrylic=")
                    && acrylic.is_none()
                {
                    lines.pop();
                    acrylic = Some(parse_bool(v, "Invalid acrylic blur setting")?);
                } else if let Some(v) = last.strip_prefix("monitor_pinned=")
                    && monitor_pinned.is_none()
                {
                    lines.pop();
                    monitor_pinned = Some(parse_bool(v, "Invalid display pin setting")?);
                } else if let Some(v) = last.strip_prefix("quality=")
                    && quality.is_none()
                {
                    lines.pop();
                    quality = Some(Quality::from_key(v).ok_or("Invalid quality preset setting")?);
                } else if let Some(v) = last.strip_prefix("gpu=")
                    && gpu_preference.is_none()
                {
                    lines.pop();
                    gpu_preference =
                        Some(GpuPreference::from_key(v).ok_or("Invalid GPU preference setting")?);
                } else if let Some(v) = last.strip_prefix("volume=")
                    && audio_volume.is_none()
                {
                    lines.pop();
                    let vol = v
                        .parse::<u8>()
                        .ok()
                        .filter(|vol| *vol <= 100)
                        .ok_or("Invalid audio volume setting")?;
                    audio_volume = Some(vol);
                } else if let Some(v) = last.strip_prefix("battery_saver=")
                    && battery_saver_only.is_none()
                {
                    lines.pop();
                    battery_saver_only = Some(parse_bool(v, "Invalid battery saver setting")?);
                } else if let Some(v) = last.strip_prefix("slideshow=")
                    && slideshow.is_none()
                {
                    lines.pop();
                    slideshow = Some(Slideshow::from_key(v).ok_or("Invalid slideshow setting")?);
                } else if let Some(v) = last.strip_prefix("updates=")
                    && auto_update_check.is_none()
                {
                    lines.pop();
                    auto_update_check = Some(parse_bool(v, "Invalid update check setting")?);
                } else if let Some(v) = last.strip_prefix("clock=")
                    && clock_enabled.is_none()
                {
                    lines.pop();
                    clock_enabled = Some(parse_bool(v, "Invalid clock toggle setting")?);
                } else if let Some(v) = last.strip_prefix("clock_lock=")
                    && clock_locked.is_none()
                {
                    lines.pop();
                    clock_locked = Some(parse_bool(v, "Invalid clock lock setting")?);
                } else if let Some(v) = last.strip_prefix("clock_icons=")
                    && clock_behind_icons.is_none()
                {
                    lines.pop();
                    clock_behind_icons = Some(parse_bool(v, "Invalid clock layering setting")?);
                } else if let Some(v) = last.strip_prefix("clock_24h=")
                    && clock_24h.is_none()
                {
                    lines.pop();
                    clock_24h = Some(parse_bool(v, "Invalid clock format setting")?);
                } else if let Some(v) = last.strip_prefix("clock_size=")
                    && clock_size.is_none()
                {
                    lines.pop();
                    let sz = v
                        .parse::<u32>()
                        .ok()
                        .filter(|s| (50..=200).contains(s))
                        .ok_or("Invalid clock size setting")?;
                    clock_size = Some(sz);
                } else if let Some(v) = last.strip_prefix("clock_opacity=")
                    && clock_opacity.is_none()
                {
                    lines.pop();
                    let op = v
                        .parse::<u32>()
                        .ok()
                        .filter(|o| (20..=100).contains(o))
                        .ok_or("Invalid clock opacity setting")?;
                    clock_opacity = Some(op);
                } else if let Some(v) = last.strip_prefix("clock_color=")
                    && clock_color.is_none()
                {
                    lines.pop();
                    let hex = v.strip_prefix('#').unwrap_or(v);
                    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return Err("Invalid clock colour setting".into());
                    }
                    clock_color = Some(
                        u32::from_str_radix(hex, 16).map_err(|_| "Invalid clock colour setting")?,
                    );
                } else if let Some(v) = last.strip_prefix("clock_pos=")
                    && clock_pos.is_none()
                {
                    lines.pop();
                    let (xs, ys) = v.split_once(',').ok_or("Invalid clock position setting")?;
                    let x = xs
                        .parse::<i32>()
                        .map_err(|_| "Invalid clock position setting")?;
                    let y = ys
                        .parse::<i32>()
                        .map_err(|_| "Invalid clock position setting")?;
                    clock_pos = Some(Some((x, y)));
                } else {
                    break;
                }
            }
        }
        let legacy = lines.len() == 5 && lines[0] == "version=1";
        let previous = lines.len() == 7 && lines[0] == "version=2";
        let current = lines.len() == 8 && lines[0] == "version=3";
        let multiple = lines.len() >= 8
            && lines[0] == "version=4"
            && (lines.len() - 8).is_multiple_of(2)
            && lines.len() <= 136;
        if !legacy && !previous && !current && !multiple {
            return Err("Invalid configuration version or contents".into());
        }
        let fps = if current || multiple {
            lines[7]
                .strip_prefix("fps=")
                .and_then(|s| s.parse::<u32>().ok())
                .filter(|f| FPS_OPTIONS.contains(f))
                .ok_or("Invalid frame-rate limit")?
        } else {
            30
        };
        let audio_enabled = if legacy {
            false
        } else {
            match lines[5] {
                "audio=true" => true,
                "audio=false" => false,
                _ => return Err("Invalid audio setting".into()),
            }
        };
        let pause_fullscreen = if legacy {
            true
        } else {
            match lines[6] {
                "fullscreen=true" => true,
                "fullscreen=false" => false,
                _ => return Err("Invalid fullscreen pause setting".into()),
            }
        };
        let fit = match lines[1] {
            "fit=fill" => Fit::Fill,
            "fit=contain" => Fit::Contain,
            _ => return Err("Invalid display fit mode".into()),
        };
        let (pause_battery, battery_saver_from_line) = match lines[2] {
            "battery=true" => (true, false),
            "battery=false" => (false, false),
            "battery=saver" => (true, true),
            _ => return Err("Invalid battery pause setting".into()),
        };
        let monitor = lines[3]
            .strip_prefix("monitor=")
            .ok_or("Invalid monitor setting")?
            .to_owned();
        let path = lines[4].strip_prefix("path=").ok_or("Invalid file path")?;
        if monitor.chars().any(char::is_control) {
            return Err("Invalid monitor setting".into());
        }
        if !path.is_empty() {
            validate_path_syntax(Path::new(path))?;
        }
        let mut wallpapers = Vec::new();
        if multiple {
            for pair in lines[8..].as_chunks::<2>().0 {
                let display = pair[0]
                    .strip_prefix("display=")
                    .ok_or("Invalid display assignment")?;
                let media = pair[1]
                    .strip_prefix("wallpaper=")
                    .ok_or("Invalid display wallpaper")?;
                if display.is_empty()
                    || display == "*"
                    || display.chars().any(char::is_control)
                    || wallpapers.iter().any(|(name, _): &(String, PathBuf)| {
                        name.to_lowercase() == display.to_lowercase()
                    })
                {
                    return Err("Invalid or duplicate display wallpaper assignment".into());
                }
                let media = PathBuf::from(media);
                validate_path_syntax(&media)?;
                if !supported_extension(&media) {
                    return Err("Invalid display wallpaper format".into());
                }
                wallpapers.push((display.to_owned(), media));
            }
        }
        Ok(Self {
            path: if path.is_empty() {
                None
            } else {
                Some(PathBuf::from(path))
            },
            monitor,
            monitor_pinned: monitor_pinned.unwrap_or(false),
            wallpapers,
            fit,
            pause_battery,
            battery_saver_only: battery_saver_only.unwrap_or(battery_saver_from_line),
            audio_enabled,
            audio_volume: audio_volume.unwrap_or(100),
            pause_fullscreen,
            fps,
            quality: quality.unwrap_or(Quality::Optimize),
            gpu_preference: gpu_preference.unwrap_or(GpuPreference::Auto),
            slideshow: slideshow.unwrap_or(Slideshow::Off),
            acrylic_blur: acrylic.unwrap_or(false),
            auto_update_check: auto_update_check.unwrap_or(true),
            clock_enabled: clock_enabled.unwrap_or(false),
            clock_locked: clock_locked.unwrap_or(false),
            clock_behind_icons: clock_behind_icons.unwrap_or(true),
            clock_24h: clock_24h.unwrap_or(true),
            clock_size: clock_size.unwrap_or(100),
            clock_opacity: clock_opacity.unwrap_or(100),
            clock_color: clock_color.unwrap_or(0x00FF_FFFF),
            clock_pos: clock_pos.unwrap_or(None),
        })
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PauseReasons {
    pub manual: bool,
    pub locked: bool,
    pub remote: bool,
    pub disconnected: bool,
    pub display_off: bool,
    pub suspended: bool,
    pub battery: bool,
    pub battery_saver: bool,
    pub fullscreen: bool,
    pub maximized: bool,
    pub occluded: bool,
}
impl PauseReasons {
    #[cfg(test)]
    pub fn foreground(&mut self, eligible: bool, maximized: bool, area: Rect, display: Rect) {
        self.fullscreen = eligible && area.covers(display);
        self.maximized = eligible && maximized && area.intersects(display);
    }
    pub fn session_event(&mut self, event: u32) {
        match event {
            1 => {
                self.disconnected = false;
                self.remote = false;
            }
            2 => self.disconnected = true,
            3 => {
                self.remote = true;
                self.disconnected = false;
            }
            4 => self.disconnected = true,
            6 => self.disconnected = true,
            7 => self.locked = true,
            8 => self.locked = false,
            _ => {}
        }
    }
    pub fn reason(&self) -> Option<&'static str> {
        if self.locked {
            Some("Paused: session inactive")
        } else if self.remote || self.disconnected {
            Some("Paused: remote or disconnected session")
        } else if self.suspended {
            Some("Paused: system suspended")
        } else if self.display_off {
            Some("Paused: display off")
        } else if self.manual {
            Some("Paused manually")
        } else if self.battery_saver {
            Some("Paused: battery saver")
        } else if self.battery {
            Some("Paused: on battery")
        } else if self.maximized {
            Some("Paused: maximized application")
        } else if self.fullscreen {
            Some("Paused: fullscreen application")
        } else if self.occluded {
            Some("Paused: covered by applications")
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}
impl Rect {
    pub fn intersects(self, other: Self) -> bool {
        self.right > self.left
            && self.bottom > self.top
            && other.right > other.left
            && other.bottom > other.top
            && self.left < other.right
            && other.left < self.right
            && self.top < other.bottom
            && other.top < self.bottom
    }
    pub fn covers(self, other: Self) -> bool {
        self.right > self.left
            && self.bottom > self.top
            && other.right > other.left
            && other.bottom > other.top
            && self.left <= other.left
            && self.top <= other.top
            && self.right >= other.right
            && self.bottom >= other.bottom
    }
}

#[inline]
fn rect_covers_percent(rect: Rect, target: Rect, threshold_percent: u32) -> bool {
    let target_w = target.right - target.left;
    let target_h = target.bottom - target.top;
    if target_w <= 0 || target_h <= 0 {
        return false;
    }
    let pct = threshold_percent.min(100);
    if pct == 0 {
        return true;
    }
    let left = rect.left.max(target.left);
    let top = rect.top.max(target.top);
    let right = rect.right.min(target.right);
    let bottom = rect.bottom.min(target.bottom);
    if right <= left || bottom <= top {
        return false;
    }
    let covered = u128::from((right - left) as u32) * u128::from((bottom - top) as u32);
    let total = u128::from(target_w as u32) * u128::from(target_h as u32);
    covered * 100 >= total * u128::from(pct)
}

pub fn rect_union_covers(rects: &[Rect], target: Rect, threshold_percent: u32) -> bool {
    if target.right <= target.left || target.bottom <= target.top {
        return false;
    }
    let pct = threshold_percent.min(100);
    if pct == 0 {
        return true;
    }
    if rects.is_empty() {
        return false;
    }
    if let [single] = rects {
        return rect_covers_percent(*single, target, pct);
    }
    let mut clipped = Vec::with_capacity(rects.len());
    for &r in rects {
        let left = r.left.max(target.left);
        let top = r.top.max(target.top);
        let right = r.right.min(target.right);
        let bottom = r.bottom.min(target.bottom);
        if right > left && bottom > top {
            clipped.push(Rect {
                left,
                top,
                right,
                bottom,
            });
        }
    }
    if clipped.is_empty() {
        return false;
    }
    if let [single] = clipped.as_slice() {
        return rect_covers_percent(*single, target, pct);
    }
    let mut xs = Vec::with_capacity(clipped.len() * 2);
    for r in &clipped {
        xs.push(r.left);
        xs.push(r.right);
    }
    xs.sort_unstable();
    xs.dedup();
    let mut intervals: Vec<(i32, i32)> = Vec::with_capacity(clipped.len());
    let mut covered: u128 = 0;
    for pair in xs.windows(2) {
        let x0 = pair[0];
        let x1 = pair[1];
        let dx = u128::from((x1 - x0) as u32);
        intervals.clear();
        for r in &clipped {
            if r.left <= x0 && r.right >= x1 {
                intervals.push((r.top, r.bottom));
            }
        }
        if intervals.is_empty() {
            continue;
        }
        intervals.sort_unstable();
        let mut cur_start = intervals[0].0;
        let mut cur_end = intervals[0].1;
        let mut y_sum: u128 = 0;
        for &(top, bottom) in &intervals[1..] {
            if top <= cur_end {
                cur_end = cur_end.max(bottom);
            } else {
                y_sum += u128::from((cur_end - cur_start) as u32);
                cur_start = top;
                cur_end = bottom;
            }
        }
        y_sum += u128::from((cur_end - cur_start) as u32);
        covered += dx * y_sum;
    }
    let total = u128::from((target.right - target.left) as u32)
        * u128::from((target.bottom - target.top) as u32);
    covered * 100 >= total * u128::from(pct)
}

pub fn evaluate_display_windows(
    windows: &[(Rect, bool)],
    display: Rect,
    work_area: Rect,
) -> (bool, bool, bool) {
    if display.right <= display.left || display.bottom <= display.top || windows.is_empty() {
        return (false, false, false);
    }
    let area = if work_area.right > work_area.left && work_area.bottom > work_area.top {
        work_area
    } else {
        display
    };
    let mut fullscreen = false;
    let mut maximized = false;
    let mut single_occluded = false;
    let mut intersecting = 0usize;
    for &(rect, zoomed) in windows {
        if !fullscreen && rect.covers(display) {
            fullscreen = true;
        }
        if !maximized && zoomed && rect_covers_percent(rect, area, 80) {
            maximized = true;
        }
        if rect.intersects(area) {
            intersecting += 1;
            if !single_occluded && rect_covers_percent(rect, area, 98) {
                single_occluded = true;
            }
        }
    }
    let occluded = if single_occluded {
        true
    } else if intersecting <= 1 {
        false
    } else {
        let mut rects = Vec::with_capacity(intersecting);
        for &(r, _) in windows {
            if r.intersects(area) {
                rects.push(r);
            }
        }
        rect_union_covers(&rects, area, 98)
    };
    (fullscreen, maximized, occluded)
}

pub fn validate_path_syntax(path: &Path) -> Result<(), String> {
    let s = path.to_str().ok_or("File name is not valid Unicode")?;
    let b = s.as_bytes();
    if b.len() < 3
        || !b[0].is_ascii_alphabetic()
        || b[1] != b':'
        || !matches!(b[2], b'\\' | b'/')
        || s[2..].contains(':')
        || s.chars().any(char::is_control)
    {
        return Err(
            "Choose a file on a local drive, not a URL, network share, or device path".into(),
        );
    }
    Ok(())
}
#[inline]
fn matches_ext(path: &Path, list: &[&str]) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|ext| list.iter().any(|cand| ext.eq_ignore_ascii_case(cand)))
}
pub fn live_extension(path: &Path) -> bool {
    const LIVE: [&str; 10] = [
        "mp4", "gif", "mkv", "webm", "mov", "avi", "mpg", "mpeg", "m4v", "apng",
    ];
    matches_ext(path, &LIVE)
}
pub fn image_extension(path: &Path) -> bool {
    const IMAGE: [&str; 7] = ["gif", "apng", "png", "jpg", "jpeg", "bmp", "webp"];
    matches_ext(path, &IMAGE)
}
pub fn supported_extension(path: &Path) -> bool {
    live_extension(path) || image_extension(path)
}
pub fn is_local_drive(path: &Path) -> bool {
    let Some(text) = path.to_str() else {
        return false;
    };
    let bytes = text.as_bytes();
    if bytes.len() < 3
        || !bytes[0].is_ascii_alphabetic()
        || bytes[1] != b':'
        || !matches!(bytes[2], b'\\' | b'/')
    {
        return false;
    }
    let root: [u16; 4] = [u16::from(bytes[0]), u16::from(b':'), u16::from(b'\\'), 0];
    // SAFETY: NUL-terminated static-length drive root query; does not mutate drive state.
    let drive_type = unsafe {
        windows::Win32::Storage::FileSystem::GetDriveTypeW(windows::core::PCWSTR(root.as_ptr()))
    };
    // DRIVE_REMOVABLE (2), DRIVE_FIXED (3), DRIVE_CDROM (5); explicitly blocks DRIVE_REMOTE (4).
    matches!(drive_type, 2 | 3 | 5)
}

pub fn is_fixed_or_removable_drive(path: &Path) -> bool {
    let Some(text) = path.to_str() else {
        return false;
    };
    let bytes = text.as_bytes();
    if bytes.len() < 3
        || !bytes[0].is_ascii_alphabetic()
        || bytes[1] != b':'
        || !matches!(bytes[2], b'\\' | b'/')
    {
        return false;
    }
    let root: [u16; 4] = [u16::from(bytes[0]), u16::from(b':'), u16::from(b'\\'), 0];
    // SAFETY: NUL-terminated static-length drive root query; does not mutate drive state.
    let drive_type = unsafe {
        windows::Win32::Storage::FileSystem::GetDriveTypeW(windows::core::PCWSTR(root.as_ptr()))
    };
    // DRIVE_REMOVABLE (2) or DRIVE_FIXED (3) only; blocks DRIVE_REMOTE (4).
    matches!(drive_type, 2 | 3)
}

pub fn is_reparse_point(path: &Path) -> std::io::Result<bool> {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
    let meta = std::fs::symlink_metadata(path)?;
    Ok(meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0)
}

pub fn has_reparse_ancestor(path: &Path) -> Result<bool, String> {
    let mut current = Some(path);
    while let Some(p) = current {
        // Stop at drive root (e.g. C:\).
        if p.parent().is_none() {
            break;
        }
        match is_reparse_point(p) {
            Ok(true) => return Ok(true),
            Ok(false) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("Could not inspect path attributes: {e}")),
        }
        current = p.parent();
    }
    Ok(false)
}

pub fn validate_media(path: &Path) -> Result<PathBuf, String> {
    validate_path_syntax(path)?;
    if !supported_extension(path) {
        return Err("Unsupported file format".into());
    }
    if !is_local_drive(path) {
        return Err(
            "Choose a file on a local drive, not a network share or mapped remote drive".into(),
        );
    }
    let canonical = path
        .canonicalize()
        .map_err(|e| format!("Could not read the file: {e}"))?;
    let s = canonical.to_str().ok_or("File name is not valid Unicode")?;
    let clean = PathBuf::from(s.strip_prefix(r"\\?\").unwrap_or(s));
    validate_path_syntax(&clean)?;
    if !is_local_drive(&clean) {
        return Err(
            "Choose a file on a local drive, not a network share or mapped remote drive".into(),
        );
    }
    if !clean.is_file() {
        return Err("Choose a media file, not a folder".into());
    }
    Ok(clean)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conservative_defaults() {
        let s = Settings::default();
        assert!(s.path.is_none());
        assert_eq!(s.monitor, "*");
        assert!(!s.monitor_pinned);
        assert!(s.pause_battery);
        assert_eq!(s.fit, Fit::Fill);
    }

    #[test]
    fn settings_roundtrip_unicode() {
        let s = Settings {
            path: Some(PathBuf::from(r"C:\media\pemandangan senja é.mp4")),
            monitor: r"\\.\DISPLAY1".into(),
            monitor_pinned: true,
            wallpapers: Vec::new(),
            fit: Fit::Contain,
            pause_battery: false,
            battery_saver_only: true,
            audio_enabled: true,
            audio_volume: 65,
            pause_fullscreen: false,
            fps: 45,
            quality: Quality::High,
            gpu_preference: GpuPreference::HighPerformance,
            slideshow: Slideshow::Shuffle15,
            acrylic_blur: true,
            auto_update_check: false,
            clock_enabled: true,
            clock_locked: true,
            clock_behind_icons: false,
            clock_24h: false,
            clock_size: 135,
            clock_opacity: 85,
            clock_color: 0xD9541E,
            clock_pos: Some((320, 140)),
        };
        assert_eq!(Settings::decode(&s.encode().unwrap()).unwrap(), s);
        assert!(
            Settings::decode(&s.encode().unwrap().replace("acrylic=true", "acrylic=maybe"))
                .is_err()
        );
        assert!(
            Settings::decode(
                &s.encode()
                    .unwrap()
                    .replace("updates=false", "updates=always")
            )
            .is_err()
        );
        let empty = Settings::default();
        assert!(!empty.acrylic_blur);
        assert!(empty.auto_update_check);
        assert_eq!(Settings::decode(&empty.encode().unwrap()).unwrap(), empty);
    }

    #[test]
    fn multi_display_settings_and_pause_stay_independent() {
        let mut settings = Settings {
            monitor: "*".into(),
            wallpapers: vec![
                (r"\\.\DISPLAY1".into(), PathBuf::from(r"C:\media\senja.mp4")),
                (r"\\.\DISPLAY2".into(), PathBuf::from(r"C:\media\hujan.gif")),
            ],
            ..Default::default()
        };
        let encoded = settings.encode().unwrap();
        assert_eq!(Settings::decode(&encoded).unwrap(), settings);
        assert!(Settings::decode(&(encoded.clone() + "display=bad\n")).is_err());
        assert!(Settings::decode(&encoded.replace(r"\\.\DISPLAY2", r"\\.\DISPLAY1")).is_err());
        assert!(Settings::decode(&encoded.replace("hujan.gif", "hujan.exe")).is_err());
        settings.wallpapers[0].0.push('\n');
        assert!(settings.encode().is_err());
        let old = "version=3\nfit=fill\nbattery=true\nmonitor=\\\\.\\DISPLAY2\npath=C:\\media\\senja.mp4\naudio=false\nfullscreen=true\nfps=30\n";
        let migrated = Settings::decode(old).unwrap();
        assert_eq!(migrated.monitor, r"\\.\DISPLAY2");
        assert_eq!(migrated.path, Some(PathBuf::from(r"C:\media\senja.mp4")));
        assert!(migrated.wallpapers.is_empty());
        let first = Rect {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1080,
        };
        let second = Rect {
            left: 0,
            top: 0,
            right: 2712,
            bottom: 1220,
        };
        let mut left = PauseReasons::default();
        let mut right = PauseReasons::default();
        left.foreground(true, true, first, first);
        right.foreground(true, true, first, second);
        assert!(left.reason().is_some() && right.reason().is_none());
        right.manual = true;
        right.foreground(false, false, first, second);
        assert_eq!(right.reason(), Some("Paused manually"));
    }

    #[test]
    fn invalid_settings_are_rejected() {
        for text in [
            "",
            "version=2\n",
            "version=1\nfit=fill\nbattery=true\nmonitor=\npath=\nfit=fill\n",
            "version=1\nfit=bad\nbattery=true\nmonitor=\npath=\n",
            "version=1\nfit=fill\nbattery=maybe\nmonitor=\npath=\n",
        ] {
            assert!(Settings::decode(text).is_err(), "accepted {text:?}");
        }
    }

    #[test]
    fn legacy_settings_keep_audio_disabled_and_fullscreen_pause_enabled() {
        let text = "version=1\nfit=contain\nbattery=false\nmonitor=\\\\.\\DISPLAY1\npath=C:\\media\\wallpaper.mp4\n";
        let settings = Settings::decode(text).unwrap();
        assert!(!settings.audio_enabled);
        assert!(settings.pause_fullscreen);
        assert_eq!(settings.fit, Fit::Contain);
        let mut changed = settings;
        changed.audio_enabled = true;
        changed.pause_fullscreen = false;
        assert_eq!(
            Settings::decode(&changed.encode().unwrap()).unwrap(),
            changed
        );
        assert!(
            Settings::decode(
                &changed
                    .encode()
                    .unwrap()
                    .replace("audio=true", "audio=maybe")
            )
            .is_err()
        );
    }

    #[test]
    fn frame_rate_preferences_migrate_and_validate() {
        for fps in FPS_OPTIONS {
            let settings = Settings {
                fps,
                ..Settings::default()
            };
            assert_eq!(
                Settings::decode(&settings.encode().unwrap()).unwrap().fps,
                fps
            );
        }
        let old =
            "version=2\nfit=fill\nbattery=true\nmonitor=\npath=\naudio=true\nfullscreen=true\n";
        assert_eq!(Settings::decode(old).unwrap().fps, 30);
        let settings = Settings {
            fps: 120,
            ..Settings::default()
        };
        assert!(settings.encode().is_err());
        assert!(
            Settings::decode(
                &Settings::default()
                    .encode()
                    .unwrap()
                    .replace("fps=30", "fps=120")
            )
            .is_err()
        );
        let display = Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let maximized = Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        assert!(!maximized.covers(display));
        assert!(maximized.intersects(display));
        assert!(!maximized.intersects(Rect {
            left: 1920,
            top: 0,
            right: 3840,
            bottom: 1080
        }));
        assert!(!Rect::default().intersects(display));
        let mut reasons = PauseReasons {
            maximized: true,
            ..Default::default()
        };
        assert_eq!(reasons.reason(), Some("Paused: maximized application"));
        reasons.manual = true;
        reasons.maximized = false;
        assert_eq!(reasons.reason(), Some("Paused manually"));
    }

    #[test]
    fn local_paths_only() {
        for p in [
            "https://example.org/a.mp4",
            r"\\server\share\a.mp4",
            r"\\?\C:\a.mp4",
            r"\\.\pipe\a.mp4",
            r"C:\media\a.mp4:evil",
            "C:\\a.mp4\n",
        ] {
            assert!(validate_path_syntax(Path::new(p)).is_err(), "accepted {p}");
        }
        assert!(validate_path_syntax(Path::new(r"C:\media\file with spaces.mp4")).is_ok());
    }

    #[test]
    fn finite_extensions() {
        for extension in [
            "mp4", "GIF", "mkv", "webm", "mov", "avi", "mpg", "mpeg", "m4v", "apng", "png", "jpg",
            "jpeg", "bmp", "webp",
        ] {
            assert!(
                supported_extension(Path::new(&format!("wallpaper.{extension}"))),
                "{extension}"
            );
        }
        for extension in ["exe", "html", "m3u", "m3u8", "mp3", "bat", "lnk"] {
            assert!(!supported_extension(Path::new(&format!(
                "wallpaper.{extension}"
            ))));
        }
    }

    #[test]
    fn live_extensions_exclude_static_images() {
        for extension in [
            "mp4", "MP4", "GIF", "mkv", "webm", "mov", "avi", "mpg", "mpeg", "m4v", "apng",
        ] {
            assert!(
                live_extension(Path::new(&format!("wallpaper.{extension}"))),
                "{extension}"
            );
        }
        for extension in [
            "jpg", "JPG", "jpeg", "JPEG", "png", "PNG", "bmp", "BMP", "webp", "WEBP", "exe",
        ] {
            assert!(
                !live_extension(Path::new(&format!("preview.{extension}"))),
                "{extension}"
            );
        }
    }

    #[test]
    fn fullscreen_negative_monitor_origin() {
        let monitor = Rect {
            left: -1920,
            top: -200,
            right: 0,
            bottom: 880,
        };
        assert!(monitor.covers(monitor));
        assert!(
            !Rect {
                right: -1,
                ..monitor
            }
            .covers(monitor)
        );
        assert!(!Rect::default().covers(monitor));
        assert!(!monitor.covers(Rect::default()));
    }

    #[test]
    fn manual_pause_survives_automatic_resume() {
        let mut p = PauseReasons {
            manual: true,
            fullscreen: true,
            ..Default::default()
        };
        assert!(p.reason().is_some());
        p.fullscreen = false;
        assert_eq!(p.reason(), Some("Paused manually"));
        p.manual = false;
        assert!(p.reason().is_none());
        p.battery = true;
        assert_eq!(p.reason(), Some("Paused: on battery"));
        p.locked = true;
        assert_eq!(p.reason(), Some("Paused: session inactive"));
    }

    #[test]
    fn session_unlock_does_not_clear_remote_pause() {
        let mut reasons = PauseReasons::default();
        reasons.session_event(3);
        reasons.session_event(8);
        assert!(reasons.reason().is_some());
        reasons.session_event(1);
        assert!(reasons.reason().is_none());
        reasons.session_event(7);
        reasons.session_event(10);
        assert!(reasons.reason().is_some());
        reasons.session_event(8);
        assert!(reasons.reason().is_none());
    }

    #[test]
    fn absent_media_rejected() {
        assert!(
            validate_media(Path::new(r"C:\definitely-missing-wallpaper-3f491927.mp4")).is_err()
        );
        assert!(!is_local_drive(Path::new(r"\\server\share\clip.mp4")));
        assert!(!is_local_drive(Path::new("relative.mp4")));
        assert!(is_local_drive(Path::new(r"C:\Windows\System32")));
        assert!(validate_media(Path::new(r"\\127.0.0.1\c$\clip.mp4")).is_err());
    }

    #[test]
    fn quality_preferences_encode_decode_and_reject_invalid() {
        assert_eq!(Settings::default().quality, Quality::Optimize);
        for quality in QUALITY_OPTIONS {
            let settings = Settings {
                quality,
                ..Settings::default()
            };
            let decoded = Settings::decode(&settings.encode().unwrap()).unwrap();
            assert_eq!(decoded.quality, quality);
        }
        let invalid = format!("{}quality=ultra\n", Settings::default().encode().unwrap());
        assert!(Settings::decode(&invalid).is_err());
    }

    #[test]
    fn gpu_preferences_encode_decode_and_reject_invalid() {
        assert_eq!(Settings::default().gpu_preference, GpuPreference::Auto);
        for gpu_preference in GPU_OPTIONS {
            let settings = Settings {
                gpu_preference,
                ..Settings::default()
            };
            let decoded = Settings::decode(&settings.encode().unwrap()).unwrap();
            assert_eq!(decoded.gpu_preference, gpu_preference);
        }
        let invalid = format!("{}gpu=tpu\n", Settings::default().encode().unwrap());
        assert!(Settings::decode(&invalid).is_err());
    }

    #[test]
    fn occlusion_checks_union_coverage_and_isolates_adjacent_monitors() {
        let mon1 = Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let work1 = Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        let mon2 = Rect {
            left: 1920,
            top: 0,
            right: 3840,
            bottom: 1080,
        };
        let work2 = Rect {
            left: 1920,
            top: 0,
            right: 3840,
            bottom: 1040,
        };

        // Split-screen two windows covering 100% of work1.
        let left_half = Rect {
            left: 0,
            top: 0,
            right: 960,
            bottom: 1040,
        };
        let right_half = Rect {
            left: 960,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        assert!(rect_union_covers(&[left_half, right_half], work1, 98));

        // Three-window tiling layout with tiny 1px gap still clears 98%.
        let w1 = Rect {
            left: 0,
            top: 0,
            right: 960,
            bottom: 1040,
        };
        let w2 = Rect {
            left: 961,
            top: 0,
            right: 1920,
            bottom: 520,
        };
        let w3 = Rect {
            left: 961,
            top: 520,
            right: 1920,
            bottom: 1040,
        };
        assert!(rect_union_covers(&[w1, w2, w3], work1, 98));

        // Visible gap leaves coverage well below 98%.
        assert!(!rect_union_covers(&[left_half], work1, 98));
        assert!(!rect_union_covers(&[], work1, 98));
        assert!(!rect_union_covers(&[left_half], Rect::default(), 98));

        // Maximized window on mon1 with standard 7px DWM border overhang must not pause mon2.
        let max_with_bleed = (
            Rect {
                left: -7,
                top: -7,
                right: 1927,
                bottom: 1047,
            },
            true,
        );
        assert_eq!(
            evaluate_display_windows(&[max_with_bleed], mon1, work1),
            (false, true, true)
        );
        assert_eq!(
            evaluate_display_windows(&[max_with_bleed], mon2, work2),
            (false, false, false)
        );

        // Fullscreen window covering mon1 leaves mon2 unpaused.
        let fs = (mon1, false);
        assert_eq!(
            evaluate_display_windows(&[fs], mon1, work1),
            (true, false, true)
        );
        assert_eq!(
            evaluate_display_windows(&[fs], mon2, work2),
            (false, false, false)
        );

        let mut occluded_reason = PauseReasons {
            occluded: true,
            ..Default::default()
        };
        assert_eq!(
            occluded_reason.reason(),
            Some("Paused: covered by applications")
        );
        occluded_reason.fullscreen = true;
        assert_eq!(
            occluded_reason.reason(),
            Some("Paused: fullscreen application")
        );
    }

    #[test]
    fn volume_battery_saver_and_slideshow_roundtrip_and_validate() {
        for volume in [0u8, 15, 42, 75, 100] {
            let settings = Settings {
                audio_volume: volume,
                ..Settings::default()
            };
            let decoded = Settings::decode(&settings.encode().unwrap()).unwrap();
            assert_eq!(decoded.audio_volume, volume);
        }
        assert!(
            Settings {
                audio_volume: 101,
                ..Settings::default()
            }
            .encode()
            .is_err()
        );
        assert!(
            Settings::decode(&format!(
                "{}volume=101\n",
                Settings::default().encode().unwrap()
            ))
            .is_err()
        );

        for slideshow in SLIDESHOW_OPTIONS {
            let settings = Settings {
                slideshow,
                ..Settings::default()
            };
            let decoded = Settings::decode(&settings.encode().unwrap()).unwrap();
            assert_eq!(decoded.slideshow, slideshow);
        }
        assert!(
            Settings::decode(&format!(
                "{}slideshow=2m\n",
                Settings::default().encode().unwrap()
            ))
            .is_err()
        );

        let saver = Settings {
            pause_battery: true,
            battery_saver_only: true,
            ..Settings::default()
        };
        assert_eq!(saver.battery_pause(), BatteryPause::SaverOnly);
        let decoded = Settings::decode(&saver.encode().unwrap()).unwrap();
        assert_eq!(decoded, saver);
        assert!(BatteryPause::Always.should_pause(true, false));
        assert!(!BatteryPause::Always.should_pause(false, true));
        assert!(!BatteryPause::SaverOnly.should_pause(true, false));
        assert!(BatteryPause::SaverOnly.should_pause(true, true));
        assert!(!BatteryPause::Off.should_pause(true, true));

        let reason = PauseReasons {
            battery_saver: true,
            ..Default::default()
        };
        assert_eq!(reason.reason(), Some("Paused: battery saver"));
    }
}
