//! Wireless peripheral battery monitor (USB every 5 seconds, Bluetooth every minute):
//! - Universal Bluetooth (BLE & Classic) via Windows PnP `DEVPKEY_Bluetooth_Battery`
//! - Universal XInput / Xbox Wireless Adapter gamepads via `xinput1_4.dll` (`XInputGetBatteryInformation`)
//! - 2.4 GHz USB HID dongles via native Windows HID (`HidP_GetCaps` + `OVERLAPPED` `WriteFile`/`ReadFile`):
//!   - MCHOSE wireless mice (`0x3837`: 1014, 1016, 1018, 102C, 102D, 4028, 1015 — Report 0x4D)
//!   - MCHOSE wireless headsets (`0x3837`: 6011, 6013, 6045 — Report 0x55 MC protocol)
//!   - MCHOSE / Compx wireless keyboards (`0x3837:3033`, `0x41E4:2001` — GLW 0x55 / Compx 0x08)
//!   - Logitech Lightspeed / Bolt / Unifying (`0x046D` — HID++ 2.0)
//!   - Razer HyperSpeed (`0x1532` — 90-byte feature report)
//!   - SteelSeries Wireless (`0x1038`)
//!   - Sony DualSense / DualShock 4 (`0x054C`)
//!   - Compx / CX52850 / Nordic 2.4 GHz mice (`0x3554`, `0x25A7`, `0x373B`, `0x41E4`)

use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

const POLL_INTERVAL: Duration = Duration::from_secs(5); // 5s fast USB HID poll so charger plug-in updates almost immediately
const BT_POLL_INTERVAL: Duration = Duration::from_secs(60); // Bluetooth PowerShell runs on its own background thread every 60s

fn max_missed_polls_for(kind: &str) -> u16 {
    match kind {
        // Keyboards frequently enter 2.4 GHz RF sleep while watching video / gaming on mouse
        "keyboard" => 120, // ~10 minutes of continuous silence before hiding
        "headset" => 3,    // ~15s
        _ => 4,            // ~20s for mice/gamepads
    }
}

#[derive(Debug, Clone)]
struct CachedBattery {
    battery: WirelessBattery,
    missed: u16,
}

static SCAN_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static SHARED_BATTERIES: OnceLock<Mutex<Vec<CachedBattery>>> = OnceLock::new();
static BT_CACHE: OnceLock<Mutex<(Option<Instant>, Vec<WirelessBattery>)>> = OnceLock::new();
static BT_INFLIGHT: OnceLock<Arc<std::sync::atomic::AtomicBool>> = OnceLock::new();

fn bt_cache() -> &'static Mutex<(Option<Instant>, Vec<WirelessBattery>)> {
    BT_CACHE.get_or_init(|| Mutex::new((None, Vec::new())))
}

fn bt_inflight() -> &'static Arc<std::sync::atomic::AtomicBool> {
    BT_INFLIGHT.get_or_init(|| Arc::new(std::sync::atomic::AtomicBool::new(false)))
}

fn keyboard_cache_path() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("APPDATA")?;
    Some(
        std::path::PathBuf::from(base)
            .join("com.thermalright.lcd.controller")
            .join("wireless_kbd_cache.json"),
    )
}

fn load_keyboard_cache() -> Vec<WirelessBattery> {
    let Some(path) = keyboard_cache_path() else {
        return Vec::new();
    };
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<WirelessBattery>>(&s).ok())
        .unwrap_or_default()
}

fn save_keyboard_cache(batteries: &[WirelessBattery]) {
    let kbds: Vec<&WirelessBattery> = batteries.iter().filter(|b| b.kind == "keyboard").collect();
    if kbds.is_empty() {
        return;
    }
    if let Some(path) = keyboard_cache_path() {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string(&kbds) {
            if std::fs::read_to_string(&path).ok().as_ref() != Some(&json) {
                let _ = std::fs::write(path, json);
            }
        }
    }
}

fn scan_lock() -> &'static Mutex<()> {
    SCAN_LOCK.get_or_init(|| Mutex::new(()))
}

fn shared_batteries() -> &'static Mutex<Vec<CachedBattery>> {
    SHARED_BATTERIES.get_or_init(|| Mutex::new(Vec::new()))
}

fn current_cached_batteries() -> Vec<WirelessBattery> {
    shared_batteries()
        .lock()
        .map(|list| list.iter().map(|c| c.battery.clone()).collect())
        .unwrap_or_default()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WirelessBattery {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub percent: f32,
    pub charging: bool,
    pub source: String,
}

pub fn device_emoji(kind: &str) -> &'static str {
    match kind {
        "mouse" => "🖱️",
        "keyboard" => "⌨️",
        "headset" => "🎧",
        "gamepad" => "🎮",
        _ => "🔋",
    }
}

pub fn classify_device_kind(vid: u16, pid: u16, name: &str) -> &'static str {
    let lower = name.to_lowercase();
    if vid == 0x054C
        || lower.contains("gamepad")
        || lower.contains("controller")
        || lower.contains("xbox")
        || lower.contains("dualsense")
        || lower.contains("dualshock")
        || lower.contains("геймпад")
    {
        return "gamepad";
    }
    if (vid == 0x3837 && matches!(pid, 0x6011 | 0x6013 | 0x6044 | 0x6045))
        || lower.contains("headset")
        || lower.contains("headphone")
        || lower.contains("arctis")
        || lower.contains("barracuda")
        || lower.contains("airpods")
        || lower.contains("buds")
        || lower.contains("pods")
        || lower.contains("mchose x9")
        || lower.contains("наушн")
    {
        return "headset";
    }
    if (vid == 0x41E4 && pid == 0x2001)
        || (vid == 0x3837 && pid == 0x3033)
        || lower.contains("keyboard")
        || lower.contains("kbd")
        || lower.contains("f75")
        || lower.contains("f87")
        || lower.contains("f99")
        || lower.contains("k99")
        || lower.contains("g75")
        || lower.contains("клавиатур")
    {
        return "keyboard";
    }
    if (vid == 0x3837
        && matches!(
            pid,
            0x1014 | 0x1015 | 0x1016 | 0x1018 | 0x102C | 0x102D | 0x4028 | 0x4033
        ))
        || lower.contains("mouse")
        || lower.contains("superlight")
        || lower.contains("viper")
        || lower.contains("deathadder")
        || lower.contains("g502")
        || lower.contains("a7 ")
        || lower.contains("мыш")
    {
        return "mouse";
    }
    "device"
}

