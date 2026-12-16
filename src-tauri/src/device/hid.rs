//! USB HID transport for Thermalright Winbond/Nuvoton HID LCD models
//! (`0416:5302`, `0416:8001` — e.g. Frozen Warframe, Elite Vision, Assassin Spirit Vision).

use std::time::Duration;

use nusb::transfer::RequestBuffer;
use tokio::runtime::{Builder, Runtime};

use crate::device::catalog::{resolve_profile, DisplayProfile};
use crate::device::protocol::{HandshakeInfo, PixelFormat};
use crate::device::DisplayTransport;
use crate::error::{AppError, AppResult};

pub const HID_KNOWN_DEVICES: &[(u16, u16, &str)] = &[
    (0x0416, 0x5302, "Thermalright HID (0416:5302)"),
    (0x0416, 0x8001, "Thermalright HID (0416:8001)"),
];

const HID_MAGIC: [u8; 4] = [0xDA, 0xDB, 0xDC, 0xDD];
const HID_REPORT_SIZE: usize = 512;
const HID_IO_TIMEOUT: Duration = Duration::from_secs(2);

pub struct HidDisplay {
    rt: Runtime,
    interface: nusb::Interface,
    ep_out: u8,
    handshake: HandshakeInfo,
    profile: DisplayProfile,
}

impl HidDisplay {
    /// Tries to open the first connected Thermalright HID LCD (`0416:5302` or `0416:8001`).
    pub fn open_first() -> AppResult<Self> {
        let rt = Builder::new_current_thread()
            .enable_time()
            .build()
            .map_err(|e| AppError::Device(format!("failed to create HID async runtime: {e}")))?;

        let devices = nusb::list_devices()
            .map_err(|e| AppError::Device(format!("failed to enumerate USB devices: {e}")))?;

        let mut matched = None;
        for dev in devices {
            if let Some(&(vid, pid, label)) = HID_KNOWN_DEVICES
                .iter()
                .find(|&&(v, p, _)| dev.vendor_id() == v && dev.product_id() == p)
            {
                matched = Some((dev, vid, pid, label));
                break;
            }
        }

        let (dev_info, vid, pid, label) = matched.ok_or_else(|| {
            AppError::NotFound("Thermalright HID LCD (0416:5302 / 0416:8001) not connected".into())
        })?;

        let device = dev_info.open().map_err(|e| {
            AppError::Device(format!(
                "cannot open {label} (закройте TRCC / проверьте драйвер): {e}"
            ))
        })?;

        // Locate the first interface with an Interrupt OUT endpoint (or fallback to interface 0 / EP 0x01).
        let (iface_num, ep_out, ep_in) = find_interrupt_endpoints(&device).unwrap_or((0, 0x01, 0x81));
        let interface = device.claim_interface(iface_num).map_err(|e| {
            AppError::Device(format!(
                "cannot claim HID interface {iface_num} on {vid:04X}:{pid:04X} (закройте TRCC): {e}"
            ))
        })?;

        let handshake = Self::try_hid_handshake(&rt, &interface, ep_out, ep_in);
        let profile = if let Some(ref hs) = handshake {
            resolve_profile(hs.pm, hs.sub)
        } else if pid == 0x8001 {
            DisplayProfile::new(
                "hid_480x480",
                "Thermalright HID (480×480)",
                480,
                480,
                PixelFormat::Jpeg,
                0,
            )
        } else {
            DisplayProfile::new(
                "hid_320x320",
                "Thermalright HID (320×320)",
                320,
                320,
                PixelFormat::Rgb565Le,
                0,
            )
        };

        Ok(Self {
            rt,
            interface,
            ep_out,
            handshake: handshake.unwrap_or(HandshakeInfo {
                firmware_tag: format!("HID-{vid:04X}:{pid:04X}"),
                pm: 32,
                sub: 0,
                panel_id: None,
            }),
            profile,
        })
    }

