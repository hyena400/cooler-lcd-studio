use std::time::Duration;

use nusb::transfer::RequestBuffer;
use tokio::runtime::{Builder, Runtime};

use crate::device::catalog::{resolve_profile, DisplayProfile};
use crate::device::protocol::{
    build_backlight_packet, build_frame_packet, build_handshake_packet, parse_handshake_response,
    HandshakeInfo, BULK_CHUNK_SIZE, EP_IN, EP_OUT, MAX_HANDSHAKE_RESP_LEN, USB_PID, USB_VID,
};
use crate::device::DisplayTransport;
use crate::error::{AppError, AppResult};

const USB_IO_TIMEOUT: Duration = Duration::from_secs(2);

/// Direct WinUSB/libusb transport for Thermalright `87AD:70DB` screens using `nusb`.
pub struct UsbDisplay {
    rt: Runtime,
    interface: nusb::Interface,
    handshake: HandshakeInfo,
    profile: DisplayProfile,
}

impl UsbDisplay {
    /// Discovers and opens the first connected `87AD:70DB` screen and performs handshake.
    pub fn open_first() -> AppResult<Self> {
        let rt = Builder::new_current_thread()
            .enable_time()
            .build()
            .map_err(|e| AppError::Device(format!("failed to create USB async runtime: {e}")))?;

        let devices = nusb::list_devices()
            .map_err(|e| AppError::Device(format!("failed to enumerate USB devices: {e}")))?;

        let dev_info = devices
            .into_iter()
            .find(|d| d.vendor_id() == USB_VID && d.product_id() == USB_PID)
            .ok_or_else(|| {
                AppError::NotFound("Thermalright LCD (87AD:70DB) not connected".into())
            })?;

        let device = dev_info.open().map_err(|e| {
            AppError::Device(format!(
                "cannot open Thermalright LCD (is TRCC still running?): {e}"
            ))
        })?;

        let interface = device.claim_interface(0).map_err(|e| {
            AppError::Device(format!(
                "cannot claim USB interface 0 (close TRCC first): {e}"
            ))
        })?;

        let handshake = Self::perform_handshake(&rt, &interface)?;
        let profile = resolve_profile(handshake.pm, handshake.sub);

        Ok(Self {
            rt,
            interface,
            handshake,
            profile,
        })
    }

    fn perform_handshake(rt: &Runtime, interface: &nusb::Interface) -> AppResult<HandshakeInfo> {
        let mut last_err = AppError::Device("handshake failed".into());
        for _ in 0..3 {
            let req = build_handshake_packet().to_vec();
            let out_completion = rt.block_on(async {
                tokio::time::timeout(USB_IO_TIMEOUT, interface.bulk_out(EP_OUT, req))
                    .await
                    .map_err(|_| AppError::Device("handshake write timed out".into()))
            })?;

            out_completion
                .status
                .map_err(|e| AppError::Device(format!("handshake bulk_out failed: {e}")))?;

            let in_completion = rt.block_on(async {
                tokio::time::timeout(
                    USB_IO_TIMEOUT,
                    interface.bulk_in(EP_IN, RequestBuffer::new(MAX_HANDSHAKE_RESP_LEN)),
                )
                .await
                .map_err(|_| AppError::Device("handshake read timed out".into()))
            })?;

            in_completion
                .status
                .map_err(|e| AppError::Device(format!("handshake bulk_in failed: {e}")))?;

            match parse_handshake_response(&in_completion.data) {
                Ok(info) => return Ok(info),
                Err(err) => last_err = err,
            }
        }
        Err(last_err)
    }

    fn write_bulk_all(&self, data: &[u8]) -> AppResult<()> {
        for chunk in data.chunks(BULK_CHUNK_SIZE) {
            let expected = chunk.len();
            let completion = self.rt.block_on(async {
                tokio::time::timeout(
                    USB_IO_TIMEOUT,
                    self.interface.bulk_out(EP_OUT, chunk.to_vec()),
                )
                .await
                .map_err(|_| AppError::Device("frame write timed out".into()))
            })?;

            completion
                .status
                .map_err(|e| AppError::Device(format!("bulk_out failed: {e}")))?;

            if completion.data.actual_length() != expected {
                return Err(AppError::Device(format!(
                    "short USB write: {} of {} bytes",
                    completion.data.actual_length(),
                    expected
                )));
            }
        }
        Ok(())
    }

    fn send_zlp(&self) -> AppResult<()> {
        let completion = self.rt.block_on(async {
            tokio::time::timeout(USB_IO_TIMEOUT, self.interface.bulk_out(EP_OUT, Vec::new()))
                .await
                .map_err(|_| AppError::Device("ZLP write timed out".into()))
        })?;
        completion
            .status
            .map_err(|e| AppError::Device(format!("ZLP bulk_out failed: {e}")))?;
        Ok(())
    }
}

impl DisplayTransport for UsbDisplay {
    fn profile(&self) -> &DisplayProfile {
        &self.profile
    }

    fn handshake(&self) -> &HandshakeInfo {
        &self.handshake
    }

    fn send_encoded_frame(&mut self, profile: &DisplayProfile, payload: &[u8]) -> AppResult<()> {
        let (packet, needs_zlp) =
            build_frame_packet(profile.format, profile.width, profile.height, payload)?;
        self.write_bulk_all(&packet)?;
        if needs_zlp {
            self.send_zlp()?;
        }
        Ok(())
    }

    fn set_backlight(&mut self, level: u32) -> AppResult<()> {
        let pkt = build_backlight_packet(level);
        self.write_bulk_all(&pkt)
    }
}
