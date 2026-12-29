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
    fn rounded(self) -> Self {
        let [x, y, width, height] = [self.x, self.y, self.width, self.height].map(f64::round);
        Self { x, y, width, height }
    }

    /// Whether nothing of the other one is outside of it.
    pub fn covers(self, other: Self) -> bool {
        other.within(self) == other
    }

    /// What of it is in the other one.
    fn within(self, other: Self) -> Self {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let width = (self.x + self.width).min(other.x + other.width) - x;
        let height = (self.y + self.height).min(other.y + other.height) - y;
        Self { x, y, width: width.max(0.0), height: height.max(0.0) }
    }

    fn dots(self) -> f64 {
        self.width * self.height
    }
}

/// A screen of the computer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    /// macOS's number for it.
    pub number: u32,
    /// The part of the desktop that it shows.
    pub area: Area,
}

/// What is filmed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scene {
    /// macOS's number for the window.
    pub window: u32,
    /// Where on the desktop the window is, and where the huddle in it.
    pub frame: Area,
    huddle: Area,
    /// There is something else in the window, as there is in Slack's large one.
    pub is_part: bool,
    /// Where the huddle is to be seen.
    pub screen: Option<Screen>,
    /// The window lies in the Dock.
    pub is_docked: bool,
}

impl Scene {
    /// `part` is the huddle's, when it has not all of the window. `screens` are those that the window is on now: none
    /// when it is put away, or on a desktop that is not in front.
    pub fn new(window: u32, frame: Area, part: Option<Area>, screens: &[Screen]) -> Self {
        let (frame, is_part) = (frame.rounded(), part.is_some());
        let huddle = part.map_or(frame, |part| part.rounded().within(frame));
        // Some keep the windows of a desktop that is not in front in a corner of the screen, with a dot of each in sight.
        let shows = |screen: &&Screen| huddle.within(screen.area).dots() * 2.0 > huddle.dots();
        let screen = screens.iter().find(shows).copied();
        let huddle = screen.map_or(huddle, |screen| huddle.within(screen.area));
        Self { window, frame, huddle, is_part, screen, is_docked: false }
    }

    /// Nobody knows where in the window the huddle is while it lies there.
    pub fn docked(window: u32, frame: Area) -> Self {
        Self { is_docked: true, ..Self::new(window, frame, None, &[]) }
    }

    /// The part of the desktop that macOS draws for it, counted from the corner of the screen or of the window.
    pub fn drawn(&self) -> Area {
        match self.screen {
            Some(Screen { area, .. }) => Area { x: self.huddle.x - area.x, y: self.huddle.y - area.y, ..self.huddle },
            None => Area { x: 0.0, y: 0.0, ..self.frame },
        }
    }
}

