pub mod audio;
pub mod battery;
pub mod gpu;
pub mod music;
pub mod pawnio;
pub mod pdh;
pub mod weather;

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sysinfo::{Components, Disks, Networks, ProcessesToUpdate, System};

use crate::sensors::battery::WirelessBatteryMonitor;
use crate::sensors::gpu::UniversalGpuReader;
use crate::sensors::pawnio::PawnIoCpuTemp;
use crate::sensors::pdh::TaskManagerCounters;
use crate::sensors::weather::WeatherReader;

pub(crate) const CLOCK_SENSOR_ID: &str = "system.time";

#[derive(Debug, Clone, Deserialize)]
struct QuotaSyncStatus {
    error: Option<String>,
    #[serde(default)]
    checked_at: u64,
    last_attempt_at: Option<u64>,
    #[serde(flatten)]
    availability: HashMap<String, serde_json::Value>,
}

impl QuotaSyncStatus {
    fn has(&self, field: &str) -> bool {
        self.availability
            .get(field)
            .and_then(serde_json::Value::as_bool)
            == Some(true)
    }
}

/// Values and availability metadata published by the automatic quota worker.
#[derive(Debug, Clone, Default, Deserialize)]
struct ExternalAiQuotaFile {
    #[serde(rename = "_sync", default)]
    sync_status: HashMap<String, QuotaSyncStatus>,
    #[serde(flatten)]
    values: HashMap<String, serde_json::Value>,
}

/// Category for grouping sensors in the editor UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SensorCategory {
    Cpu,
    Gpu,
    Memory,
    Storage,
    Ai,
    System,
}

/// A single live hardware or AI quota sensor reading.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SensorReading {
    pub id: String,
    pub name: String,
    pub category: SensorCategory,
    pub value: f32,
    pub unit: String,
    /// Optional pre-formatted display string (e.g. `04:32` countdown for AI quota reset).
    #[serde(default)]
    pub display_text: Option<String>,
}

/// Snapshot of all current hardware readings keyed by sensor ID.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SensorSnapshot {
    pub readings: Vec<SensorReading>,
    #[serde(default)]
    pub running_providers: Vec<String>,
    #[serde(default)]
    pub music: Option<music::Playback>,
    #[serde(default)]
    pub audio_bands: [f32; 16],
    #[serde(default)]
    pub weather_code: Option<i32>,
    #[serde(default)]
    pub history: HashMap<String, Vec<f32>>,
    pub quota_from_file: bool,
    pub quota_error: Option<String>,
}

impl SensorSnapshot {
    pub fn value_of(&self, id: &str) -> Option<f32> {
        self.get(id).map(|r| r.value)
    }

    pub fn get(&self, id: &str) -> Option<&SensorReading> {
        if let Some(found) = self.readings.iter().find(|r| r.id == id) {
            return Some(found);
        }
        // Backwards compatibility for themes saved with old PID-based battery IDs
        let alias = match id {
            "battery.usb_3837_1018" | "battery.usb_3837_4033" => {
                Some("battery.dev_mchose_a7_v3_ultra")
            }
            "battery.usb_3837_6045" | "battery.usb_3837_6044" => Some("battery.dev_mchose_x9"),
            "battery.usb_41e4_2001" => Some("battery.dev_mchose_2_4g_wireless"),
            _ => None,
        };
        alias.and_then(|a| self.readings.iter().find(|r| r.id == a))
    }

    pub fn as_map(&self) -> HashMap<String, f32> {
        self.readings
            .iter()
            .map(|r| (r.id.clone(), r.value))
            .collect()
    }
}

/// Controls which expensive OS/external sensor queries are needed for the current tick.
#[derive(Debug, Clone)]
pub struct SensorDemand {
    pub need_gpu: bool,
    pub need_ai: bool,
    pub need_disk: bool,
    pub need_network: bool,
    pub need_battery: bool,
    pub weather_city: String,
}

impl SensorDemand {
    pub fn all() -> Self {
        Self {
            need_gpu: true,
            need_ai: true,
            need_disk: true,
            need_network: true,
            need_battery: true,
            weather_city: String::new(),
        }
    }
}

/// Collects live CPU, GPU, RAM, disk, network, weather, and wireless battery metrics.
pub struct SensorCollector {
    sys: System,
    components: Components,
    disks: Disks,
    networks: Networks,
    last_net_sample: Instant,
    pawnio: Option<PawnIoCpuTemp>,
    pdh: Option<TaskManagerCounters>,
    gpu: UniversalGpuReader,
    nvidia: NvidiaReader,
    weather: WeatherReader,
    batteries: WirelessBatteryMonitor,
    history: HashMap<String, VecDeque<f32>>,
    cpu_external_temp: Option<(std::time::Instant, Option<f32>)>,
    cpu_external_updates: Option<std::sync::mpsc::Receiver<(std::time::Instant, Option<f32>)>>,
    quota_file_path: Option<PathBuf>,
    quota_file_mtime: Option<SystemTime>,
    quota_error: Option<String>,
    cached_external_quota: Option<ExternalAiQuotaFile>,
}

