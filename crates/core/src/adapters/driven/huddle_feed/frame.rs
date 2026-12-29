//! One picture of a film. All of them have one size, however large Slack's window is and wherever in it the huddle stands,
//! so that a single file can hold a whole huddle.

use crate::domain::video::Size;

/// Large enough for the words on a shared screen to be read.
pub const PICTURE: Size = Size { width: 1920, height: 1080 };
/// How many bytes a picture has: one for how bright each dot is, and then two for the colour of every four of them.
pub const BYTES: usize = DOTS / 2 * 3;
const DOTS: usize = (PICTURE.width * PICTURE.height) as usize;
const BLACK: u8 = 16;
const NO_COLOUR: u8 = 128;
/// A window is not drawn larger than this to have a small part of it large.
const LARGEST: f64 = 4096.0;

/// A rectangle on the screen, in the points that macOS counts it in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Area {
    /// Whether the others leave nothing of it free.
    pub fn is_under(&self, others: &[Area]) -> bool {
        // Their edges cut it into pieces, and each piece is under one of them from its first corner on, or under none.
        let cuts = |from: f64, length: f64, edges: fn(&Area) -> [f64; 2]| {
            let edges = others.iter().flat_map(edges).filter(move |edge| (from..from + length).contains(edge));
            edges.chain([from]).collect::<Vec<_>>()
        };
        let across = cuts(self.x, self.width, |other| [other.x, other.x + other.width]);
        let down = cuts(self.y, self.height, |other| [other.y, other.y + other.height]);
        across.iter().all(|x| down.iter().all(|y| others.iter().any(|other| other.has(*x, *y))))
    }

    fn has(&self, x: f64, y: f64) -> bool {
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + self.height).contains(&y)
    }
}

/// What is filmed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scene {
    /// macOS's number for the window.
    pub window: u32,
    /// How large the window is and where in it the huddle, when there is something else in it too.
    pub part: Option<(Area, Area)>,
}

impl Scene {
    pub fn whole(window: u32) -> Self {
        Self { window, part: None }
    }

    /// It stays the same one while somebody moves the window.
    pub fn part(window: u32, frame: Area, huddle: Area) -> Self {
        let round = |x: f64, y: f64, of: Area| {
            let [x, y, width, height] = [x, y, of.width, of.height].map(f64::round);
            Area { x, y, width, height }
        };
        let part = (round(0.0, 0.0, frame), round(huddle.x - frame.x, huddle.y - frame.y, huddle));
        Self { window, part: Some(part) }
    }
}

/// How a picture of the window becomes one of the film.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cut {
    /// How large the window has to be drawn.
    pub drawn: Size,
    /// Where the huddle begins in that, and where it goes.
    from: (usize, usize),
    to: (usize, usize),
    size: Size,
}

/// Some rows of bytes. Each may be longer than what is in it.
pub struct Rows<'a> {
    pub bytes: &'a [u8],
    pub each: usize,
}

/// A window as macOS draws it: how bright each dot is, and then the colour of every four of them.
pub struct Drawn<'a> {
    pub size: Size,
    pub light: Rows<'a>,
    pub colour: Rows<'a>,
}

/// A film of nothing, to be drawn on.
pub fn black() -> Vec<u8> {
    let mut picture = vec![BLACK; DOTS];
    picture.resize(BYTES, NO_COLOUR);
    picture
}

impl Cut {
    pub fn of(scene: &Scene) -> Self {
        // macOS puts a whole window in the middle by itself, and leaves the rest black.
        let Some((window, huddle)) = scene.part else {
            return Self { drawn: PICTURE, from: (0, 0), to: (0, 0), size: PICTURE };
        };
        let fits = |room: u32, length: f64| f64::from(room) / length.max(1.0);
        let larger = fits(PICTURE.width, huddle.width).min(fits(PICTURE.height, huddle.height));
        let larger = larger.min(LARGEST / window.width.max(1.0)).min(LARGEST / window.height.max(1.0));
        let dots = |points: f64| even((points * larger).max(0.0) as u32);
        let drawn = Size { width: dots(window.width).max(2), height: dots(window.height).max(2) };
        // What stands out of the window, as a page that is scrolled does, is not drawn.
        let (left, top) = (dots(huddle.x - window.x).min(drawn.width), dots(huddle.y - window.y).min(drawn.height));
        let width = dots(huddle.width).min(drawn.width - left).min(PICTURE.width);
        let height = dots(huddle.height).min(drawn.height - top).min(PICTURE.height);
        let middle = |room: u32, length: u32| even((room - length) / 2) as usize;
        Self {
            drawn,
            from: (left as usize, top as usize),
            to: (middle(PICTURE.width, width), middle(PICTURE.height, height)),
            size: Size { width, height },
        }
    }

