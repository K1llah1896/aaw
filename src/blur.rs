//! Box blur for the backdrop snapshot.
//!
//! The blur runs on plain `0x00RRGGBB` pixels so it can be exercised without a
//! window: the backdrop is a still image taken once per session, and three
//! passes of a box blur are a cheap stand-in for a gaussian.

/// Blur `canvas` in place with `passes` box passes of the given radius.
///
/// Each pass is a horizontal sweep followed by a vertical one, both driven by
/// running sums, so the cost is linear in pixels rather than in the radius. The
/// alpha byte is left alone: opacity is applied when the backdrop is composited.
pub fn blur(canvas: &mut [u32], width: usize, height: usize, radius: i32, passes: usize) {
    if radius <= 0 || width == 0 || height == 0 || canvas.len() < width * height {
        return;
    }
    let radius = (radius as usize)
        .min(width.min(height).saturating_sub(1) / 2)
        .max(1);
    let mut scratch = vec![0u32; width * height];
    // One extra entry per line so the range sum is a plain subtraction.
    let mut sums = vec![0u64; (width.max(height) + 1) * 3];

    for _ in 0..passes {
        for row in 0..height {
            let base = row * width;
            for column in 0..width {
                accumulate(&mut sums, column, canvas[base + column]);
            }
            prefix_sums(&mut sums, width);
            for column in 0..width {
                let from = column.saturating_sub(radius);
                let to = (column + radius).min(width - 1);
                scratch[base + column] = average(&sums, from, to);
            }
        }
        for column in 0..width {
            for row in 0..height {
                accumulate(&mut sums, row, scratch[row * width + column]);
            }
            prefix_sums(&mut sums, height);
            for row in 0..height {
                let from = row.saturating_sub(radius);
                let to = (row + radius).min(height - 1);
                canvas[row * width + column] = average(&sums, from, to);
            }
        }
    }
}

/// Store one pixel's channels at `position + 1`, leaving slot zero for the
/// leading zero a prefix sum needs.
fn accumulate(sums: &mut [u64], position: usize, pixel: u32) {
    let index = (position + 1) * 3;
    sums[index] = ((pixel >> 16) & 0xff) as u64;
    sums[index + 1] = ((pixel >> 8) & 0xff) as u64;
    sums[index + 2] = (pixel & 0xff) as u64;
}

/// Turn the per-position channel values into running sums, in place.
fn prefix_sums(sums: &mut [u64], length: usize) {
    sums[0] = 0;
    sums[1] = 0;
    sums[2] = 0;
    for position in 0..length {
        let previous = position * 3;
        let current = (position + 1) * 3;
        sums[current] += sums[previous];
        sums[current + 1] += sums[previous + 1];
        sums[current + 2] += sums[previous + 2];
    }
}

/// Mean of `sums[from..=to]` for the three colour channels.
fn average(sums: &[u64], from: usize, to: usize) -> u32 {
    let base = from * 3;
    let end = (to + 1) * 3;
    let count = (to - from + 1) as u64;
    let red = (sums[end] - sums[base]) / count;
    let green = (sums[end + 1] - sums[base + 1]) / count;
    let blue = (sums[end + 2] - sums[base + 2]) / count;
    ((red as u32) << 16) | ((green as u32) << 8) | (blue as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(red: u8, green: u8, blue: u8) -> u32 {
        ((red as u32) << 16) | ((green as u32) << 8) | blue as u32
    }

    fn channels(value: u32) -> (u8, u8, u8) {
        (
            ((value >> 16) & 0xff) as u8,
            ((value >> 8) & 0xff) as u8,
            (value & 0xff) as u8,
        )
    }

    #[test]
    fn a_uniform_image_survives_unchanged() {
        let mut canvas = vec![pixel(0x12, 0x34, 0x56); 40 * 30];
        blur(&mut canvas, 40, 30, 4, 3);
        for value in canvas {
            assert_eq!(channels(value), (0x12, 0x34, 0x56));
        }
    }

    #[test]
    fn a_bright_pixel_spreads_and_dims() {
        let (width, height) = (33, 21);
        let mut canvas = vec![pixel(0, 0, 0); width * height];
        let center = (height / 2) * width + width / 2;
        canvas[center] = pixel(255, 255, 255);
        blur(&mut canvas, width, height, 3, 1);
        // The source pixel is no longer the brightest, and its neighbours are
        // no longer black: the energy moved outward.
        assert!(canvas[center] != pixel(255, 255, 255));
        assert_ne!(canvas[center - 1], pixel(0, 0, 0));
        assert_eq!(canvas[0], pixel(0, 0, 0));
        // A single bright pixel can only get dimmer, never brighter: a
        // mismatched running sum would have produced values above 255 that a
        // release build would wrap and a checked build would panic on.
        let brightest = canvas.iter().map(|v| channels(*v).0).max().unwrap();
        assert!(brightest < 255, "the peak stayed at {brightest}");
    }

    #[test]
    fn every_pixel_stays_a_sane_colour() {
        // A gradient is the case that broke when the running sums were never
        // summed: subtracting two unrelated values produced nonsense, and in a
        // checked build it panicked outright.
        let (width, height) = (64, 48);
        let mut canvas = Vec::with_capacity(width * height);
        for row in 0..height {
            for column in 0..width {
                canvas.push(pixel((column * 4) as u8, (row * 5) as u8, 0x40));
            }
        }
        let red_of = |value: u32| channels(value).0;
        let before: Vec<u8> = canvas[..width].iter().map(|value| red_of(*value)).collect();
        blur(&mut canvas, width, height, 6, 3);
        let after: Vec<u8> = canvas[..width].iter().map(|value| red_of(*value)).collect();

        let spread = |values: &[u8]| {
            let high = values.iter().copied().max().unwrap_or(0);
            let low = values.iter().copied().min().unwrap_or(0);
            high - low
        };
        assert!(
            spread(&after) < spread(&before),
            "blur should flatten the gradient: {} -> {}",
            spread(&before),
            spread(&after)
        );
        for value in &canvas {
            assert_eq!(channels(*value).2, 0x40, "an untouched channel drifted");
        }
    }

    #[test]
    fn tiny_images_do_not_overflow_the_radius() {
        for (width, height) in [(1, 1), (1, 9), (9, 1), (2, 3), (3, 2)] {
            let mut canvas = vec![pixel(0x10, 0x20, 0x30); width * height];
            blur(&mut canvas, width, height, 40, 2);
            assert_eq!(channels(canvas[0]), (0x10, 0x20, 0x30));
        }
    }

    #[test]
    fn a_radius_of_zero_or_a_bad_length_leaves_the_image_alone() {
        let mut canvas = vec![pixel(1, 2, 3); 4];
        blur(&mut canvas, 2, 2, 0, 3);
        assert_eq!(canvas, vec![pixel(1, 2, 3); 4]);
        let mut short = vec![pixel(1, 2, 3); 3];
        blur(&mut short, 2, 2, 2, 2);
        assert_eq!(short, vec![pixel(1, 2, 3); 3]);
    }
}