impl SensorCollector {
    pub fn new(quota_file_path: Option<PathBuf>) -> Self {
        let mut sys = System::new_all();
        sys.refresh_all();
        let components = Components::new_with_refreshed_list();
        let disks = Disks::new_with_refreshed_list();
        let networks = Networks::new_with_refreshed_list();
        let pawnio = PawnIoCpuTemp::try_open();
        let pdh = TaskManagerCounters::try_open();
        let gpu = UniversalGpuReader::open();
        Self {
            sys,
            components,
            disks,
            networks,
            last_net_sample: Instant::now(),
            pawnio,
            pdh,
            gpu,
            nvidia: NvidiaReader::start(),
            weather: WeatherReader::new(),
            batteries: WirelessBatteryMonitor::new(),
            history: HashMap::new(),
            cpu_external_temp: None,
            cpu_external_updates: None,
            quota_file_path,
            quota_file_mtime: None,
            quota_error: None,
            cached_external_quota: None,
        }
    }

    fn refresh_external_quota(&mut self) {
        let Some(path) = &self.quota_file_path else {
            return;
        };
        let mtime = fs::metadata(path).and_then(|m| m.modified()).ok();
        if mtime.is_some() && self.quota_file_mtime == mtime {
            return;
        }
        self.quota_file_mtime = None;
        self.quota_error = None;
        match fs::read_to_string(path) {
            Ok(raw) => match serde_json::from_str::<ExternalAiQuotaFile>(
                raw.trim_start_matches('\u{feff}'),
            ) {
                Ok(data) => {
                    self.cached_external_quota = Some(data);
                    self.quota_file_mtime = mtime;
                }
                Err(err) => self.quota_error = Some(err.to_string()),
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                self.cached_external_quota = None
            }
            Err(err) => self.quota_error = Some(err.to_string()),
        }
    }

    pub fn sample(&mut self) -> SensorSnapshot {
        self.sample_with_demand(SensorDemand::all())
    }