// Captured by the worker closure, including on thread creation failure or panic.
struct PollGuard(Arc<std::sync::atomic::AtomicBool>);
impl Drop for PollGuard {
    fn drop(&mut self) {
        self.0.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

pub struct WirelessBatteryMonitor {
    last_poll: Option<Instant>,
    inflight: Arc<std::sync::atomic::AtomicBool>,
}

impl Default for WirelessBatteryMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl WirelessBatteryMonitor {
    pub fn new() -> Self {
        Self {
            last_poll: None,
            inflight: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        }
    }

    pub fn force_refresh(&mut self) {
        self.last_poll = None;
    }

    /// Returns cached wireless device batteries; triggers a background refresh at most once per POLL_INTERVAL.
    pub fn sample(&mut self, active: bool) -> Vec<WirelessBattery> {
        if !active {
            return current_cached_batteries();
        }

        let due = self.last_poll.is_none_or(|t| t.elapsed() >= POLL_INTERVAL);
        if due
            && self
                .inflight
                .compare_exchange(
                    false,
                    true,
                    std::sync::atomic::Ordering::SeqCst,
                    std::sync::atomic::Ordering::SeqCst,
                )
                .is_ok()
        {
            self.last_poll = Some(Instant::now());
            let guard = PollGuard(Arc::clone(&self.inflight));
            let _ = std::thread::Builder::new()
                .name("wireless-battery-poll".into())
                .spawn(move || {
                    let _ = scan_all_wireless_batteries();
                    drop(guard);
                });
        }

        current_cached_batteries()
    }
}

pub fn scan_all_wireless_batteries() -> Vec<WirelessBattery> {
    let _guard = scan_lock().lock().unwrap_or_else(|e| e.into_inner());
    #[cfg(windows)]
    let fresh: Vec<WirelessBattery> = {
        let mut results = Vec::new();
        let (hid_items, present_kbd_ids) = win::read_hid_dongle_batteries();
        results.extend(hid_items.iter().cloned());
        results.extend(win::read_xinput_gamepads());

        // If a known keyboard USB dongle is physically plugged in right now but didn't answer yet
        // (e.g. deep 2.4 GHz RF sleep at startup), seed it immediately from the last-known keyboard cache.
        static SEEDED: OnceLock<()> = OnceLock::new();
        if !present_kbd_ids.is_empty() && SEEDED.set(()).is_ok() {
            let already_have_kbd =
                |id: &str, list: &[WirelessBattery]| list.iter().any(|b| b.id == id);
            let cached_kbds = load_keyboard_cache();
            for kbd in cached_kbds {
                if present_kbd_ids.contains(&kbd.id) && !already_have_kbd(&kbd.id, &results) {
                    results.push(WirelessBattery {
                        charging: false,
                        ..kbd
                    });
                }
            }
        }

        save_keyboard_cache(&hid_items);

        // Kick off slow Bluetooth PowerShell scan asynchronously so it NEVER blocks USB HID startup!
        let bt_items = if let Ok(guard) = bt_cache().lock() {
            let due = guard.0.is_none_or(|t| t.elapsed() >= BT_POLL_INTERVAL);
            let cached = guard.1.clone();
            drop(guard);
            if due
                && bt_inflight()
                    .compare_exchange(
                        false,
                        true,
                        std::sync::atomic::Ordering::SeqCst,
                        std::sync::atomic::Ordering::SeqCst,
                    )
                    .is_ok()
            {
                let guard = PollGuard(Arc::clone(bt_inflight()));
                let _ = std::thread::Builder::new()
                    .name("bt-battery-poll".into())
                    .spawn(move || {
                        let fresh_bt = win::read_bluetooth_batteries();
                        if let Ok(mut g) = bt_cache().lock() {
                            g.0 = Some(Instant::now());
                            g.1 = fresh_bt.clone();
                        }
                        if !fresh_bt.is_empty() {
                            if let Ok(mut slot) = shared_batteries().lock() {
                                for item in fresh_bt {
                                    if let Some(existing) =
                                        slot.iter_mut().find(|c| c.battery.id == item.id)
                                    {
                                        existing.battery = item;
                                        existing.missed = 0;
                                    } else {
                                        slot.push(CachedBattery {
                                            battery: item,
                                            missed: 0,
                                        });
                                    }
                                }
                            }
                        }
                        drop(guard);
                    });
            }
            cached
        } else {
            Vec::new()
        };
        results.extend(bt_items);

        let mut by_id: std::collections::HashMap<String, WirelessBattery> =
            std::collections::HashMap::new();
        let mut order: Vec<String> = Vec::new();
        for item in results {
            if let Some(existing) = by_id.get_mut(&item.id) {
                if item.charging && !existing.charging {
                    *existing = item;
                }
            } else {
                order.push(item.id.clone());
                by_id.insert(item.id.clone(), item);
            }
        }
        order
            .into_iter()
            .filter_map(|id| by_id.remove(&id))
            .collect()
    };
    #[cfg(not(windows))]
    let fresh: Vec<WirelessBattery> = Vec::new();

    if let Ok(mut slot) = shared_batteries().lock() {
        let merged = merge_readings(&slot, &fresh);
        *slot = merged;
        return slot.iter().map(|c| c.battery.clone()).collect();
    }
    fresh
}

fn merge_readings(slot: &[CachedBattery], fresh: &[WirelessBattery]) -> Vec<CachedBattery> {
    let mut merged: Vec<CachedBattery> = Vec::new();
    let mut seen = std::collections::HashSet::new();

    // Update existing devices in stable order; keep transient misses up to MAX_MISSED_POLLS
    for prev in slot.iter() {
        if let Some(updated) = fresh.iter().find(|f| f.id == prev.battery.id) {
            seen.insert(updated.id.clone());
            merged.push(CachedBattery {
                battery: updated.clone(),
                missed: 0,
            });
        } else if prev.missed + 1 < max_missed_polls_for(&prev.battery.kind) {
            seen.insert(prev.battery.id.clone());
            merged.push(CachedBattery {
                battery: WirelessBattery {
                    charging: false,
                    ..prev.battery.clone()
                },
                missed: prev.missed + 1,
            });
        }
    }
    // Append any newly discovered devices
    for item in fresh {
        if seen.insert(item.id.clone()) {
            merged.push(CachedBattery {
                battery: item.clone(),
                missed: 0,
            });
        }
    }
    merged
}

fn slugify(raw: &str) -> String {
    let mut slug = String::new();
    let mut last_dash = false;
    for ch in raw.chars() {
        if ch.is_alphanumeric() {
            slug.extend(ch.to_lowercase());
            last_dash = false;
        } else if !last_dash && !slug.is_empty() {
            slug.push('_');
            last_dash = true;
        }
        if slug.chars().count() >= 28 {
            break;
        }
    }
    let trimmed = slug.trim_matches('_').to_string();
    if trimmed.is_empty() {
        "device".into()
    } else {
        trimmed
    }
}

#[cfg(windows)]
mod win {
    use super::{slugify, WirelessBattery};
    use std::ffi::{c_void, CString};
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::ptr;

    use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};

    // -------------------------------------------------------------------------
    // 1. Universal XInput / Xbox Wireless Adapter Gamepads (`xinput1_4.dll`)
    // -------------------------------------------------------------------------
    const BATTERY_DEVTYPE_GAMEPAD: u8 = 0x00;
    const BATTERY_TYPE_DISCONNECTED: u8 = 0x00;
    const BATTERY_TYPE_WIRED: u8 = 0x01;
    const BATTERY_LEVEL_EMPTY: u8 = 0x00;
    const BATTERY_LEVEL_LOW: u8 = 0x01;
    const BATTERY_LEVEL_MEDIUM: u8 = 0x02;
    const BATTERY_LEVEL_FULL: u8 = 0x03;

    #[repr(C)]
    struct XInputBatteryInfo {
        battery_type: u8,
        battery_level: u8,
    }

    type FnXInputGetBatteryInformation =
        unsafe extern "system" fn(u32, u8, *mut XInputBatteryInfo) -> u32;

    pub fn read_xinput_gamepads() -> Vec<WirelessBattery> {
        let mut out = Vec::new();
        let candidates = [
            r"C:\Windows\System32\xinput1_4.dll",
            r"C:\Windows\System32\xinput1_3.dll",
        ];
        let mut lib: HMODULE = ptr::null_mut();
        for path in candidates {
            let Ok(cpath) = CString::new(path) else {
                continue;
            };
            lib = unsafe { LoadLibraryA(cpath.as_ptr().cast()) };
            if !lib.is_null() {
                break;
            }
        }
        if lib.is_null() {
            return out;
        }

        unsafe {
            if let Some(sym) = GetProcAddress(lib, c"XInputGetBatteryInformation".as_ptr().cast()) {
                let get_bat: FnXInputGetBatteryInformation = std::mem::transmute(sym);
                for idx in 0..4u32 {
                    let mut info = XInputBatteryInfo {
                        battery_type: 0,
                        battery_level: 0,
                    };
                    if get_bat(idx, BATTERY_DEVTYPE_GAMEPAD, &mut info) == 0
                        && info.battery_type != BATTERY_TYPE_DISCONNECTED
                        && info.battery_type != BATTERY_TYPE_WIRED
                    {
                        let pct = match info.battery_level {
                            BATTERY_LEVEL_EMPTY => 5.0,
                            BATTERY_LEVEL_LOW => 25.0,
                            BATTERY_LEVEL_MEDIUM => 65.0,
                            BATTERY_LEVEL_FULL => 100.0,
                            _ => 50.0,
                        };
                        out.push(WirelessBattery {
                            id: format!("battery.gamepad_{}", idx + 1),
                            name: format!("Геймпад #{}", idx + 1),
                            kind: "gamepad".into(),
                            percent: pct,
                            charging: false,
                            source: "XInput / Dongle".into(),
                        });
                    }
                }
            }
            FreeLibrary(lib);
        }
        out
    }

    // -------------------------------------------------------------------------
    // 2. Universal Bluetooth Devices (`DEVPKEY_Bluetooth_Battery` via PnP)
    // -------------------------------------------------------------------------
    pub fn read_bluetooth_batteries() -> Vec<WirelessBattery> {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let script = r#"
$ErrorActionPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
$key = '{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2'
$items = @()
$devs = Get-PnpDevice -Class Bluetooth -Status OK
foreach ($d in $devs) {
    $prop = Get-PnpDeviceProperty -InstanceId $d.InstanceId -KeyName $key
    if ($prop -and $null -ne $prop.Data) {
        $val = [int]$prop.Data
        if ($val -ge 0 -and $val -le 100) {
            $name = if ($d.FriendlyName) { [string]$d.FriendlyName } else { 'Bluetooth' }
            $items += [ordered]@{ name = $name; pct = $val }
        }
    }
}
if ($items.Count -eq 0) { Write-Output '[]' } else { ConvertTo-Json -InputObject @($items) -Compress }
"#;
        let Ok(output) = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-Command",
                script,
            ])
            .stdin(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        else {
            return Vec::new();
        };
        if !output.status.success() {
            return Vec::new();
        }
        let raw = String::from_utf8_lossy(&output.stdout);
        let trimmed = raw.trim().trim_start_matches('\u{feff}');
        if trimmed.is_empty() || trimmed == "null" {
            return Vec::new();
        }

        #[derive(serde::Deserialize)]
        struct RawBt {
            name: String,
            pct: f32,
        }
        let list: Vec<RawBt> = serde_json::from_str(trimmed).unwrap_or_default();
        list.into_iter()
            .map(|b| {
                let kind = super::classify_device_kind(0, 0, &b.name).to_string();
                WirelessBattery {
                    id: format!("battery.bt_{}", slugify(&b.name)),
                    name: b.name,
                    kind,
                    percent: b.pct.clamp(0.0, 100.0),
                    charging: false,
                    source: "Bluetooth".into(),
                }
            })
            .collect()
    }

