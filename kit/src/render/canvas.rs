//! Drawing on a picture. Positions are in 720p units, and everything is drawn larger.

use std::{cell::RefCell, collections::HashMap, fs::File, io::BufReader, path::Path, rc::Rc};

use ab_glyph::{Font, FontVec, PxScale, ScaleFont};
use anyhow::{Context, Result, ensure};

/// Everything is laid out for 720p and drawn larger. Video keeps color at half resolution, so small
/// pixels would blur into each other.
pub const SCALE: usize = 2;

pub type Color = [u8; 3];

/// Where a text's position is: at its top left, its top right or its middle.
#[derive(Clone, Copy, PartialEq)]
pub enum Anchor {
    Left,
    Right,
    Middle,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Face {
    Sans,
    SansBold,
    Mono,
    MonoBold,
}

/// A letter's shape: where it starts, its width, and how much of each pixel it covers.
struct Glyph {
    left: i64,
    top: i64,
    width: usize,
    cover: Vec<f32>,
}

pub struct Fonts {
    faces: [FontVec; 4],
    glyphs: RefCell<HashMap<(Face, usize, char), Rc<Glyph>>>,
}

impl Fonts {
    pub fn load(folder: &Path) -> Result<Self> {
        let load = |name: &str| -> Result<FontVec> {
            let path = folder.join(format!("{name}.ttf"));
            Ok(FontVec::try_from_vec(std::fs::read(&path).with_context(|| path.display().to_string())?)?)
        };
        let faces = [load("DejaVuSans")?, load("DejaVuSans-Bold")?, load("DejaVuSansMono")?, load("DejaVuSansMono-Bold")?];
        Ok(Self { faces, glyphs: RefCell::default() })
    }

    /// `size` is the height of the em square, in 720p units.
    fn scale(font: &FontVec, size: usize) -> PxScale {
        let em = font.units_per_em().unwrap_or(2048.0);
        PxScale::from((size * SCALE) as f32 * font.height_unscaled() / em)
    }

    fn advance(&self, face: Face, size: usize, letter: char) -> f32 {
        let font = &self.faces[face as usize];
        font.as_scaled(Self::scale(font, size)).h_advance(font.glyph_id(letter)).round()
    }

    /// In real pixels.
    fn width(&self, face: Face, size: usize, text: &str) -> f32 {
        text.chars().map(|c| self.advance(face, size, c)).sum()
    }

    pub fn fits(&self, face: Face, size: usize, text: &str, width: usize) -> bool {
        self.width(face, size, text) <= (width * SCALE) as f32
    }