    pub fn sample_with_demand(&mut self, demand: SensorDemand) -> SensorSnapshot {
        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();
        if demand.need_ai {
            self.sys.refresh_processes(ProcessesToUpdate::All, true);
        }
        if demand.need_disk {
            self.disks.refresh(true);
        }

        let mut readings = Vec::new();

        // CPU & GPU utilization (match Windows 11 Task Manager PDH counters)
        let (pdh_cpu, pdh_gpu) = self
            .pdh
            .as_ref()
            .map(|counter| counter.sample(demand.need_gpu))
            .unwrap_or((None, None));
        let cpu_load = pdh_cpu.unwrap_or_else(|| self.sys.global_cpu_usage());
        readings.push(SensorReading {
            id: "cpu.load".into(),
            name: "CPU Load".into(),
            category: SensorCategory::Cpu,
            value: cpu_load,
            unit: "%".into(),
            display_text: None,
        });

        let cpu_freq = self
            .sys
            .cpus()
            .first()
            .map(|c| c.frequency() as f32)
            .unwrap_or(0.0);
        readings.push(SensorReading {
            id: "cpu.clock".into(),
            name: "CPU Clock".into(),
            category: SensorCategory::Cpu,
            value: cpu_freq,
            unit: "MHz".into(),
            display_text: None,
        });

        let cpu_temp = self
            .pawnio
            .as_ref()
            .and_then(|reader| reader.read_temp_c())
            .or_else(query_hwinfo_cpu_temp)
            .or_else(|| {
                let updates = self
                    .cpu_external_updates
                    .get_or_insert_with(spawn_cpu_temperature_reader);
                if let Some(result) = updates.try_iter().last() {
                    self.cpu_external_temp = Some(result);
                }
                self.cpu_external_temp
                    .filter(|(at, _)| at.elapsed().as_secs() < 12)
                    .and_then(|(_, temperature)| temperature)
            })
            .or_else(|| {
                self.components.refresh(true);
                self.components
                    .iter()
                    .filter(|c| {
                        let lbl = c.label().to_ascii_lowercase();
                        lbl.contains("cpu")
                            || lbl.contains("package")
                            || lbl.contains("tctl")
                            || lbl.contains("tdie")
                            || lbl.contains("core")
                    })
                    .filter_map(|c| c.temperature())
                    .filter(|&t| t > 1.0 && t < 130.0)
                    .fold(None, |acc: Option<f32>, t| {
                        Some(acc.map_or(t, |cur| cur.max(t)))
                    })
            });

        readings.push(SensorReading {
            id: "cpu.temp".into(),
            name: "CPU Temp".into(),
            category: SensorCategory::Cpu,
            value: cpu_temp.unwrap_or_default(),
            unit: "°C".into(),
            display_text: cpu_temp.is_none().then(|| "—".into()),
        });

        // Memory
        let total_mem = self.sys.total_memory().max(1) as f64;
        let used_mem = self.sys.used_memory() as f64;
        let ram_pct = ((used_mem / total_mem) * 100.0) as f32;
        let ram_gb = (used_mem / (1024.0 * 1024.0 * 1024.0)) as f32;

        readings.push(SensorReading {
            id: "ram.load".into(),
            name: "RAM Usage".into(),
            category: SensorCategory::Memory,
            value: ram_pct,
            unit: "%".into(),
            display_text: None,
        });
        readings.push(SensorReading {
            id: "ram.used_gb".into(),
            name: "RAM Used".into(),
            category: SensorCategory::Memory,
            value: ram_gb,
            unit: "GB".into(),
            display_text: None,
        });

        // Universal GPU telemetry (NVIDIA NVML, AMD ADL2, Intel IGCL) + Windows PDH GPU % load
        let (gpu_temp, vendor_gpu_load, gpu_mem_pct, gpu_power_w) = if demand.need_gpu {
            let native = self.gpu.sample();
            if native.temp_c.is_some() || native.vram_pct.is_some() || native.load_pct.is_some() {
                (
                    native.temp_c.unwrap_or(0.0),
                    native.load_pct.unwrap_or(0.0),
                    native.vram_pct.unwrap_or(0.0),
                    native.power_w,
                )
            } else {
                let (t, l, m) = self.nvidia.sample().unwrap_or((0.0, 0.0, 0.0));
                (t, l, m, None)
            }
        } else {
            (0.0, 0.0, 0.0, None)
        };
        let gpu_load = pdh_gpu.unwrap_or(vendor_gpu_load);
        readings.push(SensorReading {
            id: "gpu.temp".into(),
            name: "GPU Temp".into(),
            category: SensorCategory::Gpu,
            value: gpu_temp,
            unit: "°C".into(),
            display_text: (gpu_temp <= 0.1).then(|| "—".into()),
        });
        readings.push(SensorReading {
            id: "gpu.load".into(),
            name: "GPU Load".into(),
            category: SensorCategory::Gpu,
            value: gpu_load,
            unit: "%".into(),
            display_text: None,
        });
        readings.push(SensorReading {
            id: "gpu.vram".into(),
            name: "GPU VRAM".into(),
            category: SensorCategory::Gpu,
            value: gpu_mem_pct,
            unit: "%".into(),
            display_text: None,
        });
        if let Some(power_w) = gpu_power_w {
            readings.push(SensorReading {
                id: "gpu.power".into(),
                name: "GPU Power".into(),
                category: SensorCategory::Gpu,
                value: power_w,
                unit: "W".into(),
                display_text: None,
            });
        }

        // Primary disk usage
        if demand.need_disk {
            if let Some(disk) = self.disks.first() {
                let total = disk.total_space().max(1) as f64;
                let used = total - (disk.available_space() as f64);
                readings.push(SensorReading {
                    id: "disk.usage".into(),
                    name: "Disk Usage".into(),
                    category: SensorCategory::Storage,
                    value: ((used / total) * 100.0) as f32,
                    unit: "%".into(),
                    display_text: None,
                });
            }
        }

        // Network download/upload speed (MB/s)
        if demand.need_network {
            let dt = self.last_net_sample.elapsed().as_secs_f64().max(0.2);
            self.last_net_sample = Instant::now();
            self.networks.refresh(false);
            let mut rx_bytes: u64 = 0;
            let mut tx_bytes: u64 = 0;
            for data in self.networks.values() {
                rx_bytes = rx_bytes.saturating_add(data.received());
                tx_bytes = tx_bytes.saturating_add(data.transmitted());
            }
            let down_mb = (rx_bytes as f64 / (1024.0 * 1024.0) / dt) as f32;
            let up_mb = (tx_bytes as f64 / (1024.0 * 1024.0) / dt) as f32;
            readings.push(SensorReading {
                id: "net.down".into(),
                name: "Интернет ↓".into(),
                category: SensorCategory::System,
                value: down_mb,
                unit: "МБ/с".into(),
                display_text: Some(format!("{down_mb:.1} МБ/с")),
            });
            readings.push(SensorReading {
                id: "net.up".into(),
                name: "Интернет ↑".into(),
                category: SensorCategory::System,
                value: up_mb,
                unit: "МБ/с".into(),
                display_text: Some(format!("{up_mb:.1} МБ/с")),
            });
        }

        // Weather (Open-Meteo, 15-min cache, always listed so users can pick it immediately)
        let weather_reading = self.weather.sample(&demand.weather_city);
        let weather_code = weather_reading.as_ref().map(|w| w.code);
        if let Some(w) = weather_reading {
            readings.push(SensorReading {
                id: "weather.temp".into(),
                name: "Погода".into(),
                category: SensorCategory::System,
                value: w.temp_c,
                unit: "°C".into(),
                display_text: Some(w.summary),
            });
        } else {
            readings.push(SensorReading {
                id: "weather.temp".into(),
                name: "Погода".into(),
                category: SensorCategory::System,
                value: 0.0,
                unit: "°C".into(),
                display_text: Some(if demand.weather_city.trim().is_empty() {
                    "Город?".into()
                } else {
                    "…".into()
                }),
            });
        }

        // Wireless peripheral batteries (Bluetooth, XInput, 2.4 GHz dongles)
        for dev in self.batteries.sample(demand.need_battery) {
            let icon = battery::device_emoji(&dev.kind);
            readings.push(SensorReading {
                id: dev.id,
                name: format!("{icon} {}", dev.name),
                category: SensorCategory::System,
                value: dev.percent,
                unit: "%".into(),
                display_text: Some(if dev.charging {
                    format!("⚡ {:.0}%", dev.percent)
                } else {
                    format!("{:.0}%", dev.percent)
                }),
            });
        }

        // Record 60-sample rolling history for Sparkline widgets
        for r in &readings {
            if r.category != SensorCategory::Ai && r.id != CLOCK_SENSOR_ID {
                let buf = self.history.entry(r.id.clone()).or_default();
                if buf.len() >= 60 {
                    buf.pop_front();
                }
                buf.push_back(r.value);
            }
        }
        let history: HashMap<String, Vec<f32>> = self
            .history
            .iter()
            .map(|(k, v)| (k.clone(), v.iter().copied().collect()))
            .collect();

        #[cfg(windows)]
        readings.push(local_clock_reading());

        let running_providers = if demand.need_ai {
            active_providers(&self.sys)
        } else {
            Vec::new()
        };
        if !running_providers.is_empty() {
            self.refresh_external_quota();
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            append_quota_readings(
                self.cached_external_quota.as_ref(),
                &running_providers,
                now,
                &mut readings,
            );
        }
        SensorSnapshot {
            readings,
            running_providers,
            music: None,
            audio_bands: [0.0; 16],
            weather_code,
            history,
            quota_from_file: self.cached_external_quota.is_some(),
            quota_error: self.quota_error.clone(),
        }
    }
}

