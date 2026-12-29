//! When a device is opened, opened again and closed. One that works can stop giving anything, or give nothing but
//! zeros, and does not say so: the output was changed, the computer slept, the sound system stumbled, or the user
//! allowed it a moment too late. To open it again is all that helps, and as long as it does not help, that is done less
//! and less often.

use std::time::Duration;

use super::ring::Given;

/// An open device. It is closed when it is dropped.
pub trait Device {
    fn given(&self) -> Given;
    /// It is still there, and gives its sound the way it did when it was opened.
    fn is_as_it_was(&self) -> bool;
}

/// What Slack does with a side at the moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Busy {
    No,
    Yes,
    /// Its window also shows that somebody speaks who is on that side.
    Speaks,
}

/// How long a device may give nothing, or nothing but zeros, while Slack is busy with the same side. After that it is
/// opened again.
#[derive(Debug, Clone, Copy)]
pub struct Rules {
    nothing: Duration,
    zeros: Duration,
    /// The same for zeros in which a sound broke off, instead of fading.
    broken_off: Duration,
    /// The first pause between two times that this is done because of the zeros, and the longest.
    pauses: [Duration; 2],
}

/// The same for zeros while somebody is shown as speaking. Slack goes on showing it for some seconds after they stopped.
const SPEAKS: Duration = seconds(4);
/// The same when nothing was heard since they are shown, and nothing for as long before. The voice comes before the sign.
const UNHEARD: Duration = seconds(1);
/// The pauses when a sound broke off or somebody is shown as speaking.
const DEAF_PAUSES: [Duration; 2] = [seconds(4), seconds(30)];
/// A sound that was as loud as this a moment ago has not faded. It is a thousandth of the loudest there is.
const LOUD: u16 = 33;

/// What Slack plays is all zeros while nobody says anything.
pub const OTHERS: Rules = Rules {
    nothing: seconds(3),
    zeros: seconds(15),
    broken_off: Duration::from_millis(500),
    pauses: [seconds(30), seconds(30)],
};
/// A microphone always has some noise in it, unless it has a switch of its own.
pub const USER: Rules =
    Rules { nothing: seconds(3), zeros: seconds(5), broken_off: seconds(5), pauses: [seconds(2), seconds(60)] };
/// The same pauses for a device that could not be opened, or was lost at once.
const LOST: [Duration; 2] = [seconds(1), seconds(30)];

const fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

/// Gets longer until something helps.
#[derive(Debug, Clone)]
struct Pause {
    first: Duration,
    longest: Duration,
    next: Duration,
    began: Duration,
    until: Duration,
}

impl Pause {
    fn new([first, longest]: [Duration; 2]) -> Self {
        Self { first, longest, next: first, began: Duration::ZERO, until: Duration::ZERO }
    }

    fn is_over(&self, now: Duration) -> bool {
        now >= self.until
    }

    fn begin(&mut self, now: Duration) {
        (self.began, self.until) = (now, now + self.next);
        self.next = self.longest.min(self.next * 2);
    }

    /// One that goes on already does not last longer than the first either.
    fn be_short_again(&mut self) {
        self.next = self.first;
        self.until = self.until.min(self.began + self.first);
    }
}

/// What was opened last, or could not be.
struct Tried<S> {
    source: S,
    at: Duration,
    given: Given,
    /// When something came last, and when that was no zero.
    came: Duration,
    sounded: Duration,
    /// When nobody was shown as speaking last.
    calm: Duration,
}

impl<S> Tried<S> {
    fn new(source: S, now: Duration) -> Self {
        Self { source, at: now, given: Given::default(), came: now, sounded: now, calm: now }
    }

    /// While Slack is not busy it is no wonder that nothing comes.
    fn hear(&mut self, now: Duration, given: Given, busy: Busy) {
        if given.samples != self.given.samples || busy == Busy::No {
            self.came = now;
        }
        if given.sounds != self.given.sounds || busy == Busy::No {
            self.sounded = now;
        }
        if busy != Busy::Speaks {
            self.calm = now;
        }
        self.given = given;
    }

