//! Wireless peripheral battery monitor (polls every 10 minutes to avoid draining device batteries):
//! - Universal Bluetooth (BLE & Classic) via Windows PnP `DEVPKEY_Bluetooth_Battery`
//! - Universal XInput / Xbox Wireless Adapter gamepads via `xinput1_4.dll` (`XInputGetBatteryInformation`)
//! - Popular 2.4 GHz USB dongles via native Windows HID (`hid.dll` + `setupapi.dll`):
//!   - Logitech Lightspeed / Bolt / Unifying (VID 0x046D, HID++ 2.0)
//!   - Razer HyperSpeed (VID 0x1532, 90-byte feature report)
//!   - SteelSeries Wireless (VID 0x1038)
//!   - Sony DualSense / DualShock 4 (VID 0x054C)
//!   - Compx / CX52850 / Nordic 2.4 GHz mice (Attack Shark, VGN/ATK, Ajazz, Darmoshark, etc.)

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;

const POLL_INTERVAL: Duration = Duration::from_secs(10 * 60); // 10 minutes

#[derive(Debug, Clone, Serialize)]
pub struct WirelessBattery {
    pub id: String,
    pub name: String,
    pub percent: f32,
    pub source: String,
}

pub struct WirelessBatteryMonitor {
    last_poll: Option<Instant>,
    inflight: Arc<std::sync::atomic::AtomicBool>,
    latest: Arc<Mutex<Vec<WirelessBattery>>>,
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
            latest: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// Returns cached wireless device batteries; triggers a background refresh at most once every 10 minutes.
    pub fn sample(&mut self, active: bool) -> Vec<WirelessBattery> {
        if !active {
            return self
                .latest
                .lock()
                .map(|v| v.clone())
                .unwrap_or_default();
        }

        let due = self
            .last_poll
            .map_or(true, |t| t.elapsed() >= POLL_INTERVAL);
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
            let inflight = Arc::clone(&self.inflight);
            let latest = Arc::clone(&self.latest);
            let _ = std::thread::Builder::new()
                .name("wireless-battery-poll".into())
                .spawn(move || {
                    let devices = scan_all_wireless_batteries();
                    if let Ok(mut slot) = latest.lock() {
                        *slot = devices;
                    }
                    inflight.store(false, std::sync::atomic::Ordering::SeqCst);
                });
        }

        self.latest
            .lock()
            .map(|v| v.clone())
            .unwrap_or_default()
    }
}