    // -------------------------------------------------------------------------
    // 3. 2.4 GHz USB HID Dongles via `HidP_GetCaps` + OVERLAPPED `WriteFile`/`ReadFile`
    // -------------------------------------------------------------------------
    const DIGCF_PRESENT: u32 = 0x0000_0002;
    const DIGCF_DEVICEINTERFACE: u32 = 0x0000_0010;
    const GENERIC_READ: u32 = 0x8000_0000;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const FILE_SHARE_READ: u32 = 0x0000_0001;
    const FILE_SHARE_WRITE: u32 = 0x0000_0002;
    const OPEN_EXISTING: u32 = 3;
    const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;
    const INVALID_HANDLE: *mut c_void = -1isize as *mut c_void;
    const ERROR_IO_PENDING: u32 = 997;
    const WAIT_OBJECT_0: u32 = 0;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    #[repr(C)]
    struct SpDeviceInterfaceData {
        cb_size: u32,
        interface_class_guid: Guid,
        flags: u32,
        reserved: usize,
    }

    #[repr(C)]
    struct HiddAttributes {
        size: u32,
        vendor_id: u16,
        product_id: u16,
        version_number: u16,
    }

    #[repr(C)]
    #[derive(Default)]
    struct HidpCaps {
        usage: u16,
        usage_page: u16,
        input_report_byte_length: u16,
        output_report_byte_length: u16,
        feature_report_byte_length: u16,
        reserved: [u16; 17],
        number_link_collection_nodes: u16,
        number_input_button_caps: u16,
        number_input_value_caps: u16,
        number_input_data_indices: u16,
        number_output_button_caps: u16,
        number_output_value_caps: u16,
        number_output_data_indices: u16,
        number_feature_button_caps: u16,
        number_feature_value_caps: u16,
        number_feature_data_indices: u16,
    }

