//! Names on the pictures, and a line where there is none. Drawn here, since not every build of `ffmpeg` can write.
//! They go straight into the planes of a picture, whose colours have half the resolution of its light.

use ab_glyph::{point, Font, FontRef, GlyphId, PxScale, PxScaleFont, ScaleFont};

use crate::domain::video::Size;

/// Inter, cut down to the alphabets of Europe. See `NOTICE`.
static FONT: &[u8] = include_bytes!("../../../../assets/label.ttf");

const WHITE: f32 = 235.0;
const BLACK: f32 = 16.0;
const NO_COLOUR: u16 = 128;
/// How dark it is behind a name, from 0 to 1. White on a white wall is read by it.
const BEHIND_NAME: f32 = 0.62;

/// Something to put on pictures: how much of what is there stays at each dot, and the light added to it.
pub struct Stamp {
    pub width: usize,
    pub height: usize,
    stays: Vec<u8>,
    light: Vec<u8>,
}

/// A name, on a dark ground with round corners. `None` when it has no letter the font knows.
pub fn name(text: &str, letters: f32, widest: usize) -> Option<Stamp> {
    drawn(text, letters, letters * 0.5, widest, BEHIND_NAME)
}

/// Words on nothing.
pub fn line(text: &str, letters: f32, widest: usize) -> Option<Stamp> {
    drawn(text, letters, 0.0, widest, 0.0)
}

/// A few letters in the middle of a square: how much of each dot they cover. Smaller where they would not fit.
pub fn in_the_middle(text: &str, letters: f32, side: usize) -> Option<Vec<f32>> {
    let fits = side as f32 * 0.8 / length(&font(letters), &fit(&font(letters), text, f32::INFINITY)?);
    let font = font(letters * fits.min(1.0));
    let glyphs = fit(&font, text, f32::INFINITY)?;
    // In the middle by a capital, which nothing hangs from.
    let capital = font.outline_glyph(font.glyph_id('H').with_scale(font.scale))?.px_bounds().height();
    let corner = ((side as f32 - length(&font, &glyphs)) / 2.0, (side as f32 + capital) / 2.0);
    Some(ink(&font, &glyphs, side, side, corner))
}

/// Whether the font has a letter for it.
pub fn can_write(letter: char) -> bool {
    font(1.0).glyph_id(letter).0 != 0
}

fn font(letters: f32) -> PxScaleFont<FontRef<'static>> {
    let font = FontRef::try_from_slice(FONT).expect("the font is part of the program");
    font.into_scaled(PxScale::from(letters))
}

fn drawn(text: &str, letters: f32, margin: f32, widest: usize, behind: f32) -> Option<Stamp> {
    let font = font(letters);
    let glyphs = fit(&font, text, widest as f32 - 2.0 * margin)?;
    let even = |n: f32| (n / 2.0).ceil() as usize * 2;
    let (width, height) = (even(length(&font, &glyphs) + 2.0 * margin), even(letters * 1.4));
    if width > widest {
        return None;
    }
    let ink = ink(&font, &glyphs, width, height, (margin, (height as f32 + font.ascent() + font.descent()) / 2.0));
    let mut stamp = Stamp { width, height, stays: Vec::new(), light: Vec::new() };
    for (i, ink) in ink.into_iter().enumerate() {
        let ground = behind * rounded(i % width, i / width, width, height, letters * 0.35);
        stamp.stays.push(((1.0 - ground) * (1.0 - ink) * 255.0).round() as u8);
        stamp.light.push((BLACK * ground * (1.0 - ink) + WHITE * ink).round() as u8);
    }
    Some(stamp)
}

/// How much of each dot of a rectangle the letters cover, from where their line begins.
fn ink<F: Font>(
    font: &PxScaleFont<F>,
    glyphs: &[GlyphId],
    width: usize,
    height: usize,
    (mut x, baseline): (f32, f32),
) -> Vec<f32> {
    let mut ink = vec![0.0_f32; width * height];
    for id in glyphs {
        if let Some(outline) = font.outline_glyph(id.with_scale_and_position(font.scale, point(x, baseline))) {
            let corner = outline.px_bounds().min;
            outline.draw(|column, row, cover| {
                let (column, row) = (corner.x as i64 + i64::from(column), corner.y as i64 + i64::from(row));
                if (0..width as i64).contains(&column) && (0..height as i64).contains(&row) {
                    let dot = &mut ink[row as usize * width + column as usize];
                    *dot = (*dot + cover).min(1.0);
                }
            });
        }
        x += font.h_advance(*id);
    }
    ink
}

/// The letters that fit, with an ellipsis for the ones that do not.
fn fit<F: Font>(font: &PxScaleFont<F>, text: &str, widest: f32) -> Option<Vec<GlyphId>> {
    let mut glyphs: Vec<GlyphId> = text.chars().map(|c| font.glyph_id(c)).filter(|id| id.0 != 0).collect();
    let blank = font.glyph_id(' ');
    // What stood after it may be gone.
    glyphs.truncate(glyphs.iter().rposition(|id| *id != blank)? + 1);
    if length(font, &glyphs) > widest {
        let more = font.glyph_id('…');
        while !glyphs.is_empty() && length(font, &glyphs) + font.h_advance(more) > widest {
            glyphs.pop();
        }
        glyphs.push(more);
    }
    Some(glyphs)
}

