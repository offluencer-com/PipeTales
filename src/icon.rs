//! The app's icon: the "smoking pipe" of Material Design Icons (Apache 2.0,
//! pictogrammers.com), beige on dark brown. `assets/icon.svg` has the name
//! under it (MedievalSharp, OFL, as outlines) for big sizes: the desktop, the
//! launcher, the Windows program file (`assets/icon.ico`, see `build.rs`).
//! `assets/icon-small.svg` is the pipe alone, for small sizes: the window
//! and the task bar get it from raw pixels made once from that drawing
//! (`rsvg-convert -w 128 assets/icon-small.svg | magick - rgba:assets/icon-128.rgba`),
//! so no picture decoder is needed.

use eframe::egui::IconData;

const SIZE: u32 = 128;
const PIXELS: &[u8] = include_bytes!("../assets/icon-128.rgba");

pub fn window_icon() -> IconData {
    IconData { rgba: PIXELS.to_vec(), width: SIZE, height: SIZE }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_icon_is_whole() {
        let icon = super::window_icon();
        assert_eq!(icon.rgba.len(), (icon.width * icon.height * 4) as usize);
        // a corner is see-through (round edges), the middle is not
        assert_eq!(icon.rgba[3], 0);
        let mid = ((64 * 128 + 64) * 4) as usize;
        assert_eq!(icon.rgba[mid + 3], 255);
    }
}