    fn glyph(&self, face: Face, size: usize, letter: char) -> Rc<Glyph> {
        self.glyphs.borrow_mut().entry((face, size, letter)).or_insert_with(|| {
            let font = &self.faces[face as usize];
            let shape = font.outline_glyph(font.glyph_id(letter).with_scale(Self::scale(font, size)));
            Rc::new(shape.map_or(Glyph { left: 0, top: 0, width: 1, cover: vec![] }, |shape| {
                let bounds = shape.px_bounds();
                let width = bounds.width() as usize;
                let mut cover = vec![0.0; width * bounds.height() as usize];
                shape.draw(|x, y, c| {
                    if let Some(pixel) = cover.get_mut(y as usize * width + x as usize) {
                        *pixel = c.min(1.0);
                    }
                });
                Glyph { left: bounds.min.x as i64, top: bounds.min.y as i64, width, cover }
            }))
        }).clone()
    }
}

pub struct Canvas {
    /// Red, green and blue of each pixel.
    pub data: Vec<u8>,
    width: usize,
    height: usize,
    #[cfg(test)]
    pub said: Vec<String>,
}

impl Canvas {
    pub fn new(width: usize, height: usize, color: Color) -> Self {
        let (width, height) = (width * SCALE, height * SCALE);
        Self { data: color.repeat(width * height), width, height, #[cfg(test)] said: vec![] }
    }

    fn blend(&mut self, x: i64, y: i64, color: Color, cover: f32) {
        if (0..self.width as i64).contains(&x) && (0..self.height as i64).contains(&y) {
            let at = (y as usize * self.width + x as usize) * 3;
            for (old, new) in self.data[at..at + 3].iter_mut().zip(color) {
                *old = (f32::from(*old) + (f32::from(new) - f32::from(*old)) * cover).round() as u8;
            }
        }
    }

    pub fn text(&mut self, fonts: &Fonts, (x, y): (usize, usize), text: &str, (face, size): (Face, usize), color: Color,
                anchor: Anchor) {
        #[cfg(test)]
        self.said.push(text.into());
        let font = &fonts.faces[face as usize];
        let scaled = font.as_scaled(Fonts::scale(font, size));
        let (up, down) = (scaled.ascent().ceil(), scaled.descent().floor());
        let width = fonts.width(face, size, text);
        let mut x = (x * SCALE) as i64 - match anchor {
            Anchor::Left => 0,
            Anchor::Right => width as i64,
            Anchor::Middle => (width / 2.0) as i64,
        };
        // Where the letters stand.
        let base = (y * SCALE) as i64 + if anchor == Anchor::Middle { ((up + down) / 2.0) as i64 } else { up as i64 };
        for letter in text.chars() {
            let glyph = fonts.glyph(face, size, letter);
            for (i, &cover) in glyph.cover.iter().enumerate().filter(|(_, c)| **c > 0.0) {
                let (column, row) = ((i % glyph.width) as i64, (i / glyph.width) as i64);
                self.blend(x + glyph.left + column, base + glyph.top + row, color, cover);
            }
            x += fonts.advance(face, size, letter) as i64;
        }
    }

    /// `end` is just outside.
    pub fn rectangle(&mut self, start: (usize, usize), end: (usize, usize), color: Color) {
        let (left, right) = (start.0 * SCALE, (end.0 * SCALE).min(self.width));
        for y in start.1 * SCALE..(end.1 * SCALE).min(self.height) {
            for pixel in self.data[(y * self.width + left) * 3..(y * self.width + right) * 3].as_chunks_mut().0 {
                *pixel = color;
            }
        }
    }

    pub fn rounded_rectangle(&mut self, start: (usize, usize), end: (usize, usize), radius: usize, color: Color) {
        let [left, top, right, bottom] = [start.0, start.1, end.0, end.1].map(|n| n * SCALE);
        let radius = ((radius * SCALE) as f32).min((right - left) as f32 / 2.0).min((bottom - top) as f32 / 2.0);
        // How far a pixel is into a corner, along one axis.
        let into = |at: usize, low: usize, high: usize| {
            let at = at as f32 + 0.5;
            (low as f32 + radius - at).max(at - (high as f32 - radius)).max(0.0)
        };
        for y in top..bottom {
            for x in left..right {
                let distance = into(x, left, right).hypot(into(y, top, bottom));
                self.blend(x as i64, y as i64, color, (radius - distance + 0.5).clamp(0.0, 1.0));
            }
        }
    }

    /// Put a picture somewhere, in real pixels.
    pub fn paste(&mut self, picture: &Picture, x: usize, y: usize) {
        let count = picture.width.min(self.width - x) * 3;
        for (row, line) in picture.data.chunks_exact(picture.width * 3).enumerate().take(self.height - y) {
            let at = ((y + row) * self.width + x) * 3;
            self.data[at..at + count].copy_from_slice(&line[..count]);
        }
    }

    /// Put a console's screen in the middle of an area, as large as whole pixels allow.
    pub fn screen(&mut self, pixels: &[u32], width: usize, area: (usize, usize)) {
        let (height, area) = (pixels.len() / width, (area.0 * SCALE, area.1 * SCALE));
        let scale = (area.0 / width).min(area.1 / height);
        let (left, top) = ((area.0 - width * scale) / 2, (area.1 - height * scale) / 2);
        let mut line = Vec::with_capacity(width * scale * 3);
        for (y, row) in pixels.chunks_exact(width).enumerate() {
            line.clear();
            for pixel in row {
                let [blue, green, red, _] = pixel.to_le_bytes();
                (0..scale).for_each(|_| line.extend([red, green, blue]));
            }
            for y in top + y * scale..top + (y + 1) * scale {
                let at = (y * self.width + left) * 3;
                self.data[at..at + line.len()].copy_from_slice(&line);
            }
        }
    }
}

/// A picture without transparency.
pub struct Picture {
    data: Vec<u8>,
    width: usize,
}

impl Picture {
    pub fn load(path: &Path) -> Result<Self> {
        let mut decoder = png::Decoder::new(BufReader::new(File::open(path)?));
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info()?;
        let mut data = vec![0; reader.output_buffer_size().context("too large")?];
        let info = reader.next_frame(&mut data)?;
        let samples = info.color_type.samples();
        ensure!(samples >= 3, "{} has no colors", path.display());
        let data = data[..info.buffer_size()].chunks_exact(samples).flat_map(|p| [p[0], p[1], p[2]]).collect();
        Ok(Self { data, width: info.width as usize })
    }
}