    #[repr(C)]
    struct Overlapped {
        internal: usize,
        internal_high: usize,
        offset: u32,
        offset_high: u32,
        h_event: *mut c_void,
    }

    #[link(name = "hid")]
    extern "system" {
        fn HidD_GetHidGuid(hid_guid: *mut Guid);
        fn HidD_GetAttributes(hid_device: *mut c_void, attributes: *mut HiddAttributes) -> u8;
        fn HidD_GetProductString(hid_device: *mut c_void, buffer: *mut c_void, len: u32) -> u8;
        fn HidD_GetPreparsedData(hid_device: *mut c_void, preparsed: *mut *mut c_void) -> u8;
        fn HidD_FreePreparsedData(preparsed: *mut c_void) -> u8;
        fn HidD_FlushQueue(hid_device: *mut c_void) -> u8;
        fn HidD_SetFeature(hid_device: *mut c_void, report: *const u8, len: u32) -> u8;
        fn HidD_GetFeature(hid_device: *mut c_void, report: *mut u8, len: u32) -> u8;
        fn HidD_GetInputReport(hid_device: *mut c_void, report: *mut u8, len: u32) -> u8;
        fn HidP_GetCaps(preparsed: *mut c_void, caps: *mut HidpCaps) -> i32;
    }

    #[link(name = "setupapi")]
    extern "system" {
        fn SetupDiGetClassDevsW(
            class_guid: *const Guid,
            enumerator: *const u16,
            hwnd_parent: *mut c_void,
            flags: u32,
        ) -> *mut c_void;
        fn SetupDiEnumDeviceInterfaces(
            device_info_set: *mut c_void,
            device_info_data: *mut c_void,
            interface_class_guid: *const Guid,
            member_index: u32,
            device_interface_data: *mut SpDeviceInterfaceData,
        ) -> i32;
        fn SetupDiGetDeviceInterfaceDetailW(
            device_info_set: *mut c_void,
            device_interface_data: *mut SpDeviceInterfaceData,
            device_interface_detail_data: *mut c_void,
            device_interface_detail_data_size: u32,
            required_size: *mut u32,
            device_info_data: *mut c_void,
        ) -> i32;
        fn SetupDiDestroyDeviceInfoList(device_info_set: *mut c_void) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateFileW(
            file_name: *const u16,
            desired_access: u32,
            share_mode: u32,
            security_attributes: *mut c_void,
            creation_disposition: u32,
            flags_and_attributes: u32,
            template_file: *mut c_void,
        ) -> *mut c_void;
        fn CreateEventW(
            attrs: *mut c_void,
            manual_reset: i32,
            initial_state: i32,
            name: *const u16,
        ) -> *mut c_void;
        fn WriteFile(
            handle: *mut c_void,
            buf: *const u8,
            len: u32,
            written: *mut u32,
            overlapped: *mut Overlapped,
        ) -> i32;
        fn ReadFile(
            handle: *mut c_void,
            buf: *mut u8,
            len: u32,
            read: *mut u32,
            overlapped: *mut Overlapped,
        ) -> i32;
        fn WaitForSingleObject(handle: *mut c_void, ms: u32) -> u32;
        fn GetOverlappedResult(
            handle: *mut c_void,
            overlapped: *mut Overlapped,
            transferred: *mut u32,
            wait: i32,
        ) -> i32;
        fn CancelIoEx(handle: *mut c_void, overlapped: *mut Overlapped) -> i32;
        fn GetLastError() -> u32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }

