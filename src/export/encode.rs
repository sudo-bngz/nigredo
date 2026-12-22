//! Writes pixels in each format.

use std::io::Cursor;

use jpeg_encoder::{ColorType as JpegColour, PixelDensity, PixelDensityUnit, SamplingFactor};
use tiff::encoder::{
    Compression as TiffCompression, DeflateLevel, Rational, TiffEncoder, colortype,
};
use tiff::tags::{ExtraSamples, ResolutionUnit, Tag};
use tiny_skia::Pixmap;
use webp_animation::{EncoderOptions, EncodingConfig, EncodingType, LossyEncodingConfig};

use super::motion::{self, Motion};
use super::palette::Palette;
use super::{Error, Format, Options};
use crate::drawing::Drawing;
use crate::render::View;

/// How a TIFF is packed. None of them loses anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compression {
    None,
    Lzw,
    Deflate,
}

pub fn raster(
    drawing: &Drawing,
    view: &View,
    o: &Options,
    go_on: &mut dyn FnMut(f32) -> bool,
) -> Result<Vec<u8>, Error> {
    if !go_on(0.0) {
        return Err(Error::Stopped);
    }
    let frames = o.motion().frames();
    let mut advance = |done: u32| {
        if go_on(done as f32 / frames as f32) { Ok(()) } else { Err(Error::Stopped) }
    };
    match o.format {
        Format::Jpeg => jpeg(&straight(&motion::still(drawing, view, o)?), o),
        Format::Tiff => tiff(&straight(&motion::still(drawing, view, o)?), o),
        Format::Png => png(drawing, view, o, &mut advance),
        Format::Gif => gif(drawing, view, o, &mut advance),
        Format::WebP => webp(drawing, view, o, &mut advance),
        Format::Mp4 | Format::Mov => super::video::film(drawing, view, o, &mut advance),
        Format::Svg | Format::Pdf => Err(Error::Failed("not a pixel format".into())),
    }
}

/// Undoes the premultiplied alpha that drawing works with.
pub(super) fn straight(pixmap: &Pixmap) -> Vec<u8> {
    let mut out = Vec::with_capacity(pixmap.data().len());
    for p in pixmap.pixels() {
        let c = p.demultiply();
        out.extend([c.red(), c.green(), c.blue(), c.alpha()]);
    }
    out
}

fn opaque(rgba: &[u8]) -> Vec<u8> {
    rgba.as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect()
}

fn jpeg(rgba: &[u8], o: &Options) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    let mut encoder = jpeg_encoder::Encoder::new(&mut out, o.quality.clamp(1, 100));
    encoder.set_progressive(o.progressive);
    encoder.set_optimized_huffman_tables(true);
    // Thin coloured lines smear when colour is kept at half the resolution.
    let sharp = o.quality >= 80;
    encoder.set_sampling_factor(if sharp { SamplingFactor::F_1_1 } else { SamplingFactor::F_2_2 });
    let density = o.density.min(65_535) as u16;
    encoder
        .set_density(PixelDensity { density: (density, density), unit: PixelDensityUnit::Inches });
    encoder
        .encode(&opaque(rgba), o.width as u16, o.height as u16, JpegColour::Rgb)
        .map_err(Error::from)?;
    Ok(out)
}

