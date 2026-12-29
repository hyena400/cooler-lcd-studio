use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

/// Background media source for a theme.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BackgroundSource {
    Solid { color: String },
    Media { path: String },
    TrccZt { path: String },
}

pub(crate) const DEFAULT_QUOTA_ARC_GAP: f32 = 2.0;

fn default_quota_arc_gap() -> f32 {
    DEFAULT_QUOTA_ARC_GAP
}

fn default_true() -> bool {
    true
}

fn default_font_family() -> String {
    "segoe_ui".into()
}

fn default_font_weight() -> u16 {
    700
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstrumentShape {
    Speedometer,
    Dual,
    Ticks,
    Column,
    Thermometer,
    Equalizer,
    Honeycomb,
    Matrix,
    Wave,
    Split,
    Led,
    Perimeter,
    Corner,
    Chip,
    Card,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Instrument {
    pub shape: InstrumentShape,
    pub width: f32,
    pub height: f32,
    pub detail: u8,
    pub stroke: f32,
    pub text_size: f32,
    pub text_color: String,
    #[serde(default)]
    pub second_id: String,
    #[serde(default)]
    pub second_color: String,
    #[serde(default)]
    pub second_max: f32,
    #[serde(default)]
    pub corner: u8,
    #[serde(default)]
    pub show_label: bool,
}

/// Per-layer settings retained when switching between indicator designs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InstrumentPreset {
    pub x: f32,
    pub y: f32,
    pub instrument: Option<Instrument>,
    pub color: String,
    pub color_end: Option<String>,
    pub track_color: String,
    pub show_percent: bool,
    pub thermo_color: bool,
}

/// Visual style for ring/arc gauges.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GaugeStyle {
    #[default]
    Horseshoe,
    Circle,
    Semi,
    Segmented,
    MinimalRing,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuotaShape {
    #[default]
    Card,
    Ring,
    Horseshoe,
    Bar,
    Text,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioVisStyle {
    #[default]
    Bars,
    Mirror,
    Ring,
}

fn default_night_start() -> u8 {
    23
}

fn default_night_end() -> u8 {
    8
}

fn default_night_brightness() -> u8 {
    15
}

fn default_carousel_interval() -> u16 {
    15
}

fn default_vis_bars() -> u8 {
    16
}

fn default_sensitivity() -> f32 {
    1.0
}

fn default_fill_opacity() -> u8 {
    28
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SensorEffects {
    pub depth: u8,
}

impl SensorEffects {
    pub fn is_flat(&self) -> bool {
        self.depth == 0
    }
}

/// Visual layer drawn on top of the background.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Layer {
    SensorValue {
        id: String,
        #[serde(default)]
        locked: bool,
        #[serde(default)]
        rotation: f32,
        #[serde(default = "default_opacity")]
        opacity: u8,
        #[serde(default)]
        hidden: bool,
        sensor_id: String,
        label: String,
        x: f32,
        y: f32,
        font_size: f32,
        #[serde(default = "default_font_family")]
        font_family: String,
        #[serde(default = "default_font_weight")]
        font_weight: u16,
        color: String,
        #[serde(default)]
        color_end: Option<String>,
        label_color: String,
        show_unit: bool,
        decimals: u8,
        #[serde(default = "default_true")]
        clock_show_seconds: bool,
        #[serde(default)]
        quota_shape: QuotaShape,
        #[serde(default = "default_true")]
        show_percent: bool,
        #[serde(default = "default_true")]
        show_weekly_percent: bool,
        #[serde(default)]
        weekly_percent_font_size: Option<f32>,
        #[serde(default = "default_true")]
        show_timer: bool,
        #[serde(default)]
        paired_quota: bool,
        #[serde(default)]
        concentric_quota: bool,
        #[serde(default)]
        quota_outer_stroke: Option<f32>,
        #[serde(default)]
        quota_inner_stroke: Option<f32>,
        #[serde(default)]
        quota_inner_offset_y: f32,
        #[serde(default = "default_quota_arc_gap")]
        quota_arc_gap: f32,
        #[serde(default)]
        quota_radius: Option<f32>,
        #[serde(default)]
        thermo_color: bool,
        #[serde(default, skip_serializing_if = "SensorEffects::is_flat")]
        effects: SensorEffects,
        backdrop: bool,
        #[serde(default)]
        backdrop_color: Option<String>,
        #[serde(default)]
        backdrop_opacity: Option<u8>,
    },
    Text {
        id: String,
        #[serde(default, skip_serializing_if = "SensorEffects::is_flat")]
        effects: SensorEffects,
        #[serde(default)]
        locked: bool,
        #[serde(default)]
        rotation: f32,
        #[serde(default = "default_opacity")]
        opacity: u8,
        #[serde(default)]
        hidden: bool,
        content: String,
        x: f32,
        y: f32,
        font_size: f32,
        #[serde(default = "default_font_family")]
        font_family: String,
        #[serde(default = "default_font_weight")]
        font_weight: u16,
        color: String,
        #[serde(default)]
        color_end: Option<String>,
        backdrop: bool,
        #[serde(default)]
        backdrop_color: Option<String>,
        #[serde(default)]
        backdrop_opacity: Option<u8>,
    },
    RingGauge {
        id: String,
        #[serde(default)]
        locked: bool,
        #[serde(default)]
        rotation: f32,
        #[serde(default = "default_opacity")]
        opacity: u8,
        #[serde(default)]
        hidden: bool,
        sensor_id: String,
        #[serde(default)]
        label: String,
        #[serde(default)]
        style: GaugeStyle,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        instrument: Option<Box<Instrument>>,
        #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
        instrument_bank: std::collections::BTreeMap<String, InstrumentPreset>,
        #[serde(default = "default_font_family")]
        font_family: String,
        #[serde(default)]
        font_weight: Option<u16>,
        #[serde(default)]
        font_size: Option<f32>,
        #[serde(default = "default_true")]
        show_percent: bool,
        x: f32,
        y: f32,
        radius: f32,
        thickness: f32,
        min_value: f32,
        max_value: f32,
        color: String,
        #[serde(default)]
        color_end: Option<String>,
        track_color: String,
        #[serde(default)]
        thermo_color: bool,
        #[serde(default, skip_serializing_if = "SensorEffects::is_flat")]
        effects: SensorEffects,
        #[serde(default)]
        backdrop: bool,
        #[serde(default)]
        backdrop_color: Option<String>,
        #[serde(default)]
        backdrop_opacity: Option<u8>,
    },
    Music {
        id: String,
        #[serde(default, skip_serializing_if = "SensorEffects::is_flat")]
        effects: SensorEffects,
        #[serde(default)]
        locked: bool,
        #[serde(default)]
        rotation: f32,
        #[serde(default = "default_opacity")]
        opacity: u8,
        #[serde(default)]
        hidden: bool,
        x: f32,
        y: f32,
        width: f32,
        font_size: f32,
        #[serde(default = "default_font_family")]
        font_family: String,
        #[serde(default = "default_font_weight")]
        font_weight: u16,
        color: String,
        #[serde(default)]
        color_end: Option<String>,
        #[serde(default)]
        backdrop: bool,
        #[serde(default)]
        backdrop_color: Option<String>,
        #[serde(default)]
        backdrop_opacity: Option<u8>,
    },
    BarGauge {
        id: String,
        #[serde(default)]
        locked: bool,
        #[serde(default)]
        rotation: f32,
        #[serde(default = "default_opacity")]
        opacity: u8,
        #[serde(default)]
        hidden: bool,
        sensor_id: String,
        #[serde(default)]
        label: String,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        min_value: f32,
        max_value: f32,
        color: String,
        #[serde(default)]
        color_end: Option<String>,
        track_color: String,
        #[serde(default)]
        thermo_color: bool,
        #[serde(default, skip_serializing_if = "SensorEffects::is_flat")]
        effects: SensorEffects,
        #[serde(default)]
        backdrop: bool,
        #[serde(default)]
        backdrop_color: Option<String>,
        #[serde(default)]
        backdrop_opacity: Option<u8>,
    },
    Sparkline {
        id: String,
        #[serde(default)]
        locked: bool,
        #[serde(default)]
        rotation: f32,
        #[serde(default = "default_opacity")]
        opacity: u8,
        #[serde(default)]
        hidden: bool,
        sensor_id: String,
        #[serde(default)]
        label: String,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        color: String,
        #[serde(default)]
        color_end: Option<String>,
        #[serde(default = "default_fill_opacity")]
        fill_opacity: u8,
        #[serde(default = "default_true")]
        show_value: bool,
        #[serde(default)]
        thermo_color: bool,
        #[serde(default, skip_serializing_if = "SensorEffects::is_flat")]
        effects: SensorEffects,
        #[serde(default = "default_font_family")]
        font_family: String,
        #[serde(default = "default_font_weight")]
        font_weight: u16,
        font_size: f32,
        #[serde(default)]
        backdrop: bool,
        #[serde(default)]
        backdrop_color: Option<String>,
        #[serde(default)]
        backdrop_opacity: Option<u8>,
    },
    AudioVisualizer {
        id: String,
        #[serde(default, skip_serializing_if = "SensorEffects::is_flat")]
        effects: SensorEffects,
        #[serde(default)]
        locked: bool,
        #[serde(default)]
        rotation: f32,
        #[serde(default = "default_opacity")]
        opacity: u8,
        #[serde(default)]
        hidden: bool,
        #[serde(default)]
        style: AudioVisStyle,
        #[serde(default = "default_vis_bars")]
        bars: u8,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        color: String,
        #[serde(default)]
        secondary_color: Option<String>,
        #[serde(default = "default_sensitivity")]
        sensitivity: f32,
        #[serde(default)]
        backdrop: bool,
        #[serde(default)]
        backdrop_color: Option<String>,
        #[serde(default)]
        backdrop_opacity: Option<u8>,
    },
    AnalogClock {
        id: String,
        #[serde(default, skip_serializing_if = "SensorEffects::is_flat")]
        effects: SensorEffects,
        #[serde(default)]
        locked: bool,
        #[serde(default)]
        rotation: f32,
        #[serde(default = "default_opacity")]
        opacity: u8,
        #[serde(default)]
        hidden: bool,
        x: f32,
        y: f32,
        radius: f32,
        color: String,
        #[serde(default)]
        color_end: Option<String>,
        #[serde(default)]
        accent_color: Option<String>,
        #[serde(default = "default_true")]
        show_seconds: bool,
        #[serde(default = "default_true")]
        show_ticks: bool,
        #[serde(default)]
        show_digital: bool,
        #[serde(default)]
        backdrop: bool,
        #[serde(default)]
        backdrop_color: Option<String>,
        #[serde(default)]
        backdrop_opacity: Option<u8>,
    },
}

fn default_opacity() -> u8 {
    100
}

impl Layer {
    pub fn rotation(&self) -> f32 {
        match self {
            Self::SensorValue { rotation, .. }
            | Self::Text { rotation, .. }
            | Self::RingGauge { rotation, .. }
            | Self::BarGauge { rotation, .. }
            | Self::Music { rotation, .. }
            | Self::Sparkline { rotation, .. }
            | Self::AudioVisualizer { rotation, .. }
            | Self::AnalogClock { rotation, .. } => rotation.rem_euclid(360.0),
        }
    }

    pub fn effects(&self) -> SensorEffects {
        match self {
            Self::SensorValue { effects, .. }
            | Self::RingGauge { effects, .. }
            | Self::BarGauge { effects, .. }
            | Self::Music { effects, .. }
            | Self::Text { effects, .. }
            | Self::AnalogClock { effects, .. }
            | Self::AudioVisualizer { effects, .. }
            | Self::Sparkline { effects, .. } => *effects,
        }
    }

    pub fn opacity(&self) -> u8 {
        match self {
            Self::SensorValue { opacity, .. }
            | Self::Text { opacity, .. }
            | Self::RingGauge { opacity, .. }
            | Self::BarGauge { opacity, .. }
            | Self::Music { opacity, .. }
            | Self::Sparkline { opacity, .. }
            | Self::AudioVisualizer { opacity, .. }
            | Self::AnalogClock { opacity, .. } => (*opacity).min(100),
        }
    }

    pub fn hidden(&self) -> bool {
        match self {
            Self::SensorValue { hidden, .. }
            | Self::Text { hidden, .. }
            | Self::RingGauge { hidden, .. }
            | Self::BarGauge { hidden, .. }
            | Self::Music { hidden, .. }
            | Self::Sparkline { hidden, .. }
            | Self::AudioVisualizer { hidden, .. }
            | Self::AnalogClock { hidden, .. } => *hidden,
        }
    }

    pub fn id(&self) -> &str {
        match self {
            Self::SensorValue { id, .. }
            | Self::Text { id, .. }
            | Self::RingGauge { id, .. }
            | Self::BarGauge { id, .. }
            | Self::Music { id, .. }
            | Self::Sparkline { id, .. }
            | Self::AudioVisualizer { id, .. }
            | Self::AnalogClock { id, .. } => id,
        }
    }

    pub fn locked(&self) -> bool {
        match self {
            Self::SensorValue { locked, .. }
            | Self::Text { locked, .. }
            | Self::RingGauge { locked, .. }
            | Self::BarGauge { locked, .. }
            | Self::Music { locked, .. }
            | Self::Sparkline { locked, .. }
            | Self::AudioVisualizer { locked, .. }
            | Self::AnalogClock { locked, .. } => *locked,
        }
    }
}

/// How the background image/video is fitted to the LCD panel before user scale/pan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundFit {
    #[default]
    Contain,
    Cover,
    Stretch,
}

/// Position, scale, and fit mode for the background media layer.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MediaTransform {
    pub offset_x: f32,
    pub offset_y: f32,
    pub scale: f32,
    #[serde(default)]
    pub fit: BackgroundFit,
}

