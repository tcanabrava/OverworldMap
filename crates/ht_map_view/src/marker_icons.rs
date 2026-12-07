//! High-contrast sign faces, shared by the front, back and top of each 3D stop totem.
use bevy::prelude::*;
use ab_glyph::{Font, FontRef, ScaleFont, point};
use bevy::{
    asset::RenderAssetUsages,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
/// The default sign symbols (see `MarkerSymbols`).
pub const SYMBOLS: [&str; 10] = ["?", "⌂", "U", "€", "F", "B", "T", "•", "★", "!"];
pub fn icon(symbol: &str) -> Image {
    const SIZE: u32 = 128;
    let unknown = symbol == "?";
    let background = if unknown {
        [55, 65, 78]
    } else {
        [248, 245, 226]
    };
    let ink = if unknown {
        [242, 245, 248]
    } else {
        [20, 32, 43]
    };
    let mut pixels = Vec::new();
    for _ in 0..SIZE * SIZE {
        pixels.extend([background[0], background[1], background[2], 255]);
    }
    for y in 0..SIZE {
        for x in 0..SIZE {
            if x < 7 || y < 7 || x >= SIZE - 7 || y >= SIZE - 7 {
                let i = ((y * SIZE + x) * 4) as usize;
                pixels[i..i + 3].copy_from_slice(&[20, 32, 43]);
            }
        }
    }
    let font = FontRef::try_from_slice(include_bytes!("../assets/DejaVuSans-Bold.ttf"))
        .unwrap();
    let scale = 104.;
    let scaled = font.as_scaled(scale);
    let mut pen = 0.;
    let mut outlines = vec![];
    for ch in symbol.chars() {
        let id = font.glyph_id(ch);
        outlines.extend(font.outline_glyph(id.with_scale_and_position(scale, point(pen, 0.))));
        pen += scaled.h_advance(id);
    }
    let min = outlines
        .iter()
        .map(|g| g.px_bounds().min)
        .fold(Vec2::splat(f32::INFINITY), |a, b| {
            a.min(Vec2::new(b.x, b.y))
        });
    let max = outlines
        .iter()
        .map(|g| g.px_bounds().max)
        .fold(Vec2::splat(f32::NEG_INFINITY), |a, b| {
            a.max(Vec2::new(b.x, b.y))
        });
    let offset = (Vec2::splat(SIZE as f32) - (max - min)) * 0.5 - min;
    for glyph in outlines {
        let bounds = glyph.px_bounds();
        glyph.draw(|x, y, c| {
            let x = (x as f32 + bounds.min.x + offset.x).round() as u32;
            let y = (y as f32 + bounds.min.y + offset.y).round() as u32;
            if x >= SIZE || y >= SIZE {
                return;
            }
            let index = ((y * SIZE + x) * 4) as usize;
            for channel in 0..3 {
                pixels[index + channel] =
                    (background[channel] as f32 * (1. - c) + ink[channel] as f32 * c) as u8;
            }
        });
    }
    Image::new(
        Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    )
}
