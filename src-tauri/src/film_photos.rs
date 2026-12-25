//! Photos in a film: what the export does to one that it doesn't do to a clip.
//!
//! The picture itself is the upright JPEG FoxCull keeps for looking at a photo
//! (`thumbs`, up to 3840 pixels), so a RAW or a HEIC goes in like any other and
//! the film shows what the Edit window showed. ffmpeg reads it once and works on
//! it once; only the finished frame is repeated.

use serde::Deserialize;

#[derive(Clone, Copy, Deserialize, Debug, PartialEq)]
pub struct EditPhoto {
    /// The slow zoom counts from this moment (seconds; below 0 = it hasn't begun
    /// yet). The second half of a photo that was split goes on where the first
    /// one ended.
    pub zoom_from_s: f64,
    /// How much bigger it gets every second. 0 = it stands still.
    pub zoom_per_s: f64,
}

/// A JPEG's colours as a film's: another matrix, and black at 16 instead of 0.
pub const TO_FILM: &str = "scale=in_color_matrix=bt601:in_range=pc:out_color_matrix=bt709:out_range=tv,format=yuv420p";

/// Hold the one frame for `frames` frames at `fps`, growing about the point that
/// stays put in the crop (0..1). The Edit window does the same sum: `driftAt` in
/// model.ts, `grow` in EditFrame.svelte.
pub fn hold(photo: &EditPhoto, fps: u32, frames: u64, x: f64, y: f64) -> String {
    let mut f = format!("loop=loop=-1:size=1:start=0,settb=1/{fps},setpts=N,fps={fps},trim=end_frame={frames}");
    if photo.zoom_per_s > 1e-6 {
        // Moves by fractions of a pixel, so it glides; zoompan and crop jump.
        // A corner is `keep` of the way in, and the picture `s` of the whole.
        let s = format!("(1/max(1,1+{:.6}*({:.6}+on/{fps})))", photo.zoom_per_s, photo.zoom_from_s);
        let (x, y) = (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0));
        let (l, t) = (format!("W*(1-{s})*{x:.6}"), format!("H*(1-{s})*{y:.6}"));
        let (r, b) = (format!("{l}+W*{s}"), format!("{t}+H*{s}"));
        f.push_str(&format!(
            ",perspective=x0='{l}':y0='{t}':x1='{r}':y1='{t}':x2='{l}':y2='{b}':x3='{r}':y3='{b}':interpolation=cubic:eval=frame"
        ));
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_photo_is_held_and_only_a_drifting_one_moves() {
        let still = hold(&EditPhoto { zoom_from_s: 0.0, zoom_per_s: 0.0 }, 30, 90, 0.5, 0.5);
        assert!(still.contains("trim=end_frame=90") && !still.contains("perspective"));
        let drift = hold(&EditPhoto { zoom_from_s: 1.5, zoom_per_s: 0.02 }, 60, 180, 0.0, 1.0);
        assert!(drift.contains("1+0.020000*(1.500000+on/60)"));
        assert!(drift.contains("eval=frame") && drift.contains("trim=end_frame=180"));
    }
}