/// How what macOS draws becomes a picture of the film.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cut {
    /// How large it has to be drawn.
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
        // On its screen the huddle is all that is drawn. Away from it macOS only draws the whole window.
        let Scene { frame, huddle, .. } = *scene;
        let window = if scene.screen.is_some() { huddle } else { frame };
        let fits = |room: u32, length: f64| f64::from(room) / length.max(1.0);
        let larger = fits(PICTURE.width, huddle.width).min(fits(PICTURE.height, huddle.height));
        let larger = larger.min(LARGEST / window.width.max(1.0)).min(LARGEST / window.height.max(1.0));
        let dots = |points: f64| even((points * larger).max(0.0) as u32);
        let drawn = Size { width: dots(window.width).max(2), height: dots(window.height).max(2) };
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

    const SCREEN: Screen = Screen { number: 1, area: Area { x: 0.0, y: 0.0, width: 1440.0, height: 900.0 } };
    const BESIDE: Screen = Screen { number: 2, area: Area { x: 1440.0, y: -180.0, width: 1920.0, height: 1080.0 } };

    #[test]
    fn a_window_covers_another_one_when_nothing_of_that_is_beside_it() {
        let (huddle, large) = (area(60.0, 60.0, 720.0, 520.0), area(0.0, 25.0, 1440.0, 875.0));
        assert!(large.covers(huddle) && huddle.covers(huddle));
        assert!(!huddle.covers(large));
        for (x, width, height) in [(61.0, 900.0, 900.0), (60.0, 720.0, 519.0), (800.0, 720.0, 520.0)] {
            assert!(!area(x, 60.0, width, height).covers(huddle), "{width} by {height} from {x}");
        }
    }

    /// A huddle in a large window that is on no screen.
    fn cut(window: Area, huddle: Area) -> Cut {
        Cut::of(&Scene::new(1, window, Some(huddle), &[]))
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
    fn a_window_on_a_screen_is_all_that_is_drawn_and_stands_in_the_middle() {
        for (screens, x) in [(vec![SCREEN, BESIDE], 100.0), (vec![], 0.0)] {
            let scene = Scene::new(1, area(100.0, 50.0, 720.0, 420.0), None, &screens);
            assert_eq!(scene.drawn(), area(x, x / 2.0, 720.0, 420.0));
            let cut = Cut::of(&scene);
            assert_eq!((cut.drawn, cut.size), (size(1850, 1080), size(1850, 1080)));
            let window = window(cut.drawn, |x, y| ((x / 2 + y / 2) % 90) as u8);
            let mut picture = black();
            assert!(cut.draw(&drawn(cut.drawn, &window), &mut picture));
            for (x, y) in [(0, 0), (1849, 1079), (700, 301), (1, 1078)] {
                let light = ((x / 2 + y / 2) % 90) as u8;
                assert_eq!(dot(&picture, 34 + x, y), (light, light + 100), "{x} {y}");
            }
            for x in [33, 34 + 1850] {
                assert_eq!(dot(&picture, x, 500), (BLACK, NO_COLOUR), "{x}");
            }
        }
    }

    #[test]
    fn a_part_on_a_screen_is_all_that_is_drawn() {
        let scene =
            Scene::new(1, area(1500.0, -80.0, 1400.0, 900.0), Some(area(1800.0, 0.0, 960.0, 500.0)), &[SCREEN, BESIDE]);
        assert_eq!((scene.screen, scene.drawn()), (Some(BESIDE), area(360.0, 180.0, 960.0, 500.0)));
        let cut = Cut::of(&scene);
        assert_eq!((cut.drawn, cut.from, cut.to), (size(1920, 1000), (0, 0), (0, 40)));
    }

    #[test]
    fn a_window_is_on_the_screen_that_has_most_of_it() {
        let on = |x: f64| Scene::new(1, area(x, 100.0, 800.0, 600.0), None, &[SCREEN, BESIDE]);
        let [left, right] = [on(1000.0), on(1100.0)];
        assert_eq!((left.screen, left.drawn()), (Some(SCREEN), area(1000.0, 100.0, 440.0, 600.0)));
        assert_eq!((right.screen, right.drawn()), (Some(BESIDE), area(0.0, 280.0, 460.0, 600.0)));
        // Put away with a dot in sight.
        let away = Scene::new(1, area(1439.0, 899.0, 800.0, 600.0), None, &[SCREEN]);
        assert_eq!((away.screen, away.drawn()), (None, area(0.0, 0.0, 800.0, 600.0)));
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
        assert_eq!((over.drawn, over.from, over.size), (size(2880, 2160), (1440, 1080), size(1440, 1080)));
        let away = cut(window, area(2000.0, 2000.0, 960.0, 540.0));
        assert_eq!(away.size, size(0, 0));
        let before = cut(window, area(0.0, 0.0, 960.0, 540.0));
        assert_eq!((before.from, before.size), ((0, 0), size(1920, 1056)));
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
        let cut = Cut::of(&Scene::new(1, SCREEN.area, None, &[SCREEN]));
        let other = size(1280, 720);
        let window = window(other, |_, _| 90);
        let mut picture = black();
        assert!(!cut.draw(&drawn(other, &window), &mut picture));
        assert_eq!(picture, black());
        let short = window.0[..5000].to_vec();
        let rows = |bytes| Rows { bytes, each: window.2 };
        assert!(!cut.draw(&Drawn { size: cut.drawn, light: rows(&short), colour: rows(&short) }, &mut picture));
    }
}