    /// Whether there are zeros where there cannot be silence.
    fn is_deaf(&self, now: Duration, rules: &Rules) -> bool {
        let has_broken_off = self.given.last.unsigned_abs() >= LOUD && now - self.sounded >= rules.broken_off;
        let was_heard = self.given.sounds > 0 && self.sounded + UNHEARD >= self.calm;
        let patience = if was_heard { SPEAKS } else { UNHEARD };
        has_broken_off || now - self.calm >= patience && now - self.sounded >= patience
    }
}

/// The one device of a side, or none. `S` is all that makes it another one when it changes.
pub struct Upkeep<S, D> {
    rules: Rules,
    device: Option<D>,
    tried: Option<Tried<S>>,
    lost: Pause,
    zeros: Pause,
    deaf: Pause,
}

impl<S: PartialEq, D: Device> Upkeep<S, D> {
    pub fn new(rules: Rules) -> Self {
        let [lost, zeros, deaf] = [LOST, rules.pauses, DEAF_PAUSES].map(Pause::new);
        Self { rules, device: None, tried: None, lost, zeros, deaf }
    }

    /// Does what has to be done now. `clock` is asked again after a device was opened, because that can take seconds.
    pub fn tend(
        &mut self,
        clock: impl Fn() -> Duration,
        wanted: Option<S>,
        busy: Busy,
        open: impl FnOnce(&S) -> Option<D>,
    ) {
        let Some(wanted) = wanted else {
            (self.device, self.tried) = (None, None);
            return;
        };
        if !self.is_due(clock(), &wanted, busy) {
            return;
        }
        // Two of them at once could be in each other's way.
        self.device = None;
        self.device = open(&wanted);
        let now = clock();
        self.lost.begin(now);
        self.tried = Some(Tried::new(wanted, now));
    }

    fn is_due(&mut self, now: Duration, wanted: &S, busy: Busy) -> bool {
        let Some(tried) = self.tried.as_mut().filter(|tried| tried.source == *wanted) else {
            [self.lost, self.zeros, self.deaf] = [LOST, self.rules.pauses, DEAF_PAUSES].map(Pause::new);
            return true;
        };
        let Some(device) = &self.device else { return self.lost.is_over(now) };
        tried.hear(now, device.given(), busy);
        if !device.is_as_it_was() || now - tried.came >= self.rules.nothing {
            return self.lost.is_over(now);
        }
        if now - tried.at >= self.rules.nothing {
            self.lost.be_short_again();
        }
        if tried.sounded == now {
            self.zeros.be_short_again();
            self.deaf.be_short_again();
        }
        let is_silent = now - tried.sounded >= self.rules.zeros && self.zeros.is_over(now);
        let is_deaf = tried.is_deaf(now, &self.rules) && self.deaf.is_over(now);
        if is_silent || is_deaf {
            self.zeros.begin(now);
        }
        if is_deaf {
            self.deaf.begin(now);
        }
        is_silent || is_deaf
    }
}

/// What a tap is made of: the processes it hears, and where they play. What Core Audio does not say has not changed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tapped<I> {
    pub processes: Vec<I>,
    output: Option<I>,
}

impl<I: Ord> Tapped<I> {
    pub fn see(&mut self, processes: Option<Vec<I>>, output: Option<I>) {
        if let Some(mut processes) = processes {
            processes.sort_unstable();
            self.processes = processes;
        }
        self.output = output.or(self.output.take());
    }
}

/// Which microphone is listened to.
pub struct Choice<M> {
    slacks: Option<M>,
}

impl<M: Copy> Choice<M> {
    pub fn new() -> Self {
        Self { slacks: None }
    }

