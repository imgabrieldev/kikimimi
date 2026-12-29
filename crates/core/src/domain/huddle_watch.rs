//! When a huddle begins and when it is over. Slack says neither, and no single sign of it is enough: it keeps the
//! microphone long after some huddles, plays music to who waits for somebody, and plays a video that somebody sent.

use super::huddle::Sighting;
use super::EpochMs;

/// How long the signs of a huddle can be away without it being over: Slack was opened again, or the network was gone.
const AWAY_MS: i64 = 15_000;
/// The same when Slack let go of the microphone and of everybody in sight at once, which is what it does when the user
/// leaves. It goes on playing nothing for some ten seconds after that.
const LEFT_MS: i64 = 5_000;
/// How long the one can go before the other for both to have gone at once.
const AT_ONCE_MS: i64 = 5_000;
/// The same while Slack still has the microphone, or shows the user alone in there. Somebody may come back.
const NEARLY_AWAY_MS: i64 = 60_000;
/// How long the sound alone has to go on for it to be a huddle, when nobody can be seen in it.
const SURE_MS: i64 = 20_000;
/// The same when Slack's windows can be read and have none. It lasts longer than what people send each other to listen to.
const SURE_ALL_THE_SAME_MS: i64 = 300_000;
/// How soon what was not a huddle after all is dropped.
const NOTHING_MS: i64 = 5_000;
/// Between two looks there is a second at the most. After this long the computer was asleep, or its clock was set.
const SLEPT_MS: i64 = 60_000;
/// A clock that is put right goes back by less than this.
const PUT_RIGHT_MS: i64 = 5_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HuddleSignal {
    /// One seems to have begun. It is recorded from here on, so that nothing is lost while that is not sure.
    Began,
    /// It is one.
    Sure,
    /// It was none, and nothing of it is worth keeping.
    WasNothing,
    /// `at` is when it was seen last, and not when that was confirmed.
    Over { at: EpochMs },
}

/// What a sighting says of a huddle, from the weakest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Sign {
    Nothing,
    /// It only plays, and nobody could be seen. Whoever is muted may have no microphone open.
    Plays,
    /// The microphone is Slack's and no more than that, or the user is in a huddle that nobody else is in.
    Nearly,
    /// It listens and plays, and nobody could be seen.
    Sounds,
    /// Somebody else is there.
    Company,
}

fn sign(seen: &Sighting) -> Sign {
    let tiles = seen.window.iter().flat_map(|window| &window.tiles);
    match tiles.map(|tile| !tile.is_user).reduce(|one, other| one || other) {
        _ if !seen.microphone && !seen.playing => Sign::Nothing,
        Some(true) => Sign::Company,
        Some(false) => Sign::Nearly,
        None if seen.microphone && seen.playing => Sign::Sounds,
        None if seen.playing => Sign::Plays,
        None if shows_none(seen) => Sign::Nothing,
        None => Sign::Nearly,
    }
}

/// Whether Slack's windows were read to the end, and none of them is a huddle's. There can be one all the same: whoever
/// closes its window stays in it, and the system does not list the windows of another desktop.
fn shows_none(seen: &Sighting) -> bool {
    seen.window.as_ref().is_some_and(|window| window.tiles.is_empty() && window.subject().is_empty())
}