    /// Draws the huddle into a picture of the film. `false` for a window of another size than was asked for.
    pub fn draw(&self, drawn: &Drawn, picture: &mut [u8]) -> bool {
        if drawn.size != self.drawn || picture.len() != BYTES {
            return false;
        }
        let (light, colour) = picture.split_at_mut(DOTS);
        // Two bytes of colour for every two dots of a row, and one row of them for every two.
        self.copy(&drawn.light, light, 1) && self.copy(&drawn.colour, colour, 2)
    }

    /// `rows` is how many rows of dots one row of the bytes is for.
    fn copy(&self, from: &Rows, to: &mut [u8], rows: usize) -> bool {
        let (width, across) = (self.size.width as usize, PICTURE.width as usize);
        (0..self.size.height as usize / rows).all(|row| {
            let source = (self.from.1 / rows + row) * from.each + self.from.0;
            let target = (self.to.1 / rows + row) * across + self.to.0;
            let source = from.bytes.get(source..source + width);
            source.map(|source| to[target..target + width].copy_from_slice(source)).is_some()
        })
    }
}

/// The colour of two dots is one, so nothing begins or ends between them.
fn even(n: u32) -> u32 {
    n / 2 * 2
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(x: f64, y: f64, width: f64, height: f64) -> Area {
        Area { x, y, width, height }
    }

    fn cut(window: Area, huddle: Area) -> Cut {
        Cut::of(&Scene::part(1, window, huddle))
    }

    fn size(width: u32, height: u32) -> Size {
        Size { width, height }
    }

    /// A window that is as bright as `light` says of each dot, with rows that are longer than it is wide.
    fn window(size: Size, light: impl Fn(usize, usize) -> u8) -> (Vec<u8>, Vec<u8>, usize) {
        let (width, height, each) = (size.width as usize, size.height as usize, size.width as usize + 64);
        let mut bright = vec![255; each * height];
        let mut colour = vec![255; each * height / 2];
        for y in 0..height {
            for x in 0..width {
                bright[y * each + x] = light(x, y);
                // The colour says the same of the first of its four dots, and is told from its brightness.
                colour[y / 2 * each + x] = light(x / 2 * 2, y / 2 * 2) + 100;
            }
        }
        (bright, colour, each)
    }

    fn drawn<'a>(size: Size, (light, colour, each): &'a (Vec<u8>, Vec<u8>, usize)) -> Drawn<'a> {
        Drawn { size, light: Rows { bytes: light, each: *each }, colour: Rows { bytes: colour, each: *each } }
    }

    /// How bright and of what colour a dot of a film's picture is.
    fn dot(picture: &[u8], x: usize, y: usize) -> (u8, u8) {
        let across = PICTURE.width as usize;
        (picture[y * across + x], picture[DOTS + y / 2 * across + x])
    }

    #[test]
    fn a_window_with_nothing_but_the_huddle_is_taken_as_it_is_drawn() {
        let cut = Cut::of(&Scene { window: 1, part: None });
        assert_eq!(cut.drawn, PICTURE);
        let window = window(PICTURE, |x, y| ((x / 2 + y / 2) % 90) as u8);
        let mut picture = black();
        assert!(cut.draw(&drawn(PICTURE, &window), &mut picture));
        for (x, y) in [(0, 0), (1919, 1079), (700, 301), (1, 1078)] {
            let light = ((x / 2 + y / 2) % 90) as u8;
            assert_eq!(dot(&picture, x, y), (light, light + 100), "{x} {y}");
        }
    }

    #[test]
    fn only_the_huddle_is_taken_out_of_a_large_window_as_large_as_it_fits() {
        // 960 points wide in a window of 1400, whose left side has the channels.
        let cut = cut(area(100.0, 50.0, 1400.0, 900.0), area(400.0, 90.0, 960.0, 500.0));
        assert_eq!((cut.drawn, cut.size), (size(2800, 1800), size(1920, 1000)));
        assert_eq!((cut.from, cut.to), ((600, 80), (0, 40)));
        let is_inside = |x: usize, y: usize| (600..2520).contains(&x) && (80..1080).contains(&y);
        let window = window(cut.drawn, |x, y| if is_inside(x, y) { 90 } else { 7 });
        let mut picture = black();
        assert!(cut.draw(&drawn(cut.drawn, &window), &mut picture));
        for (x, y) in [(0, 40), (1919, 40), (0, 1039), (1919, 1039), (960, 540)] {
            assert_eq!(dot(&picture, x, y), (90, 190), "{x} {y}");
        }
        for (x, y) in [(0, 39), (1919, 0), (0, 1040), (1919, 1079)] {
            assert_eq!(dot(&picture, x, y), (BLACK, NO_COLOUR), "{x} {y}");
        }
    }

    #[test]
    fn one_that_is_higher_than_wide_stands_in_the_middle() {
        let cut = cut(area(0.0, 0.0, 1000.0, 800.0), area(0.0, 0.0, 300.0, 720.0));
        assert_eq!((cut.drawn, cut.size, cut.to), (size(1500, 1200), size(450, 1080), (734, 0)));
    }

    #[test]
    fn a_small_part_of_a_large_window_is_not_made_larger_than_macos_draws() {
        let cut = cut(area(0.0, 0.0, 2048.0, 1200.0), area(1900.0, 1100.0, 148.0, 100.0));
        assert_eq!((cut.drawn, cut.size), (size(4096, 2400), size(296, 200)));
        assert_eq!((cut.from, cut.to), ((3800, 2200), (812, 440)));
    }

    #[test]
    fn what_stands_out_of_the_window_is_left_out() {
        let window = area(100.0, 100.0, 800.0, 600.0);
        let over = cut(window, area(500.0, 400.0, 960.0, 540.0));
        assert_eq!((over.drawn, over.from, over.size), (size(1600, 1200), (800, 600), size(800, 600)));
        let away = cut(window, area(2000.0, 2000.0, 960.0, 540.0));
        assert_eq!(away.size, size(0, 0));
        let before = cut(window, area(0.0, 0.0, 960.0, 540.0));
        assert_eq!((before.from, before.size), ((0, 0), size(1600, 1080)));
        for cut in [over, away, before] {
            let window = super::tests::window(cut.drawn, |_, _| 90);
            assert!(cut.draw(&drawn(cut.drawn, &window), &mut black()));
        }
    }

    #[test]
    fn every_part_has_a_whole_number_of_colours() {
        for points in 1..60 {
            let points = f64::from(points);
            let cut =
                cut(area(3.3, 1.7, 700.0 + points, 500.0 + points), area(17.0 + points, 9.0, 301.0, 203.0 + points));
            let Cut { drawn, from, to, size } = cut;
            let all = [drawn.width, drawn.height, size.width, size.height].map(|n| n as usize);
            assert!(all.into_iter().chain([from.0, from.1, to.0, to.1]).all(|n| n % 2 == 0), "{cut:?}");
            assert!(to.0 + size.width as usize <= PICTURE.width as usize, "{cut:?}");
            assert!(to.1 + size.height as usize <= PICTURE.height as usize, "{cut:?}");
        }
    }

    #[test]
    fn a_window_drawn_at_another_size_is_no_picture() {
        let cut = Cut::of(&Scene { window: 1, part: None });
        let other = size(1280, 720);
        let window = window(other, |_, _| 90);
        let mut picture = black();
        assert!(!cut.draw(&drawn(other, &window), &mut picture));
        assert_eq!(picture, black());
        let short = window.0[..5000].to_vec();
        let rows = |bytes| Rows { bytes, each: window.2 };
        assert!(!cut.draw(&Drawn { size: PICTURE, light: rows(&short), colour: rows(&short) }, &mut picture));
    }
}