    /// The one that Slack listens to, or else the `usual` one of the computer. Slack can name none while the user is
    /// muted, and then it is the one it named last.
    pub fn of(&mut self, named: &[M], usual: Option<M>, can_be_heard: impl Fn(M) -> bool) -> Option<M> {
        self.slacks = named.iter().copied().chain(self.slacks).find(|one| can_be_heard(*one));
        self.slacks.or(usual.filter(|one| can_be_heard(*one)))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use super::*;

    const TURN: Duration = Duration::from_millis(500);

    /// What the devices do, from one turn to the next.
    #[derive(Clone, Copy, PartialEq)]
    enum Does {
        /// They cannot be opened.
        Fail,
        Nothing,
        Zeros,
        /// So soft at its end that it can be over.
        Sound,
        Loud,
        /// Sound, but another than before.
        Change,
    }
    use Does::*;

    impl From<bool> for Busy {
        fn from(is_busy: bool) -> Self {
            if is_busy {
                Self::Yes
            } else {
                Self::No
            }
        }
    }

    struct Fake {
        does: Rc<Cell<Does>>,
        given: Rc<Cell<Given>>,
        log: Log,
    }

    type Log = Rc<RefCell<Vec<String>>>;

    impl Device for Fake {
        fn given(&self) -> Given {
            self.given.get()
        }

        fn is_as_it_was(&self) -> bool {
            self.does.get() != Change
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            self.log.borrow_mut().push("closed".into());
        }
    }

    /// A side whose devices do as they are told, on a clock of its own.
    struct Side {
        upkeep: Upkeep<&'static str, Fake>,
        now: Duration,
        /// How long it takes to open one.
        takes: Duration,
        does: Rc<Cell<Does>>,
        given: Rc<Cell<Given>>,
        log: Log,
    }

    impl Side {
        fn new(rules: Rules) -> Self {
            Self {
                upkeep: Upkeep::new(rules),
                now: Duration::ZERO,
                takes: Duration::ZERO,
                does: Rc::new(Cell::new(Sound)),
                given: Rc::default(),
                log: Rc::default(),
            }
        }

        /// One turn after the other until `until`, in seconds.
        fn turns(&mut self, until: f64, wanted: Option<&'static str>, busy: impl Into<Busy>, does: Does) {
            let busy = busy.into();
            self.does.set(does);
            while self.now < Duration::from_secs_f64(until) {
                self.turn(wanted, busy);
                self.now += TURN;
            }
        }

        fn turn(&mut self, wanted: Option<&'static str>, busy: Busy) {
            let given = self.given.get();
            let (samples, sounds) = (given.samples + 512, given.sounds + 512);
            self.given.set(match self.does.get() {
                Fail | Nothing => given,
                Zeros => Given { samples, ..given },
                Sound | Change => Given { samples, sounds, last: 32 },
                Loud => Given { samples, sounds, last: -33 },
            });
            let clock = Rc::new(Cell::new(self.now));
            let open = |source: &&'static str| {
                self.log.borrow_mut().push(format!("{source} at {}", clock.get().as_secs_f64()));
                clock.set(clock.get() + self.takes);
                self.given.set(Given::default());
                let device = Fake { does: self.does.clone(), given: self.given.clone(), log: self.log.clone() };
                (self.does.get() != Fail).then_some(device)
            };
            self.upkeep.tend(|| clock.get(), wanted, busy, open);
            self.now = clock.get();
        }

        /// When one was opened or tried, without the times it was closed.
        fn opened(&self) -> Vec<String> {
            self.log.borrow().iter().filter(|line| *line != "closed").cloned().collect()
        }
    }

    fn at<const N: usize>(times: [f64; N]) -> [String; N] {
        times.map(|time| format!("a at {time}"))
    }

    #[test]
    fn what_works_is_left_alone() {
        let mut side = Side::new(OTHERS);
        side.turns(600.0, Some("a"), true, Sound);
        assert_eq!(*side.log.borrow(), ["a at 0"]);
    }

    #[test]
    fn nothing_is_opened_while_nothing_is_there() {
        let mut side = Side::new(OTHERS);
        side.turns(2.0, None, true, Sound);
        assert!(side.log.borrow().is_empty());
        side.turns(4.0, Some("a"), true, Sound);
        side.turns(6.0, None, true, Sound);
        assert_eq!(*side.log.borrow(), ["a at 2", "closed"]);
        side.turns(8.0, Some("a"), true, Sound);
        assert_eq!(side.opened(), at([2.0, 6.0]));
        side.turns(40.0, Some("a"), true, Fail);
        side.turns(40.5, None, true, Sound);
        side.turns(41.0, Some("a"), true, Sound);
        assert_eq!(side.opened().last().unwrap(), "a at 40.5", "and how it went before does not count");
    }