    unsafe fn hid_write_timeout(handle: *mut c_void, data: &[u8], timeout_ms: u32) -> bool {
        let ev = CreateEventW(ptr::null_mut(), 1, 0, ptr::null());
        if ev.is_null() {
            return false;
        }
        let mut ov = Overlapped {
            internal: 0,
            internal_high: 0,
            offset: 0,
            offset_high: 0,
            h_event: ev,
        };
        let mut written = 0u32;
        let ok = WriteFile(
            handle,
            data.as_ptr(),
            data.len() as u32,
            &mut written,
            &mut ov,
        ) != 0;
        let success = if ok {
            true
        } else if GetLastError() == ERROR_IO_PENDING {
            if WaitForSingleObject(ev, timeout_ms) == WAIT_OBJECT_0 {
                GetOverlappedResult(handle, &mut ov, &mut written, 0) != 0
            } else {
                CancelIoEx(handle, &mut ov);
                // Cancellation is asynchronous. Keep the event, buffer and OVERLAPPED alive.
                GetOverlappedResult(handle, &mut ov, &mut written, 1);
                false
            }
        } else {
            false
        };
        CloseHandle(ev);
        success && written as usize == data.len()
    }

    unsafe fn hid_read_timeout(handle: *mut c_void, buf: &mut [u8], timeout_ms: u32) -> usize {
        let ev = CreateEventW(ptr::null_mut(), 1, 0, ptr::null());
        if ev.is_null() {
            return 0;
        }
        let mut ov = Overlapped {
            internal: 0,
            internal_high: 0,
            offset: 0,
            offset_high: 0,
            h_event: ev,
        };
        let mut read = 0u32;
        let ok = ReadFile(
            handle,
            buf.as_mut_ptr(),
            buf.len() as u32,
            &mut read,
            &mut ov,
        ) != 0;
        let n = if ok {
            read as usize
        } else if GetLastError() == ERROR_IO_PENDING {
            if WaitForSingleObject(ev, timeout_ms) == WAIT_OBJECT_0 {
                if GetOverlappedResult(handle, &mut ov, &mut read, 0) != 0 {
                    read as usize
                } else {
                    0
                }
            } else {
                CancelIoEx(handle, &mut ov);
                // Cancellation is asynchronous. Keep the event, buffer and OVERLAPPED alive.
                GetOverlappedResult(handle, &mut ov, &mut read, 1);
                0
            }
        } else {
            0
        };
        CloseHandle(ev);
        n
    }

    unsafe fn get_hid_caps(handle: *mut c_void) -> Option<HidpCaps> {
        let mut preparsed: *mut c_void = ptr::null_mut();
        if HidD_GetPreparsedData(handle, &mut preparsed) == 0 || preparsed.is_null() {
            return None;
        }
        let mut caps = HidpCaps::default();
        let ok = HidP_GetCaps(preparsed, &mut caps) >= 0;
        HidD_FreePreparsedData(preparsed);
        ok.then_some(caps)
    }

    pub fn read_hid_dongle_batteries() -> (Vec<WirelessBattery>, std::collections::HashSet<String>)
    {
        let mut results = Vec::new();
        let mut found_vid_pid = std::collections::HashSet::new();
        let mut present_kbd_ids = std::collections::HashSet::new();

        unsafe {
            let mut hid_guid = Guid {
                data1: 0,
                data2: 0,
                data3: 0,
                data4: [0; 8],
            };
            HidD_GetHidGuid(&mut hid_guid);

            let dev_info = SetupDiGetClassDevsW(
                &hid_guid,
                ptr::null(),
                ptr::null_mut(),
                DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
            );
            if dev_info == INVALID_HANDLE || dev_info.is_null() {
                return (results, present_kbd_ids);
            }

            let mut index = 0u32;
            loop {
                let mut if_data = SpDeviceInterfaceData {
                    cb_size: std::mem::size_of::<SpDeviceInterfaceData>() as u32,
                    interface_class_guid: hid_guid,
                    flags: 0,
                    reserved: 0,
                };
                if SetupDiEnumDeviceInterfaces(
                    dev_info,
                    ptr::null_mut(),
                    &hid_guid,
                    index,
                    &mut if_data,
                ) == 0
                {
                    break;
                }
                index += 1;

                let mut req_size = 0u32;
                SetupDiGetDeviceInterfaceDetailW(
                    dev_info,
                    &mut if_data,
                    ptr::null_mut(),
                    0,
                    &mut req_size,
                    ptr::null_mut(),
                );
                if !(8..=4096).contains(&req_size) {
                    continue;
                }

                let mut buf = vec![0u8; req_size as usize];
                let cb_size: u32 = if std::mem::size_of::<usize>() == 8 {
                    8
                } else {
                    6
                };
                buf[0..4].copy_from_slice(&cb_size.to_le_bytes());

                if SetupDiGetDeviceInterfaceDetailW(
                    dev_info,
                    &mut if_data,
                    buf.as_mut_ptr().cast(),
                    req_size,
                    ptr::null_mut(),
                    ptr::null_mut(),
                ) == 0
                {
                    continue;
                }

                let path_ptr = buf.as_ptr().add(4) as *const u16;
                let handle = CreateFileW(
                    path_ptr,
                    GENERIC_READ | GENERIC_WRITE,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    ptr::null_mut(),
                    OPEN_EXISTING,
                    FILE_FLAG_OVERLAPPED,
                    ptr::null_mut(),
                );
                if handle == INVALID_HANDLE || handle.is_null() {
                    continue;
                }

                let mut attrs = HiddAttributes {
                    size: std::mem::size_of::<HiddAttributes>() as u32,
                    vendor_id: 0,
                    product_id: 0,
                    version_number: 0,
                };
                if HidD_GetAttributes(handle, &mut attrs) != 0 {
                    let vid = attrs.vendor_id;
                    let pid = attrs.product_id;

                    if matches!(
                        vid,
                        0x3837
                            | 0x41E4
                            | 0x046D
                            | 0x1532
                            | 0x054C
                            | 0x1038
                            | 0x3554
                            | 0x25A7
                            | 0x373B
                    ) && !found_vid_pid.contains(&(vid, pid))
                    {
                        if let Some(caps) = get_hid_caps(handle) {
                            // Skip standard keyboard/mouse/consumer interfaces for vendor-page protocols
                            if vid != 0x054C && caps.usage_page < 0xFF00 {
                                CloseHandle(handle);
                                continue;
                            }
                            let product_opt = read_product_name(handle);
                            let product = product_opt
                                .clone()
                                .unwrap_or_else(|| format!("USB {vid:04X}:{pid:04X}"));
                            if super::classify_device_kind(vid, pid, &product) == "keyboard" {
                                let kbd_id = if product_opt.is_some() {
                                    format!("battery.dev_{}", slugify(&product))
                                } else {
                                    format!("battery.usb_{vid:04x}_{pid:04x}")
                                };
                                present_kbd_ids.insert(kbd_id);
                            }
                            let battery = match vid {
                                0x3837 => query_mchose_battery(handle, pid, &caps),
                                0x41E4 => query_compx_or_glw_battery(handle, &caps),
                                0x1532 => query_razer_battery(handle),
                                0x046D => query_logitech_hidpp_battery(handle, &caps),
                                0x054C => query_sony_dualsense_battery(handle),
                                0x1038 => query_steelseries_battery(handle, &caps),
                                0x3554 | 0x25A7 | 0x373B => {
                                    query_compx_or_glw_battery(handle, &caps)
                                }
                                _ => None,
                            };
                            if let Some((pct, charging)) = battery {
                                found_vid_pid.insert((vid, pid));
                                let kind =
                                    super::classify_device_kind(vid, pid, &product).to_string();
                                let id = if vid == 0x3837 && matches!(pid, 0x6044 | 0x6045) {
                                    "battery.dev_mchose_x9".into()
                                } else if product_opt.is_some() {
                                    format!("battery.dev_{}", slugify(&product))
                                } else {
                                    format!("battery.usb_{vid:04x}_{pid:04x}")
                                };
                                let display_name =
                                    if vid == 0x3837 && matches!(pid, 0x6044 | 0x6045) {
                                        "MCHOSE X9".into()
                                    } else {
                                        product
                                    };
                                results.push(WirelessBattery {
                                    id,
                                    name: display_name,
                                    kind,
                                    percent: pct.clamp(0.0, 100.0),
                                    charging,
                                    source: if charging {
                                        "USB / Charging".into()
                                    } else {
                                        "2.4 GHz Dongle".into()
                                    },
                                });
                            }
                        }
                    }
                }

                CloseHandle(handle);
            }

            SetupDiDestroyDeviceInfoList(dev_info);
        }

        (results, present_kbd_ids)
    }