#[cfg(windows)]
fn local_clock_reading() -> SensorReading {
    let mut time = std::mem::MaybeUninit::uninit();
    // GetLocalTime always writes the local Windows clock to its output.
    let time = unsafe {
        windows_sys::Win32::System::SystemInformation::GetLocalTime(time.as_mut_ptr());
        time.assume_init()
    };
    SensorReading {
        id: CLOCK_SENSOR_ID.into(),
        name: "Время".into(),
        category: SensorCategory::System,
        value: (u32::from(time.wHour) * 3600
            + u32::from(time.wMinute) * 60
            + u32::from(time.wSecond)) as f32,
        unit: String::new(),
        display_text: Some(format!(
            "{:02}:{:02}:{:02}",
            time.wHour, time.wMinute, time.wSecond
        )),
    }
}

impl Default for SensorCollector {
    fn default() -> Self {
        Self::new(None)
    }
}

type GpuMetrics = (f32, f32, f32);

const NVIDIA_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_secs(2);

struct NvidiaReader {
    request: std::sync::mpsc::SyncSender<()>,
    result: std::sync::mpsc::Receiver<Option<GpuMetrics>>,
    latest: Option<GpuMetrics>,
    last_request: Option<std::time::Instant>,
}

impl NvidiaReader {
    fn start() -> Self {
        let (request, requests) = std::sync::mpsc::sync_channel(1);
        let (results, result) = std::sync::mpsc::sync_channel(1);
        std::thread::spawn(move || {
            while requests.recv().is_ok() {
                if results.send(query_nvidia_smi()).is_err() {
                    break;
                }
            }
        });
        Self {
            request,
            result,
            latest: None,
            last_request: None,
        }
    }

    fn sample(&mut self) -> Option<GpuMetrics> {
        for result in self.result.try_iter() {
            self.latest = result;
        }
        let due = self
            .last_request
            .is_none_or(|at| at.elapsed() >= NVIDIA_POLL_INTERVAL);
        if due && self.request.try_send(()).is_ok() {
            self.last_request = Some(std::time::Instant::now());
        }
        self.latest
    }
}