impl Default for MediaTransform {
    fn default() -> Self {
        Self {
            offset_x: 0.0,
            offset_y: 0.0,
            scale: 1.0,
            fit: BackgroundFit::Contain,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BackgroundTint {
    pub color: String,
    pub opacity: u8,
    pub gradient: bool,
}

/// Complete theme definition persisted as JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Theme {
    pub id: String,
    pub name: String,
    pub background: BackgroundSource,
    #[serde(default)]
    pub background_transform: MediaTransform,
    #[serde(default)]
    pub tint: Option<BackgroundTint>,
    pub brightness: u8,
    pub rotation: u16,
    pub target_fps: u32,
    pub layers: Vec<Layer>,
}

impl Theme {
    /// Creates a clean starter theme with CPU/GPU telemetry and ring gauges.
    pub fn default_starter() -> Self {
        Self {
            id: "starter-obsidian".into(),
            name: "Obsidian Telemetry".into(),
            background: BackgroundSource::Solid {
                color: "#12151C".into(),
            },
            background_transform: MediaTransform::default(),
            tint: None,
            brightness: 100,
            rotation: 0,
            target_fps: 24,
            layers: vec![
                Layer::RingGauge {
                    id: "ring-cpu".into(),
                    locked: false,
                    opacity: 100,
                    hidden: false,
                    rotation: 0.0,
                    sensor_id: "cpu.temp".into(),
                    show_percent: true,
                    label: "CPU".into(),
                    style: GaugeStyle::Horseshoe,
                    instrument: None,
                    instrument_bank: Default::default(),
                    font_family: default_font_family(),
                    font_weight: None,
                    font_size: None,
                    x: 82.0,
                    y: 105.0,
                    radius: 66.0,
                    thickness: 8.0,
                    min_value: 20.0,
                    max_value: 100.0,
                    color: "#7AD3FF".into(),
                    color_end: None,
                    track_color: "#FFFFFF24".into(),
                    thermo_color: false,
                    effects: SensorEffects::default(),
                    backdrop: false,
                    backdrop_color: None,
                    backdrop_opacity: None,
                },
                Layer::RingGauge {
                    id: "ring-gpu".into(),
                    locked: false,
                    opacity: 100,
                    hidden: false,
                    rotation: 0.0,
                    sensor_id: "gpu.temp".into(),
                    show_percent: true,
                    label: "GPU".into(),
                    style: GaugeStyle::Horseshoe,
                    instrument: None,
                    instrument_bank: Default::default(),
                    font_family: default_font_family(),
                    font_weight: None,
                    font_size: None,
                    x: 238.0,
                    y: 105.0,
                    radius: 66.0,
                    thickness: 8.0,
                    min_value: 20.0,
                    max_value: 95.0,
                    color: "#FFB020".into(),
                    color_end: None,
                    track_color: "#FFFFFF24".into(),
                    thermo_color: false,
                    effects: SensorEffects::default(),
                    backdrop: false,
                    backdrop_color: None,
                    backdrop_opacity: None,
                },
                Layer::BarGauge {
                    id: "bar-ram".into(),
                    locked: false,
                    opacity: 100,
                    hidden: false,
                    rotation: 0.0,
                    sensor_id: "ram.load".into(),
                    label: "RAM".into(),
                    x: 40.0,
                    y: 199.0,
                    width: 240.0,
                    height: 9.0,
                    min_value: 0.0,
                    max_value: 100.0,
                    color: "#5DD39E".into(),
                    color_end: None,
                    track_color: "#FFFFFF24".into(),
                    thermo_color: false,
                    effects: SensorEffects::default(),
                    backdrop: false,
                    backdrop_color: None,
                    backdrop_opacity: None,
                },
            ],
        }
    }
}

/// Application settings persisted alongside themes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default)]
    pub active_theme_id: String,
    pub model_override_id: Option<String>,
    #[serde(default)]
    pub last_profile_id: Option<String>,
    pub minimize_to_tray: bool,
    pub throttle_on_fullscreen: bool,
    pub autostart: bool,
    #[serde(default)]
    pub screen_off: bool,
    #[serde(default)]
    pub paused: bool,
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
    #[serde(default)]
    pub night_mode_enabled: bool,
    #[serde(default = "default_night_start")]
    pub night_start_hour: u8,
    #[serde(default = "default_night_end")]
    pub night_end_hour: u8,
    #[serde(default = "default_night_brightness")]
    pub night_brightness: u8,
    #[serde(default)]
    pub idle_sleep_minutes: u16,
    #[serde(default)]
    pub carousel_enabled: bool,
    #[serde(default = "default_carousel_interval")]
    pub carousel_interval_secs: u16,
    #[serde(default)]
    pub carousel_theme_ids: Vec<String>,
    #[serde(default)]
    pub game_profile_enabled: bool,
    #[serde(default)]
    pub game_theme_id: Option<String>,
    #[serde(default)]
    pub weather_city: String,
    // Preserve the model preference from older clients without changing server routing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub openrouter_model: Option<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            active_theme_id: "starter-obsidian".into(),
            model_override_id: None,
            last_profile_id: None,
            minimize_to_tray: true,
            throttle_on_fullscreen: true,
            autostart: false,
            screen_off: false,
            paused: false,
            auto_check_updates: true,
            night_mode_enabled: false,
            night_start_hour: 23,
            night_end_hour: 8,
            night_brightness: 15,
            idle_sleep_minutes: 0,
            carousel_enabled: false,
            carousel_interval_secs: 15,
            carousel_theme_ids: Vec::new(),
            game_profile_enabled: false,
            game_theme_id: None,
            weather_city: String::new(),
            openrouter_model: None,
        }
    }
}

