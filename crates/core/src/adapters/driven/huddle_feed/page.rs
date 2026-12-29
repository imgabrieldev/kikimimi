//! Slack's page rests while nobody can see its window, and what the system says of it stays as it was: whoever spoke at
//! that moment goes on speaking, and nobody else ever does. So nobody is taken to speak there until something changes.

use super::frame::Scene;
use super::slack::Unanswered;
use crate::domain::huddle::{Tile, Window};
use crate::domain::EpochMs;

/// A page that goes out of sight may draw once more, and one that is back takes a moment to draw what is so by now.
const DRAWS_MS: i64 = 1_000;

/// Whether Slack draws the page where its window is. It goes on in one that is filmed, also where others cover it.
pub fn is_drawn(
    scene: Result<Option<Scene>, Unanswered>,
    is_filmed: bool,
    is_covered: impl Fn(&Scene) -> bool,
) -> bool {
    match scene {
        Ok(Some(scene)) => scene.screen.is_some() && (is_filmed || !is_covered(&scene)),
        // Its window is gone.
        Ok(None) => false,
        // It may still be where it was.
        Err(Unanswered) => true,
    }
}

/// The page with the huddle, from one look to the next.
#[derive(Default)]
pub struct Page {
    /// When it was out of sight last. `None` while everybody can see it.
    hidden_at: Option<EpochMs>,
    rest: Option<Rest>,
}

struct Rest {
    since: EpochMs,
    /// Who was there and who spoke, when it was drawn last.
    tiles: Vec<Tile>,
    /// It has changed all the same. Not every page rests.
    is_awake: bool,
}

impl Page {
    /// What is so in a window that says this.
    pub fn shows(&mut self, mut window: Window, is_in_sight: bool, now: EpochMs) -> Window {
        if !is_in_sight {
            self.hidden_at = Some(now);
        }
        if self.hidden_at.is_none_or(|at| now - at >= DRAWS_MS) {
            *self = Self::default();
            return window;
        }
        let rest = self.rest.get_or_insert_with(|| Rest { since: now, tiles: Vec::new(), is_awake: false });
        if now - rest.since < DRAWS_MS {
            rest.tiles.clone_from(&window.tiles);
        }
        rest.is_awake |= rest.tiles != window.tiles;
        if !rest.is_awake {
            window.tiles.iter_mut().for_each(|tile| tile.speaks = false);
        }
        window
    }
}

#[cfg(test)]
mod tests {
    use super::super::frame::{Area, Screen};
    use super::*;

    const START: EpochMs = 1_798_036_200_000;

    #[test]
    fn a_page_is_drawn_where_somebody_sees_or_films_it() {
        let area = Area { x: 0.0, y: 0.0, width: 1440.0, height: 900.0 };
        let on = |screens: &[Screen]| Ok(Some(Scene::new(7, area, None, screens)));
        let here = on(&[Screen { number: 1, area }]);
        // What macOS says of its window, whether it is filmed, whether others cover it, and whether it is drawn.
        let all = [
            (here, false, false, true),
            (here, false, true, false),
            (here, true, true, true),
            (on(&[]), true, false, false),
            (Ok(Some(Scene::docked(7, area))), true, false, false),
            (Ok(None), true, false, false),
            (Err(Unanswered), false, true, true),
        ];
        for (scene, is_filmed, is_covered, expected) in all {
            assert_eq!(is_drawn(scene, is_filmed, |_| is_covered), expected, "{scene:?} {is_filmed} {is_covered}");
        }
    }

    /// Who the page says speaks, out of Ana and Bia, and who is taken to: each so many milliseconds after the beginning.
    fn taken(looks: &[(i64, bool, &str)]) -> Vec<String> {
        let mut page = Page::default();
        let look = |(at, is_in_sight, speaks): &(i64, bool, &str)| {
            let tile = |name: &str| Tile { name: name.into(), is_user: false, speaks: speaks.contains(name) };
            let window = Window { title: "Huddle: #deploy".into(), tiles: ["Ana", "Bia"].map(tile).into() };
            let shown = page.shows(window, *is_in_sight, START + at);
            assert_eq!((shown.title.as_str(), shown.tiles.len()), ("Huddle: #deploy", 2), "they are all still there");
            shown.tiles.iter().filter(|tile| tile.speaks).map(|tile| tile.name.clone()).collect()
        };
        looks.iter().map(look).collect()
    }

    #[test]
    fn whoever_spoke_when_the_page_went_out_of_sight_is_not_taken_to_go_on() {
        let looks = [(0, true, "Ana"), (250, false, "Ana"), (900, false, "Ana"), (60_000, false, "Ana")];
        assert_eq!(taken(&looks), ["Ana", "", "", ""]);
        // It is drawn once more, and rests from there on.
        let looks = [(0, true, "Ana"), (250, false, "Ana"), (900, false, "Bia"), (60_000, false, "Bia")];
        assert_eq!(taken(&looks), ["Ana", "", "", ""]);
    }

    #[test]
    fn a_page_that_goes_on_out_of_sight_is_believed_there() {
        let looks =
            [(0, true, "Ana"), (250, false, "Ana"), (4000, false, ""), (4250, false, "Bia"), (9000, false, "Ana")];
        assert_eq!(taken(&looks), ["Ana", "", "", "Bia", "Ana"], "also when it is as it was again");
    }

    #[test]
    fn one_that_is_back_is_believed_once_it_has_drawn() {
        let looks =
            [(0, false, "Ana"), (5000, false, "Ana"), (5250, true, "Ana"), (5500, true, "Bia"), (5750, true, "Bia")];
        assert_eq!(taken(&looks), ["", "", "", "Bia", "Bia"]);
        // Ana speaks again, or still. Nothing has changed, and by now it is so.
        let looks = [(0, false, "Ana"), (5000, false, "Ana"), (5250, true, "Ana"), (6000, true, "Ana")];
        assert_eq!(taken(&looks), ["", "", "", "Ana"]);
        // Away again, it rests again.
        let looks =
            [(0, false, "Ana"), (5000, false, ""), (7000, true, "Bia"), (7250, false, "Bia"), (9000, false, "Bia")];
        assert_eq!(taken(&looks), ["", "", "Bia", "", ""]);
    }
}
