//! Colours on a picture in the layout `yuv420p`: the light of every dot, and after it the colours, blue and then red,
//! at half the resolution.

use crate::domain::video::Size;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Colour {
    pub light: f32,
    pub blue: f32,
    pub red: f32,
}

impl Colour {
    /// As a video of today has it: BT.709, from 16 to 235.
    pub fn of([red, green, blue]: [u8; 3]) -> Self {
        let [red, green, blue] = [red, green, blue].map(|part| f32::from(part) / 255.0);
        let light = 0.2126 * red + 0.7152 * green + 0.0722 * blue;
        Self {
            light: 16.0 + 219.0 * light,
            blue: 128.0 + 224.0 * (blue - light) / 1.8556,
            red: 128.0 + 224.0 * (red - light) / 1.5748,
        }
    }

    /// This one under so much of another, from 0 to 1.
    pub fn under(self, other: Self, cover: f32) -> Self {
        let mixed = |own: f32, other: f32| own + (other - own) * cover;
        Self {
            light: mixed(self.light, other.light),
            blue: mixed(self.blue, other.blue),
            red: mixed(self.red, other.red),
        }
    }

    pub fn mean(all: &[Self]) -> Self {
        let mean = |of: fn(&Self) -> f32| all.iter().map(of).sum::<f32>() / all.len() as f32;
        Self { light: mean(|one| one.light), blue: mean(|one| one.blue), red: mean(|one| one.red) }
    }
}

/// A part of a picture that is drawn once and then put on many.
pub struct Patch {
    pub size: Size,
    pub dots: Vec<u8>,
}

impl Patch {
    pub fn of(size: Size, colour: Colour) -> Self {
        let all = (size.width * size.height) as usize;
        let mut dots = vec![colour.light.round() as u8; all];
        dots.resize(all * 5 / 4, colour.blue.round() as u8);
        dots.resize(all * 3 / 2, colour.red.round() as u8);
        Self { size, dots }
    }

    /// Paints a square of it from an even place on. `what` has the colour of each dot there, and how much of the dot it
    /// covers.
    pub fn paint(&mut self, left: usize, top: usize, side: usize, what: impl Fn(usize, usize) -> (Colour, f32)) {
        let (width, all) = (self.size.width as usize, (self.size.width * self.size.height) as usize);
        let lay = |dot: &mut u8, value: f32, cover: f32| {
            *dot = (f32::from(*dot) + (value - f32::from(*dot)) * cover).round() as u8;
        };
        for row in (0..side).step_by(2) {
            for column in (0..side).step_by(2) {
                let four = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(x, y)| (column + x, row + y));
                let laid = four.map(|(x, y)| what(x, y));
                for ((x, y), (colour, cover)) in four.into_iter().zip(laid) {
                    lay(&mut self.dots[(top + y) * width + left + x], colour.light, cover);
                }
                let cover: f32 = laid.iter().map(|(_, cover)| cover).sum();
                if cover > 0.0 {
                    let mean =
                        |of: fn(&Colour) -> f32| laid.iter().map(|(c, cover)| of(c) * cover).sum::<f32>() / cover;
                    let at = all + (top + row) / 2 * (width / 2) + (left + column) / 2;
                    lay(&mut self.dots[at], mean(|colour| colour.blue), cover / 4.0);
                    lay(&mut self.dots[at + all / 4], mean(|colour| colour.red), cover / 4.0);
                }
            }
        }
    }

    /// Puts it on a picture, at an even place. All of it has to be inside.
    pub fn put(&self, picture: &mut [u8], frame: Size, x: usize, y: usize) {
        let (own, theirs) = (planes(self.size), planes(frame));
        for ((from, width, height), (to, across, _)) in own.into_iter().zip(theirs) {
            let (x, y) = if across == frame.width as usize { (x, y) } else { (x / 2, y / 2) };
            for (row, dots) in self.dots[from..from + width * height].chunks_exact(width).enumerate() {
                picture[to + (y + row) * across + x..][..width].copy_from_slice(dots);
            }
        }
    }
}

/// Where the light and the two colours of a picture begin, and how wide and high each of them is.
pub fn planes(size: Size) -> [(usize, usize, usize); 3] {
    let (width, height) = (size.width as usize, size.height as usize);
    let (all, half) = (width * height, (width / 2, height / 2));
    [(0, width, height), (all, half.0, half.1), (all + all / 4, half.0, half.1)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_is_what_a_video_has_for_it() {
        let whole = |colour: Colour| [colour.light, colour.blue, colour.red].map(|part| part.round() as u8);
        assert_eq!(whole(Colour::of([0, 0, 0])), [16, 128, 128]);
        assert_eq!(whole(Colour::of([255, 255, 255])), [235, 128, 128]);
        assert_eq!(whole(Colour::of([255, 0, 0])), [63, 102, 240]);
        assert_eq!(whole(Colour::of([0, 0, 255])), [32, 240, 118]);
    }

    #[test]
    fn a_patch_covers_its_own_place_and_nothing_else() {
        let frame = Size { width: 16, height: 8 };
        let mut picture = Patch::of(frame, Colour::of([0, 0, 0])).dots;
        let red = Colour::of([255, 0, 0]);
        Patch::of(Size { width: 4, height: 2 }, red).put(&mut picture, frame, 6, 4);
        for (start, width, height) in planes(frame) {
            let scale = 16 / width;
            for (i, dot) in picture[start..start + width * height].iter().enumerate() {
                let (x, y) = (i % width * scale, i / width * scale);
                let is_inside = (6..10).contains(&x) && (4..6).contains(&y);
                assert_eq!(!matches!(dot, 16 | 128), is_inside, "{x} {y} of the plane at {start}");
            }
        }
    }

    #[test]
    fn half_a_dot_is_half_a_colour() {
        let mut patch = Patch::of(Size { width: 4, height: 4 }, Colour::of([0, 0, 0]));
        patch.paint(2, 2, 2, |_, _| (Colour::of([255, 255, 255]), 0.5));
        assert_eq!(patch.dots[..16], [[16; 4], [16; 4], [16, 16, 126, 126], [16, 16, 126, 126]].concat());
        patch.paint(0, 0, 2, |x, _| (Colour::of([255, 0, 0]), x as f32));
        assert_eq!((patch.dots[0], patch.dots[1]), (16, 63));
        assert_eq!((patch.dots[16], patch.dots[17]), (115, 128), "the colour of four dots is what they have together");
    }
}
