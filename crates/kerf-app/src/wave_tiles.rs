//! Waveform tiles, for scrolling by fractions of a pixel.
//!
//! The waveform is drawn one column per physical pixel, on a grid fixed to the
//! timeline. Drawn directly, those columns can only sit on whole pixels, so a
//! view that follows the playhead would move in uneven whole-pixel steps (or
//! the zoom would have to bend to the scroll speed). Instead, while the view
//! scrolls smoothly, runs of [`TILE`] columns are drawn once into textures and
//! shown at their exact position with linear filtering: every frame moves the
//! same distance, and no column changes its shape on the way.
//!
//! Fine detail (a lone column, the tip of a spike) still shimmers as it
//! crosses pixels: sharp one frame, spread over two the next. So the tiles
//! are softened a little ([`soften`]), about as much as the eye blurs the
//! motion anyway; the view sharpens again when it stops.
//!
//! A tile is drawn again only when what it shows changes (the zoom, the clip,
//! the lane's height, ...); tiles that go unused are dropped.

use std::collections::HashMap;

use eframe::egui::{self, Color32, ColorImage, TextureHandle, TextureId, TextureOptions};
use kerf_core::project::ClipId;

/// Columns per tile.
pub const TILE: i64 = 256;

/// Each tile has extra columns on either side, so softening and filtering at
/// its edges blend with its neighbours' columns just as they do inside.
pub const PAD: usize = 2;

/// Frames a tile stays without being used before it is dropped. Following
/// the playhead, tiles it has passed are not shown again.
const KEEP_FRAMES: u64 = 10;

/// Frames the zoom must hold before tiles are drawn (a zoom gesture's steps
/// come a few frames apart; tiles drawn between them would go to waste).
const STEADY_FRAMES: u32 = 6;

struct Tile<P> {
    /// What it shows; drawn again when this changes.
    params: P,
    texture: TextureHandle,
    used: u64,
}

pub struct WaveTiles<P> {
    tiles: HashMap<(ClipId, i64), Tile<P>>,
    frame: u64,
    /// Frames per physical pixel, and for how many frames it has held.
    zoom: Option<(f64, u32)>,
}

impl<P> Default for WaveTiles<P> {
    fn default() -> Self {
        Self {
            tiles: HashMap::new(),
            frame: 0,
            zoom: None,
        }
    }
}

impl<P: PartialEq> WaveTiles<P> {
    /// Start a frame at `zoom` (frames per physical pixel). Returns whether
    /// to draw from tiles: not while the zoom changes, when every tile would
    /// have to be drawn again each frame (the columns are drawn directly then).
    pub fn begin_frame(&mut self, zoom: f64) -> bool {
        self.frame += 1;
        let frame = self.frame;
        self.tiles
            .retain(|_, t| frame.saturating_sub(t.used) <= KEEP_FRAMES);
        let held = match self.zoom {
            Some((z, n)) if z == zoom => n.saturating_add(1),
            _ => 0,
        };
        self.zoom = Some((zoom, held));
        held >= STEADY_FRAMES
    }

    /// Drop every tile (when they are not being drawn, so their textures
    /// are not kept while the UI idles).
    pub fn clear(&mut self) {
        self.tiles.clear();
    }

    /// The texture for tile `index` of `clip`, `size` texels (padding
    /// included), drawn by `draw` into a transparent image if what it shows
    /// (`params`) has changed.
    pub fn get(
        &mut self,
        ctx: &egui::Context,
        clip: ClipId,
        index: i64,
        params: &P,
        size: [usize; 2],
        draw: impl FnOnce(&mut ColorImage),
    ) -> TextureId
    where
        P: Clone,
    {
        let image = || {
            let mut image = ColorImage::filled(size, Color32::TRANSPARENT);
            draw(&mut image);
            image
        };
        let frame = self.frame;
        if let Some(t) = self.tiles.get_mut(&(clip, index)) {
            if t.params != *params {
                t.texture.set(image(), TextureOptions::LINEAR);
                t.params = params.clone();
            }
            t.used = frame;
            return t.texture.id();
        }
        let name = format!("wave-{}-{index}", clip.0);
        let texture = ctx.load_texture(name, image(), TextureOptions::LINEAR);
        let id = texture.id();
        let params = params.clone();
        self.tiles.insert(
            (clip, index),
            Tile {
                params,
                texture,
                used: frame,
            },
        );
        id
    }
}

