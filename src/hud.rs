//! Overlay HUD layout and the paint-evidence hash.
//!
//! The layout lives here rather than in the Windows layer so the property the
//! probe depends on — which lines the evidence hash covers — is testable on any
//! platform.

/// Left edge of the HUD panel, in physical pixels.
pub const HUD_X: i32 = 24;
/// Top edge of the HUD panel.
pub const HUD_Y: i32 = 24;
/// Width of the HUD panel.
pub const HUD_WIDTH: i32 = 248;
/// Height of the HUD panel: five lines and the padding around them.
pub const HUD_HEIGHT: i32 = 172;
/// Height of one text line.
pub const HUD_FONT_HEIGHT: i32 = 22;
/// Vertical pitch between lines.
pub const HUD_LINE: i32 = 32;
/// Padding between the panel edge and the first line.
pub const HUD_PAD: i32 = 8;

/// Line indices, top to bottom.
pub const LINE_HITS: i32 = 0;
pub const LINE_ACCURACY: i32 = 1;
pub const LINE_TIME: i32 = 2;
pub const LINE_SENSITIVITY: i32 = 3;
pub const LINE_PAUSED: i32 = 4;

/// Number of leading lines the paint-evidence hash covers.
///
/// Only the hit and accuracy lines: the elapsed time changes every frame and the
/// sensitivity and paused lines are not evidence of a changed session, so
/// including any of them would let an unchanged counter still alter the hash.
pub const HASHED_LINES: i32 = 2;

/// Top edge of one HUD line.
pub const fn line_top(line: i32) -> i32 {
    HUD_Y + HUD_PAD + HUD_LINE * line
}

/// The rectangle one text line occupies: `(left, top, right, bottom)`.
pub const fn line_region(line: i32) -> (i32, i32, i32, i32) {
    let top = line_top(line);
    (HUD_X, top, HUD_X + HUD_WIDTH, top + HUD_FONT_HEIGHT)
}

/// The region the paint-evidence hash covers: `(left, top, right, bottom)`.
pub const fn hashed_region() -> (i32, i32, i32, i32) {
    (
        HUD_X,
        HUD_Y + HUD_PAD,
        HUD_X + HUD_WIDTH,
        HUD_Y + HUD_PAD + HUD_LINE * HASHED_LINES,
    )
}

/// FNV-1a over one premultiplied-BGRA region of a canvas.
///
/// The region is clipped to the canvas so a smaller-than-expected surface
/// produces a hash of what exists rather than a panic.
pub fn region_hash(canvas: &[u32], width: usize, region: (i32, i32, i32, i32)) -> u64 {
    let (left, top, right, bottom) = region;
    let left = left.max(0) as usize;
    let top = top.max(0) as usize;
    let height = canvas.len() / width.max(1);
    let right = (right.max(0) as usize).min(width);
    let bottom = (bottom.max(0) as usize).min(height);
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for y in top..bottom {
        for x in left..right {
            let pixel = canvas[y * width + x];
            for byte in pixel.to_le_bytes() {
                hash ^= u64::from(byte);
                hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    const SURFACE_WIDTH: usize = HUD_X as usize + HUD_WIDTH as usize + 40;
    const SURFACE_HEIGHT: usize = HUD_HEIGHT as usize + 40;

    fn canvas() -> Vec<u32> {
        vec![0xff20_2020; SURFACE_WIDTH * SURFACE_HEIGHT]
    }

    fn set(canvas: &mut [u32], x: i32, y: i32, value: u32) {
        let index = y as usize * SURFACE_WIDTH + x as usize;
        canvas[index] = value;
    }

    #[test]
    fn the_hashed_region_covers_the_hit_and_accuracy_lines() {
        let region = hashed_region();
        let (left, top, right, bottom) = region;
        assert_eq!(left, HUD_X);
        assert_eq!(top, line_top(LINE_HITS));
        assert!(bottom > line_top(LINE_ACCURACY));
        assert!(bottom <= line_top(LINE_TIME), "the time line must stay out");
        assert!(right > left);

        let mut changed = canvas();
        let hash = region_hash(&changed, SURFACE_WIDTH, region);
        set(
            &mut changed,
            HUD_X + 4,
            line_top(LINE_HITS) + 4,
            0xffff_ffff,
        );
        assert_ne!(region_hash(&changed, SURFACE_WIDTH, region), hash);

        let mut accuracy = canvas();
        set(
            &mut accuracy,
            HUD_X + 4,
            line_top(LINE_ACCURACY) + 4,
            0xffff_ffff,
        );
        assert_ne!(region_hash(&accuracy, SURFACE_WIDTH, region), hash);
    }

    #[test]
    fn a_drawn_sensitivity_line_does_not_change_the_evidence_hash() {
        let region = hashed_region();
        let base = canvas();
        let hash = region_hash(&base, SURFACE_WIDTH, region);
        let mut with_sensitivity = base.clone();
        for x in HUD_X..(HUD_X + HUD_WIDTH) {
            set(
                &mut with_sensitivity,
                x,
                line_top(LINE_SENSITIVITY) + 6,
                0xffff_ffff,
            );
        }
        assert_eq!(region_hash(&with_sensitivity, SURFACE_WIDTH, region), hash);
    }

    #[test]
    fn a_drawn_paused_line_does_not_change_the_evidence_hash() {
        let region = hashed_region();
        let base = canvas();
        let hash = region_hash(&base, SURFACE_WIDTH, region);
        let mut with_paused = base.clone();
        for x in HUD_X..(HUD_X + HUD_WIDTH) {
            set(&mut with_paused, x, line_top(LINE_PAUSED) + 6, 0xffff_ffff);
        }
        assert_eq!(region_hash(&with_paused, SURFACE_WIDTH, region), hash);
    }

    #[test]
    fn a_line_region_covers_that_line_only() {
        let sensitivity = line_region(LINE_SENSITIVITY);
        let paused = line_region(LINE_PAUSED);
        assert_eq!(sensitivity.1, line_top(LINE_SENSITIVITY));
        assert_eq!(sensitivity.3 - sensitivity.1, HUD_FONT_HEIGHT);
        assert!(sensitivity.3 <= paused.1, "the lines do not overlap");
        assert_eq!(sensitivity.2, HUD_X + HUD_WIDTH);
        assert_eq!(sensitivity.0, hashed_region().0);
    }

    #[test]
    fn every_line_fits_inside_the_panel() {
        assert!(line_top(LINE_PAUSED) + HUD_FONT_HEIGHT <= HUD_Y + HUD_HEIGHT);
        assert!(hashed_region().3 <= HUD_Y + HUD_HEIGHT);
    }

    #[test]
    fn a_region_larger_than_the_canvas_is_clipped() {
        let small = vec![0u32; 4];
        let hash = region_hash(&small, 2, (-10, -10, 10, 10));
        assert_ne!(hash, 0);
        // A zero width never divides by zero.
        assert_ne!(region_hash(&small, 0, (0, 0, 2, 2)), 0);
    }
}
