use cooler_lcd_studio_lib::media::decoder::load_media;
use image::{Rgb, RgbImage};

#[test]
fn editor_image_formats_round_trip_from_unicode_paths() {
    let dir = tempfile::tempdir().unwrap();
    let image = RgbImage::from_pixel(96, 60, Rgb([190, 50, 20]));
    for ext in ["png", "jpg", "jpeg", "bmp", "webp", "gif"] {
        let path = dir.path().join(format!("Фон 屏幕.{ext}"));
        image.save(&path).unwrap();
        let media = load_media(&path, 320, 240, 8).unwrap();
        assert_eq!(media.frames.len(), 1);
        let frame = media.frames[0].decode_rgba().unwrap();
        assert!(frame.width() >= 320 && frame.height() >= 240);
    }
}

#[test]
fn malformed_backgrounds_report_an_error() {
    let dir = tempfile::tempdir().unwrap();
    for ext in ["png", "gif", "unknown", "zt"] {
        let path = dir.path().join(format!("broken.{ext}"));
        std::fs::write(&path, "corrupt file").unwrap();
        assert!(load_media(&path, 320, 240, 15).is_err());
    }
}
