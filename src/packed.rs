//! Pictures that wait, many of them, until they are shown.

use image::ImageDecoder;
use jpeg_encoder::{ColorType, Encoder, SamplingFactor};

/// The pixels of a picture, premultiplied, in little room.
pub struct Packed {
    pub width: u32,
    pub height: u32,
    ink: Ink,
}

enum Ink {
    /// Drawings have large plain parts, which are nothing once packed.
    Whole(Vec<u8>),
    /// Photographs have none. Their opacity, if there is some, is kept as it is.
    Photo(Vec<u8>, Option<Vec<u8>>),
}

impl Packed {
    pub fn new(pixels: &[u8], width: u32, height: u32) -> Self {
        let whole = lz4_flex::compress_prepend_size(pixels);
        let count = (width * height) as usize;
        // A photograph takes a tenth of that as one.
        let photo = (whole.len() > count && count > 4096).then(|| photo(pixels, width, height));
        let ink = photo.flatten().unwrap_or(Ink::Whole(whole));
        Self { width, height, ink }
    }

    /// One that comes as a JPEG already.
    pub fn from_jpeg(jpeg: Vec<u8>) -> Option<Self> {
        let decoder = image::codecs::jpeg::JpegDecoder::new(std::io::Cursor::new(&jpeg)).ok()?;
        let (width, height) = decoder.dimensions();
        Some(Self { width, height, ink: Ink::Photo(jpeg, None) })
    }

    /// How many bytes it takes.
    pub fn weight(&self) -> usize {
        match &self.ink {
            Ink::Whole(data) => data.len(),
            Ink::Photo(jpeg, alpha) => jpeg.len() + alpha.as_ref().map_or(0, Vec::len),
        }
    }

    pub fn open(&self) -> Vec<u8> {
        let size = (self.width * self.height) as usize * 4;
        let read = match &self.ink {
            Ink::Whole(data) => lz4_flex::decompress_size_prepended(data).ok(),
            Ink::Photo(jpeg, alpha) => developed(jpeg, alpha.as_deref()),
        };
        // What cannot be read is not there.
        read.filter(|p| p.len() == size).unwrap_or_else(|| vec![0; size])
    }
}

fn photo(pixels: &[u8], width: u32, height: u32) -> Option<Ink> {
    let all = pixels.as_chunks::<4>().0;
    let mut jpeg = Vec::new();
    let mut encoder = Encoder::new(&mut jpeg, 88);
    encoder.set_sampling_factor(SamplingFactor::F_2_2);
    let (w, h) = (u16::try_from(width).ok()?, u16::try_from(height).ok()?);
    encoder.encode(pixels, w, h, ColorType::Rgba).ok()?;
    let opaque = all.iter().all(|p| p[3] == 255);
    let alpha = || all.iter().map(|p| p[3]).collect::<Vec<u8>>();
    let alpha = (!opaque).then(|| lz4_flex::compress_prepend_size(&alpha()));
    Some(Ink::Photo(jpeg, alpha))
}

fn developed(jpeg: &[u8], alpha: Option<&[u8]>) -> Option<Vec<u8>> {
    let decoder = image::codecs::jpeg::JpegDecoder::new(std::io::Cursor::new(jpeg)).ok()?;
    let grey = decoder.color_type() == image::ColorType::L8;
    let mut colours = vec![0; decoder.total_bytes() as usize];
    decoder.read_image(&mut colours).ok()?;
    let mut out: Vec<u8> = if grey {
        colours.iter().flat_map(|v| [*v, *v, *v, 255]).collect()
    } else {
        colours.as_chunks::<3>().0.iter().flat_map(|[r, g, b]| [*r, *g, *b, 255]).collect()
    };
    if let Some(alpha) = alpha {
        let alpha = lz4_flex::decompress_size_prepended(alpha).ok()?;
        for (p, a) in out.as_chunks_mut::<4>().0.iter_mut().zip(alpha) {
            // The edges of a JPEG tremble: no colour can be more than its opacity.
            *p = [p[0].min(a), p[1].min(a), p[2].min(a), a];
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(alpha: impl Fn(u32) -> u8) -> Vec<u8> {
        let grain = |i: u32| (crate::chance::hash(i64::from(i), 0, 3) * 24.0) as u8;
        let pixel = |i: u32| {
            let a = alpha(i);
            let v = |c: u8| ((u32::from(c) + u32::from(grain(i))) * u32::from(a) / 255) as u8;
            [v(120), v(60), v(20), a]
        };
        (0..200 * 100).flat_map(pixel).collect()
    }

    #[test]
    fn a_drawing_comes_back_as_it_was() {
        let mut pixels = vec![0; 200 * 100 * 4];
        pixels[4000..8000].fill(255);
        let packed = Packed::new(&pixels, 200, 100);
        assert!(packed.weight() < 2000);
        assert_eq!(packed.open(), pixels);
    }

    #[test]
    fn a_photograph_is_light_and_keeps_its_opacity() {
        for alpha in [|_: u32| 255_u8, |i: u32| if i % 200 < 100 { 0 } else { 128 }] {
            let pixels = noise(alpha);
            let packed = Packed::new(&pixels, 200, 100);
            assert!(packed.weight() < pixels.len() / 3, "{}", packed.weight());
            let open = packed.open();
            let pairs = open.as_chunks::<4>().0.iter().zip(pixels.as_chunks::<4>().0);
            let mut away = 0;
            for (a, b) in pairs {
                assert_eq!(a[3], b[3]);
                assert!(a[..3].iter().all(|v| *v <= a[3]));
                away += (0..3).map(|c| a[c].abs_diff(b[c]) as usize).sum::<usize>();
            }
            assert!(away < 200 * 100 * 3 * 9, "{away}");
        }
    }
}