    #[test]
    fn another_one_is_opened_at_once_and_the_old_one_is_closed_before() {
        let mut side = Side::new(USER);
        side.turns(2.0, Some("a"), false, Sound);
        side.turns(2.5, Some("b"), false, Sound);
        side.turns(3.0, Some("a"), false, Sound);
        assert_eq!(*side.log.borrow(), ["a at 0", "closed", "b at 2", "closed", "a at 2.5"]);
    }

    #[test]
    fn what_cannot_be_opened_is_tried_again_less_and_less_often() {
        let mut side = Side::new(OTHERS);
        side.turns(100.0, Some("a"), true, Fail);
        assert_eq!(side.opened(), at([0.0, 1.0, 3.0, 7.0, 15.0, 31.0, 61.0, 91.0]));
        side.turns(104.0, Some("b"), true, Fail);
        assert_eq!(side.opened()[8..], ["b at 100", "b at 101", "b at 103"], "another one has not failed yet");
    }

    #[test]
    fn what_never_gives_anything_is_opened_again_less_and_less_often() {
        let mut side = Side::new(OTHERS);
        side.turns(70.0, Some("a"), true, Nothing);
        assert_eq!(side.opened(), at([0.0, 3.0, 6.0, 10.0, 18.0, 34.0, 64.0]));
    }

    #[test]
    fn what_stops_is_opened_again_after_three_seconds() {
        let mut side = Side::new(OTHERS);
        side.turns(50.0, Some("a"), true, Sound);
        side.turns(53.0, Some("a"), true, Nothing);
        assert_eq!(side.opened(), at([0.0, 52.5]), "it gave something last at 49.5");
        side.turns(100.0, Some("a"), true, Sound);
        side.turns(103.0, Some("a"), true, Nothing);
        assert_eq!(side.opened(), at([0.0, 52.5, 102.5]), "it worked in between, so there is no pause");
    }

    #[test]
    fn what_changes_is_opened_again_at_once() {
        let mut side = Side::new(OTHERS);
        side.turns(10.0, Some("a"), false, Sound);
        side.turns(10.5, Some("a"), false, Change);
        side.turns(20.0, Some("a"), false, Sound);
        assert_eq!(side.opened(), at([0.0, 10.0]));
        side.turns(40.0, Some("a"), false, Change);
        assert_eq!(side.opened()[2..], at([20.0, 21.0, 23.0, 27.0, 35.0]), "but not all the time");
    }

    #[test]
    fn nothing_is_missing_while_slack_is_quiet() {
        let mut side = Side::new(OTHERS);
        side.turns(100.0, Some("a"), false, Nothing);
        side.turns(103.0, Some("a"), true, Nothing);
        side.turns(200.0, Some("a"), false, Zeros);
        side.turns(214.5, Some("a"), true, Zeros);
        assert_eq!(side.opened(), at([0.0, 102.5]));
        side.turns(215.0, Some("a"), true, Zeros);
        assert_eq!(side.opened(), at([0.0, 102.5, 214.5]), "Slack was quiet last at 199.5");
    }

    #[test]
    fn the_others_are_opened_again_after_a_quarter_of_a_minute_of_zeros_and_then_every_half() {
        let mut side = Side::new(OTHERS);
        side.turns(110.0, Some("a"), true, Zeros);
        assert_eq!(side.opened(), at([0.0, 15.0, 45.0, 75.0, 105.0]));
        side.turns(111.0, Some("a"), true, Sound);
        side.turns(134.5, Some("a"), true, Zeros);
        assert_eq!(side.opened().len(), 5, "never more often, whatever came in between");
        side.turns(136.0, Some("a"), true, Zeros);
        assert_eq!(side.opened().last().unwrap(), "a at 135");
    }