fn length<F: Font>(font: &PxScaleFont<F>, glyphs: &[GlyphId]) -> f32 {
    glyphs.iter().map(|id| font.h_advance(*id)).sum()
}

/// How much of a dot is inside a rectangle with round corners.
fn rounded(column: usize, row: usize, width: usize, height: usize, radius: f32) -> f32 {
    let past = |at: usize, size: usize| {
        let at = at as f32 + 0.5;
        (radius - at).max(at - (size as f32 - radius)).max(0.0)
    };
    (radius - past(column, width).hypot(past(row, height)) + 0.5).clamp(0.0, 1.0)
}

impl Stamp {
    /// Puts it on a picture in the layout `yuv420p`, at an even place. All of it has to be inside.
    pub fn put(&self, picture: &mut [u8], size: Size, x: usize, y: usize) {
        let (width, all) = (size.width as usize, (size.width * size.height) as usize);
        for (i, (stays, light)) in self.stays.iter().zip(&self.light).enumerate() {
            let dot = &mut picture[(y + i / self.width) * width + x + i % self.width];
            *dot = (u16::from(*dot) * u16::from(*stays) / 255) as u8 + light;
        }
        for plane in [all, all + all / 4] {
            for row in (0..self.height).step_by(2) {
                for column in (0..self.width).step_by(2) {
                    let stays = u16::from(self.stays[row * self.width + column]);
                    let dot = &mut picture[plane + (y + row) / 2 * (width / 2) + (x + column) / 2];
                    *dot = ((u16::from(*dot) * stays + NO_COLOUR * (255 - stays)) / 255) as u8;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: Size = Size { width: 320, height: 180 };

    /// A picture of one light and one colour.
    fn picture(light: u8, colour: u8) -> Vec<u8> {
        let all = (SIZE.width * SIZE.height) as usize;
        [vec![light; all], vec![colour; all / 2]].concat()
    }

    fn lights(stamp: &Stamp, picture: &[u8], x: usize, y: usize) -> Vec<u8> {
        let row = |r: usize| &picture[(y + r) * SIZE.width as usize + x..][..stamp.width];
        (0..stamp.height).flat_map(|r| row(r).to_vec()).collect()
    }

    #[test]
    fn a_name_is_read_on_white_and_on_black() {
        let stamp = name("Ana Lima", 14.0, 200).unwrap();
        for light in [235, 16] {
            let mut picture = picture(light, 200);
            let before = picture.clone();
            stamp.put(&mut picture, SIZE, 10, 20);
            let dots = lights(&stamp, &picture, 10, 20);
            let (white, dark) = (dots.iter().filter(|d| **d > 220).count(), dots.iter().filter(|d| **d < 110).count());
            assert!(white > dots.len() / 40, "{white} of {} are white", dots.len());
            assert!(dark > dots.len() / 3, "{dark} of {} are dark", dots.len());
            let changed = |i: usize| picture[i] != before[i];
            let inside = |i: usize| {
                let (x, y) = (i % 320, i / 320);
                (10..10 + stamp.width).contains(&x) && (20..20 + stamp.height).contains(&y)
            };
            assert!((0..320 * 180).all(|i| !changed(i) || inside(i)), "nothing outside of it changes");
        }
    }

    #[test]
    fn a_name_too_long_for_its_picture_ends_in_an_ellipsis() {
        let long = "Maria Aparecida dos Santos de Oliveira";
        let (whole, cut) = (name(long, 14.0, 1000).unwrap(), name(long, 14.0, 120).unwrap());
        assert!(whole.width > 200 && (90..=120).contains(&cut.width), "{} and {}", whole.width, cut.width);
        assert!(name(long, 14.0, 10).is_none(), "and where not even that fits there is none");
    }

    #[test]
    fn a_name_the_font_cannot_write_is_not_a_row_of_boxes() {
        for unknown in ["", "  ", "山田", "🎉"] {
            assert!(name(unknown, 14.0, 200).is_none(), "{unknown}");
        }
        let (plain, party) = (name("Ana", 14.0, 200).unwrap(), name("Ana 🎉", 14.0, 200).unwrap());
        assert_eq!(plain.width, party.width);
        for known in ["João", "Žaneta", "Ολγα", "Юлия"] {
            assert!(name(known, 14.0, 200).unwrap().width > 30, "{known}");
        }
    }

    #[test]
    fn the_colour_under_a_name_is_gone_and_beside_it_stays() {
        let mut picture = picture(100, 240);
        let stamp = name("mmmmmm", 20.0, 300).unwrap();
        stamp.put(&mut picture, SIZE, 0, 0);
        let colours = &picture[320 * 180..];
        assert!(colours[stamp.height / 4 * 160 + stamp.width / 4] < 200);
        assert_eq!(colours[stamp.height / 4 * 160 + stamp.width / 2 + 1], 240);
        assert_eq!(colours[160 * 90 + 159], 240);
    }

    #[test]
    fn a_line_has_nothing_behind_it() {
        let mut picture = picture(26, 128);
        let stamp = line("Friday", 40.0, 300).unwrap();
        stamp.put(&mut picture, SIZE, 0, 0);
        // One less is a rounding.
        assert!(lights(&stamp, &picture, 0, 0).iter().all(|dot| *dot >= 25));
    }
}