    unsafe fn read_product_name(handle: *mut c_void) -> Option<String> {
        let mut wide = [0u16; 128];
        if HidD_GetProductString(handle, wide.as_mut_ptr().cast(), (wide.len() * 2) as u32) == 0 {
            return None;
        }
        let len = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
        let text = String::from_utf16_lossy(&wide[..len]).trim().to_string();
        (!text.is_empty()).then_some(text)
    }

    /// MCHOSE (VID 0x3837):
    /// - MCHOSE X9 headset (`3837:6045`): 64-byte `55 65 01` on `0xFF90:0001`
    /// - Modern mice (`1014/1016/1018/102C/102D/4028/1015`): Report `0x4D` on `FF01:0001` / `FF80:0001`
    /// - Wireless headsets (`6011/6013`): Report `0x55` MC protocol on `FF07:*`
    /// - Wireless keyboards (`3033`): GLW `0x55 0x05` frame
    unsafe fn query_mchose_battery(
        handle: *mut c_void,
        pid: u16,
        caps: &HidpCaps,
    ) -> Option<(f32, bool)> {
        // MCHOSE MagDock (3837:1012) is a passive magnetic charging dock with no battery telemetry
        if pid == 0x1012 {
            return None;
        }
        let out_len = caps.output_report_byte_length as usize;
        let in_len = caps.input_report_byte_length as usize;
        if out_len < 16 || in_len < 16 {
            return None;
        }

        // 0) MCHOSE X9 Headset (3837:6045 dongle & 3837:6044 wired USB ONLY speak on usage_page 0xFF90, 64-byte)
        if matches!(pid, 0x6044 | 0x6045) {
            if caps.usage_page != 0xFF90 || out_len != 64 || in_len != 64 {
                return None;
            }
            HidD_FlushQueue(handle);
            let mut req = vec![0u8; 64];
            req[0] = 0x55;
            req[1] = 0x65;
            req[2] = 0x01;
            if hid_write_timeout(handle, &req, 250) {
                let mut resp = vec![0u8; 64];
                for _ in 0..4 {
                    let n = hid_read_timeout(handle, &mut resp, 350);
                    if n == 64 && resp != req && resp[0] == 0x55 && resp[1] == 0x65 {
                        let pct = resp[2];
                        let charging = pid == 0x6044 || resp[3] == 3;
                        if (1..=100).contains(&pct) {
                            return Some((pct as f32, charging));
                        }
                    } else if n == 0 {
                        break;
                    }
                }
            }
            return None;
        }

        // 1) Modern MCHOSE Mouse/Keyboard protocol (Report 0x4D, cmd 0x0900) on vendor pages
        let is_known_4d_mouse = matches!(
            pid,
            0x1014 | 0x1015 | 0x1016 | 0x1018 | 0x102C | 0x102D | 0x4028 | 0x4033
        );
        if is_known_4d_mouse && !matches!(caps.usage_page, 0xFF01 | 0xFF80) {
            return None;
        }
        if caps.usage_page >= 0xFF00 {
            HidD_FlushQueue(handle);
            let mut req = vec![0u8; out_len];
            req[0] = 0x4D;
            req[1] = 0x01;
            req[2] = 0x01;
            req[3] = 0x00;
            req[4] = 0x00;
            req[5] = 0x09;
            req[6] = 0x00;
            req[7] = 0x00;
            req[8] = req[2] ^ req[3] ^ req[4] ^ req[5] ^ req[6] ^ req[7];
            if hid_write_timeout(handle, &req, 200) {
                let mut resp = vec![0u8; in_len];
                for _ in 0..4 {
                    let n = hid_read_timeout(handle, &mut resp, 220);
                    if n >= 22 && resp[0] == 0x4D && resp[4] == 0x00 && resp[5] == 0x09 {
                        let len = resp[3] as usize;
                        if len >= 14 && 8 + len < n {
                            let link = resp[8 + 10];
                            let charging = resp[8 + 11] == 1;
                            let pct = resp[8 + 12];
                            if link != 0 && pct <= 100 {
                                return Some((pct as f32, charging));
                            }
                        }
                    } else if n == 0 {
                        break;
                    }
                }
            }
            if is_known_4d_mouse {
                return None;
            }
        }

        // 2) MCHOSE Headset MC protocol (Report 0x55, sub-cmd 0x0B)
        if caps.usage_page >= 0xFF00 {
            HidD_FlushQueue(handle);
            let mut req = vec![0u8; out_len];
            req[0] = 0x55;
            req[1] = 0xAA;
            req[2] = 0x01;
            req[3] = 0x00;
            req[4] = 0x01;
            req[5] = 0x00;
            req[6] = 0x01;
            req[7] = 0x0B;
            req[8] = 0x00;
            if hid_write_timeout(handle, &req, 200) {
                let mut resp = vec![0u8; in_len];
                for _ in 0..4 {
                    let n = hid_read_timeout(handle, &mut resp, 250);
                    if n >= 10
                        && resp[0] == 0x55
                        && resp[1] == 0xAA
                        && resp[2] == 0x01
                        && resp[5] == 0x00
                        && ((resp[6] == 0x01 && resp[7] == 0x0B)
                            || (resp[6] == 0x04 && resp[7] == 0x22))
                    {
                        let body_ok = resp[8];
                        let charging = (resp[9] & 0x80) != 0;
                        let pct = resp[9] & 0x7F;
                        if body_ok != 0 && pct <= 100 {
                            return Some((pct as f32, charging));
                        }
                    } else if n == 0 {
                        break;
                    }
                }
            }
        }

        // 3) Fallback: GLW keyboard protocol (0x55 0x05)
        query_compx_or_glw_battery(handle, caps)
    }