/// Fill rows of column `x` of `image` whose centres lie in `top..bottom`
/// (physical pixels from the image's top), as drawing a rectangle there does.
pub fn fill_column(image: &mut ColorImage, x: usize, top: f32, bottom: f32, color: Color32) {
    let [w, h] = image.resolution();
    if x >= w {
        return;
    }
    let r0 = (top - 0.5).ceil().max(0.0) as usize;
    let r1 = ((bottom - 0.5).ceil().max(0.0) as usize).min(h);
    let pixels = image.pixels_mut();
    for r in r0..r1 {
        pixels[r * w + x] = color;
    }
}

/// Blur `image` horizontally by `a` (`[a, 1 - 2a, a]`, `a` up to ¼; at ¼
/// detail one pixel wide no longer shimmers as it crosses pixels). The
/// outermost columns are left as they are: they are padding.
pub fn soften(image: &mut ColorImage, a: f32) {
    if a <= 0.0 {
        return;
    }
    let [w, h] = image.resolution();
    let pixels = image.pixels_mut();
    let mut row = Vec::with_capacity(w);
    for r in 0..h {
        let line = &mut pixels[r * w..(r + 1) * w];
        if line.iter().all(|p| *p == Color32::TRANSPARENT) {
            continue;
        }
        row.clear();
        row.extend_from_slice(line);
        for x in 1..w.saturating_sub(1) {
            let mix = |c: fn(&Color32) -> u8| {
                let v = a * (c(&row[x - 1]) as f32 + c(&row[x + 1]) as f32)
                    + (1.0 - 2.0 * a) * c(&row[x]) as f32;
                v.round() as u8
            };
            // Colours are premultiplied, so each channel blends alike.
            line[x] = Color32::from_rgba_premultiplied(
                mix(Color32::r),
                mix(Color32::g),
                mix(Color32::b),
                mix(Color32::a),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_fill_the_rows_a_rectangle_would_cover() {
        let mut img = ColorImage::filled([2, 6], Color32::TRANSPARENT);
        // Rows whose centres (0.5, 1.5, ...) fall in 1.2..3.5: rows 1 and 2.
        fill_column(&mut img, 1, 1.2, 3.5, Color32::WHITE);
        let filled: Vec<usize> = (0..6)
            .filter(|r| img.pixels()[r * 2 + 1] == Color32::WHITE)
            .collect();
        assert_eq!(filled, [1, 2]);
        assert!((0..6).all(|r| img.pixels()[r * 2] == Color32::TRANSPARENT));
        // Out of range is clipped, not a panic.
        fill_column(&mut img, 0, -3.0, 99.0, Color32::WHITE);
        fill_column(&mut img, 5, 0.0, 6.0, Color32::WHITE);
    }

    #[test]
    fn softening_spreads_a_column_to_its_neighbours() {
        let mut img = ColorImage::filled([5, 1], Color32::TRANSPARENT);
        img.pixels_mut()[2] = Color32::WHITE;
        soften(&mut img, 0.25);
        let alpha: Vec<u8> = img.pixels().iter().map(|p| p.a()).collect();
        assert_eq!(alpha, [0, 64, 128, 64, 0]);
        // Nothing to do at 0.
        let mut img = ColorImage::filled([3, 1], Color32::WHITE);
        soften(&mut img, 0.0);
        assert!(img.pixels().iter().all(|p| *p == Color32::WHITE));
    }

    #[test]
    fn tiles_are_drawn_once_and_again_when_they_change() {
        let ctx = egui::Context::default();
        let mut tiles = WaveTiles::<u32>::default();
        let clip = ClipId(1);
        let mut draws = 0;
        let mut get = |tiles: &mut WaveTiles<u32>, index, params| {
            tiles.get(&ctx, clip, index, &params, [4, 4], |_| draws += 1);
        };
        // The zoom is steady once it has held for a few frames.
        for _ in 0..STEADY_FRAMES {
            assert!(!tiles.begin_frame(10.0));
        }
        assert!(tiles.begin_frame(10.0));
        get(&mut tiles, 0, 7);
        tiles.begin_frame(10.0);
        get(&mut tiles, 0, 7);
        get(&mut tiles, 1, 7);
        get(&mut tiles, 0, 8);
        drop(get);
        assert_eq!(draws, 3);
        assert!(!tiles.begin_frame(5.0), "zooming");
        // Unused tiles go after a while.
        for _ in 0..=KEEP_FRAMES {
            tiles.begin_frame(5.0);
        }
        assert!(tiles.tiles.is_empty());
    }
}