fn query_nvidia_smi() -> Option<GpuMetrics> {
    let mut cmd = Command::new("nvidia-smi");
    cmd.args([
        "--query-gpu=temperature.gpu,utilization.gpu,memory.used,memory.total",
        "--format=csv,noheader,nounits",
    ]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let output = capture_sensor_output(&mut cmd, std::time::Duration::from_secs(2))?;
    let line = String::from_utf8_lossy(&output.stdout);
    let first = line.lines().next()?;
    let parts: Vec<f32> = first
        .split(',')
        .filter_map(|s| s.trim().parse::<f32>().ok())
        .collect();

    if parts.len() >= 4 && parts[3] > 0.0 {
        let vram_pct = (parts[2] / parts[3]) * 100.0;
        Some((parts[0], parts[1], vram_pct))
    } else {
        None
    }
}

fn capture_sensor_output(
    cmd: &mut Command,
    timeout: std::time::Duration,
) -> Option<std::process::Output> {
    if crate::session::io_paused() {
        return None;
    }
    let mut child = cmd
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let deadline = std::time::Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if std::time::Instant::now() < deadline && !crate::session::io_paused() => {
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let output = child.wait_with_output().ok()?;

    output.status.success().then_some(output)
}

/// Reads CPU temperature (Tctl/Tdie or Package) directly from HWiNFO64 Shared Memory (`Global\HWiNFO_SENS_SM2`).
#[cfg(windows)]
fn query_hwinfo_cpu_temp() -> Option<f32> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Memory::{
        MapViewOfFile, OpenFileMappingA, UnmapViewOfFile, FILE_MAP_READ,
    };

    // HWiNFO_SENSORS_SHARED_MEM2 layout:
    // 0..4: dwSignature ("HWiS")
    // 4..8: dwVersion
    // 8..12: dwRevision
    // 12..20: poll_time (i64)
    // 20..24: dwOffsetOfSensorSection
    // 24..28: dwSizeOfSensorElement
    // 28..32: dwNumSensorElements
    // 32..36: dwOffsetOfReadingSection
    // 36..40: dwSizeOfReadingElement
    // 40..44: dwNumReadingElements
    const HEADER_SIZE: usize = 44;
    const SENSOR_TYPE_TEMP: u32 = 1;

    // SAFETY: Read-only access to HWiNFO64 shared memory mapping, bounds-checked on every read.
    unsafe {
        let name = b"Global\\HWiNFO_SENS_SM2\0";
        let handle = OpenFileMappingA(FILE_MAP_READ, 0, name.as_ptr());
        if handle.is_null() {
            return None;
        }
        let view = MapViewOfFile(handle, FILE_MAP_READ, 0, 0, 0);
        if view.Value.is_null() {
            CloseHandle(handle);
            return None;
        }

        let base = view.Value as *const u8;
        let header = std::slice::from_raw_parts(base, HEADER_SIZE);
        let reading_offset = u32::from_le_bytes(header[32..36].try_into().ok()?) as usize;
        let reading_size = u32::from_le_bytes(header[36..40].try_into().ok()?) as usize;
        let reading_count = u32::from_le_bytes(header[40..44].try_into().ok()?) as usize;

        let mut best_temp: Option<f32> = None;
        // Each HWiNFO reading element:
        // 0..4: tReading (u32, 1 = Temp)
        // 4..8: dwSensorIndex
        // 8..12: dwReadingID
        // 12..140: szLabelOrig[128]
        // 140..268: szLabelUser[128]
        // 268..284: szUnit[16]
        // 284..292: Value (f64)
        if reading_size >= 292 && reading_count <= 4096 {
            for i in 0..reading_count {
                let elem = std::slice::from_raw_parts(
                    base.add(reading_offset + i * reading_size),
                    reading_size,
                );
                let kind = u32::from_le_bytes(elem[0..4].try_into().unwrap_or([0; 4]));
                if kind != SENSOR_TYPE_TEMP {
                    continue;
                }
                let label_bytes = &elem[12..140];
                let end = label_bytes
                    .iter()
                    .position(|&b| b == 0)
                    .unwrap_or(label_bytes.len());
                let label = String::from_utf8_lossy(&label_bytes[..end]).to_ascii_lowercase();
                if label.contains("tctl")
                    || label.contains("tdie")
                    || label.contains("cpu package")
                    || label == "cpu"
                {
                    let val =
                        f64::from_le_bytes(elem[284..292].try_into().unwrap_or([0; 8])) as f32;
                    if val > 1.0 && val < 130.0 {
                        best_temp = Some(val);
                        if label.contains("tctl")
                            || label.contains("tdie")
                            || label.contains("package")
                        {
                            break;
                        }
                    }
                }
            }
        }

        UnmapViewOfFile(view);
        CloseHandle(handle);
        best_temp
    }
}

#[cfg(not(windows))]
fn query_hwinfo_cpu_temp() -> Option<f32> {
    None
}

/// Keep the external CLI and WMI calls off the main sensor sampling loop.
fn spawn_cpu_temperature_reader() -> std::sync::mpsc::Receiver<(std::time::Instant, Option<f32>)> {
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || loop {
        let value = query_thermi_cpu_temp().or_else(query_wmi_cpu_temp);
        if sender.send((std::time::Instant::now(), value)).is_err() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(650));
    });
    receiver
}

