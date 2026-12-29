//! The border of whoever speaks. It is put on a copy of each picture on its way through, so all that can be is worked out
//! before: which bytes of the picture it is.

use std::ops::Range;

use super::paint::{planes, Colour};
use crate::domain::mosaic::Place;
use crate::domain::video::{Size, Stretch};
use crate::domain::OffsetMs;

/// The app's accent as its player has it: `oklch(.8 .15 283)`. The player is dark by day too, and so is a video.
const ACCENT: [u8; 3] = [177, 176, 255];
/// Between the border and the picture. Without it nobody sees where it ends on a white wall.
const INNER: [u8; 3] = [0, 0, 0];
const INNER_WIDTH: usize = 2;
/// It comes and goes over three pictures.
const FADE_MS: OffsetMs = 200;

pub struct Border {
    /// The bytes with the same value, one row of one plane at a time.
    runs: Vec<(Range<usize>, u8)>,
}

impl Border {
    /// Inside a tile: around a single one there is no room.
    pub fn of(place: Place, frame: Size) -> Self {
        // Even, since the colours have half the resolution.
        let outer = (frame.height as usize + 120) / 240 * 2;
        let mut runs = Vec::new();
        if place.width.min(place.height) as usize <= 4 * (outer + INNER_WIDTH) {
            return Self { runs };
        }
        let (accent, inner) = (Colour::of(ACCENT), Colour::of(INNER));
        let values = [(accent.light, inner.light), (accent.blue, inner.blue), (accent.red, inner.red)];
        for ((start, across, _), (accent, inner)) in planes(frame).into_iter().zip(values) {
            let scale = frame.width as usize / across;
            let [x, y, width, height] = [place.x, place.y, place.width, place.height].map(|n| n as usize / scale);
            let (outer, both) = (outer / scale, (outer + INNER_WIDTH) / scale);
            for row in 0..height {
                let begin = start + (y + row) * across + x;
                let mut run = |from: usize, to: usize, value: f32| {
                    runs.push((begin + from..begin + to, value.round() as u8));
                };
                let from_edge = row.min(height - 1 - row);
                if from_edge < outer {
                    run(0, width, accent);
                    continue;
                }
                run(0, outer, accent);
                run(width - outer, width, accent);
                if from_edge < both {
                    run(outer, width - outer, inner);
                } else {
                    run(outer, both, inner);
                    run(width - both, width - outer, inner);
                }
            }
        }
        Self { runs }
    }

    /// `strength` is how much of it is seen, up to 256.
    pub fn put(&self, picture: &mut [u8], strength: u16) {
        for (run, value) in &self.runs {
            for dot in &mut picture[run.clone()] {
                *dot = ((u16::from(*dot) * (256 - strength) + u16::from(*value) * strength) >> 8) as u8;
            }
        }
    }
}

/// How much of the border there is at a moment, up to 256.
pub fn strength(speaks: &[Stretch], at: OffsetMs) -> u16 {
    let begun = speaks.partition_point(|stretch| stretch.from <= at);
    // The one before may be on its way out when somebody goes on at once.
    let near = &speaks[begun.saturating_sub(2)..begun];
    let share = |stretch: &Stretch| (at - stretch.from).min(stretch.to + FADE_MS - at).clamp(0, FADE_MS);
    (near.iter().map(share).max().unwrap_or(0) * 256 / FADE_MS) as u16
}

#[cfg(test)]
mod tests {
    use super::super::paint::Patch;
    use super::*;

    const FRAME: Size = Size { width: 1280, height: 720 };
    const PLACE: Place = Place { x: 640, y: 200, width: 320, height: 180 };

    fn on(ground: [u8; 3], place: Place) -> Vec<u8> {
        let mut picture = Patch::of(FRAME, Colour::of(ground)).dots;
        Border::of(place, FRAME).put(&mut picture, 256);
        picture
    }

    #[test]
    fn it_is_as_wide_on_every_side_and_nowhere_else() {
        let (light, inner) = (Colour::of(ACCENT).light.round() as u8, 16);
        let picture = on([255, 255, 255], PLACE);
        let dot = |x: usize, y: usize| picture[y * 1280 + x];
        let from_outside = [235, light, light, light, light, light, light, inner, inner, 235];
        let across =
            |begin: usize, step: i64| [0, 1, 2, 3, 4, 5, 6, 7, 8, 9].map(|i| (begin as i64 + i * step) as usize);
        assert_eq!(across(639, 1).map(|x| dot(x, 290)), from_outside);
        assert_eq!(across(960, -1).map(|x| dot(x, 290)), from_outside);
        assert_eq!(across(199, 1).map(|y| dot(800, y)), from_outside);
        assert_eq!(across(380, -1).map(|y| dot(800, y)), from_outside);
        for (start, width, height) in planes(FRAME).into_iter().skip(1) {
            let (plane, ground) = (&picture[start..start + width * height], 128);
            assert_eq!(
                [319, 320, 322, 323, 324].map(|x| plane[145 * width + x] != ground),
                [false, true, true, false, false]
            );
        }
    }

    #[test]
    fn it_is_seen_on_a_white_wall_and_in_the_dark() {
        for ground in [[255, 255, 255], [36, 35, 60]] {
            let picture = on(ground, PLACE);
            let row: Vec<i32> = (640..660).map(|x| i32::from(picture[290 * 1280 + x])).collect();
            let steps = row.windows(2).map(|two| (two[0] - two[1]).abs()).max().unwrap();
            assert!(steps > 90, "{ground:?}: {row:?}");
        }
    }

    #[test]
    fn a_picture_with_no_room_for_it_has_none() {
        assert!(Border::of(Place { x: 4, y: 358, width: 634, height: 2 }, FRAME).runs.is_empty());
    }

    #[test]
    fn it_comes_when_they_begin_and_goes_after_they_end() {
        let speaks = [(1000, 3000), (3100, 4000), (9000, 9100)].map(|(from, to)| Stretch { from, to });
        let at = |moments: [OffsetMs; 4]| moments.map(|at| strength(&speaks, at));
        assert_eq!(at([0, 1000, 1067, 1134]), [0, 0, 85, 171]);
        assert_eq!(at([1200, 2000, 3000, 3100]), [256, 256, 256, 128]);
        assert_eq!(at([3150, 3300, 4100, 4200]), [64, 256, 128, 0], "from one to the next it is not gone");
        assert_eq!(at([5000, 9100, 9200, 9400]), [0, 128, 128, 0].map(|n| n), "and a word is seen too");
        assert_eq!(strength(&[], 100), 0);
    }

    #[test]
    fn half_of_it_lets_the_picture_through() {
        let mut picture = Patch::of(FRAME, Colour::of([255, 255, 255])).dots;
        Border::of(PLACE, FRAME).put(&mut picture, 128);
        assert_eq!(picture[290 * 1280 + 647], ((235 + 16) / 2) as u8);
    }
}
