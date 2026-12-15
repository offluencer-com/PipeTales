//! The app's icon: a churchwarden pipe on dark green and wood brown (`assets/icon.svg`).
//! The window gets it from raw pixels made once from that drawing
//! (`magick assets/icon.png -resize 128x128 rgba:assets/icon-128.rgba`),
//! so no picture decoder is needed. The Windows program file gets
//! `assets/icon.ico` (see `build.rs`).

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
