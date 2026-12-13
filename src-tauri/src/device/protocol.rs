use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

/// USB identifiers for Thermalright ChiZhu LCD controllers.
pub const USB_VID: u16 = 0x87AD;
pub const USB_PID: u16 = 0x70DB;

/// Bulk endpoints for ChiZhu WinUSB interface.
pub const EP_OUT: u8 = 0x01;
pub const EP_IN: u8 = 0x81;

/// Packet framing constants.
pub const MAGIC: [u8; 4] = [0x12, 0x34, 0x56, 0x78];
pub const HEADER_LEN: usize = 64;
pub const MIN_HANDSHAKE_RESP_LEN: usize = 57;
pub const MAX_HANDSHAKE_RESP_LEN: usize = 1024;
pub const BULK_CHUNK_SIZE: usize = 16 * 1024;
pub const USB_MAX_PACKET_SIZE: usize = 512;

/// Image wire format expected by the LCD controller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PixelFormat {
    Jpeg,
    Rgb565Le,
    Rgb565Be,
}

impl PixelFormat {
    pub const fn wire_code(self) -> u32 {
        match self {
            Self::Jpeg => 2,
            Self::Rgb565Le | Self::Rgb565Be => 3,
        }
    }
}

/// Parsed response from the 64-byte ChiZhu handshake query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandshakeInfo {
    pub firmware_tag: String,
    pub pm: u8,
    pub sub: u8,
    pub panel_id: Option<u32>,
}

/// Builds the 64-byte handshake packet sent to endpoint `0x01`.
pub fn build_handshake_packet() -> [u8; HEADER_LEN] {
    let mut buf = [0u8; HEADER_LEN];
    buf[0..4].copy_from_slice(&MAGIC);
    buf[56] = 0x01;
    buf
}

/// Parses the device response read from endpoint `0x81` (at least 57 bytes).
pub fn parse_handshake_response(raw: &[u8]) -> AppResult<HandshakeInfo> {
    if raw.len() < MIN_HANDSHAKE_RESP_LEN {
        return Err(AppError::Protocol(format!(
            "handshake response too short: {} bytes (expected >= {})",
            raw.len(),
            MIN_HANDSHAKE_RESP_LEN
        )));
    }

    if raw[0..4] != MAGIC {
        return Err(AppError::Protocol(format!(
            "invalid handshake magic: {:02X?}",
            &raw[0..4]
        )));
    }

    let pm = raw[24];
    if pm == 0 {
        return Err(AppError::Protocol(
            "device reported PM=0 (not a valid display panel)".into(),
        ));
    }

    let sub = raw[36];
    let firmware_tag = String::from_utf8_lossy(&raw[4..12])
        .trim_end_matches('\0')
        .to_string();

    let panel_id = if raw[56] == 0x81 {
        Some(u32::from_le_bytes([raw[48], raw[49], raw[50], raw[51]]))
    } else {
        None
    };

    Ok(HandshakeInfo {
        firmware_tag,
        pm,
        sub,
        panel_id,
    })
}

/// Builds the 64-byte ChiZhu hardware backlight command (`SSCRM_CMD_TYPE_BKL_SET = 8`).
/// `level`: `0` turns backlight off, `100` restores full backlight.
pub fn build_backlight_packet(level: u32) -> [u8; HEADER_LEN] {
    let mut pkt = [0u8; HEADER_LEN];
    pkt[0..4].copy_from_slice(&MAGIC);
    pkt[4..8].copy_from_slice(&level.min(100).to_le_bytes());
    pkt[56..60].copy_from_slice(&8u32.to_le_bytes());
    pkt
}

/// Builds the 64-byte frame header that precedes an encoded JPEG or RGB565 payload.
pub fn build_frame_header(
    format: PixelFormat,
    width: u32,
    height: u32,
    payload_len: u32,
) -> [u8; HEADER_LEN] {
    let mut header = [0u8; HEADER_LEN];
    header[0..4].copy_from_slice(&MAGIC);
    header[4..8].copy_from_slice(&format.wire_code().to_le_bytes());
    header[8..12].copy_from_slice(&width.to_le_bytes());
    header[12..16].copy_from_slice(&height.to_le_bytes());
    header[56..60].copy_from_slice(&2u32.to_le_bytes());
    header[60..64].copy_from_slice(&payload_len.to_le_bytes());
    header
}