/// File-backed JSON repository for themes and settings.
pub struct ThemeStore {
    root_dir: PathBuf,
}

impl ThemeStore {
    pub fn new(root_dir: PathBuf) -> AppResult<Self> {
        fs::create_dir_all(root_dir.join("themes"))?;
        Ok(Self { root_dir })
    }

    fn theme_path(&self, id: &str) -> AppResult<PathBuf> {
        let safe = sanitize_id(id)?;
        Ok(self.root_dir.join("themes").join(format!("{safe}.json")))
    }

    fn settings_path(&self) -> PathBuf {
        self.root_dir.join("settings.json")
    }

    pub fn load_settings(&self) -> AppResult<AppSettings> {
        let path = self.settings_path();
        if !path.exists() {
            let defaults = AppSettings::default();
            self.save_settings(&defaults)?;
            return Ok(defaults);
        }
        let raw = fs::read_to_string(path)?;
        Ok(serde_json::from_str(raw.trim_start_matches('\u{feff}'))?)
    }

    pub fn save_settings(&self, settings: &AppSettings) -> AppResult<()> {
        write_json_atomically(&self.settings_path(), settings)
    }

    pub fn list_themes(&self) -> AppResult<Vec<Theme>> {
        let dir = self.root_dir.join("themes");
        let mut themes = Vec::new();

        for entry in fs::read_dir(&dir)? {
            let path = entry?.path();
            if path.extension().and_then(|e| e.to_str()) == Some("json") {
                if let Ok(raw) = fs::read_to_string(&path) {
                    if let Ok(mut theme) =
                        serde_json::from_str::<Theme>(raw.trim_start_matches('\u{feff}'))
                    {
                        migrate_legacy_sensor_ids(&mut theme);
                        themes.push(theme);
                    }
                }
            }
        }

        if themes.is_empty() {
            let starter = Theme::default_starter();
            self.save_theme(&starter)?;
            themes.push(starter);
        }

        themes.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(themes)
    }