fn tiff(rgba: &[u8], o: &Options) -> Result<Vec<u8>, Error> {
    let mut out = Cursor::new(Vec::new());
    let compression = match o.compression {
        Compression::None => TiffCompression::Uncompressed,
        Compression::Lzw => TiffCompression::Lzw,
        Compression::Deflate => TiffCompression::Deflate(DeflateLevel::Balanced),
    };
    let mut encoder =
        TiffEncoder::new(&mut out).map_err(Error::from)?.with_compression(compression);
    let resolution = Rational { n: o.density.max(1), d: 1 };
    if o.is_transparent() {
        let mut image =
            encoder.new_image::<colortype::RGBA8>(o.width, o.height).map_err(Error::from)?;
        image.resolution(ResolutionUnit::Inch, resolution);
        // Says that the fourth channel is a transparency, not multiplied in.
        image
            .encoder()
            .write_tag(Tag::ExtraSamples, &[ExtraSamples::UnassociatedAlpha][..])
            .map_err(Error::from)?;
        image.write_data(rgba).map_err(Error::from)?;
    } else {
        let mut image =
            encoder.new_image::<colortype::RGB8>(o.width, o.height).map_err(Error::from)?;
        image.resolution(ResolutionUnit::Inch, resolution);
        image.write_data(&opaque(rgba)).map_err(Error::from)?;
    }
    Ok(out.into_inner())
}

/// One palette for the whole film, or colours would flicker between frames.
fn shared_palette(drawing: &Drawing, view: &View, o: &Options) -> Result<Palette, Error> {
    let pictures = motion::glimpses(drawing, view, o)?;
    let pictures: Vec<Vec<u8>> = pictures.iter().map(straight).collect();
    let pictures: Vec<&[u8]> = pictures.iter().map(Vec::as_slice).collect();
    Ok(Palette::of(&pictures, usize::from(o.colours), o.is_transparent()))
}

fn png(
    drawing: &Drawing,
    view: &View,
    o: &Options,
    advance: &mut dyn FnMut(u32) -> Result<(), Error>,
) -> Result<Vec<u8>, Error> {
    let mut palette = o.indexed.then(|| shared_palette(drawing, view, o)).transpose()?;
    let motion = o.motion();
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, o.width, o.height);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Balanced);
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    let per_metre = (o.density as f32 / 0.0254).round() as u32;
    encoder.set_pixel_dims(Some(png::PixelDimensions {
        xppu: per_metre,
        yppu: per_metre,
        unit: png::Unit::Meter,
    }));
    if let Some(palette) = &palette {
        encoder.set_color(png::ColorType::Indexed);
        encoder.set_palette(palette.colours.concat());
        if palette.clear.is_some() {
            // The clear entry is the last one.
            let mut alphas = vec![255; palette.colours.len()];
            alphas[palette.colours.len() - 1] = 0;
            encoder.set_trns(alphas);
        }
    } else if o.is_transparent() {
        encoder.set_color(png::ColorType::Rgba);
    } else {
        encoder.set_color(png::ColorType::Rgb);
    }
    if motion != Motion::Still {
        encoder.set_animated(motion.frames(), 0).map_err(Error::from)?;
        encoder.set_dispose_op(png::DisposeOp::None).map_err(Error::from)?;
        encoder.set_blend_op(png::BlendOp::Source).map_err(Error::from)?;
    }
    let mut writer = encoder.write_header().map_err(Error::from)?;
    motion::play(drawing, view, o, &mut |frame, picture| {
        if motion != Motion::Still {
            let delay = motion.delay(frame).min(65_535) as u16;
            writer.set_frame_delay(delay, 1000).map_err(Error::from)?;
        }
        let rgba = straight(picture);
        let data = match &mut palette {
            Some(palette) => palette.index(&rgba, o.width as usize, o.dither),
            None if o.is_transparent() => rgba,
            None => opaque(&rgba),
        };
        writer.write_image_data(&data).map_err(Error::from)?;
        advance(frame + 1)
    })?;
    writer.finish().map_err(Error::from)?;
    Ok(out)
}