    #[test]
    fn a_tap_that_does_not_hear_whoever_is_shown_as_speaking_is_opened_again_soon() {
        let mut side = Side::new(OTHERS);
        side.turns(5.0, Some("a"), true, Zeros);
        side.turns(120.0, Some("a"), Busy::Speaks, Zeros);
        let times = [0.0, 5.5, 9.5, 17.5, 33.5, 63.5, 93.5];
        assert_eq!(side.opened(), at(times), "nobody was shown as speaking at 4.5");
        side.turns(130.0, Some("a"), Busy::Speaks, Sound);
        side.turns(134.0, Some("a"), Busy::Speaks, Zeros);
        assert_eq!(side.opened()[7..], at([133.5]), "it heard them at 129.5, and there is no pause any more");
        side.turns(163.0, Some("a"), true, Zeros);
        assert_eq!(side.opened().len(), 8, "and then it has half a minute, when nobody is shown as speaking");
        side.turns(164.0, Some("a"), true, Zeros);
        assert_eq!(side.opened()[8..], at([163.5]));
        side.turns(200.0, Some("a"), Busy::Speaks, Zeros);
        side.turns(204.0, Some("b"), Busy::Speaks, Zeros);
        let last: Vec<_> = side.opened().into_iter().rev().take(2).collect();
        assert_eq!(last, ["b at 201", "b at 200"], "another one is new");
    }

    #[test]
    fn who_was_heard_a_while_ago_leaves_a_tap_no_more_time_for_whoever_is_shown_now() {
        let mut side = Side::new(OTHERS);
        side.turns(5.0, Some("a"), true, Sound);
        side.turns(10.0, Some("a"), true, Zeros);
        side.turns(11.0, Some("a"), Busy::Speaks, Zeros);
        assert_eq!(side.opened(), at([0.0, 10.5]), "nobody was shown as speaking at 9.5");
    }

    #[test]
    fn a_long_silence_leaves_no_pause_for_whoever_speaks_after_it() {
        let mut side = Side::new(OTHERS);
        side.turns(106.0, Some("a"), true, Zeros);
        side.turns(107.0, Some("a"), Busy::Speaks, Zeros);
        assert_eq!(side.opened(), at([0.0, 15.0, 45.0, 75.0, 105.0, 106.5]));
    }

    #[test]
    fn a_tap_in_which_a_sound_breaks_off_is_opened_again_at_once() {
        let mut side = Side::new(OTHERS);
        side.turns(5.0, Some("a"), true, Loud);
        side.turns(8.0, Some("a"), true, Zeros);
        assert_eq!(side.opened(), at([0.0, 5.0]), "it was heard last at 4.5, and the new one never");
        side.turns(20.0, Some("a"), true, Sound);
        side.turns(34.0, Some("a"), true, Zeros);
        side.turns(36.0, Some("a"), true, Loud);
        side.turns(40.0, Some("a"), false, Zeros);
        assert_eq!(side.opened().len(), 2, "one that fades can be over, and so can one that Slack ends");
        side.turns(42.0, Some("a"), true, Loud);
        side.turns(42.5, Some("a"), true, Zeros);
        side.turns(43.5, Some("a"), true, Loud);
        side.turns(47.0, Some("a"), true, Zeros);
        assert_eq!(side.opened()[2..], at([42.0, 46.0]), "but not all the time");
        let mut microphone = Side::new(USER);
        microphone.turns(5.0, Some("a"), true, Loud);
        microphone.turns(10.0, Some("a"), true, Zeros);
        assert_eq!(microphone.opened(), at([0.0, 9.5]), "a microphone can have a switch of its own");
    }

    #[test]
    fn a_tap_is_left_alone_when_whoever_is_shown_as_speaking_has_stopped() {
        let mut side = Side::new(OTHERS);
        for begins in [0.0, 10.0, 20.0, 30.0] {
            side.turns(begins + 2.0, Some("a"), Busy::Speaks, Sound);
            side.turns(begins + 5.5, Some("a"), Busy::Speaks, Zeros);
            side.turns(begins + 10.0, Some("a"), true, Zeros);
        }
        assert_eq!(side.opened(), at([0.0]));
        side.turns(40.5, Some("a"), true, Sound);
        side.turns(41.5, Some("a"), true, Zeros);
        side.turns(45.0, Some("a"), Busy::Speaks, Zeros);
        assert_eq!(side.opened(), at([0.0]), "also when they are shown only a second after a remark");
        side.turns(45.5, Some("a"), false, Zeros);
        side.turns(46.5, Some("a"), Busy::Speaks, Zeros);
        assert_eq!(side.opened(), at([0.0]), "and when Slack plays nothing");
    }