#[cfg(windows)]
fn query_thermi_cpu_temp() -> Option<f32> {
    use std::os::windows::process::CommandExt;

    let root = PathBuf::from(std::env::var_os("ProgramFiles")?);
    let cli = root.join("thermi").join("thermi-cli.exe");
    if !cli.is_file() || crate::session::io_paused() || !thermi_service_running() {
        return None;
    }
    let mut command = Command::new(cli);
    command
        .args(["read", "cpu.temperature"])
        .creation_flags(0x0800_0000);
    let output = capture_sensor_output(&mut command, std::time::Duration::from_secs(2))?;
    parse_thermi_cpu_temp(&output.stdout)
}

#[cfg(windows)]
fn thermi_service_running() -> bool {
    use std::ptr::null;
    use windows_sys::Win32::System::Services::{
        CloseServiceHandle, OpenSCManagerA, OpenServiceA, QueryServiceStatus, SC_MANAGER_CONNECT,
        SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_STATUS,
    };
    // Query only: asking for a temperature must never start or restart the Windows service.
    unsafe {
        let manager = OpenSCManagerA(null(), null(), SC_MANAGER_CONNECT);
        if manager.is_null() {
            return false;
        }
        let service = OpenServiceA(
            manager,
            c"thermi-sensors".as_ptr().cast(),
            SERVICE_QUERY_STATUS,
        );
        let mut status: SERVICE_STATUS = std::mem::zeroed();
        let running = !service.is_null()
            && QueryServiceStatus(service, &mut status) != 0
            && status.dwCurrentState == SERVICE_RUNNING;
        if !service.is_null() {
            CloseServiceHandle(service);
        }
        CloseServiceHandle(manager);
        running
    }
}

#[cfg(windows)]
fn parse_thermi_cpu_temp(data: &[u8]) -> Option<f32> {
    let report: serde_json::Value = serde_json::from_slice(data).ok()?;
    let value = report
        .get("values")?
        .as_array()?
        .iter()
        .find(|sensor| {
            sensor.get("id").and_then(serde_json::Value::as_str) == Some("cpu.temperature")
        })?
        .get("value")?
        .as_f64()? as f32;
    (1.0..130.0).contains(&value).then_some(value)
}

#[cfg(all(test, windows))]
#[test]
fn thermi_cpu_metric_requires_a_real_reading() {
    assert_eq!(parse_thermi_cpu_temp(br#"{"values":[{"id":"gpu.temperature","value":70},{"id":"cpu.temperature","value":46.5}]}"#), Some(46.5));
    assert_eq!(
        parse_thermi_cpu_temp(br#"{"values":[{"id":"cpu.temperature","value":null}]}"#),
        None
    );
}

#[cfg(not(windows))]
fn query_thermi_cpu_temp() -> Option<f32> {
    None
}

/// Queries LibreHardwareMonitor / OpenHardwareMonitor WMI namespaces (if running) with CREATE_NO_WINDOW.
#[cfg(windows)]
fn query_wmi_cpu_temp() -> Option<f32> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let script = r#"
foreach ($ns in @('root/LibreHardwareMonitor','root/OpenHardwareMonitor')) {
  $s = Get-CimInstance -Namespace $ns -ClassName Sensor -ErrorAction SilentlyContinue |
    Where-Object { $_.SensorType -eq 'Temperature' -and ($_.Name -match 'Tctl|Tdie|Package|CPU') } |
    Select-Object -First 1
  if ($s -and $s.Value -gt 1) { [Console]::WriteLine($s.Value); exit 0 }
}
$cpuZone = Get-CimInstance -Namespace root/wmi -ClassName MSAcpi_ThermalZoneTemperature -ErrorAction SilentlyContinue |
  Where-Object { $_.InstanceName -match '(?i)(CPU|PROC)' -and $_.CurrentTemperature -gt 2731 } |
  Sort-Object CurrentTemperature -Descending | Select-Object -First 1
if ($cpuZone) { [Console]::WriteLine(($cpuZone.CurrentTemperature / 10.0) - 273.15) }
"#;

    let mut cmd = Command::new("powershell.exe");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-WindowStyle",
        "Hidden",
        "-Command",
        script,
    ])
    .creation_flags(CREATE_NO_WINDOW);
    let output = capture_sensor_output(&mut cmd, std::time::Duration::from_secs(4))?;
    let text = String::from_utf8_lossy(&output.stdout);
    let val = text.trim().replace(',', ".").parse::<f32>().ok()?;
    if val > 1.0 && val < 130.0 {
        Some(val)
    } else {
        None
    }
}

#[cfg(not(windows))]
fn query_wmi_cpu_temp() -> Option<f32> {
    None
}