    pub fn save_theme(&self, theme: &Theme) -> AppResult<()> {
        let path = self.theme_path(&theme.id)?;
        write_json_atomically(&path, theme)
    }

    pub fn delete_theme(&self, id: &str) -> AppResult<()> {
        let path = self.theme_path(id)?;
        if path.exists() {
            fs::remove_file(path)?;
        }
        Ok(())
    }
}

fn write_json_atomically(path: &std::path::Path, value: &impl Serialize) -> AppResult<()> {
    let directory = path
        .parent()
        .expect("settings and themes have a parent directory");
    let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
    serde_json::to_writer_pretty(temporary.as_file_mut(), value)?;
    temporary.as_file().sync_all()?;
    temporary.persist(path).map_err(|error| error.error)?;
    Ok(())
}

pub(crate) fn migrate_legacy_sensor_ids(theme: &mut Theme) {
    for layer in &mut theme.layers {
        let sensor_id = match layer {
            Layer::SensorValue { sensor_id, .. }
            | Layer::RingGauge { sensor_id, .. }
            | Layer::BarGauge { sensor_id, .. }
            | Layer::Sparkline { sensor_id, .. } => sensor_id,
            _ => continue,
        };
        let migrated = match sensor_id.as_str() {
            "ram.usage" => Some("ram.load"),
            "battery.usb_3837_1018" | "battery.usb_3837_4033" => {
                Some("battery.dev_mchose_a7_v3_ultra")
            }
            "battery.usb_3837_6045" | "battery.usb_3837_6044" => Some("battery.dev_mchose_x9"),
            "battery.usb_41e4_2001" => Some("battery.dev_mchose_2_4g_wireless"),
            _ => None,
        };
        if let Some(next) = migrated {
            *sensor_id = next.into();
        }
    }
}

