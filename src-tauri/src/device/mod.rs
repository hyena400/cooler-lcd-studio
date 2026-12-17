pub mod catalog;
pub mod hid;
pub mod protocol;
pub mod usb;

use serde::Serialize;

use crate::device::catalog::DisplayProfile;
use crate::device::hid::{HidDisplay, HID_KNOWN_DEVICES};
use crate::device::protocol::{HandshakeInfo, USB_PID, USB_VID};
use crate::device::usb::UsbDisplay;
use crate::error::{AppError, AppResult};

/// Abstraction over the physical LCD transport so the engine is fully unit-testable.
pub trait DisplayTransport: Send {
    fn profile(&self) -> &DisplayProfile;
    fn handshake(&self) -> &HandshakeInfo;
    fn send_encoded_frame(&mut self, profile: &DisplayProfile, payload: &[u8]) -> AppResult<()>;
    fn set_backlight(&mut self, level: u32) -> AppResult<()>;
}

#[derive(Debug, Clone, Serialize)]
pub struct DetectedUsbScreen {
    pub vid: String,
    pub pid: String,
    pub transport: String,
    pub product: String,
}

/// Lists all connected Thermalright USB displays (WinUSB `87AD:70DB` + HID `0416:5302`/`0416:8001`).
pub fn list_thermalright_usb_devices() -> Vec<DetectedUsbScreen> {
    let Ok(devices) = nusb::list_devices() else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for dev in devices {
        let vid = dev.vendor_id();
        let pid = dev.product_id();
        if vid == USB_VID && pid == USB_PID {
            found.push(DetectedUsbScreen {
                vid: format!("{vid:04X}"),
                pid: format!("{pid:04X}"),
                transport: "WinUSB Bulk".into(),
                product: dev
                    .product_string()
                    .unwrap_or("Thermalright ChiZhu LCD")
                    .to_string(),
            });
        } else if let Some(&(_, _, label)) = HID_KNOWN_DEVICES
            .iter()
            .find(|&&(v, p, _)| v == vid && p == pid)
        {
            found.push(DetectedUsbScreen {
                vid: format!("{vid:04X}"),
                pid: format!("{pid:04X}"),
                transport: "USB HID".into(),
                product: dev.product_string().unwrap_or(label).to_string(),
            });
        }
    }
    found
}

/// Checks whether official Thermalright TRCC processes are running and may block USB access.
pub fn running_trcc_processes() -> Vec<String> {
    use sysinfo::{ProcessesToUpdate, System};
    let mut sys = System::new();
    sys.refresh_processes(ProcessesToUpdate::All, true);
    let mut names: Vec<String> = sys
        .processes()
        .values()
        .filter_map(|p| {
            let n = p.name().to_string_lossy().to_string();
            let low = n.to_ascii_lowercase();
            if low == "trcc.exe" || low == "trccservice.exe" || low == "trcc_server.exe" {
                Some(n)
            } else {
                None
            }
        })
        .collect();
    names.sort();
    names.dedup();
    names
}

/// Stops official Thermalright TRCC processes so Cooler LCD Studio can claim the USB display.
pub fn stop_trcc_processes() -> usize {
    use sysinfo::{ProcessesToUpdate, System};
    let mut sys = System::new();
    sys.refresh_processes(ProcessesToUpdate::All, true);
    let mut killed = 0usize;
    for proc_info in sys.processes().values() {
        let low = proc_info.name().to_string_lossy().to_ascii_lowercase();
        if matches!(
            low.as_str(),
            "trcc.exe" | "trccservice.exe" | "trcc_server.exe"
        ) && proc_info.kill()
        {
            killed += 1;
        }
    }
    killed
}

/// Opens the first available Thermalright LCD (tries ChiZhu WinUSB `87AD:70DB` first,
/// then Winbond/Nuvoton HID `0416:5302` / `0416:8001`).
pub fn open_any_display() -> AppResult<Box<dyn DisplayTransport>> {
    match UsbDisplay::open_first() {
        Ok(usb) => Ok(Box::new(usb)),
        Err(AppError::NotFound(_)) => match HidDisplay::open_first() {
            Ok(hid) => Ok(Box::new(hid)),
            Err(AppError::NotFound(_)) => Err(AppError::NotFound(
                "Экран Thermalright не найден (поддерживаются 87AD:70DB, 0416:5302, 0416:8001)"
                    .into(),
            )),
            Err(err) => Err(err),
        },
        Err(err) => {
            if !running_trcc_processes().is_empty() {
                return Err(AppError::Device(
                    "Экран занят программой TRCC. Закройте TRCC в Настройках → Диагностика или вручную."
                        .into(),
                ));
            }
            Err(err)
        }
    }
}