    fn try_hid_handshake(
        rt: &Runtime,
        interface: &nusb::Interface,
        ep_out: u8,
        ep_in: u8,
    ) -> Option<HandshakeInfo> {
        let mut init_pkt = vec![0u8; HID_REPORT_SIZE];
        init_pkt[0..4].copy_from_slice(&HID_MAGIC);
        init_pkt[4..8].copy_from_slice(&1u32.to_le_bytes()); // init/query command

        let write_ok = rt.block_on(async {
            tokio::time::timeout(HID_IO_TIMEOUT, interface.interrupt_out(ep_out, init_pkt))
                .await
                .ok()
                .is_some_and(|c| c.status.is_ok())
        });
        if !write_ok {
            return None;
        }

        let resp = rt.block_on(async {
            tokio::time::timeout(
                Duration::from_millis(400),
                interface.interrupt_in(ep_in, RequestBuffer::new(HID_REPORT_SIZE)),
            )
            .await
            .ok()
        })?;

        if resp.status.is_ok() && resp.data.len() >= 12 {
            let pm = resp.data[6];
            let sub = resp.data[7];
            if pm > 0 {
                return Some(HandshakeInfo {
                    firmware_tag: "HID".into(),
                    pm,
                    sub,
                    panel_id: None,
                });
            }
        }
        None
    }

    fn write_hid_stream(&mut self, data: &[u8]) -> AppResult<()> {
        for chunk in data.chunks(HID_REPORT_SIZE) {
            let mut packet = vec![0u8; HID_REPORT_SIZE];
            packet[..chunk.len()].copy_from_slice(chunk);
            let res = self.rt.block_on(async {
                tokio::time::timeout(
                    HID_IO_TIMEOUT,
                    self.interface.interrupt_out(self.ep_out, packet),
                )
                .await
            });
            match res {
                Ok(completion) if completion.status.is_ok() => {}
                Ok(completion) => {
                    return Err(AppError::Device(format!(
                        "HID write failed: {:?}",
                        completion.status
                    )));
                }
                Err(_) => return Err(AppError::Device("HID write timed out".into())),
            }
        }
        Ok(())
    }
}

fn find_interrupt_endpoints(device: &nusb::Device) -> Option<(u8, u8, u8)> {
    let cfg = device.active_configuration().ok()?;
    for group in cfg.interfaces() {
        for alt in group.alt_settings() {
            let mut ep_out = None;
            let mut ep_in = None;
            for ep in alt.endpoints() {
                if ep.transfer_type() == nusb::transfer::EndpointType::Interrupt {
                    match ep.direction() {
                        nusb::transfer::Direction::Out => ep_out = Some(ep.address()),
                        nusb::transfer::Direction::In => ep_in = Some(ep.address()),
                    }
                }
            }
            if let Some(out_addr) = ep_out {
                return Some((alt.interface_number(), out_addr, ep_in.unwrap_or(0x81)));
            }
        }
    }
    None
}

impl DisplayTransport for HidDisplay {
    fn profile(&self) -> &DisplayProfile {
        &self.profile
    }

    fn handshake(&self) -> &HandshakeInfo {
        &self.handshake
    }

    fn send_encoded_frame(&mut self, profile: &DisplayProfile, payload: &[u8]) -> AppResult<()> {
        let mut packet = Vec::with_capacity(20 + payload.len());
        packet.extend_from_slice(&HID_MAGIC);
        packet.extend_from_slice(&2u32.to_le_bytes()); // frame command
        packet.extend_from_slice(&(profile.width as u16).to_le_bytes());
        packet.extend_from_slice(&(profile.height as u16).to_le_bytes());
        let mode: u32 = match profile.format {
            PixelFormat::Jpeg => 2,
            PixelFormat::Rgb565Le | PixelFormat::Rgb565Be => 1,
        };
        packet.extend_from_slice(&mode.to_le_bytes());
        packet.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        packet.extend_from_slice(payload);
        self.write_hid_stream(&packet)
    }

    fn set_backlight(&mut self, level: u32) -> AppResult<()> {
        let mut packet = vec![0u8; 16];
        packet[0..4].copy_from_slice(&HID_MAGIC);
        packet[4..8].copy_from_slice(&3u32.to_le_bytes());
        packet[8..12].copy_from_slice(&level.min(100).to_le_bytes());
        self.write_hid_stream(&packet)
    }
}