fn gif(
    drawing: &Drawing,
    view: &View,
    o: &Options,
    advance: &mut dyn FnMut(u32) -> Result<(), Error>,
) -> Result<Vec<u8>, Error> {
    let mut palette = shared_palette(drawing, view, o)?;
    let motion = o.motion();
    let (width, height) = (o.width as usize, o.height as usize);
    let mut out = Vec::new();
    let mut encoder =
        gif::Encoder::new(&mut out, o.width as u16, o.height as u16, &palette.colours.concat())
            .map_err(Error::from)?;
    if motion != Motion::Still {
        encoder.set_repeat(gif::Repeat::Infinite).map_err(Error::from)?;
    }
    let mut before: Option<Vec<u8>> = None;
    // GIF counts in hundredths: what is rounded off goes to the next frame.
    let mut owed = 0;
    motion::play(drawing, view, o, &mut |frame, picture| {
        let now = palette.index(&straight(picture), width, o.dither);
        // Only the rectangle that changed is stored. A clear pixel cannot
        // uncover what lies below it, so then every frame starts afresh.
        let area = match &before {
            Some(before) if palette.clear.is_none() => changed(before, &now, width),
            _ => (0, 0, width, height),
        };
        owed += motion.delay(frame);
        let hundredths = owed / 10;
        owed -= hundredths * 10;
        let (x0, y0, x1, y1) = area;
        let buffer: Vec<u8> =
            (y0..y1).flat_map(|y| now[y * width + x0..y * width + x1].iter().copied()).collect();
        let frame_out = gif::Frame {
            left: x0 as u16,
            top: y0 as u16,
            width: (x1 - x0) as u16,
            height: (y1 - y0) as u16,
            delay: hundredths.min(65_535) as u16,
            transparent: palette.clear,
            dispose: if palette.clear.is_some() {
                gif::DisposalMethod::Background
            } else {
                gif::DisposalMethod::Keep
            },
            buffer: buffer.into(),
            ..Default::default()
        };
        encoder.write_frame(&frame_out).map_err(Error::from)?;
        before = Some(now);
        advance(frame + 1)
    })?;
    drop(encoder);
    Ok(out)
}

/// The smallest rectangle holding every difference, never empty.
fn changed(before: &[u8], now: &[u8], width: usize) -> (usize, usize, usize, usize) {
    let (mut x0, mut y0, mut x1, mut y1) = (width, usize::MAX, 0, 0);
    for (y, (a, b)) in before.chunks_exact(width).zip(now.chunks_exact(width)).enumerate() {
        if a == b {
            continue;
        }
        let differs = |(p, q): (&u8, &u8)| p != q;
        let first = a.iter().zip(b).position(differs).unwrap_or(0);
        let last = a.iter().zip(b).rposition(differs).unwrap_or(0);
        (x0, x1) = (x0.min(first), x1.max(last + 1));
        (y0, y1) = (y0.min(y), y + 1);
    }
    if y1 == 0 { (0, 0, 1, 1) } else { (x0, y0, x1, y1) }
}

fn webp(
    drawing: &Drawing,
    view: &View,
    o: &Options,
    advance: &mut dyn FnMut(u32) -> Result<(), Error>,
) -> Result<Vec<u8>, Error> {
    let motion = o.motion();
    let config = EncodingConfig {
        encoding_type: if o.lossless {
            EncodingType::Lossless
        } else {
            EncodingType::Lossy(LossyEncodingConfig {
                use_sharp_yuv: true,
                ..LossyEncodingConfig::new_from_drawing_preset()
            })
        },
        // For lossless pictures this is an effort, not a quality.
        quality: if o.lossless { 60.0 } else { f32::from(o.quality) },
        method: if motion == Motion::Still { 4 } else { 3 },
    };
    let options = EncoderOptions { encoding_config: Some(config), ..Default::default() };
    let failed = |e| Error::Failed(format!("WebP: {e:?}"));
    let mut encoder =
        webp_animation::Encoder::new_with_options((o.width, o.height), options).map_err(failed)?;
    let mut time = 0;
    motion::play(drawing, view, o, &mut |frame, picture| {
        encoder.add_frame(&straight(picture), time).map_err(failed)?;
        time += motion.delay(frame) as i32;
        advance(frame + 1)
    })?;
    Ok(encoder.finalize(time.max(1)).map_err(failed)?.to_vec())
}
