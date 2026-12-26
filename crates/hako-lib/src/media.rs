//! Laying out the images of a line side by side.

/// The space between images side by side, and between their rows.
pub const MEDIA_GAP: f32 = 8.0;
/// Images side by side go on in another row rather than get lower than this.
const MEDIA_MIN_H: f32 = 96.0;

/// An image or video to lay out beside others.
#[derive(Clone, Copy)]
pub struct MediaSize {
    pub w: f32,
    pub h: f32,
    /// Its width was asked for: it isn't made smaller to make room.
    pub fixed: bool,
}

/// Lays out the images of a line in rows at most `width` wide: how many are in each row, and
/// every one's width. The ones in a row get the same height, but no larger than they are.
pub fn media_rows(items: &[MediaSize], width: f32) -> (Vec<usize>, Vec<f32>) {
    let mut best = fill_rows(items, width, MEDIA_MIN_H);
    if best.0.len() > 1 {
        // The highest rows that aren't more of them, so the last one isn't left with a single
        // huge image.
        for step in 1..64 {
            let next = fill_rows(items, width, MEDIA_MIN_H + 8.0 * step as f32);
            if next.0.len() > best.0.len() {
                break;
            }
            best = next;
        }
    }
    best
}

/// `media_rows`, with as many in each row as fit without getting lower than `min_h`.
fn fill_rows(items: &[MediaSize], width: f32, min_h: f32) -> (Vec<usize>, Vec<f32>) {
    let (mut rows, mut widths) = (Vec::new(), Vec::new());
    let mut from = 0;
    while from < items.len() {
        let mut n = 1;
        let mut fitted = fit_row(&items[from..=from], width, min_h).0;
        while from + n < items.len() {
            let (next, fits) = fit_row(&items[from..=from + n], width, min_h);
            if !fits {
                break;
            }
            fitted = next;
            n += 1;
        }
        rows.push(n);
        widths.extend(fitted);
        from += n;
    }
    (rows, widths)
}

/// The widths of `items` side by side, and whether they fit there without getting lower than `min_h`.
fn fit_row(items: &[MediaSize], width: f32, min_h: f32) -> (Vec<f32>, bool) {
    let mut widths: Vec<Option<f32>> = items
        .iter()
        .map(|m| m.fixed.then_some(m.w.min(width)))
        .collect();
    let gaps = MEDIA_GAP * (items.len() - 1) as f32;
    loop {
        let room = width - gaps - widths.iter().flatten().sum::<f32>();
        let open = || items.iter().zip(&widths).filter(|(_, w)| w.is_none());
        let ratios: f32 = open().map(|(m, _)| m.w / m.h).sum();
        if ratios <= 0.0 {
            // Half a point of slack, as widths in the markup are rounded.
            return (widths.into_iter().flatten().collect(), room >= -0.5);
        }
        let h = room / ratios;
        // Ones smaller than that keep their size, which leaves more room for the others.
        if open().any(|(m, _)| m.h <= h) {
            for (m, w) in items.iter().zip(&mut widths) {
                if w.is_none() && m.h <= h {
                    *w = Some(m.w);
                }
            }
            continue;
        }
        let widths = items.iter().zip(widths);
        let widths = widths.map(|(m, w)| w.unwrap_or((m.w / m.h * h).max(1.0)));
        return (widths.collect(), h >= min_h);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size(w: f32, h: f32) -> MediaSize {
        MediaSize { w, h, fixed: false }
    }

    #[test]
    fn images_share_a_row_at_one_height() {
        // A square and one twice as wide: a third of the room, and two.
        let (rows, w) = media_rows(&[size(1000.0, 1000.0), size(2000.0, 1000.0)], 608.0);
        assert_eq!((rows, w), (vec![2], vec![200.0, 400.0]));
        // A small one keeps its size, and the other gets the rest.
        let (rows, w) = media_rows(&[size(100.0, 100.0), size(1000.0, 1000.0)], 608.0);
        assert_eq!((rows, w), (vec![2], vec![100.0, 500.0]));
        // Nothing is made larger to fill the row.
        let (_, w) = media_rows(&[size(100.0, 100.0), size(150.0, 100.0)], 608.0);
        assert_eq!(w, [100.0, 150.0]);
    }

    #[test]
    fn images_wrap_when_a_row_is_full() {
        let asked = |w: f32| MediaSize {
            w,
            h: w,
            fixed: true,
        };
        // Widths that were asked for are kept, so these don't fit beside each other.
        let (rows, w) = media_rows(&[asked(400.0), asked(300.0), size(900.0, 900.0)], 608.0);
        assert_eq!((rows, w), (vec![1, 2], vec![400.0, 300.0, 300.0]));
        // Eight squares would be 69 high; two rows of them are filled evenly.
        let (rows, _) = media_rows(&[size(900.0, 900.0); 8], 608.0);
        assert_eq!(rows, [4, 4]);
    }
}
