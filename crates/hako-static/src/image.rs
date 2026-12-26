//! How large image files are drawn, read from their headers.

use std::io::Cursor;

/// The width and height of an image as shown, `None` when it isn't one browsers can tell the size
/// of.
pub fn size(bytes: &[u8]) -> Option<(f32, f32)> {
    if let Ok(s) = imagesize::blob_size(bytes) {
        let (w, h) = (s.width as f32, s.height as f32);
        let (w, h) = if on_its_side(bytes) { (h, w) } else { (w, h) };
        return (w > 0.0 && h > 0.0).then_some((w, h));
    }
    svg_size(std::str::from_utf8(bytes).ok()?)
}

/// Whether a photo's EXIF data says to turn it by a quarter.
fn on_its_side(bytes: &[u8]) -> bool {
    let exif = exif::Reader::new().read_from_container(&mut Cursor::new(bytes));
    exif.ok()
        .and_then(|e| {
            let field = e.get_field(exif::Tag::Orientation, exif::In::PRIMARY)?;
            field.value.get_uint(0)
        })
        .is_some_and(|o| (5..=8).contains(&o))
}

fn svg_size(src: &str) -> Option<(f32, f32)> {
    let tag = &src[src.find("<svg")? + 4..];
    let tag = &tag[..tag.find('>')?];
    let attr = |name: &str| {
        let (at, _) = tag.match_indices(name).find(|(i, _)| {
            tag[..*i].ends_with(char::is_whitespace)
                && tag[i + name.len()..].trim_start().starts_with('=')
        })?;
        let value = tag[at + name.len()..].trim_start()[1..].trim_start();
        let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        value[1..].split(quote).next()
    };
    let length = |name| {
        let v: f32 = attr(name)?.trim().trim_end_matches("px").parse().ok()?;
        (v > 0.0).then_some(v)
    };
    let view = attr("viewBox").and_then(|v| {
        let v: Vec<f32> = v.split([' ', ',']).filter_map(|n| n.parse().ok()).collect();
        (v.len() == 4 && v[2] > 0.0 && v[3] > 0.0).then(|| (v[2], v[3]))
    });
    match (length("width"), length("height"), view) {
        (Some(w), Some(h), _) => Some((w, h)),
        (Some(w), None, Some((vw, vh))) => Some((w, w * vh / vw)),
        (None, Some(h), Some((vw, vh))) => Some((h * vw / vh, h)),
        (_, _, view) => view,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_size_of_svgs() {
        let of = |attrs: &str| size(format!("<?xml?><svg {attrs}><rect/></svg>").as_bytes());
        assert_eq!(of("width='640px' height=\"240\""), Some((640.0, 240.0)));
        assert_eq!(of("viewBox=\"0 0 20 10\""), Some((20.0, 10.0)));
        assert_eq!(
            of("width=\"100%\" viewBox=\"0,0,20,10\""),
            Some((20.0, 10.0))
        );
        assert_eq!(of("width=\"40\" viewBox=\"0 0 20 10\""), Some((40.0, 20.0)));
        assert_eq!(of("stroke-width=\"3\""), None);
        assert_eq!(size(b"no image"), None);
    }
}
