//! Blurred copies of images, shown in their place while a spoiler covers them.

use rune::{Image, Pixels};

/// The most pixels an image is reduced to on its longer side before it's blurred: what is left to
/// tell of it, whatever its size.
const SIDE: usize = 32;
/// How much larger the blurred copy is than the reduced image, so it scales up smoothly.
const SCALE: usize = 4;
/// How far the blur reaches, in pixels of the reduced image.
const SIGMA: f32 = 1.2;

/// A blurred copy of `img`, once it's decoded.
pub fn blurred(img: &Image) -> Option<Pixels> {
    let [w, h] = img.size()?;
    let mut level = 0;
    while (w.max(h) as usize >> level) > SIDE {
        level += 1;
    }
    let (w, h, rgba) = img.mip_to_rgba(level)?;
    let (w, h, rgba) = blur(w as usize, h as usize, &rgba);
    Some(Pixels::from_rgba(w as u32, h as u32, rgba))
}

/// `rgba`, `SCALE` times as large and blurred.
fn blur(w: usize, h: usize, rgba: &[u8]) -> (usize, usize, Vec<u8>) {
    // Transparent pixels don't add their colour.
    let px: Vec<[f32; 4]> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| {
            let a = f32::from(p[3]) / 255.0;
            [0, 1, 2, 3].map(|i| f32::from(p[i]) * if i < 3 { a } else { 1.0 })
        })
        .collect();
    let across = spread(&px, w, h);
    let down = spread(&across, h, w * SCALE);
    let out = down.iter().flat_map(|p| {
        let a = (p[3] / 255.0).max(1e-4);
        [p[0] / a, p[1] / a, p[2] / a, p[3]].map(|v| v.round() as u8)
    });
    (w * SCALE, h * SCALE, out.collect())
}

/// Blurs and enlarges the `rows` rows of `len` pixels along their length. The result has rows and
/// columns swapped, so doing it twice does both directions.
fn spread(px: &[[f32; 4]], len: usize, rows: usize) -> Vec<[f32; 4]> {
    let reach = (SIGMA * 3.0).ceil() as isize;
    let mut out = Vec::with_capacity(px.len() * SCALE);
    for x in 0..len * SCALE {
        let center = (x as f32 + 0.5) / SCALE as f32 - 0.5;
        let near = center.round() as isize;
        let weights: Vec<(usize, f32)> = (near - reach..=near + reach)
            .map(|i| {
                let d = (i as f32 - center) / SIGMA;
                // Past an edge, its last pixel goes on.
                (i.clamp(0, len as isize - 1) as usize, (-d * d / 2.0).exp())
            })
            .collect();
        let total: f32 = weights.iter().map(|(_, w)| w).sum();
        for y in 0..rows {
            let mut sum = [0.0; 4];
            for &(i, w) in &weights {
                for (s, v) in sum.iter_mut().zip(px[y * len + i]) {
                    *s += v * w / total;
                }
            }
            out.push(sum);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blurs_across_and_down() {
        // Three wide, two high: black, but for white on the right.
        let row = [[0, 0, 0, 255], [0, 0, 0, 255], [255, 255, 255, 255]].concat();
        let (w, h, out) = blur(3, 2, &[row.clone(), row].concat());
        assert_eq!((w, h, out.len()), (12, 8, 12 * 8 * 4));
        let at = |x: usize, y: usize| out[(y * w + x) * 4];
        assert!(at(0, 0) < at(6, 0) && at(6, 0) < at(11, 0));
        assert_eq!(at(6, 0), at(6, 7));
        assert!(out.chunks(4).all(|p| p[3] == 255));
        // A single colour stays what it is, and see-through ones don't darken it.
        let (.., out) = blur(2, 1, &[200, 100, 50, 255, 0, 0, 0, 0]);
        assert!(out.chunks(4).all(|p| p[..3] == [200, 100, 50]));
    }
}
