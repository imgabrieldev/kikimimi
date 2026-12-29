//! The tile of somebody without a camera: their picture cut round, or their initials in a colour of their own.

use std::collections::BTreeSet;

use super::labels;
use super::paint::{Colour, Patch};
use crate::domain::faces::Face;
use crate::domain::video::Size;

/// As in the player, `oklch(.27 .045 285)`: a little lighter than the ground.
const TILE: [u8; 3] = [36, 35, 60];
/// The app's `HUES` in `words.js`, at the light that `.av` has, in the same order: a name has one colour in both.
const ROUNDS: [[u8; 3]; 10] = [
    [252, 158, 180],
    [131, 195, 255],
    [233, 179, 100],
    [134, 211, 150],
    [207, 171, 249],
    [77, 212, 219],
    [255, 161, 145],
    [175, 181, 255],
    [194, 196, 105],
    [240, 160, 213],
];
const INITIALS: [u8; 3] = [29, 26, 57];
const MORE: [u8; 3] = [227, 226, 245];
/// The circle and its letters, in hundredths of the tile's height and of the circle.
const CIRCLE: u32 = 44;
const LETTERS: f32 = 0.5;
/// The side of a picture once it was read. None is larger in the recording's folder.
pub const PORTRAIT: usize = 256;

/// A person's picture, square: the light of all its dots, their blue and their red.
pub struct Portrait(Vec<u8>);

impl Portrait {
    /// `None` when these are not the bytes of one.
    pub fn of(raw: Vec<u8>) -> Option<Self> {
        (raw.len() == PORTRAIT * PORTRAIT * 3).then_some(Self(raw))
    }

    fn dot(&self, x: usize, y: usize) -> Colour {
        let part = |plane: usize| f32::from(self.0[(plane * PORTRAIT + y) * PORTRAIT + x]);
        Colour { light: part(0), blue: part(1), red: part(2) }
    }

    /// Between its dots, in dots of it.
    fn at(&self, x: f32, y: f32) -> Colour {
        let last = (PORTRAIT - 1) as f32;
        let (x, y) = ((x - 0.5).clamp(0.0, last), (y - 0.5).clamp(0.0, last));
        let (left, top) = (x as usize, y as usize);
        let (right, below) = ((left + 1).min(PORTRAIT - 1), (top + 1).min(PORTRAIT - 1));
        let row = |y: usize| self.dot(left, y).under(self.dot(right, y), x.fract());
        row(top).under(row(below), y.fract())
    }

    /// One dot of it where it is `side` wide. Of a picture made smaller all that is under the dot counts.
    fn scaled(&self, side: usize, x: usize, y: usize) -> Colour {
        let step = PORTRAIT as f32 / side as f32;
        let samples = step.ceil() as usize;
        let place = |at: usize, i: usize| (at as f32 + (i as f32 + 0.5) / samples as f32) * step;
        let all = (0..samples * samples).map(|i| self.at(place(x, i % samples), place(y, i / samples)));
        Colour::mean(&all.collect::<Vec<_>>())
    }
}

/// Which colour each of them has: the one that the app has for that name too, or the next that is free. The user is the
/// last to choose, since the app has no colour for them.
pub fn colours(faces: &[Face]) -> Vec<usize> {
    let mut colours = vec![0; faces.len()];
    let mut used = BTreeSet::new();
    let (user, others): (Vec<usize>, Vec<usize>) = (0..faces.len()).partition(|who| faces[*who].is_user);
    for who in others.into_iter().chain(user) {
        let hash = |all: u32, letter: char| all.wrapping_mul(31).wrapping_add(letter.into());
        let own = faces[who].name.chars().fold(7, hash) as usize;
        let mut free = (own..own + ROUNDS.len()).map(|colour| colour % ROUNDS.len());
        colours[who] = free.find(|colour| !used.contains(colour)).unwrap_or(own % ROUNDS.len());
        used.insert(colours[who]);
    }
    colours
}

/// Somebody's tile. `colour` is one of [`colours`], and `below` how much of the tile's height their name takes.
pub fn face(size: Size, below: usize, colour: usize, name: &str, portrait: Option<&Portrait>) -> Patch {
    if let Some(portrait) = portrait {
        return tile(size, below, |side| Box::new(move |x, y| portrait.scaled(side, x, y)));
    }
    let round = Colour::of(ROUNDS[colour]);
    tile(size, below, |side| {
        let ink = labels::in_the_middle(&initials(name), side as f32 * LETTERS, side).unwrap_or_else(|| nobody(side));
        Box::new(move |x, y| round.under(Colour::of(INITIALS), ink[y * side + x]))
    })
}