/// Packages a frame header + payload into a single contiguous transfer buffer
/// and reports whether a Zero-Length Packet (ZLP) must follow.
pub fn build_frame_packet(
    format: PixelFormat,
    width: u32,
    height: u32,
    payload: &[u8],
) -> AppResult<(Vec<u8>, bool)> {
    let payload_len = u32::try_from(payload.len())
        .map_err(|_| AppError::Protocol("frame payload exceeds u32 length".into()))?;
    let header = build_frame_header(format, width, height, payload_len);

    let mut packet = Vec::with_capacity(HEADER_LEN + payload.len());
    packet.extend_from_slice(&header);
    packet.extend_from_slice(payload);

    let needs_zlp = packet.len() % USB_MAX_PACKET_SIZE == 0;
    Ok((packet, needs_zlp))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handshake_packet_has_magic_and_query_flag() {
        let pkt = build_handshake_packet();
        assert_eq!(pkt.len(), 64);
        assert_eq!(&pkt[0..4], &[0x12, 0x34, 0x56, 0x78]);
        assert_eq!(pkt[56], 0x01);
        assert!(pkt[4..56].iter().all(|&b| b == 0));
    }

    #[test]
    fn parses_real_mjolnir_vision_handshake() {
        let mut resp = [0u8; 64];
        resp[0..4].copy_from_slice(&MAGIC);
        resp[4..12].copy_from_slice(b"SSCRM-V1");
        resp[24] = 7; // PM 7
        resp[36] = 2; // SUB 2 -> Mjolnir Vision Pro / 360
        resp[48..52].copy_from_slice(&0x11223344u32.to_le_bytes());
        resp[56] = 0x81;

        let info = parse_handshake_response(&resp).expect("valid handshake");
        assert_eq!(info.firmware_tag, "SSCRM-V1");
        assert_eq!(info.pm, 7);
        assert_eq!(info.sub, 2);
        assert_eq!(info.panel_id, Some(0x11223344));
    }

    #[test]
    fn rejects_invalid_magic_or_zero_pm() {
        let mut resp = [0u8; 64];
        assert!(parse_handshake_response(&resp).is_err());

        resp[0..4].copy_from_slice(&MAGIC);
        resp[24] = 0;
        assert!(parse_handshake_response(&resp).is_err());
    }

    #[test]
    fn frame_packet_computes_header_and_zlp_correctly() {
        // 64 + 448 = 512 -> exact multiple of 512 -> ZLP required
        let payload = vec![0xAB; 448];
        let (pkt, zlp) = build_frame_packet(PixelFormat::Jpeg, 640, 480, &payload).expect("packet");
        assert_eq!(pkt.len(), 512);
        assert!(zlp);
        assert_eq!(u32::from_le_bytes(pkt[4..8].try_into().unwrap()), 2);
        assert_eq!(u32::from_le_bytes(pkt[8..12].try_into().unwrap()), 640);
        assert_eq!(u32::from_le_bytes(pkt[12..16].try_into().unwrap()), 480);
        assert_eq!(u32::from_le_bytes(pkt[56..60].try_into().unwrap()), 2);
        assert_eq!(u32::from_le_bytes(pkt[60..64].try_into().unwrap()), 448);

        // 64 + 449 = 513 -> no ZLP
        let payload2 = vec![0xAB; 449];
        let (_, zlp2) =
            build_frame_packet(PixelFormat::Rgb565Le, 320, 320, &payload2).expect("packet");
        assert!(!zlp2);
    }

    #[test]
    fn backlight_packet_encodes_command_8_and_level() {
        let off = build_backlight_packet(0);
        assert_eq!(&off[0..4], &MAGIC);
        assert_eq!(u32::from_le_bytes(off[4..8].try_into().unwrap()), 0);
        assert_eq!(u32::from_le_bytes(off[56..60].try_into().unwrap()), 8);

        let on = build_backlight_packet(100);
        assert_eq!(u32::from_le_bytes(on[4..8].try_into().unwrap()), 100);
    }
}