fn sanitize_id(id: &str) -> AppResult<String> {
    let cleaned: String = id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if cleaned.is_empty() {
        return Err(AppError::Theme(format!("invalid theme id: '{id}'")));
    }
    Ok(cleaned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn pause_preserves_legacy_model_preference() {
        let tmp = tempdir().unwrap();
        let store = ThemeStore::new(tmp.path().to_path_buf()).unwrap();
        let mut original = serde_json::to_value(AppSettings::default()).unwrap();
        assert!(original.get("openrouter_model").is_none());
        original["openrouter_model"] = "legacy/model".into();
        fs::write(store.settings_path(), original.to_string()).unwrap();
        let mut settings = store.load_settings().unwrap();
        settings.paused = true;
        store.save_settings(&settings).unwrap();
        original["paused"] = true.into();
        let saved: serde_json::Value =
            serde_json::from_slice(&fs::read(store.settings_path()).unwrap()).unwrap();
        assert_eq!(saved, original);
    }

    #[test]
    fn theme_store_creates_starter_and_persists_roundtrip() {
        let tmp = tempdir().expect("tempdir");
        let store = ThemeStore::new(tmp.path().to_path_buf()).expect("store");

        let themes = store.list_themes().expect("list");
        assert_eq!(themes.len(), 1);
        assert_eq!(themes[0].id, "starter-obsidian");

        let mut custom = themes[0].clone();
        custom.id = "custom-cyber".into();
        custom.name = "Cyber Panel".into();
        store.save_theme(&custom).expect("save");

        let themes_after = store.list_themes().expect("list after");
        assert_eq!(themes_after.len(), 2);

        custom.name = "Updated Cyber Panel".into();
        store.save_theme(&custom).expect("replace theme");
        let updated = store.list_themes().expect("list updated");
        assert!(updated
            .iter()
            .any(|theme| theme.id == custom.id && theme.name == custom.name));

        let mut settings = store.load_settings().expect("create settings");
        settings.active_theme_id = custom.id.clone();
        store.save_settings(&settings).expect("replace settings");
        assert_eq!(store.load_settings().expect("reload settings"), settings);

        store.delete_theme("custom-cyber").expect("delete");
        assert_eq!(store.list_themes().expect("list final").len(), 1);
    }

    #[test]
    fn old_ram_and_battery_widgets_keep_working_after_reload() {
        let tmp = tempdir().unwrap();
        let store = ThemeStore::new(tmp.path().to_path_buf()).unwrap();
        let mut theme = Theme::default_starter();
        for (old, new) in [
            ("ram.usage", "ram.load"),
            ("battery.usb_3837_6044", "battery.dev_mchose_x9"),
            ("battery.usb_3837_6045", "battery.dev_mchose_x9"),
            ("battery.usb_41e4_2001", "battery.dev_mchose_2_4g_wireless"),
        ] {
            let Layer::RingGauge { sensor_id, .. } = &mut theme.layers[0] else { panic!() };
            *sensor_id = old.into();
            store.save_theme(&theme).unwrap();
            let saved = store.list_themes().unwrap();
            assert!(matches!(&saved[0].layers[0], Layer::RingGauge {sensor_id, ..} if sensor_id == new));
        }
    }

    #[test]
    fn sanitize_id_blocks_path_traversal() {
        assert!(sanitize_id("../../etc/passwd").is_ok());
        assert_eq!(sanitize_id("../../etc/passwd").unwrap(), "etcpasswd");
        assert!(sanitize_id("...").is_err());
    }
}