fn active_providers(sys: &System) -> Vec<String> {
    let mut providers = Vec::new();
    for name in ["chatgpt", "antigravity", "claude"] {
        let exe = format!("{name}.exe");
        if sys
            .processes()
            .values()
            .any(|p| p.name().to_string_lossy().eq_ignore_ascii_case(&exe))
            && (name != "chatgpt" || chatgpt_has_window(sys))
        {
            providers.push(name.to_string());
        }
    }
    providers
}

#[cfg(windows)]
fn chatgpt_has_window(sys: &System) -> bool {
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowThreadProcessId, IsWindowVisible,
    };

    struct Probe<'a> {
        system: &'a System,
        found: bool,
    }
    unsafe extern "system" fn inspect(window: HWND, context: LPARAM) -> BOOL {
        // EnumWindows calls this synchronously while Probe is alive.
        let probe = unsafe { &mut *(context as *mut Probe<'_>) };
        let mut process_id = 0;
        if unsafe { IsWindowVisible(window) } != 0 {
            unsafe {
                GetWindowThreadProcessId(window, &mut process_id);
            }
            if probe
                .system
                .process(sysinfo::Pid::from_u32(process_id))
                .is_some_and(|process| {
                    process
                        .name()
                        .to_string_lossy()
                        .eq_ignore_ascii_case("chatgpt.exe")
                })
            {
                probe.found = true;
                return 0;
            }
        }
        1
    }
    let mut probe = Probe {
        system: sys,
        found: false,
    };
    unsafe {
        EnumWindows(Some(inspect), (&mut probe as *mut Probe<'_>) as LPARAM);
    }
    probe.found
}

#[cfg(not(windows))]
fn chatgpt_has_window(_sys: &System) -> bool {
    true
}

fn append_quota_readings(
    source: Option<&ExternalAiQuotaFile>,
    providers: &[String],
    now: u64,
    readings: &mut Vec<SensorReading>,
) {
    const QUOTA_MAX_AGE: u64 = 15 * 60;
    const QUOTA_RETRY_GRACE: u64 = 60;

    for provider in providers {
        let status = source.and_then(|source| source.sync_status.get(provider));
        let fresh = status.filter(|status| {
            let max_age = if status.error.is_some() {
                QUOTA_RETRY_GRACE
            } else {
                QUOTA_MAX_AGE
            };
            status.checked_at > 0 && now.saturating_sub(status.checked_at) <= max_age
        });
        let error = status
            .filter(|status| {
                now.saturating_sub(status.last_attempt_at.unwrap_or(status.checked_at))
                    <= QUOTA_MAX_AGE
            })
            .and_then(|status| status.error.as_deref());
        let message = match error {
            Some(error) if error.contains("Bad Gateway") => "Ошибка 502",
            Some(error) if error.contains("location") => "Регион",
            Some("Claude Code usage cache is missing or stale" | "Claude account changed") => {
                "Ожидание"
            }
            Some(_) => "Ошибка API",
            None => "Ожидание",
        };
        let mut push = |field: &str, reading: Option<(f32, &str, Option<String>)>| {
            let (value, unit, display_text) = reading.unwrap_or((0.0, "", Some(message.into())));
            readings.push(SensorReading {
                id: format!("ai.{provider}.{field}"),
                name: format!("{provider} · {field}"),
                category: SensorCategory::Ai,
                value,
                unit: unit.into(),
                display_text,
            });
        };
        let periods: &[&str] = match provider.as_str() {
            "antigravity" => &[
                "short",
                "weekly",
                "monthly",
                "claude_gpt_short",
                "claude_gpt_weekly",
            ],
            "chatgpt" => &["short", "weekly", "monthly"],
            "claude" => &["short", "weekly"],
            _ => continue,
        };
        for &period in periods {
            let prefix = if period == "short" {
                String::new()
            } else {
                format!("{period}_")
            };
            let percent_key = if period == "short" {
                "remaining_pct".into()
            } else {
                format!("{prefix}pct")
            };
            let source = source.zip(fresh);
            let reset_at = source
                .filter(|(_, sync)| sync.has(&format!("{period}_timer")))
                .and_then(|(file, _)| {
                    file.values
                        .get(&format!("{provider}_{prefix}reset_at_unix"))
                })
                .and_then(serde_json::Value::as_u64)
                .filter(|reset| *reset > 0);
            let percent = source
                .filter(|(_, sync)| sync.has(period))
                .filter(|_| reset_at.is_none_or(|reset| reset > now))
                .and_then(|(file, _)| file.values.get(&format!("{provider}_{percent_key}")))
                .and_then(serde_json::Value::as_f64)
                .filter(|value| (0.0..=100.0).contains(value))
                .map(|value| value as f32);
            let timer = reset_at
                .filter(|reset| *reset > now)
                .map(|reset| format_quota_timer(reset - now));
            let summary = percent.map(|value| {
                let text = match &timer {
                    Some((_, timer)) => format!("{value:.0}% · {timer}"),
                    None => format!("{value:.0}%"),
                };
                (value, "%", Some(text))
            });
            push(period, summary);
            if !period.starts_with("claude_gpt_") {
                push(
                    &format!("{prefix}pct"),
                    percent.map(|value| (value, "%", None)),
                );
                push(
                    &format!("{prefix}reset"),
                    timer.map(|(minutes, text)| (minutes, "m", Some(text))),
                );
            }
        }
    }
}

fn format_quota_timer(secs_left: u64) -> (f32, String) {
    let hours = secs_left / 3600;
    let text = if hours >= 24 {
        format!("{}д {:02}ч", hours / 24, hours % 24)
    } else {
        format!("{hours:02}:{:02}", (secs_left % 3600) / 60)
    };
    (secs_left as f32 / 60.0, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_running_services_with_fresh_worker_metadata_supply_quota_values() {
        let ext: ExternalAiQuotaFile = serde_json::from_value(serde_json::json!({
            "_sync": {
                "chatgpt": {"checked_at":1000,"short":true,"short_timer":true,"monthly":true},
                "antigravity": {"checked_at":1000,"weekly":true,"claude_gpt_short":true}
            },
            "chatgpt_remaining_pct":17,
            "chatgpt_reset_at_unix":1300,
            "chatgpt_monthly_pct":44,
            "antigravity_weekly_pct":42,
            "antigravity_claude_gpt_short_pct":100,
            "claude_remaining_pct":99
        }))
        .unwrap();
        let mut snapshot = SensorSnapshot::default();
        append_quota_readings(
            Some(&ext),
            &["chatgpt".into(), "antigravity".into(), "claude".into()],
            1000,
            &mut snapshot.readings,
        );
        assert_eq!(snapshot.value_of("ai.chatgpt.pct"), Some(17.0));
        assert_eq!(
            snapshot
                .get("ai.chatgpt.short")
                .unwrap()
                .display_text
                .as_deref(),
            Some("17% · 00:05")
        );
        assert_eq!(
            snapshot
                .get("ai.antigravity.weekly")
                .unwrap()
                .display_text
                .as_deref(),
            Some("42%")
        );
        assert_eq!(
            snapshot
                .get("ai.antigravity.claude_gpt_short")
                .unwrap()
                .unit,
            "%"
        );
        assert_eq!(snapshot.get("ai.chatgpt.monthly").unwrap().value, 44.0);
        assert!(snapshot.get("ai.claude.short").unwrap().unit.is_empty());

        let mut readings = Vec::new();
        append_quota_readings(Some(&ext), &[], 1000, &mut readings);
        assert!(readings.is_empty());
        append_quota_readings(Some(&ext), &["chatgpt".into()], 3000, &mut readings);
        assert!(readings.iter().all(|reading| reading.unit.is_empty()));
    }

    #[test]
    fn quota_retries_keep_valid_values_for_a_bounded_time() {
        let ext: ExternalAiQuotaFile = serde_json::from_value(serde_json::json!({
            "_sync": {
                "chatgpt": {
                    "checked_at": 1000, "last_attempt_at": 1020, "error": "TimeoutError",
                    "short": true, "short_timer": true, "weekly": true,
                }
            },
            "chatgpt_remaining_pct": 17,
            "chatgpt_reset_at_unix": 1040,
            "chatgpt_weekly_pct": 42,
        }))
        .unwrap();
        let sample = |now| {
            let mut snapshot = SensorSnapshot::default();
            append_quota_readings(Some(&ext), &["chatgpt".into()], now, &mut snapshot.readings);
            snapshot
        };
        let retrying = sample(1020);
        assert_eq!(retrying.get("ai.chatgpt.pct").unwrap().unit, "%");
        assert_eq!(retrying.get("ai.chatgpt.reset").unwrap().unit, "m");
        let reset_passed = sample(1040);
        assert!(reset_passed.get("ai.chatgpt.pct").unwrap().unit.is_empty());
        assert!(reset_passed
            .get("ai.chatgpt.reset")
            .unwrap()
            .unit
            .is_empty());
        assert_eq!(reset_passed.value_of("ai.chatgpt.weekly_pct"), Some(42.0));
        let grace_elapsed = sample(1061);
        let weekly = grace_elapsed.get("ai.chatgpt.weekly_pct").unwrap();
        assert!(weekly.unit.is_empty());
        assert_eq!(weekly.display_text.as_deref(), Some("Ошибка API"));
    }

    #[test]
    fn no_file_does_not_invent_a_quota() {
        let mut readings = Vec::new();
        append_quota_readings(None, &["chatgpt".into()], 1000, &mut readings);
        assert!(readings.iter().all(|reading| reading.unit.is_empty()));
    }
}
