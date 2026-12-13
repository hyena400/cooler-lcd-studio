use serde::{Deserialize, Serialize};

use crate::device::protocol::PixelFormat;

/// Hardware profile describing a Thermalright LCD model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayProfile {
    pub id: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub format: PixelFormat,
    /// Intrinsic panel mounting rotation in degrees (0, 90, 180, 270).
    pub default_rotation: u16,
}

impl DisplayProfile {
    pub fn new(
        id: impl Into<String>,
        name: impl Into<String>,
        width: u32,
        height: u32,
        format: PixelFormat,
        default_rotation: u16,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            width,
            height,
            format,
            default_rotation,
        }
    }
}

/// Resolves a `(pm, sub)` pair from the handshake into a display profile.
pub fn resolve_profile(pm: u8, sub: u8) -> DisplayProfile {
    match (pm, sub) {
        (1, 48) => DisplayProfile::new(
            "wide_1600x720",
            "Thermalright 1600×720",
            1600,
            720,
            PixelFormat::Jpeg,
            0,
        ),
        (1, 49) => DisplayProfile::new(
            "wide_1920x462",
            "Thermalright 1920×462",
            1920,
            462,
            PixelFormat::Jpeg,
            0,
        ),
        (1, _) => DisplayProfile::new(
            "grand_vision",
            "Grand Vision",
            480,
            480,
            PixelFormat::Jpeg,
            0,
        ),
        (3, _) => DisplayProfile::new("core_vision", "Core Vision", 480, 480, PixelFormat::Jpeg, 0),
        (4, _) => DisplayProfile::new(
            "hyper_vision",
            "Hyper Vision",
            480,
            480,
            PixelFormat::Jpeg,
            0,
        ),
        (5, _) => DisplayProfile::new(
            "mjolnir_vision_320",
            "Mjolnir Vision (320×240)",
            320,
            240,
            PixelFormat::Jpeg,
            0,
        ),
        (6, 1) => DisplayProfile::new(
            "frozen_warframe_ultra",
            "Frozen Warframe Ultra",
            480,
            480,
            PixelFormat::Jpeg,
            180,
        ),
        (6, 2) => DisplayProfile::new(
            "frozen_vision_v2",
            "Frozen Vision V2",
            480,
            480,
            PixelFormat::Jpeg,
            180,
        ),
        (6, _) => DisplayProfile::new(
            "frozen_vision",
            "Frozen Vision (180°)",
            480,
            480,
            PixelFormat::Jpeg,
            180,
        ),
        (7, 1) => DisplayProfile::new(
            "stream_vision",
            "Stream Vision",
            640,
            480,
            PixelFormat::Jpeg,
            0,
        ),
        (7, _) => DisplayProfile::new(
            "mjolnir_vision_360",
            "Mjolnir Vision 360 / Pro",
            640,
            480,
            PixelFormat::Jpeg,
            0,
        ),
        (9 | 11 | 20, _) => DisplayProfile::new(
            "wide_854x480",
            "Thermalright 854×480",
            854,
            480,
            PixelFormat::Jpeg,
            0,
        ),
        (10 | 16, _) => DisplayProfile::new(
            "wide_960x540",
            "Thermalright 960×540",
            960,
            540,
            PixelFormat::Jpeg,
            0,
        ),
        (12, _) => DisplayProfile::new(
            "wide_800x480",
            "Thermalright 800×480",
            800,
            480,
            PixelFormat::Jpeg,
            0,
        ),
        (13 | 17 | 18, _) => DisplayProfile::new(
            "wide_960x320",
            "Thermalright 960×320",
            960,
            320,
            PixelFormat::Jpeg,
            0,
        ),
        (14, _) => DisplayProfile::new(
            "vision_640x480",
            "Thermalright 640×480",
            640,
            480,
            PixelFormat::Jpeg,
            0,
        ),
        (15, _) => DisplayProfile::new(
            "rgb565_640x172",
            "Thermalright 640×172 (RGB565)",
            640,
            172,
            PixelFormat::Rgb565Le,
            0,
        ),
        (32, _) => DisplayProfile::new(
            "rgb565_320x320",
            "Thermalright 320×320 (RGB565)",
            320,
            320,
            PixelFormat::Rgb565Le,
            0,
        ),
        (50, _) => DisplayProfile::new(
            "rgb565be_320x240",
            "Thermalright 320×240 (RGB565 BE)",
            320,
            240,
            PixelFormat::Rgb565Be,
            0,
        ),
        (63 | 64, _) => DisplayProfile::new(
            "levita_vision",
            "Levita Vision (1600×720)",
            1600,
            720,
            PixelFormat::Jpeg,
            0,
        ),
        (65 | 66, _) => DisplayProfile::new(
            "wide_1920x462",
            "Thermalright 1920×462",
            1920,
            462,
            PixelFormat::Jpeg,
            0,
        ),
        (68, _) => DisplayProfile::new(
            "wide_1280x480",
            "Thermalright 1280×480",
            1280,
            480,
            PixelFormat::Jpeg,
            0,
        ),
        (69, _) => DisplayProfile::new(
            "wide_1920x440",
            "Thermalright 1920×440",
            1920,
            440,
            PixelFormat::Jpeg,
            0,
        ),
        _ => DisplayProfile::new(
            "generic_480x480",
            "Thermalright Vision (480×480)",
            480,
            480,
            PixelFormat::Jpeg,
            0,
        ),
    }
}

/// Returns the list of selectable presets for manual model override in Settings.
pub fn all_profiles() -> Vec<DisplayProfile> {
    vec![
        resolve_profile(7, 2),
        resolve_profile(7, 1),
        resolve_profile(1, 0),
        resolve_profile(4, 1),
        resolve_profile(3, 0),
        resolve_profile(6, 1),
        resolve_profile(6, 2),
        resolve_profile(5, 0),
        resolve_profile(32, 0),
        resolve_profile(15, 0),
        resolve_profile(50, 0),
        resolve_profile(64, 0),
        resolve_profile(68, 0),
        resolve_profile(66, 0),
        resolve_profile(69, 0),
    ]
}

pub fn find_profile_by_id(id: &str) -> Option<DisplayProfile> {
    all_profiles().into_iter().find(|p| p.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_known_models_and_rotations() {
        let mjolnir = resolve_profile(7, 2);
        assert_eq!((mjolnir.width, mjolnir.height), (640, 480));
        assert_eq!(mjolnir.default_rotation, 0);

        let frozen = resolve_profile(6, 1);
        assert_eq!((frozen.width, frozen.height), (480, 480));
        assert_eq!(frozen.default_rotation, 180);

        let rgb = resolve_profile(32, 0);
        assert_eq!(rgb.format, PixelFormat::Rgb565Le);
        assert_eq!((rgb.width, rgb.height), (320, 320));
    }

    #[test]
    fn fallback_unknown_pm_defaults_to_480x480_jpeg() {
        let unknown = resolve_profile(250, 0);
        assert_eq!((unknown.width, unknown.height), (480, 480));
        assert_eq!(unknown.format, PixelFormat::Jpeg);
    }
}