pub fn scan_all_wireless_batteries() -> Vec<WirelessBattery> {
    #[cfg(windows)]
    {
        let mut results = Vec::new();
        results.extend(win::read_xinput_gamepads());
        results.extend(win::read_bluetooth_batteries());
        results.extend(win::read_hid_dongle_batteries());

        // Deduplicate by id while preserving order
        let mut seen = std::collections::HashSet::new();
        results.retain(|item| seen.insert(item.id.clone()));
        results
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

fn slugify(raw: &str) -> String {
    let mut slug = String::new();
    let mut last_dash = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash && !slug.is_empty() {
            slug.push('_');
            last_dash = true;
        }
        if slug.len() >= 28 {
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
            if let Some(sym) =
                GetProcAddress(lib, c"XInputGetBatteryInformation".as_ptr().cast())
            {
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
                            percent: pct,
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
ConvertTo-Json -InputObject $items -Compress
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
            .map(|b| WirelessBattery {
                id: format!("battery.bt_{}", slugify(&b.name)),
                name: b.name,
                percent: b.pct.clamp(0.0, 100.0),
                source: "Bluetooth".into(),
            })
            .collect()
    }

    // -------------------------------------------------------------------------
    // 3. 2.4 GHz USB HID Dongles (Logitech HID++, Razer, SteelSeries, Sony, Compx)
    // -------------------------------------------------------------------------
    const DIGCF_PRESENT: u32 = 0x0000_0002;
    const DIGCF_DEVICEINTERFACE: u32 = 0x0000_0010;
    const GENERIC_READ: u32 = 0x8000_0000;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const FILE_SHARE_READ: u32 = 0x0000_0001;
    const FILE_SHARE_WRITE: u32 = 0x0000_0002;
    const OPEN_EXISTING: u32 = 3;
    const INVALID_HANDLE: *mut c_void = -1isize as *mut c_void;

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

    #[link(name = "hid")]
    extern "system" {
        fn HidD_GetHidGuid(hid_guid: *mut Guid);
        fn HidD_GetAttributes(hid_device: *mut c_void, attributes: *mut HiddAttributes) -> u8;
        fn HidD_GetProductString(hid_device: *mut c_void, buffer: *mut c_void, len: u32) -> u8;
        fn HidD_SetFeature(hid_device: *mut c_void, report: *const u8, len: u32) -> u8;
        fn HidD_GetFeature(hid_device: *mut c_void, report: *mut u8, len: u32) -> u8;
        fn HidD_SetOutputReport(hid_device: *mut c_void, report: *const u8, len: u32) -> u8;
        fn HidD_GetInputReport(hid_device: *mut c_void, report: *mut u8, len: u32) -> u8;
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
        fn CloseHandle(handle: *mut c_void) -> i32;
    }

    pub fn read_hid_dongle_batteries() -> Vec<WirelessBattery> {
        let mut results = Vec::new();
        let mut probed_vid_pid = std::collections::HashSet::new();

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
                return results;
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
                if req_size < 8 || req_size > 4096 {
                    continue;
                }

                let mut buf = vec![0u8; req_size as usize];
                // On 64-bit Windows, cbSize of SP_DEVICE_INTERFACE_DETAIL_DATA_W is 8.
                let cb_size: u32 = if std::mem::size_of::<usize>() == 8 { 8 } else { 6 };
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
                    0,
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

                    // Only probe known wireless dongle VIDs
                    if matches!(vid, 0x046D | 0x1532 | 0x054C | 0x1038 | 0x3554 | 0x25A7 | 0x373B)
                        && !probed_vid_pid.contains(&(vid, pid))
                    {
                        let product = read_product_name(handle)
                            .unwrap_or_else(|| format!("USB {vid:04X}:{pid:04X}"));
                        let battery = match vid {
                            0x1532 => query_razer_battery(handle),
                            0x046D => query_logitech_hidpp_battery(handle),
                            0x054C => query_sony_dualsense_battery(handle),
                            0x1038 => query_steelseries_battery(handle),
                            0x3554 | 0x25A7 | 0x373B => query_compx_battery(handle),
                            _ => None,
                        };
                        if let Some(pct) = battery {
                            probed_vid_pid.insert((vid, pid));
                            results.push(WirelessBattery {
                                id: format!("battery.usb_{vid:04x}_{pid:04x}"),
                                name: product,
                                percent: pct.clamp(0.0, 100.0),
                                source: "2.4 GHz Dongle".into(),
                            });
                        }
                    }
                }

                CloseHandle(handle);
            }

            SetupDiDestroyDeviceInfoList(dev_info);
        }

        results
    }

    unsafe fn read_product_name(handle: *mut c_void) -> Option<String> {
        let mut wide = [0u16; 128];
        if HidD_GetProductString(
            handle,
            wide.as_mut_ptr().cast(),
            (wide.len() * 2) as u32,
        ) == 0
        {
            return None;
        }
        let len = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
        let text = String::from_utf16_lossy(&wide[..len]).trim().to_string();
        (!text.is_empty()).then_some(text)
    }

    /// Razer HyperSpeed 2.4 GHz dongle: 91-byte feature report (Report ID 0x00 + 90 bytes).
    unsafe fn query_razer_battery(handle: *mut c_void) -> Option<f32> {
        let mut req = [0u8; 91];
        req[0] = 0x00; // Report ID
        req[2] = 0x1F; // Transaction ID (wireless)
        req[6] = 0x02; // Data size
        req[7] = 0x07; // Command class: Power
        req[8] = 0x80; // Command ID: Get Battery Level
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
        // Status byte 0x02 = successful; battery raw value 0..255 in resp[10]
        if resp[1] == 0x02 {
            let raw = resp[10] as f32;
            let pct = (raw / 255.0 * 100.0).round();
            if (0.0..=100.0).contains(&pct) {
                return Some(pct);
            }
        }
        None
    }

    /// Logitech Lightspeed / Bolt / Unifying HID++ 2.0 quick battery feature probe.
    unsafe fn query_logitech_hidpp_battery(handle: *mut c_void) -> Option<f32> {
        // Probe UnifiedBattery (0x1004) and BatteryStatus (0x1000) on device index 1 (first paired device).
        for &(feat_hi, feat_lo) in &[(0x10u8, 0x04u8), (0x10u8, 0x00u8)] {
            let mut root_req = [0u8; 7];
            root_req[0] = 0x10; // Short HID++ report
            root_req[1] = 0x01; // Device index 1
            root_req[2] = 0x00; // IRoot feature index 0
            root_req[3] = 0x01; // getFeature(featureId) | swId=1
            root_req[4] = feat_hi;
            root_req[5] = feat_lo;
            if HidD_SetOutputReport(handle, root_req.as_ptr(), root_req.len() as u32) == 0 {
                continue;
            }
            let mut root_resp = [0u8; 7];
            root_resp[0] = 0x10;
            if HidD_GetInputReport(handle, root_resp.as_mut_ptr(), root_resp.len() as u32) == 0 {
                continue;
            }
            let feat_idx = root_resp[4];
            if feat_idx == 0 || feat_idx == 0xFF {
                continue;
            }

            let mut bat_req = [0u8; 7];
            bat_req[0] = 0x10;
            bat_req[1] = 0x01;
            bat_req[2] = feat_idx;
            bat_req[3] = if feat_lo == 0x04 { 0x11 } else { 0x01 };
            if HidD_SetOutputReport(handle, bat_req.as_ptr(), bat_req.len() as u32) == 0 {
                continue;
            }
            let mut bat_resp = [0u8; 7];
            bat_resp[0] = 0x10;
            if HidD_GetInputReport(handle, bat_resp.as_mut_ptr(), bat_resp.len() as u32) != 0 {
                let pct = bat_resp[4];
                if (1..=100).contains(&pct) {
                    return Some(pct as f32);
                }
            }
        }
        None
    }

    /// Sony DualSense / DualShock 4 USB/Wireless battery nibble.
    unsafe fn query_sony_dualsense_battery(handle: *mut c_void) -> Option<f32> {
        let mut resp = [0u8; 64];
        resp[0] = 0x01;
        if HidD_GetInputReport(handle, resp.as_mut_ptr(), resp.len() as u32) == 0 {
            return None;
        }
        // DualSense USB report byte 53 low nibble (0..10 -> 0..100%)
        let level = resp[53] & 0x0F;
        if level <= 10 {
            return Some(((level as f32 + 0.5) * 10.0).min(100.0));
        }
        None
    }

    /// SteelSeries 2.4 GHz wireless headsets/mice battery feature report.
    unsafe fn query_steelseries_battery(handle: *mut c_void) -> Option<f32> {
        let mut req = [0u8; 65];
        req[0] = 0x00;
        req[1] = 0x92; // Get battery command (Aerox / Prime / Rival wireless)
        if HidD_SetOutputReport(handle, req.as_ptr(), req.len() as u32) == 0 {
            return None;
        }
        let mut resp = [0u8; 65];
        resp[0] = 0x00;
        if HidD_GetInputReport(handle, resp.as_mut_ptr(), resp.len() as u32) != 0 {
            let pct = resp[2];
            if (1..=100).contains(&pct) {
                return Some(pct as f32);
            }
        }
        None
    }

    /// Compx / CX52850 / Nordic 2.4 GHz wireless mice (Attack Shark, VGN/ATK, Ajazz, Darmoshark).
    unsafe fn query_compx_battery(handle: *mut c_void) -> Option<f32> {
        let mut req = [0u8; 17];
        req[0] = 0x08; // Compx feature report ID
        req[1] = 0x04; // Query battery command
        req[16] = 0x49; // Checksum
        if HidD_SetFeature(handle, req.as_ptr(), req.len() as u32) == 0 {
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        let mut resp = [0u8; 17];
        resp[0] = 0x08;
        if HidD_GetFeature(handle, resp.as_mut_ptr(), resp.len() as u32) != 0 {
            let pct = resp[6];
            if (1..=100).contains(&pct) {
                return Some(pct as f32);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugifies_device_names_cleanly() {
        assert_eq!(slugify("Logitech G PRO X Superlight"), "logitech_g_pro_x_superlight");
        assert_eq!(slugify("   "), "device");
    }
}