    /// Compx / GLW / Aula wireless keyboards & mice (VID 0x41E4, 0x3554, 0x25A7, 0x373B, 0x3837:3033).
    unsafe fn query_compx_or_glw_battery(
        handle: *mut c_void,
        caps: &HidpCaps,
    ) -> Option<(f32, bool)> {
        let out_len = caps.output_report_byte_length as usize;
        let in_len = caps.input_report_byte_length as usize;
        let feat_len = caps.feature_report_byte_length as usize;

        // 0) Aula / MCHOSE 2.4G Keyboard (e.g. 41E4:2001 on usage_page 0xFF02, 20-byte Report 0x13)
        if caps.usage_page == 0xFF02 && out_len == 20 && in_len == 20 {
            let mut req = [0u8; 20];
            req[0] = 0x13;
            req[1] = 0x4A;
            req[19] = req[0].wrapping_add(req[1]);
            for attempt in 0..4 {
                if attempt > 0 {
                    std::thread::sleep(std::time::Duration::from_millis(60));
                }
                HidD_FlushQueue(handle);
                if hid_write_timeout(handle, &req, 250) {
                    let mut resp = [0u8; 20];
                    for _ in 0..8 {
                        let n = hid_read_timeout(handle, &mut resp, 250);
                        if n == 20 && resp[0] == 0x13 && resp[1] == 0x4A {
                            let pct = resp[5];
                            let charging = resp[6] == 0x10;
                            if (1..=100).contains(&pct) {
                                return Some((pct as f32, charging));
                            }
                        } else if n == 0 {
                            break;
                        }
                    }
                }
            }
            return None;
        }

        if out_len == 65 && in_len == 65 {
            HidD_FlushQueue(handle);
            let mut req = vec![0u8; 65];
            req[0] = 0x00;
            req[1] = 0x55;
            req[2] = 0x05;
            req[3] = 0x00;
            req[4] = 56;
            req[5] = 56;
            if hid_write_timeout(handle, &req, 200) {
                let mut resp = vec![0u8; 65];
                for _ in 0..3 {
                    let n = hid_read_timeout(handle, &mut resp, 220);
                    if n >= 42 && resp[1] == 0xAA && resp[2] == 0x05 {
                        let charging = (resp[9 + 32] & 0x80) != 0;
                        let pct = resp[9 + 32] & 0x7F;
                        if pct <= 100 {
                            return Some((pct as f32, charging));
                        }
                    } else if n == 0 {
                        break;
                    }
                }
            }
        }

        if feat_len >= 17 {
            let mut req = vec![0u8; feat_len];
            req[0] = 0x08;
            req[1] = 0x04;
            req[16] = 0x49;
            if HidD_SetFeature(handle, req.as_ptr(), req.len() as u32) != 0 {
                std::thread::sleep(std::time::Duration::from_millis(25));
                let mut resp = vec![0u8; feat_len];
                resp[0] = 0x08;
                if HidD_GetFeature(handle, resp.as_mut_ptr(), resp.len() as u32) != 0 {
                    let pct = resp[6];
                    let charging = resp[7] != 0;
                    if (1..=100).contains(&pct) {
                        return Some((pct as f32, charging));
                    }
                }
            }
        }
        None
    }