fn shows_somebody(seen: &Sighting) -> bool {
    seen.window.as_ref().is_some_and(|window| !window.tiles.is_empty())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Huddle {
    since: EpochMs,
    /// When there was a sign of it last.
    last: EpochMs,
    /// When Slack's windows had none last, or when it began.
    none_at: EpochMs,
    /// When somebody was in sight in it last, be it the user alone.
    seen_at: Option<EpochMs>,
    /// When Slack had the microphone last, or when it began.
    listened_at: EpochMs,
    is_sure: bool,
    /// The user did not say that they want no recording of it.
    is_wanted: bool,
}

impl Huddle {
    fn begun(at: EpochMs) -> Self {
        Self { since: at, last: at, none_at: at, seen_at: None, listened_at: at, is_sure: false, is_wanted: true }
    }

    fn see(&mut self, t: EpochMs, seen: &Sighting) {
        if shows_none(seen) {
            self.none_at = t;
        }
        if shows_somebody(seen) {
            self.seen_at = Some(t);
        }
        if seen.microphone {
            self.listened_at = t;
        }
    }

    /// Whether the user went out of it. Whoever only closes its window has the microphone in it for longer, or had none
    /// before, and then it goes on for as long as it plays.
    fn is_left(&self, seen: &Sighting) -> bool {
        let is_at_once = self.seen_at.is_some_and(|at| (self.listened_at - at).abs() < AT_ONCE_MS);
        is_at_once && !seen.microphone && !shows_somebody(seen)
    }
}

#[derive(Debug, Clone, Default)]
pub struct HuddleWatch {
    now: Option<Huddle>,
    looked: Option<EpochMs>,
    /// The user has just said that there is one, and that they want it.
    is_said: bool,
}

impl HuddleWatch {
    /// Whether there is one, or what may be one, wanted or not.
    pub fn is_on(&self) -> bool {
        self.now.is_some()
    }

    pub fn observe(&mut self, t: EpochMs, seen: &Sighting) -> Vec<HuddleSignal> {
        let before = self.looked.replace(t);
        let mut signals = Vec::new();
        if before.is_some_and(|before| !(-PUT_RIGHT_MS..SLEPT_MS).contains(&(t - before))) {
            match &mut self.now {
                // It may have ended meanwhile, and the next one is another.
                Some(huddle) if !huddle.is_wanted => huddle.last = huddle.last.min(t),
                // What comes after that is another one, even in the same channel.
                _ => signals.extend(self.end()),
            }
        }
        let is_said = std::mem::take(&mut self.is_said);
        let sign = sign(seen);
        // Whoever says that there is one may be muted, and then it only plays.
        if self.now.is_none() && (sign >= Sign::Sounds || is_said && sign == Sign::Plays) {
            self.now = Some(Huddle::begun(t));
            signals.push(HuddleSignal::Began);
        }
        let Some(huddle) = &mut self.now else { return signals };
        huddle.see(t, seen);
        let is_left = huddle.is_left(seen);
        let is_there = match sign {
            _ if is_left => false,
            Sign::Nothing => false,
            Sign::Plays => huddle.is_sure || !huddle.is_wanted,
            // Whoever wants no recording of it is still in it when they are alone there for a while. Without a window it may
            // only be Slack that keeps the microphone.
            Sign::Nearly => !huddle.is_wanted && seen.window.is_some(),
            Sign::Sounds | Sign::Company => true,
        };
        if is_there {
            huddle.last = t;
        }
        let lasts = huddle.last - huddle.none_at >= SURE_MS || huddle.last - huddle.since >= SURE_ALL_THE_SAME_MS;
        let patience = match sign {
            _ if huddle.is_wanted && !huddle.is_sure => NOTHING_MS,
            _ if is_left => LEFT_MS,
            Sign::Nearly => NEARLY_AWAY_MS,
            _ => AWAY_MS,
        };
        if t - huddle.last >= patience {
            signals.extend(self.end());
        } else if huddle.is_wanted && !huddle.is_sure && (is_said || sign == Sign::Company || lasts) {
            huddle.is_sure = true;
            signals.push(HuddleSignal::Sure);
        }
        signals
    }

    /// Ends what there is, whatever the signs say.
    pub fn end(&mut self) -> Option<HuddleSignal> {
        let huddle = self.now.take().filter(|huddle| huddle.is_wanted)?;
        Some(if huddle.is_sure { HuddleSignal::Over { at: huddle.last } } else { HuddleSignal::WasNothing })
    }

    /// The user does not want the one there is. None begins until it is over.
    pub fn leave_it(&mut self) {
        if let Some(huddle) = &mut self.now {
            huddle.is_wanted = false;
        }
    }

    /// The user says that what there is is one, and that they want it.
    pub fn take_it_up(&mut self) {
        self.is_said = self.now.is_some();
        // One that they had left has another recording from here on.
        self.now.take_if(|huddle| !huddle.is_wanted);
    }
}

#[cfg(test)]
mod tests {
    use super::super::huddle::{Tile, Window};
    use super::HuddleSignal::*;
    use super::*;

    const LOOK_MS: i64 = 1_000;

    /// `tiles` is `None` when the windows could not be read, and empty when there is no huddle in them.
    fn seen(microphone: bool, playing: bool, tiles: Option<&[bool]>) -> Sighting {
        let tile = |is_user: &bool| Tile { name: "x".into(), is_user: *is_user, speaks: false };
        let title = "deploy (Channel) - Acme - Slack".to_string();
        let window = tiles.map(|tiles| Window { title, tiles: tiles.iter().map(tile).collect() });
        Sighting { microphone, playing, window }
    }

    fn company() -> Sighting {
        seen(true, true, Some(&[true, false]))
    }
    /// Slack plays music to who is alone.
    fn alone() -> Sighting {
        seen(true, true, Some(&[true]))
    }
    fn sounds() -> Sighting {
        seen(true, true, None)
    }
    /// The same, and none of the windows has a huddle in it.
    fn sounds_of_something() -> Sighting {
        seen(true, true, Some(&[]))
    }
    fn microphone() -> Sighting {
        seen(true, false, None)
    }
    fn nothing() -> Sighting {
        seen(false, false, None)
    }

    /// Looks once a second, for as long as each sighting lasts, and tells what was heard and when.
    fn heard(watch: &mut HuddleWatch, from: i64, all: &[(i64, Sighting)]) -> Vec<(i64, HuddleSignal)> {
        let (mut t, mut heard) = (from, Vec::new());
        for (lasts, seen) in all {
            let until = t + lasts;
            while t < until {
                heard.extend(watch.observe(t, seen).into_iter().map(|signal| (t, signal)));
                t += LOOK_MS;
            }
        }
        heard
    }

    fn told(all: &[(i64, Sighting)]) -> Vec<(i64, HuddleSignal)> {
        heard(&mut HuddleWatch::default(), 0, all)
    }

    #[test]
    fn it_begins_with_company_and_ends_when_it_was_last_seen() {
        assert_eq!(
            told(&[(3000, nothing()), (60_000, company()), (40_000, nothing())]),
            [(3000, Began), (3000, Sure), (62_000 + LEFT_MS, Over { at: 62_000 })]
        );
    }

    #[test]
    fn it_ends_as_one_did_in_slack() {
        // Somebody left one on a real Mac: the microphone and the window were gone at once, and the rest came later.
        let left = [(1000, seen(false, true, None)), (11_000, seen(false, true, Some(&[]))), (60_000, nothing())];
        let all =
            [&[(1000, sounds_of_something()), (1000, seen(false, true, Some(&[]))), (92_000, company())], &left[..]];
        let end = Over { at: 93_000 };
        assert_eq!(told(&all.concat()), [(0, Began), (2000, Sure), (93_000 + LEFT_MS, end)]);
        // Whoever stopped its recording before that is out of it as soon, and the next one is another.
        let mut watch = HuddleWatch::default();
        heard(&mut watch, 0, &[(30_000, company())]);
        watch.leave_it();
        heard(&mut watch, 30_000, &[(LEFT_MS, left[1].1.clone())]);
        assert!(!watch.is_on());
    }

    #[test]
    fn a_window_that_cannot_be_read_for_a_moment_ends_nothing() {
        let blind = seen(false, true, None);
        assert_eq!(told(&[(30_000, company()), (LEFT_MS - 1000, blind.clone()), (30_000, company())]).len(), 2);
        assert_eq!(told(&[(30_000, company()), (LEFT_MS, blind), (30_000, company())]).len(), 5);
    }

    #[test]
    fn who_waits_alone_hears_music_and_that_is_no_huddle_yet() {
        assert_eq!(told(&[(90_000, alone()), (2000, company())]), [(90_000, Began), (90_000, Sure)]);
        // The window comes a moment after the sound.
        assert_eq!(told(&[(2000, sounds()), (30_000, alone())]), [(0, Began), (1000 + NOTHING_MS, WasNothing)]);
        assert_eq!(told(&[(2000, sounds()), (3000, alone()), (1000, company())]), [(0, Began), (5000, Sure)]);
    }

    #[test]
    fn without_a_window_the_sound_has_to_go_on_for_a_while() {
        assert_eq!(told(&[(SURE_MS, sounds())]), [(0, Began)]);
        assert_eq!(told(&[(SURE_MS + 1000, sounds())]), [(0, Began), (SURE_MS, Sure)]);
        // A video that somebody sent, in an app that still holds the microphone.
        assert_eq!(
            told(&[(12_000, sounds()), (30_000, microphone())]),
            [(0, Began), (11_000 + NOTHING_MS, WasNothing)]
        );
    }

    #[test]
    fn a_window_without_a_huddle_says_more_than_the_sound() {
        // A video that somebody sent, in an app that still holds the microphone.
        let end = SURE_ALL_THE_SAME_MS;
        assert_eq!(told(&[(end, sounds_of_something()), (4000, nothing())]), [(0, Began)]);
        assert_eq!(
            told(&[(end, sounds_of_something()), (6000, nothing())]),
            [(0, Began), (end - 1000 + NOTHING_MS, WasNothing)]
        );
        // Some looks that could not be read to the end do not change that.
        let blinks = [(60_000, sounds_of_something()), (3000, sounds()), (60_000, sounds_of_something())];
        assert_eq!(told(&blinks), [(0, Began)]);
        let blind = [(60_000, sounds_of_something()), (30_000, sounds())];
        assert_eq!(told(&blind), [(0, Began), (59_000 + SURE_MS, Sure)]);
        // The huddle is on another desktop of the Mac, and somebody goes there or not.
        assert_eq!(told(&[(end + 1000, sounds_of_something())]), [(0, Began), (end, Sure)]);
        assert_eq!(told(&[(90_000, sounds_of_something()), (1000, company())]), [(0, Began), (90_000, Sure)]);
    }

    #[test]
    fn a_huddle_goes_on_without_its_window_for_as_long_as_slack_plays() {
        // The user closed it, and has the microphone in it for some time after that, or had none for some time before.
        let without = seen(false, true, Some(&[true, false]));
        for later in [sounds_of_something(), seen(false, true, Some(&[])), seen(false, true, None)] {
            for between in [sounds_of_something(), without.clone()] {
                let all = [(30_000, company()), (AT_ONCE_MS, between), (600_000, later.clone())];
                assert_eq!(told(&all).len(), 2, "{all:?}");
            }
        }
        let end = told(&[(30_000, company()), (60_000, seen(true, false, Some(&[])))]);
        assert_eq!(end[2..], [(29_000 + AWAY_MS, Over { at: 29_000 })], "it plays nothing any more");
    }

    #[test]
    fn a_sound_now_and_then_does_not_hold_a_huddle_that_is_over() {
        let mut watch = HuddleWatch::default();
        heard(&mut watch, 0, &[(30_000, company())]);
        let after = [(1000, sounds_of_something()), (39_000, seen(true, false, Some(&[])))];
        assert_eq!(heard(&mut watch, 30_000, &after), [(30_000 + AWAY_MS, Over { at: 30_000 })]);
        let next = heard(&mut watch, 70_000, &after);
        assert_eq!(next, [(70_000, Began), (70_000 + NOTHING_MS, WasNothing)]);
        // What only plays does not hold what is not sure either.
        let clip = [(3000, sounds()), (30_000, seen(false, true, None))];
        assert_eq!(told(&clip), [(0, Began), (2000 + NOTHING_MS, WasNothing)]);
    }

    #[test]
    fn a_window_can_be_a_huddles_and_not_say_who_is_in_it() {
        let mut nameless = sounds_of_something();
        nameless.window.as_mut().unwrap().title = "Huddle: #deploy - Acme - Slack".into();
        assert_eq!(told(&[(SURE_MS + 1000, nameless.clone())]), [(0, Began), (SURE_MS, Sure)]);
        nameless.playing = false;
        let after = told(&[(30_000, company()), (NEARLY_AWAY_MS, nameless)]);
        assert_eq!(after[2..], [(29_000 + NEARLY_AWAY_MS, Over { at: 29_000 })]);
    }

    #[test]
    fn a_microphone_that_slack_keeps_begins_nothing_and_does_not_hold_a_huddle_for_long() {
        assert_eq!(told(&[(600_000, microphone())]), []);
        assert_eq!(told(&[(600_000, seen(false, true, None))]), [], "nor does what it only plays");
        assert_eq!(told(&[(600_000, seen(false, false, Some(&[true, false])))]), [], "nor an old window");
        let all = told(&[(30_000, company()), (600_000, microphone())]);
        assert_eq!(all[2..], [(29_000 + NEARLY_AWAY_MS, Over { at: 29_000 })]);
    }

    #[test]
    fn a_connection_that_comes_back_is_the_same_huddle() {
        // Nobody saw who was in it, so nobody can tell that they are gone.
        assert_eq!(told(&[(30_000, sounds()), (AWAY_MS - 1000, nothing()), (30_000, company())]).len(), 2);
        assert_eq!(told(&[(30_000, sounds()), (AWAY_MS, nothing()), (30_000, company())]).len(), 5);
        assert_eq!(told(&[(30_000, company()), (NEARLY_AWAY_MS - 1000, alone()), (30_000, company())]).len(), 2);
        assert_eq!(told(&[(30_000, company()), (NEARLY_AWAY_MS, alone()), (30_000, company())]).len(), 5);
    }

    #[test]
    fn a_computer_that_slept_wakes_up_to_another_huddle() {
        let mut watch = HuddleWatch::default();
        heard(&mut watch, 0, &[(30_000, company())]);
        let woke = 29_000 + SLEPT_MS;
        assert_eq!(watch.observe(woke - 1, &company()), []);
        assert_eq!(watch.observe(2 * woke, &company()), [Over { at: woke - 1 }, Began, Sure]);
        assert_eq!(watch.observe(5, &nothing()), [Over { at: 2 * woke }], "and so does one whose clock was set back");
        heard(&mut watch, 10, &[(2000, sounds())]);
        assert_eq!(watch.observe(200_000, &nothing()), [WasNothing]);
    }

    #[test]
    fn a_clock_that_is_put_right_does_not_make_two_of_one() {
        let mut watch = HuddleWatch::default();
        heard(&mut watch, 0, &[(30_000, company())]);
        assert_eq!(watch.observe(29_000 - PUT_RIGHT_MS, &company()), []);
        assert_eq!(watch.observe(23_999 - PUT_RIGHT_MS, &company()), [Over { at: 24_000 }, Began, Sure]);
    }

    #[test]
    fn one_that_the_user_left_stays_theirs_while_nobody_else_is_in_it() {
        let mut watch = HuddleWatch::default();
        heard(&mut watch, 0, &[(30_000, company())]);
        watch.leave_it();
        // The others are gone for two minutes, the connection for a moment, and somebody comes back.
        let all = [(2 * NEARLY_AWAY_MS, alone()), (2000, nothing()), (10_000, company())];
        assert_eq!(heard(&mut watch, 30_000, &all), []);
        // The user goes out of it, and Slack keeps the microphone. The next one is another.
        assert_eq!(heard(&mut watch, 162_000, &[(NEARLY_AWAY_MS, microphone()), (1000, company())]).len(), 2);
    }

    #[test]
    fn one_that_the_user_left_before_it_was_shown_stays_theirs_while_they_are_muted_or_cut_off() {
        let mut watch = HuddleWatch::default();
        heard(&mut watch, 0, &[(3000, sounds())]);
        watch.leave_it();
        let muted = seen(false, true, None);
        let all = [(5000, sounds()), (2 * AWAY_MS, muted), (AWAY_MS - 1000, nothing()), (60_000, sounds())];
        assert_eq!(heard(&mut watch, 3000, &all), []);
    }

    #[test]
    fn one_that_the_user_left_does_not_begin_again_until_it_is_over() {
        let mut watch = HuddleWatch::default();
        heard(&mut watch, 0, &[(30_000, company())]);
        watch.leave_it();
        assert_eq!(heard(&mut watch, 30_000, &[(60_000, company()), (LEFT_MS - 1000, nothing())]), []);
        assert!(watch.is_on(), "the user is still in it");
        assert_eq!(heard(&mut watch, 94_000, &[(2000, company()), (LEFT_MS, nothing())]), []);
        assert!(!watch.is_on());
        assert_eq!(heard(&mut watch, 101_000, &[(1000, company())]), [(101_000, Began), (101_000, Sure)]);
    }

    #[test]
    fn one_that_the_user_left_stays_theirs_when_the_computer_slept_or_its_clock_was_set() {
        let mut watch = HuddleWatch::default();
        heard(&mut watch, 0, &[(30_000, company())]);
        watch.leave_it();
        assert_eq!(heard(&mut watch, 500_000, &[(60_000, company())]), []);
        assert_eq!(heard(&mut watch, 100_000, &[(60_000, company()), (AWAY_MS, nothing())]), []);
        assert!(!watch.is_on());
        // It ends while the computer sleeps, and the next one is another.
        heard(&mut watch, 200_000, &[(30_000, company())]);
        watch.leave_it();
        assert_eq!(watch.observe(900_000, &nothing()), []);
        assert_eq!(watch.observe(901_000, &company()), [Began, Sure]);
        // Or while the clock is set back, and nobody waits until it is as late again.
        watch.leave_it();
        assert_eq!(heard(&mut watch, 300_000, &[(AWAY_MS + 1000, nothing())]), []);
        assert_eq!(watch.observe(320_000, &company()), [Began, Sure]);
    }

    #[test]
    fn one_that_the_user_left_can_be_taken_up_again() {
        let mut watch = HuddleWatch::default();
        heard(&mut watch, 0, &[(30_000, company())]);
        watch.leave_it();
        watch.take_it_up();
        assert_eq!(watch.observe(30_000, &sounds()), [Began, Sure], "the user says that there is one");
        assert_eq!(watch.end(), Some(Over { at: 30_000 }));
        assert_eq!(watch.observe(31_000, &sounds()), [Began], "and says nothing of the next");
    }

    #[test]
    fn one_that_the_user_left_can_be_taken_up_again_while_they_are_muted() {
        let mut watch = HuddleWatch::default();
        let mut take_it_up = |from: i64, seen: Sighting| {
            heard(&mut watch, from - 30_000, &[(30_000, company())]);
            watch.leave_it();
            watch.take_it_up();
            heard(&mut watch, from, &[(30_000, seen)])
        };
        assert_eq!(take_it_up(30_000, nothing()), [], "none is on any more");
        assert_eq!(take_it_up(90_000, seen(false, true, None)), [(90_000, Began), (90_000, Sure)]);
        assert_eq!(take_it_up(150_000, alone()), [], "nobody else is there");
        assert_eq!(take_it_up(210_000, seen(true, false, None)), [], "Slack only keeps the microphone");
    }

    #[test]
    fn one_that_nobody_can_see_is_one_as_soon_as_the_user_says_so() {
        let mut watch = HuddleWatch::default();
        watch.take_it_up();
        assert_eq!(heard(&mut watch, 0, &[(3000, sounds())]), [(0, Began)], "there was none when they said so");
        watch.take_it_up();
        assert_eq!(watch.observe(3000, &sounds()), [Sure], "and what was recorded of it so far is in it");
        watch.take_it_up();
        assert_eq!(watch.observe(4000, &sounds()), [], "and it is one already");
    }
}