/// The tile that stands for everybody who has none. It is nobody, so its number is in no circle.
pub fn more(size: Size, count: usize) -> Patch {
    let (ground, letters) = (Colour::of(TILE), Colour::of(MORE));
    tile(size, 0, |side| {
        let ink = labels::in_the_middle(&format!("+{count}"), side as f32 * LETTERS, side);
        let ink = ink.expect("the font has the digits");
        Box::new(move |x, y| ground.under(letters, ink[y * side + x]))
    })
}

type Inside<'a> = Box<dyn Fn(usize, usize) -> Colour + 'a>;

/// A dark tile with a circle, which `inside` fills once it knows how wide it is.
fn tile<'a>(size: Size, below: usize, inside: impl FnOnce(usize) -> Inside<'a>) -> Patch {
    let mut patch = Patch::of(size, Colour::of(TILE));
    let (width, height) = (size.width as usize, size.height as usize);
    let even = |n: usize| n / 2 * 2;
    let side = even((size.height * CIRCLE / 100) as usize).min(even(width));
    // In a small tile the name would lie over it.
    let top = ((height - side) / 2).min((height - side).saturating_sub(below + side / 12));
    let inside = inside(side);
    patch.paint(even((width - side) / 2), even(top), side, |x, y| (inside(x, y), disc(side, 0.5, 0.5, 0.5, 0.5, x, y)));
    patch
}

/// How much of a dot is inside an ellipse, whose middle and radii are parts of a square with this side.
fn disc(side: usize, middle_x: f32, middle_y: f32, radius_x: f32, radius_y: f32, x: usize, y: usize) -> f32 {
    let part = |at: usize| (at as f32 + 0.5) / side as f32;
    let far = ((part(x) - middle_x) / radius_x).hypot((part(y) - middle_y) / radius_y);
    ((1.0 - far) * radius_x.min(radius_y) * side as f32 + 0.5).clamp(0.0, 1.0)
}

/// A head and shoulders, for a name that the font has no letter of.
fn nobody(side: usize) -> Vec<f32> {
    let shape = |x, y| disc(side, 0.5, 0.39, 0.16, 0.16, x, y).max(disc(side, 0.5, 0.88, 0.3, 0.27, x, y));
    // With a rim around it: it is nearly as dark as the tile, and would leave a hole in the circle.
    let dot = |x, y| shape(x, y).min(disc(side, 0.5, 0.5, 0.44, 0.44, x, y));
    (0..side * side).map(|i| dot(i % side, i / side)).collect()
}