    /// Razer HyperSpeed 2.4 GHz dongle: 91-byte feature report (Report ID 0x00 + 90 bytes).
    unsafe fn query_razer_battery(handle: *mut c_void) -> Option<(f32, bool)> {
        let mut req = [0u8; 91];
        req[0] = 0x00;
        req[2] = 0x1F;
        req[6] = 0x02;
        req[7] = 0x07;
        req[8] = 0x80;
        let mut crc = 0u8;
        for &b in &req[3..89] {
            crc ^= b;
        }
        req[89] = crc;

        if HidD_SetFeature(handle, req.as_ptr(), req.len() as u32) == 0 {
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
        let mut resp = [0u8; 91];
        resp[0] = 0x00;
        if HidD_GetFeature(handle, resp.as_mut_ptr(), resp.len() as u32) == 0 {
            return None;
        }
        if resp[1] == 0x02 {
            let pct = (resp[10] as f32 / 255.0 * 100.0).round();
            if (0.0..=100.0).contains(&pct) {
                return Some((pct, resp[9] != 0));
            }
        }
        None
    }

    /// Logitech Lightspeed / Bolt / Unifying HID++ 2.0 via OVERLAPPED WriteFile/ReadFile.
    unsafe fn query_logitech_hidpp_battery(
        handle: *mut c_void,
        caps: &HidpCaps,
    ) -> Option<(f32, bool)> {
        if caps.usage_page != 0xFF00 {
            return None;
        }
        let out_len = (caps.output_report_byte_length as usize).max(7);
        let in_len = (caps.input_report_byte_length as usize).max(7);
        let report_id = if out_len >= 20 { 0x11u8 } else { 0x10u8 };

        for &(feat_hi, feat_lo) in &[(0x10u8, 0x04u8), (0x10u8, 0x00u8)] {
            HidD_FlushQueue(handle);
            let mut root_req = vec![0u8; out_len];
            root_req[0] = report_id;
            root_req[1] = 0x01;
            root_req[2] = 0x00;
            root_req[3] = 0x01;
            root_req[4] = feat_hi;
            root_req[5] = feat_lo;
            if !hid_write_timeout(handle, &root_req, 180) {
                continue;
            }
            let mut root_resp = vec![0u8; in_len];
            let n = hid_read_timeout(handle, &mut root_resp, 220);
            if n < 7 || root_resp[4] == 0 || root_resp[4] == 0xFF {
                continue;
            }
            let feat_idx = root_resp[4];

            let mut bat_req = vec![0u8; out_len];
            bat_req[0] = report_id;
            bat_req[1] = 0x01;
            bat_req[2] = feat_idx;
            bat_req[3] = if feat_lo == 0x04 { 0x11 } else { 0x01 };
            if !hid_write_timeout(handle, &bat_req, 180) {
                continue;
            }
            let mut bat_resp = vec![0u8; in_len];
            let n2 = hid_read_timeout(handle, &mut bat_resp, 220);
            if n2 >= 7 && (1..=100).contains(&bat_resp[4]) {
                let charging = matches!(bat_resp[6], 1 | 2);
                return Some((bat_resp[4] as f32, charging));
            }
        }
        None
    }

    /// Sony DualSense / DualShock 4 USB/Wireless battery nibble.
    unsafe fn query_sony_dualsense_battery(handle: *mut c_void) -> Option<(f32, bool)> {
        let mut resp = [0u8; 64];
        resp[0] = 0x01;
        if HidD_GetInputReport(handle, resp.as_mut_ptr(), resp.len() as u32) == 0 {
            return None;
        }
        let level = resp[53] & 0x0F;
        let charging = ((resp[53] >> 4) & 0x0F) == 1;
        if level <= 10 {
            return Some((((level as f32 + 0.5) * 10.0).min(100.0), charging));
        }
        None
    }

    /// SteelSeries 2.4 GHz wireless headsets/mice.
    unsafe fn query_steelseries_battery(
        handle: *mut c_void,
        caps: &HidpCaps,
    ) -> Option<(f32, bool)> {
        let out_len = caps.output_report_byte_length as usize;
        let in_len = caps.input_report_byte_length as usize;
        if out_len < 4 || in_len < 4 {
            return None;
        }
        HidD_FlushQueue(handle);
        let mut req = vec![0u8; out_len];
        req[1] = 0x92;
        if !hid_write_timeout(handle, &req, 180) {
            return None;
        }
        let mut resp = vec![0u8; in_len];
        let n = hid_read_timeout(handle, &mut resp, 220);
        if n >= 3 && (1..=100).contains(&resp[2]) {
            let charging = n >= 4 && resp[3] != 0;
            return Some((resp[2] as f32, charging));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropping_unscheduled_poll_allows_retry() {
        let flag = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let guard = PollGuard(flag.clone());
        let job = move || drop(guard);
        drop(job);
        assert!(!flag.load(std::sync::atomic::Ordering::SeqCst));
    }

    #[test]
    fn missed_reports_stop_charging_then_expire_and_reconnect() {
        for kind in ["mouse", "keyboard", "headset", "gamepad"] {
            let mut item = WirelessBattery {
                id: "battery.test".into(),
                kind: kind.into(),
                percent: 23.,
                name: "Test".into(),
                source: "USB".into(),
                charging: true,
            };
            let mut list = merge_readings(&[], std::slice::from_ref(&item));
            assert!(list[0].battery.charging);
            for _ in 1..max_missed_polls_for(kind) {
                list = merge_readings(&list, &[]);
                assert_eq!(list[0].battery.percent, 23.);
                assert!(!list[0].battery.charging);
            }
            assert!(merge_readings(&list, &[]).is_empty());
            item.percent = 96.;
            let again = merge_readings(&list, &[item.clone(), item]);
            assert_eq!(again.len(), 1);
            assert_eq!(again[0].missed, 0);
            assert_eq!(again[0].battery.percent, 96.);
        }
    }

    #[test]
    fn recognizes_non_latin_device_names() {
        assert_eq!(classify_device_kind(0, 0, "МЫШЬ"), "mouse");
        assert_ne!(slugify("Наушники"), slugify("Клавиатура"));
        assert_ne!(slugify("耳机"), slugify("键盘"));
    }

    #[test]
    fn slugifies_device_names_cleanly() {
        assert_eq!(
            slugify("Logitech G PRO X Superlight"),
            "logitech_g_pro_x_superlight"
        );
        assert_eq!(slugify("   "), "device");
    }

    #[test]
    #[ignore = "live hardware probe on connected wireless dongles"]
    fn probe_connected_wireless_batteries() {
        let list = scan_all_wireless_batteries();
        println!("FOUND WIRELESS BATTERIES ({}): {:#?}", list.len(), list);
    }
}
