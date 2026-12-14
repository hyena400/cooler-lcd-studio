use std::future::Future;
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
const USB_PAUSED_MESSAGE: &str = "USB I/O paused for a Windows power or session transition";

fn check_session() -> AppResult<()> {
    if crate::session::io_paused() {
        Err(AppError::Device(USB_PAUSED_MESSAGE.into()))
    } else {
        Ok(())
    }
}

fn transfer_until<F: Future>(
    rt: &Runtime,
    timeout: Duration,
    timeout_message: &str,
    submit: impl FnOnce() -> F,
) -> AppResult<F::Output> {
    check_session()?;
    rt.block_on(async {
        tokio::select! {
            biased;
            _ = crate::session::wait_until_io_paused() => Err(AppError::Device(USB_PAUSED_MESSAGE.into())),
            result = tokio::time::timeout(timeout, async { submit().await }) => {
                result.map_err(|_| AppError::Device(timeout_message.into()))
            }
        }
    })
}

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
        check_session()?;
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

        check_session()?;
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

        let handshake = match Self::perform_handshake(&rt, &interface, 1) {
            Ok(info) => info,
            Err(error) => {
                check_session()?;
                // If a previous process was terminated mid-frame, the ChiZhu controller may still
                // be waiting for remaining payload bytes of that frame. Send a small flush + ZLP
                // to return the firmware to command mode, then retry handshake.
                let flush = vec![0u8; BULK_CHUNK_SIZE];
                for payload in std::iter::repeat_n(flush, 4).chain(std::iter::once(Vec::new())) {
                    let completion = transfer_until(
                        &rt,
                        Duration::from_millis(250),
                        "LCD recovery write timed out",
                        || interface.bulk_out(EP_OUT, payload),
                    );
                    if !completion.is_ok_and(|transfer| transfer.status.is_ok()) {
                        tracing::debug!("LCD recovery write did not complete: {error}");
                        break;
                    }
                }
                check_session()?;
                let _ = interface.clear_halt(EP_OUT);
                let _ = interface.clear_halt(EP_IN);
                std::thread::sleep(Duration::from_millis(150));
                Self::perform_handshake(&rt, &interface, 3)?
            }
        };
        let profile = resolve_profile(handshake.pm, handshake.sub);

        Ok(Self {
            rt,
            interface,
            handshake,
            profile,
        })
    }

    fn perform_handshake(
        rt: &Runtime,
        interface: &nusb::Interface,
        attempts: u32,
    ) -> AppResult<HandshakeInfo> {
        let mut last_err = AppError::Device("handshake failed".into());
        for attempt in 0..attempts {
            check_session()?;
            if attempt > 0 {
                let _ = interface.clear_halt(EP_OUT);
                let _ = interface.clear_halt(EP_IN);
                std::thread::sleep(Duration::from_millis(120));
            }
            let req = build_handshake_packet().to_vec();
            let out_res = transfer_until(rt, USB_IO_TIMEOUT, "handshake write timed out", || {
                interface.bulk_out(EP_OUT, req)
            });
            let out_completion = match out_res {
                Ok(c) => c,
                Err(err) => {
                    last_err = err;
                    continue;
                }
            };
            if let Err(e) = out_completion.status {
                last_err = AppError::Device(format!("handshake bulk_out failed: {e}"));
                continue;
            }

            let in_res = transfer_until(rt, USB_IO_TIMEOUT, "handshake read timed out", || {
                interface.bulk_in(EP_IN, RequestBuffer::new(MAX_HANDSHAKE_RESP_LEN))
            });
            let in_completion = match in_res {
                Ok(c) => c,
                Err(err) => {
                    last_err = err;
                    continue;
                }
            };
            if let Err(e) = in_completion.status {
                last_err = AppError::Device(format!("handshake bulk_in failed: {e}"));
                continue;
            }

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
            let completion =
                transfer_until(&self.rt, USB_IO_TIMEOUT, "frame write timed out", || {
                    self.interface.bulk_out(EP_OUT, chunk.to_vec())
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
        let completion = transfer_until(&self.rt, USB_IO_TIMEOUT, "ZLP write timed out", || {
            self.interface.bulk_out(EP_OUT, Vec::new())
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

#[cfg(test)]
#[test]
#[ignore = "requires physical 87AD:70DB LCD attached"]
fn test_usb_open_diag() {
    let display = UsbDisplay::open_first().expect("could not connect to the physical LCD");
    eprintln!("USB_OK: {:?} {:?}", display.handshake, display.profile);
}