/// Of the first and of the last word, as in the app.
fn initials(name: &str) -> String {
    let first_letter = |word: &str| word.chars().find(|c| c.is_alphanumeric() && labels::can_write(*c));
    let mut words = name.split_whitespace().filter_map(first_letter);
    let first = words.next();
    first.into_iter().chain(words.next_back()).filter_map(|letter| letter.to_uppercase().next()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: Size = Size { width: 320, height: 180 };

    /// The light and the two colours at a place of a patch.
    fn dot(patch: &Patch, x: usize, y: usize) -> [u8; 3] {
        let (width, all) = (patch.size.width as usize, (patch.size.width * patch.size.height) as usize);
        let colour = all + y / 2 * (width / 2) + x / 2;
        [patch.dots[y * width + x], patch.dots[colour], patch.dots[colour + all / 4]]
    }

    fn is(dot: [u8; 3], colour: [u8; 3]) -> bool {
        let Colour { light, blue, red } = Colour::of(colour);
        dot.into_iter().zip([light, blue, red]).all(|(dot, part)| (f32::from(dot) - part).abs() <= 2.0)
    }

    #[test]
    fn a_name_has_two_initials_at_most() {
        let of = ["Ana", "Ana Lima", "maria de souza", " Žaneta  (she) ", "Zé 🎉", "山田 太郎", "", "山 Bo"];
        assert_eq!(of.map(initials), ["A", "AL", "MS", "ŽS", "Z", "", "", "B"]);
    }

    #[test]
    fn everybody_has_a_circle_of_their_own_colour_on_a_dark_tile() {
        for colour in [0, 1, 9] {
            let patch = face(SIZE, 0, colour, "Ana Lima", None);
            assert!(is(dot(&patch, 160, 60), ROUNDS[colour]), "{colour}: {:?}", dot(&patch, 160, 60));
            assert!([(4, 4), (315, 175), (160, 40), (100, 90)].iter().all(|(x, y)| is(dot(&patch, *x, *y), TILE)));
            let row: Vec<u8> = (120..200).map(|x| dot(&patch, x, 90)[0]).collect();
            assert!(row.iter().any(|light| *light < 60), "the letters are in it: {row:?}");
        }
    }

    #[test]
    fn a_name_has_the_colour_that_it_has_in_the_app() {
        let named = |name: &str| Face {
            name: name.into(),
            is_user: name == "Davi",
            here: Vec::new(),
            speaks: Vec::new(),
            picture: None,
        };
        let of = |names: &[&str]| colours(&names.iter().map(|name| named(name)).collect::<Vec<_>>());
        // As `hue` in `words.js` says it.
        assert_eq!(of(&["Ana Lima", "Bia", "Caio Reis", "Duda Ramos", "Zé 🎉"]), [4, 5, 2, 9, 3]);
        assert_eq!(of(&["Davi", "Bia", "Ana"]), [6, 5, 9], "Davi and Bia have the same one, and the user gives way");
        let many: Vec<String> = (0..12).map(|i| format!("P{i}")).collect();
        let all = of(&many.iter().map(String::as_str).collect::<Vec<_>>());
        assert_eq!(all[..10].iter().collect::<BTreeSet<_>>().len(), 10, "{all:?}");
    }

    #[test]
    fn a_circle_has_no_stairs() {
        let patch = face(SIZE, 0, 0, "Ana", None);
        let (tile, round) = (Colour::of(TILE).light as u8, Colour::of(ROUNDS[0]).light as u8);
        let between = |light: &&u8| **light > tile + 8 && **light < round - 8;
        let edges = patch.dots[56 * 320..60 * 320].iter().filter(between).count();
        assert!(edges >= 8, "{edges} dots of four rows are neither the one nor the other");
    }

    #[test]
    fn a_name_the_font_cannot_write_has_a_head_and_shoulders() {
        let patch = face(SIZE, 0, 0, "山田 太郎", None);
        let is_dark = |x, y| is(dot(&patch, x, y), INITIALS);
        assert!(is_dark(160, 80) && is_dark(160, 116) && !is_dark(160, 96) && !is_dark(130, 80));
        assert!(is(dot(&patch, 160, 126), ROUNDS[0]), "and all of the circle around them");
    }

    #[test]
    fn a_picture_is_cut_round() {
        let red = Colour::of([200, 30, 30]);
        let plane = |part: f32| vec![part.round() as u8; PORTRAIT * PORTRAIT];
        let portrait = Portrait::of([plane(red.light), plane(red.blue), plane(red.red)].concat()).unwrap();
        for size in [SIZE, Size { width: 1280, height: 720 }, Size { width: 118, height: 66 }] {
            let patch = face(size, 0, 0, "Ana", Some(&portrait));
            let (x, y) = (size.width as usize / 2, size.height as usize / 2);
            assert!(is(dot(&patch, x, y), [200, 30, 30]), "{:?}", dot(&patch, x, y));
            let corner = size.height as usize * 21 / 100;
            assert!(is(dot(&patch, x - corner, y - corner), TILE));
        }
        assert!(Portrait::of(vec![0; 100]).is_none());
    }

    #[test]
    fn a_picture_made_smaller_is_all_of_it() {
        // One column in four is white: none of them alone.
        let light = (0..PORTRAIT * PORTRAIT).map(|i| if i % 4 == 0 { 216 } else { 16 });
        let portrait = Portrait::of(light.chain(vec![128; PORTRAIT * PORTRAIT * 2]).collect()).unwrap();
        let lights: Vec<f32> = (4..28).map(|x| portrait.scaled(32, x, 16).light).collect();
        assert!(lights.iter().all(|light| (light - 66.0).abs() < 12.0), "{lights:?}");
    }

    #[test]
    fn a_name_does_not_lie_over_the_circle_of_a_small_tile() {
        let small = Size { width: 204, height: 114 };
        let patch = face(small, 38, 0, "Ana", None);
        let is_tile = |y: usize| is(dot(&patch, 102, y), TILE);
        assert!((114 - 38..114).all(is_tile) && !is_tile(40));
    }

    #[test]
    fn how_many_more_there_are_fits_its_circle() {
        for count in [2, 28, 184] {
            let patch = more(SIZE, count);
            let row: Vec<u8> = (110..210).map(|x| dot(&patch, x, 90)[0]).collect();
            let white = row.iter().filter(|light| **light > 180).count();
            assert!(white > 2, "{count}: {row:?}");
            let column = |x: usize| (60..120).all(|y| is(dot(&patch, x, y), TILE));
            assert!((110..126).chain(194..210).all(column), "{count} is cut");
        }
    }
}