    #[test]
    fn a_microphone_is_opened_again_after_five_seconds_of_zeros_and_then_less_and_less_often() {
        let mut side = Side::new(USER);
        side.turns(200.0, Some("a"), true, Zeros);
        assert_eq!(side.opened(), at([0.0, 5.0, 10.0, 15.0, 23.0, 39.0, 71.0, 131.0, 191.0]));
        side.turns(251.0, Some("a"), true, Sound);
        side.turns(262.0, Some("a"), true, Zeros);
        assert_eq!(side.opened()[9..], at([255.5, 260.5]), "it was heard last at 250.5");
        side.turns(400.0, Some("a"), true, Zeros);
        side.turns(412.0, Some("b"), true, Zeros);
        assert_eq!(side.opened()[16..], ["b at 400", "b at 405", "b at 410"], "another one was not silent yet");
    }

    #[test]
    fn a_pause_that_goes_on_already_gets_short_when_something_helps() {
        let mut microphone = Side::new(USER);
        microphone.turns(131.5, Some("a"), true, Zeros);
        microphone.turns(150.0, Some("a"), true, Sound);
        microphone.turns(155.0, Some("a"), true, Zeros);
        assert_eq!(microphone.opened()[7..], at([131.0, 154.5]), "it was heard last at 149.5");
        for (does, again) in [(Change, 70.0), (Nothing, 72.5)] {
            let mut tap = Side::new(OTHERS);
            tap.turns(61.0, Some("a"), true, Fail);
            tap.turns(70.0, Some("a"), true, Sound);
            tap.turns(again + 0.5, Some("a"), true, does);
            assert_eq!(tap.opened()[5..], at([31.0, 61.0, again]));
        }
        let mut quiet = Side::new(OTHERS);
        quiet.turns(5.0, Some("a"), true, Sound);
        quiet.turns(20.0, Some("a"), true, Zeros);
        assert_eq!(quiet.opened(), at([0.0, 19.5]), "and there is none before the first");
    }

    #[test]
    fn the_time_it_takes_to_open_one_is_not_held_against_it() {
        let mut side = Side::new(OTHERS);
        side.takes = Duration::from_secs(10);
        side.turns(12.5, Some("a"), true, Nothing);
        assert_eq!(side.opened(), at([0.0]));
        side.turns(13.5, Some("a"), true, Nothing);
        assert_eq!(side.opened(), at([0.0, 13.0]));
    }

    #[test]
    fn a_tap_is_another_one_when_core_audio_says_so_and_not_when_it_says_nothing() {
        let mut tapped = Tapped::default();
        tapped.see(Some(vec![7, 5]), Some(1));
        assert_eq!(tapped, Tapped { processes: vec![5, 7], output: Some(1) }, "they come in any order");
        let mut seen = |processes, output| {
            tapped.see(processes, output);
            tapped.clone()
        };
        assert_eq!(seen(None, None), Tapped { processes: vec![5, 7], output: Some(1) });
        assert_eq!(seen(None, Some(2)), Tapped { processes: vec![5, 7], output: Some(2) });
        assert_eq!(seen(Some(vec![5]), None), Tapped { processes: vec![5], output: Some(2) });
        assert_eq!(seen(Some(vec![]), None), Tapped { processes: vec![], output: Some(2) }, "none is an answer too");
    }

    #[test]
    fn the_microphone_is_the_one_slack_listens_to() {
        let mut choice = Choice::new();
        let all = |_| true;
        assert_eq!(choice.of(&[], Some(1), all), Some(1));
        assert_eq!(choice.of(&[2, 3], Some(1), |one| one != 2), Some(3));
        assert_eq!(choice.of(&[], Some(1), all), Some(3), "it named that one last");
        assert_eq!(choice.of(&[], Some(1), |one| one != 3), Some(1), "it was unplugged");
        assert_eq!(choice.of(&[], Some(1), all), Some(1), "and it may be another one that has its place");
        assert_eq!(choice.of(&[2], Some(1), |_| false), None);
    }
}
