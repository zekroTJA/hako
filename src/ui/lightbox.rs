//! An embedded image maximized over the darkened window. Scrolling a mouse wheel, pinching or
//! clicking zooms in where the pointer is; dragging or scrolling a trackpad moves around in it.

use std::path::PathBuf;

use rune::{Cursor, Cx, Drag, El, Image, MagnifyEvent, Phase, Tx, WheelEvent, col, el};

use crate::app::{App, Media};

/// The space left around the fitted image, on both sides together.
const MARGIN: f32 = 96.0;
/// How far a click zooms in.
const CLICK_ZOOM: f32 = 2.5;

/// The maximized image and the part of it in view.
pub struct Lightbox {
    pub path: PathBuf,
    /// The image at its full size; the note's own copy may be reduced (`app::load_image`).
    pub full: Option<Image>,
    /// `full` is on the GPU. Until then the note's copy shows, so nothing blinks.
    pub sharp: bool,
    /// 1 is fitted to the window.
    zoom: f32,
    /// How far the image's center is from the window's.
    pan: [f32; 2],
    /// `pan` when the drag began.
    grabbed: [f32; 2],
}

/// The sizes zooming depends on.
#[derive(Clone, Copy)]
struct Frame {
    window: [f32; 2],
    /// The image fitted to the window.
    fit: [f32; 2],
    max_zoom: f32,
}

impl Frame {
    fn new(window: [f32; 2], image: [f32; 2]) -> Frame {
        let scale = ((window[0] - MARGIN) / image[0])
            .min((window[1] - MARGIN) / image[1])
            .max(0.01);
        Frame {
            window,
            fit: [image[0] * scale, image[1] * scale],
            // Far enough to tell the pixels of a large image apart.
            max_zoom: (4.0 / scale).max(8.0),
        }
    }

    /// `pan`, kept from moving the image further than its edges.
    fn clamp(&self, pan: [f32; 2], zoom: f32) -> [f32; 2] {
        [0, 1].map(|i| {
            let room = ((self.fit[i] * zoom - (self.window[i] - MARGIN)) / 2.0).max(0.0);
            pan[i].clamp(-room, room)
        })
    }
}

impl Lightbox {
    pub fn new(path: PathBuf, full: Option<Image>) -> Lightbox {
        Lightbox {
            path,
            full,
            sharp: false,
            zoom: 1.0,
            pan: [0.0; 2],
            grabbed: [0.0; 2],
        }
    }

    fn zoomed(&self) -> bool {
        self.zoom > 1.001
    }

    /// Zooms to `zoom`, keeping what's at `at` (from the window's center) where it is.
    fn zoom_to(&mut self, zoom: f32, at: [f32; 2], f: Frame) {
        let zoom = zoom.clamp(1.0, f.max_zoom);
        let by = zoom / self.zoom;
        let pan = [0, 1].map(|i| at[i] - (at[i] - self.pan[i]) * by);
        self.pan = f.clamp(pan, zoom);
        self.zoom = zoom;
    }

    fn pan_to(&mut self, pan: [f32; 2], f: Frame) {
        self.pan = f.clamp(pan, self.zoom);
    }
}

/// The maximized image, if there is one. A click beside it or Escape closes it.
pub fn view(s: &App, cx: &mut Cx<App>) -> Option<El> {
    let l = s.lightbox.as_ref()?;
    let Some(Media::Image(img)) = s.media.get(&l.path) else {
        return None;
    };
    let shown = l.full.as_ref().filter(|_| l.sharp).unwrap_or(img);
    let window = cx
        .layout_with("root", |r| [r[2], r[3]])
        .unwrap_or([1180.0, 760.0]);
    let image = img
        .intrinsic_size()
        .map_or(window, |[w, h]| [w.max(1.0), h.max(1.0)]);
    let f = Frame::new(window, image);
    let [w, h] = f.fit.map(|v| v * l.zoom);
    // Again, since the window may have been resized.
    let [px, py] = f.clamp(l.pan, l.zoom);
    let from_center = move |x: f32, y: f32| [x - window[0] / 2.0, y - window[1] / 2.0];
    let close = |s: &mut App| s.lightbox = None;

    let picture = el()
        .key("lightbox-img")
        .absolute((window[0] - w) / 2.0 + px, (window[1] - h) / 2.0 + py)
        .size(w, h)
        .radius(6.0)
        .pixels(shown.pixels())
        .role("img")
        .cursor(if l.zoomed() { Cursor::Grab } else { Cursor::ZoomIn })
        .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| {
            let Some(l) = &mut s.lightbox else { return };
            match d.phase {
                Phase::Down => l.grabbed = l.pan,
                Phase::Up if d.dx.abs() + d.dy.abs() <= 4.0 => {
                    // A click: in, or back out.
                    let to = if l.zoomed() { 1.0 } else { CLICK_ZOOM };
                    let at = [d.x - d.w / 2.0 + l.pan[0], d.y - d.h / 2.0 + l.pan[1]];
                    l.zoom_to(to, at, f);
                    tx.animated();
                    return;
                }
                _ => l.pan_to([l.grabbed[0] + d.dx, l.grabbed[1] + d.dy], f),
            }
            tx.instant();
        });
    Some(
        col()
            .key("lightbox")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .fill(rune::Color::BLACK.alpha(0.88))
            .modal(true, close)
            .on_escape(move |s: &mut App, _| close(s))
            .on_press(close)
            .cursor(Cursor::ZoomOut)
            .on_wheel(move |s: &mut App, ev: WheelEvent, tx: &mut Tx| {
                let Some(l) = &mut s.lightbox else {
                    return false;
                };
                if ev.precise && !ev.mods.cmd && !ev.mods.ctrl {
                    // A trackpad moves the image; pinching zooms.
                    l.pan_to([l.pan[0] + ev.dx, l.pan[1] + ev.dy], f);
                } else {
                    let to = l.zoom * (ev.dy * 0.005).exp();
                    l.zoom_to(to, from_center(ev.x, ev.y), f);
                }
                tx.instant();
                true
            })
            .on_magnify(move |s: &mut App, ev: MagnifyEvent, tx: &mut Tx| {
                let Some(l) = &mut s.lightbox else {
                    return false;
                };
                let to = l.zoom * (1.0 + ev.delta).max(0.1);
                l.zoom_to(to, from_center(ev.x, ev.y), f);
                tx.instant();
                true
            })
            .child(picture),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zooms_around_the_pointer_and_stops_at_the_edges() {
        // Fits at 1000x500 in the window, with room above and below.
        let f = Frame::new([1096.0, 796.0], [2000.0, 1000.0]);
        assert_eq!(f.fit, [1000.0, 500.0]);
        let mut l = Lightbox::new(PathBuf::new(), None);
        l.pan_to([50.0, 50.0], f);
        assert_eq!(l.pan, [0.0, 0.0]);
        // The point under the pointer stays: 100 from the center is 200 at twice the size.
        l.zoom_to(2.0, [100.0, 50.0], f);
        assert_eq!(l.pan, [-100.0, -50.0]);
        l.pan_to([9999.0, -9999.0], f);
        assert_eq!(l.pan, [500.0, -150.0]);
        l.zoom_to(0.1, [300.0, 0.0], f);
        assert_eq!((l.zoom, l.pan), (1.0, [0.0, 0.0]));
        l.zoom_to(1000.0, [0.0, 0.0], f);
        assert_eq!(l.zoom, f.max_zoom);
    }
}
