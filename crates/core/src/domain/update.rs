//! Newer versions of the app: which one there is, and when to look for one, bring it here and put it in place. The rules
//! are told the time and what goes on, and answer with the next thing to do.

use std::fmt;

use serde::{Deserialize, Serialize};

use super::EpochMs;

const MINUTE_MS: i64 = 60_000;
const LOOK_EVERY_MS: i64 = 6 * 60 * MINUTE_MS;
/// After the first time that something did not work. Each time after that it is twice as long.
const AGAIN_AFTER_MS: i64 = 5 * MINUTE_MS;
/// Nobody is at a computer that was not touched for so long.
const UNTOUCHED_MS: i64 = 2 * MINUTE_MS;
/// How long the window at the opening is seen before the app closes, so that whoever is there can say no.
const TIME_TO_SAY_NO_MS: i64 = 10_000;
/// For how long after it came into sight the app still counts as just opened. The first look may fail, such as before
/// the network is there, and the second comes five minutes later.
const OPENS_MS: i64 = 10 * MINUTE_MS;
/// The app has some thirty megabytes. More than this is something else.
const LARGEST: u64 = 300_000_000;

/// Three numbers, the first of them the one that counts most.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Version([u32; 3]);

impl Version {
    /// `None` for whatever is not three plain numbers, such as `1.0` and `1.0.0-beta`.
    pub fn parse(text: &str) -> Option<Self> {
        let number = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit()).then(|| part.parse().ok()).flatten();
        let numbers: Vec<u32> = text.split('.').map(number).collect::<Option<_>>()?;
        numbers.try_into().ok().map(Self)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [first, second, third] = self.0;
        write!(f, "{first}.{second}.{third}")
    }
}

impl From<Version> for String {
    fn from(version: Version) -> Self {
        version.to_string()
    }
}

impl TryFrom<String> for Version {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        Self::parse(&text).ok_or_else(|| format!("{text} is not a version"))
    }
}

/// A version that can be fetched, as the file beside it says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Told")]
pub struct Release {
    pub version: Version,
    pub file: String,
    pub bytes: u64,
    pub sha256: String,
}

/// The same before anybody looked whether it can be true.
#[derive(Deserialize)]
struct Told {
    version: Version,
    file: String,
    bytes: u64,
    sha256: String,
}

impl TryFrom<Told> for Release {
    type Error = String;

    fn try_from(told: Told) -> Result<Self, String> {
        let Told { version, file, bytes, sha256 } = told;
        // It becomes a name in a folder of the app's own, and must not lead out of there.
        let is_plain = |c: char| c.is_ascii_alphanumeric() || "-_.".contains(c);
        if file.len() > 100 || !file.ends_with(".zip") || file.starts_with('.') || !file.chars().all(is_plain) {
            return Err("its file has no name that a file can have".into());
        }
        if !(1..=LARGEST).contains(&bytes) {
            return Err(format!("{bytes} bytes is not the size of an app"));
        }
        if sha256.len() != 64 || !sha256.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err("its checksum is none".into());
        }
        Ok(Self { version, file, bytes, sha256: sha256.to_ascii_lowercase() })
    }
}

/// Why there is no newer version here yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Fault {
    /// Nothing answered.
    Offline,
    /// The service asked to wait, or was not well.
    Busy,
    DiskFull,
    /// What came is not what was promised.
    WrongFile,
    /// It could not be signed as this one is, and the system would ask for everything again.
    NotSigned,
    /// The system does not let the app change what is in the folder of the programs.
    NotAllowed,
    /// Anything else, in the words of whoever said it.
    Other {
        said: String,
    },
}

/// What came of the last version that was put in place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum Came {
    /// It is the one that runs.
    Updated { version: Version },
    /// It did not start, and the one before it is back.
    FellBack { version: Version },
}

/// What this app can do about a newer version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum May {
    /// It is no installed app, so there is nothing to replace.
    Nothing,
    /// Its user may not change what is in the folder of the programs. Somebody else can.
    Tell,
    Replace,
}

/// Where the app's window is, for whoever is at the computer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sight {
    /// It has the keyboard.
    InFront,
    /// There to be seen, while the keyboard is another app's.
    Behind,
    #[default]
    Out,
}

/// The window's place on the screens, in points.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// How the app is when it closes for a newer one, which opens the same way.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Scene {
    pub sight: Sight,
    pub frame: Option<Frame>,
    pub full_screen: bool,
    pub tab: String,
    /// The one whose page is open.
    pub recording: Option<String>,
}

/// What goes on at this moment, as far as it is in the way of an update.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    pub now: EpochMs,
    /// A call or a huddle is on, or about to be. It has the network to itself.
    pub in_a_call: bool,
    /// Something is still being done with a recording.
    pub at_work: bool,
    /// The user has typed something that is not saved.
    pub is_typing: bool,
    /// A meeting of the day is about to begin, or has just begun. `None` while nobody has read the day yet.
    pub is_meeting_near: Option<bool>,
    /// For how long nobody touched the computer. `None` where nobody can tell.
    pub untouched: Option<i64>,
}

impl Moment {
    fn is_quiet(&self) -> bool {
        !self.in_a_call && !self.at_work
    }

    /// Whether the user has something in hand that only their own word may cut.
    fn is_theirs(&self) -> bool {
        self.is_typing || self.is_meeting_near == Some(true)
    }
}

/// What an update that is wanted waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InTheWay {
    Call,
    Recordings,
    Text,
    Meeting,
}

/// The next thing to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Look,
    Fetch(Release),
    PutInPlace(Release),
}

/// What did not work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    Looking,
    Fetching,
    Placing,
}

/// How it is, for whoever looks at it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum How {
    /// Nobody has looked yet.
    Unknown,
    Looking,
    /// There is no newer one than this.
    Newest,
    Found,
    /// So much of it is here, in hundredths.
    Coming {
        share: u32,
    },
    Ready,
    /// It is wanted now, and something is in its way.
    Waiting {
        r#for: InTheWay,
    },
    Placing,
    Failed {
        at: Part,
        why: Fault,
    },
}

/// When something is tried again.
#[derive(Debug, Clone, Default)]
struct Tries {
    next: EpochMs,
    failed: u32,
}

impl Tries {
    /// A time that is further away than any wait was set before the clock was put back.
    fn are_due(&self, now: EpochMs) -> bool {
        now >= self.next || self.next - now > LOOK_EVERY_MS
    }

    fn went_well(&mut self, now: EpochMs) {
        *self = Self { next: now + LOOK_EVERY_MS, failed: 0 };
    }

    fn went_wrong(&mut self, now: EpochMs) {
        self.next = now + (AGAIN_AFTER_MS << self.failed.min(10)).min(LOOK_EVERY_MS);
        self.failed += 1;
    }
}

/// The window that says it when the app opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Opening {
    /// The app is open since then, and it is not known yet whether there is anything to say.
    Looking(EpochMs),
    /// Nobody said no yet. The time counts from when it is seen with nothing in the way: another window may be in
    /// front of it.
    Stands {
        seen: Option<EpochMs>,
    },
    Over,
}

/// From the opening of the app until it closes for a newer one.
#[derive(Debug, Clone)]
pub struct UpdatePlan {
    mine: Version,
    /// The one that was put in place once and did not start.
    fell_back: Option<Version>,
    /// Whether the user leaves it to the app.
    by_itself: bool,
    /// It cannot put anything in place, and says what there is.
    only_tells: bool,
    opening: Opening,
    newer: Option<Release>,
    /// It is fetched, looked at and signed.
    is_here: bool,
    /// The user wants it now.
    is_asked_for: bool,
    looks: Tries,
    looked: bool,
    look_now: bool,
    not_looked: Option<Fault>,
    fetches: Tries,
    trouble: Option<(Part, Fault)>,
    doing: Option<Part>,
    share: u32,
}

impl UpdatePlan {
    /// `opened` is when the app opened with its window. Without one, nobody is there to be told.
    pub fn new(mine: Version, fell_back: Option<Version>, by_itself: bool, opened: Option<EpochMs>) -> Self {
        Self {
            mine,
            fell_back,
            by_itself,
            only_tells: false,
            opening: opened.map_or(Opening::Over, Opening::Looking),
            newer: None,
            is_here: false,
            is_asked_for: false,
            looks: Tries::default(),
            looked: false,
            look_now: false,
            not_looked: None,
            fetches: Tries::default(),
            trouble: None,
            doing: None,
            share: 0,
        }
    }

    pub fn that_only_tells(self) -> Self {
        Self { only_tells: true, ..self }
    }

    pub fn mine(&self) -> Version {
        self.mine
    }

    pub fn newer(&self) -> Option<Version> {
        self.newer.as_ref().map(|newer| newer.version)
    }

    pub fn is_asked_for(&self) -> bool {
        self.is_asked_for
    }

    /// Whether the window of this opening says something, and nobody put it off.
    pub fn has_a_window(&self) -> bool {
        matches!(self.opening, Opening::Stands { .. })
    }

    /// The screens show that window, or something else is in front of it.
    pub fn window_is_seen(&mut self, is_seen: bool, now: EpochMs) {
        if let Opening::Stands { seen } = &mut self.opening {
            *seen = is_seen.then(|| seen.unwrap_or(now));
        }
    }

    /// The app's window was closed while the app went on, and is back. To its user that is to open it.
    pub fn opens_again(&mut self, moment: &Moment) {
        if self.has_a_window() {
            return;
        }
        self.opening = Opening::Looking(moment.now);
        let is_known = self.looked && self.not_looked.is_none() && !self.looks.are_due(moment.now);
        if is_known || self.newer.is_some() {
            self.tell_whoever_opened(moment);
        } else if self.doing.is_none() {
            self.look_now = true;
        }
    }

    /// Whether this version is taken without anybody asking. One that did not start would not start the next time either,
    /// and what could not be put in place would be refused again.
    pub fn is_taken_by_itself(&self) -> bool {
        let is_stuck = matches!(self.trouble, Some((Part::Placing, _)));
        self.by_itself
            && !self.only_tells
            && !is_stuck
            && self.newer().is_some_and(|newer| self.fell_back != Some(newer))
    }

    /// Whether to go on with what is being fetched.
    pub fn is_wanted(&self) -> bool {
        self.is_asked_for || self.is_taken_by_itself()
    }

    pub fn leave_it_to_the_app(&mut self, by_itself: bool) {
        self.by_itself = by_itself;
    }

    /// The user wants to know whether there is a newer one.
    pub fn look_now(&mut self) {
        self.look_now = true;
    }

    /// The user wants it.
    pub fn update_now(&mut self) {
        if self.newer.is_none() || self.only_tells {
            return;
        }
        self.is_asked_for = true;
        self.trouble = None;
        self.fetches = Tries::default();
    }

    /// The user does not want it now. It comes when nobody is at the computer, or when the app opens the next time.
    pub fn not_now(&mut self) {
        self.is_asked_for = false;
        self.opening = Opening::Over;
    }

    /// What to do now. Whoever asks does it, and says what came of it before asking again.
    pub fn next(&mut self, moment: &Moment) -> Option<Step> {
        if !moment.is_quiet() || moment.is_theirs() {
            self.gives_time_again(moment.now);
        }
        if self.doing.is_some() {
            return None;
        }
        if self.look_now || (self.looks.are_due(moment.now) && !moment.in_a_call) {
            self.look_now = false;
            self.doing = Some(Part::Looking);
            return Some(Step::Look);
        }
        let newer = self.newer.clone()?;
        if self.is_here {
            return self.can_be_put_in_place(moment).then(|| {
                self.doing = Some(Part::Placing);
                Step::PutInPlace(newer)
            });
        }
        let is_time = self.fetches.are_due(moment.now) && !moment.in_a_call;
        (is_time && self.is_wanted()).then(|| {
            (self.doing, self.share) = (Some(Part::Fetching), 0);
            Step::Fetch(newer)
        })
    }

    /// Whoever saw something else in its way did not see it coming.
    fn gives_time_again(&mut self, now: EpochMs) {
        if let Opening::Stands { seen: Some(since) } = &mut self.opening {
            *since = now;
        }
    }

    fn can_be_put_in_place(&self, moment: &Moment) -> bool {
        let is_nobody_there = moment.untouched.is_some_and(|ms| ms >= UNTOUCHED_MS);
        let nobody_said_no = match self.opening {
            Opening::Stands { seen: Some(since) } => moment.now - since >= TIME_TO_SAY_NO_MS,
            _ => false,
        };
        // Somebody may have opened the app for a meeting that nobody here has read of yet.
        let is_in_nobodys_way = !moment.is_theirs() && moment.is_meeting_near.is_some();
        let by_itself = self.is_taken_by_itself() && is_in_nobodys_way && (nobody_said_no || is_nobody_there);
        moment.is_quiet() && (self.is_asked_for || by_itself)
    }

    /// Whether somebody asked for it, or was told that it comes, and did not say no.
    fn is_wanted_now(&self) -> bool {
        self.is_asked_for || (self.has_a_window() && self.is_taken_by_itself())
    }

    /// Whether it is put in place at the first moment that nothing is in its way, which is worth looking for often.
    pub fn is_about_to_be_placed(&self) -> bool {
        self.is_here && self.doing.is_none() && self.is_wanted_now()
    }

    /// What came of looking: the newest version there is, or `None` where there is none yet.
    pub fn looked(&mut self, found: Result<Option<Release>, Fault>, moment: &Moment) {
        self.doing = None;
        match found {
            Ok(newest) => {
                self.looks.went_well(moment.now);
                (self.looked, self.not_looked) = (true, None);
                self.found(newest.filter(|newest| newest.version > self.mine));
            }
            Err(why) => {
                self.looks.went_wrong(moment.now);
                self.not_looked = Some(why);
                return;
            }
        }
        self.tell_whoever_opened(moment);
    }

    fn tell_whoever_opened(&mut self, moment: &Moment) {
        let Opening::Looking(since) = self.opening else { return };
        let is_news = self.newer.is_some() && self.newer() != self.fell_back && !self.only_tells;
        // Whoever is in a call by now is not told in the middle of it, nor when they come out of it.
        let is_time = moment.now - since < OPENS_MS && !moment.in_a_call;
        self.opening = if is_news && is_time { Opening::Stands { seen: None } } else { Opening::Over };
    }

    fn found(&mut self, newer: Option<Release>) {
        if self.newer == newer {
            return;
        }
        // Whoever wanted the one before wants the newest.
        self.is_asked_for &= newer.is_some();
        (self.newer, self.is_here, self.trouble) = (newer, false, None);
        self.fetches = Tries::default();
    }

    pub fn coming(&mut self, share: u32) {
        self.share = share;
    }

    /// It is here, signed and ready.
    pub fn fetched(&mut self) {
        (self.doing, self.is_here, self.trouble) = (None, true, None);
    }

    /// It was stopped, for a call or because nobody wants it any more.
    pub fn stopped(&mut self) {
        self.doing = None;
    }

    pub fn not_fetched(&mut self, why: Fault, now: EpochMs) {
        self.fetches.went_wrong(now);
        self.gives_up(Part::Fetching, why);
    }

    pub fn not_placed(&mut self, why: Fault) {
        // What was here may be gone, or be half of it.
        self.is_here = false;
        self.gives_up(Part::Placing, why);
    }

    fn gives_up(&mut self, at: Part, why: Fault) {
        (self.doing, self.is_asked_for) = (None, false);
        self.trouble = Some((at, why));
    }

    pub fn how(&self, moment: &Moment) -> How {
        if self.newer.is_none() {
            return match &self.not_looked {
                _ if self.doing == Some(Part::Looking) => How::Looking,
                Some(why) => How::Failed { at: Part::Looking, why: why.clone() },
                None if self.looked => How::Newest,
                None => How::Unknown,
            };
        }
        let in_the_way = self.what_is_in_the_way(moment).filter(|_| self.is_wanted_now());
        match (&self.trouble, self.doing) {
            (_, Some(Part::Placing)) => How::Placing,
            (_, Some(Part::Fetching)) if !moment.in_a_call => How::Coming { share: self.share },
            (Some((at, why)), _) => How::Failed { at: *at, why: why.clone() },
            (None, _) => match in_the_way {
                Some(what) => How::Waiting { r#for: what },
                None if self.is_here => How::Ready,
                None => How::Found,
            },
        }
    }

    fn what_is_in_the_way(&self, moment: &Moment) -> Option<InTheWay> {
        // Only to put it in place is there more to wait for than a call.
        let placing = [
            (moment.at_work, InTheWay::Recordings),
            (moment.is_typing && !self.is_asked_for, InTheWay::Text),
            (moment.is_meeting_near == Some(true) && !self.is_asked_for, InTheWay::Meeting),
        ];
        let placing = placing.into_iter().filter(|_| self.is_here);
        std::iter::once((moment.in_a_call, InTheWay::Call)).chain(placing).find_map(|(is, what)| is.then_some(what))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR_MS: i64 = 60 * MINUTE_MS;
    const T0: EpochMs = 1_798_036_200_000;

    fn version(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    fn release(text: &str) -> Release {
        Release { version: version(text), file: format!("Kikimimi-{text}.zip"), bytes: 5, sha256: "a".repeat(64) }
    }

    /// Nothing goes on, and somebody is at the computer.
    fn at(now: EpochMs) -> Moment {
        Moment {
            now,
            in_a_call: false,
            at_work: false,
            is_typing: false,
            is_meeting_near: Some(false),
            untouched: Some(0),
        }
    }

    fn in_a_call(now: EpochMs) -> Moment {
        Moment { in_a_call: true, ..at(now) }
    }

    fn left_alone(now: EpochMs) -> Moment {
        Moment { untouched: Some(120_000), ..at(now) }
    }

    fn opened(by_itself: bool) -> UpdatePlan {
        UpdatePlan::new(version("0.2.0"), None, by_itself, Some(T0))
    }

    /// One that has just opened and found a newer version.
    fn with_a_newer_one(by_itself: bool) -> UpdatePlan {
        let mut plan = opened(by_itself);
        assert_eq!(plan.next(&at(T0)), Some(Step::Look));
        plan.looked(Ok(Some(release("0.3.0"))), &at(T0));
        plan.window_is_seen(true, T0);
        plan
    }

    /// The same once it is fetched.
    fn ready(by_itself: bool) -> UpdatePlan {
        let mut plan = with_a_newer_one(by_itself);
        if !by_itself {
            plan.update_now();
        }
        assert_eq!(plan.next(&at(T0)), Some(Step::Fetch(release("0.3.0"))));
        plan.fetched();
        plan
    }

    fn placing() -> Option<Step> {
        Some(Step::PutInPlace(release("0.3.0")))
    }

    #[test]
    fn a_version_is_three_numbers_and_nothing_else() {
        assert!(version("0.10.0") > version("0.9.9") && version("1.0.0") > version("0.99.99"));
        assert_eq!(version("12.0.3").to_string(), "12.0.3");
        for text in ["", "1", "1.0", "1.0.0.0", "1.0.0-beta", "v1.0.0", "1..0", "+1.0.0", " 1.0.0", "1.0.99999999999"] {
            assert_eq!(Version::parse(text), None, "{text}");
        }
    }

    #[test]
    fn what_cannot_be_an_app_is_no_release() {
        let read = |file: &str, bytes: u64, sha256: &str| {
            let told = serde_json::json!({ "version": "0.3.0", "file": file, "bytes": bytes, "sha256": sha256 });
            serde_json::from_value::<Release>(told).ok()
        };
        let (file, sum) = ("Kikimimi-0.3.0.zip", "a".repeat(64));
        assert_eq!(read(file, 5, &"A".repeat(64)), Some(release("0.3.0")), "in small letters, as it is reckoned here");
        assert!(read(file, LARGEST, &sum).is_some());
        for bytes in [0, LARGEST + 1] {
            assert_eq!(read(file, bytes, &sum), None, "{bytes} bytes");
        }
        for name in
            ["", ".zip", "../a.zip", "a/b.zip", "/a.zip", "a\\b.zip", "a.tar", "a b.zip", &("a".repeat(97) + ".zip")]
        {
            assert_eq!(read(name, 5, &sum), None, "{name}");
        }
        for wrong in ["", "abc", &"g".repeat(64), &"a".repeat(65)] {
            assert_eq!(read(file, 5, wrong), None, "{wrong}");
        }
    }

    #[test]
    fn it_looks_when_the_app_opens_and_every_six_hours() {
        let mut plan = opened(true);
        assert_eq!(plan.how(&at(T0)), How::Unknown);
        assert_eq!(plan.next(&at(T0)), Some(Step::Look));
        assert_eq!((plan.next(&at(T0)), plan.how(&at(T0))), (None, How::Looking), "one thing at a time");
        plan.looked(Ok(Some(release("0.2.0"))), &at(T0));
        assert_eq!((plan.how(&at(T0)), plan.newer()), (How::Newest, None));
        assert_eq!(plan.next(&at(T0 + 6 * HOUR_MS - 1)), None);
        assert_eq!(plan.next(&at(T0 + 6 * HOUR_MS)), Some(Step::Look));
        plan.looked(Ok(Some(release("0.1.9"))), &at(T0));
        assert_eq!(plan.newer(), None, "an older one is no news");
        plan.look_now();
        assert_eq!(plan.next(&at(T0)), Some(Step::Look), "or as soon as somebody asks");
        plan.looked(Ok(None), &at(T0));
        assert_eq!(plan.how(&at(T0)), How::Newest, "nothing was released yet");
        for (found, how) in
            [(Err(Fault::Busy), How::Failed { at: Part::Looking, why: Fault::Busy }), (Ok(None), How::Newest)]
        {
            plan.look_now();
            plan.next(&at(T0));
            plan.looked(found, &at(T0));
            assert_eq!(plan.how(&at(T0)), how);
        }
    }

    #[test]
    fn what_did_not_work_is_tried_again_sooner_and_then_less_and_less_often() {
        let mut plan = opened(true);
        let mut now = T0;
        let waits: Vec<i64> = (0..9)
            .map(|_| {
                assert_eq!(plan.next(&at(now)), Some(Step::Look));
                plan.looked(Err(Fault::Offline), &at(now));
                let failed = How::Failed { at: Part::Looking, why: Fault::Offline };
                assert_eq!(plan.how(&at(now)), failed);
                let from = now;
                while plan.clone().next(&at(now)).is_none() {
                    now += MINUTE_MS;
                }
                (now - from) / MINUTE_MS
            })
            .collect();
        assert_eq!(waits, [5, 10, 20, 40, 80, 160, 320, 360, 360]);
        plan.next(&at(now));
        plan.looked(Ok(None), &at(now));
        plan.look_now();
        plan.next(&at(now));
        plan.looked(Err(Fault::Busy), &at(now));
        assert_eq!(plan.next(&at(now + 5 * MINUTE_MS)), Some(Step::Look), "from the start again");
    }

    #[test]
    fn a_clock_that_is_put_back_does_not_keep_it_from_looking() {
        let mut plan = opened(true);
        plan.next(&at(T0));
        plan.looked(Ok(None), &at(T0));
        assert_eq!(plan.next(&at(T0 - HOUR_MS)), Some(Step::Look));
    }

    #[test]
    fn a_newer_one_is_fetched_when_the_app_may_or_the_user_asks() {
        let mut plan = with_a_newer_one(true);
        assert_eq!(plan.next(&at(T0)), Some(Step::Fetch(release("0.3.0"))));
        assert_eq!(plan.how(&at(T0)), How::Coming { share: 0 });
        plan.coming(40);
        assert_eq!(plan.how(&at(T0)), How::Coming { share: 40 });
        plan.fetched();
        assert_eq!(plan.how(&at(T0)), How::Ready);

        let mut asked = with_a_newer_one(false);
        assert_eq!((asked.next(&at(T0)), asked.how(&at(T0))), (None, How::Found));
        assert!(asked.has_a_window() && !asked.is_wanted(), "the window asks");
        asked.update_now();
        assert_eq!(asked.next(&at(T0)), Some(Step::Fetch(release("0.3.0"))));
        assert!(asked.is_wanted());
        asked.not_now();
        assert!(!asked.is_wanted() && !asked.has_a_window());
        asked.stopped();
        assert_eq!((asked.next(&at(T0)), asked.how(&at(T0))), (None, How::Found));
        asked.leave_it_to_the_app(true);
        assert_eq!(asked.next(&at(T0)), Some(Step::Fetch(release("0.3.0"))));

        let mut nothing = opened(false);
        nothing.update_now();
        assert!(!nothing.is_asked_for(), "there is none to want");
    }

    #[test]
    fn a_call_has_the_network_to_itself() {
        let mut plan = opened(true);
        assert_eq!(plan.next(&in_a_call(T0)), None);
        plan.look_now();
        assert_eq!(plan.next(&in_a_call(T0)), Some(Step::Look), "one small file, for whoever asks");
        plan.looked(Ok(Some(release("0.3.0"))), &in_a_call(T0));
        assert!(!plan.has_a_window(), "nobody is told in the middle of a call");
        plan.update_now();
        assert_eq!(plan.next(&in_a_call(T0)), None);
        assert_eq!(plan.how(&in_a_call(T0)), How::Waiting { r#for: InTheWay::Call });
        assert_eq!(plan.next(&at(T0)), Some(Step::Fetch(release("0.3.0"))));
        assert_eq!(plan.how(&in_a_call(T0)), How::Waiting { r#for: InTheWay::Call }, "it is about to stop");
        plan.stopped();
        assert_eq!(plan.next(&at(T0)), Some(Step::Fetch(release("0.3.0"))), "and goes on after it");
    }

    #[test]
    fn a_fetch_that_went_wrong_is_tried_again_by_itself_or_at_once_when_the_user_wants_it() {
        let failed = How::Failed { at: Part::Fetching, why: Fault::DiskFull };
        let mut plan = with_a_newer_one(true);
        plan.next(&at(T0));
        plan.not_fetched(Fault::DiskFull, T0);
        assert_eq!((plan.how(&at(T0)), plan.next(&at(T0 + 5 * MINUTE_MS - 1))), (failed.clone(), None));
        assert!(plan.clone().next(&at(T0 + 5 * MINUTE_MS)).is_some());
        plan.update_now();
        assert_eq!(plan.how(&at(T0)), How::Found);
        assert!(plan.next(&at(T0)).is_some());

        let mut asked = with_a_newer_one(false);
        asked.update_now();
        asked.next(&at(T0));
        asked.not_fetched(Fault::DiskFull, T0);
        assert_eq!((asked.how(&at(T0)), asked.is_asked_for()), (failed, false));
        assert_eq!(asked.next(&at(T0 + HOUR_MS)), None, "they are told, and ask again");
    }

    #[test]
    fn whoever_opens_the_app_has_some_seconds_to_say_no() {
        let mut plan = ready(true);
        assert_eq!(plan.next(&at(T0 + TIME_TO_SAY_NO_MS - 1)), None);
        assert!(plan.is_about_to_be_placed());
        let mut refused = plan.clone();
        assert_eq!(plan.next(&at(T0 + TIME_TO_SAY_NO_MS)), placing());
        assert_eq!(plan.how(&at(T0)), How::Placing);
        assert!(!plan.is_about_to_be_placed());

        refused.not_now();
        assert!(!refused.is_about_to_be_placed());
        assert_eq!(refused.next(&at(T0 + HOUR_MS)), None);
        assert_eq!(refused.how(&at(T0)), How::Ready);
        let almost = Moment { untouched: Some(UNTOUCHED_MS - 1), ..at(T0) };
        let unknown = Moment { untouched: None, ..at(T0) };
        assert_eq!([refused.next(&almost), refused.next(&unknown)], [None, None]);
        assert_eq!(refused.next(&left_alone(T0)), placing(), "nobody is there");
    }

    #[test]
    fn nothing_that_goes_on_is_cut() {
        for wanted in [true, false] {
            let mut plan = ready(true);
            if wanted {
                plan.update_now();
            }
            let now = T0 + HOUR_MS;
            for (in_a_call, at_work) in [(true, false), (false, true), (true, true)] {
                let moment = Moment { in_a_call, at_work, ..left_alone(now) };
                assert_eq!(plan.next(&moment), None);
                let r#for = if in_a_call { InTheWay::Call } else { InTheWay::Recordings };
                assert_eq!(plan.how(&moment), How::Waiting { r#for });
            }
            if !wanted {
                assert_eq!(plan.next(&at(now + TIME_TO_SAY_NO_MS - 1)), None, "it is said once more that it comes");
            }
            assert_eq!(plan.next(&at(now + TIME_TO_SAY_NO_MS)), placing());
        }
    }

    #[test]
    fn what_the_user_has_in_hand_is_cut_only_by_their_own_word() {
        let typing = |now| Moment { is_typing: true, ..left_alone(now) };
        let before_a_meeting = |now| Moment { is_meeting_near: Some(true), ..left_alone(now) };
        let now = T0 + HOUR_MS;
        for (moment, r#for) in [(typing(now), InTheWay::Text), (before_a_meeting(now), InTheWay::Meeting)] {
            let mut plan = ready(true);
            assert_eq!(plan.next(&moment), None);
            assert_eq!(plan.how(&moment), How::Waiting { r#for });
            assert_eq!(plan.next(&at(now + TIME_TO_SAY_NO_MS - 1)), None, "it is said once more that it comes");
            plan.update_now();
            assert_eq!(plan.how(&moment), How::Ready, "whoever wants it now has it now");
            assert_eq!(plan.next(&moment), placing());
        }
        let nobody_has_read_the_day = Moment { is_meeting_near: None, ..left_alone(now) };
        let mut plan = ready(true);
        assert_eq!((plan.next(&nobody_has_read_the_day), plan.how(&nobody_has_read_the_day)), (None, How::Ready));
        assert_eq!(plan.next(&at(now)), placing(), "the window was seen all the while");
        let mut fetching = with_a_newer_one(true);
        assert!(fetching.next(&typing(T0)).is_some(), "to fetch it is in nobody's way");
        assert_eq!(fetching.how(&typing(T0)), How::Coming { share: 0 });
        fetching.stopped();
        assert_eq!(fetching.how(&typing(T0)), How::Found, "and it does not wait for them");
        plan = ready(true);
        plan.not_now();
        assert_eq!(plan.how(&in_a_call(now)), How::Ready, "nobody waits for what comes when nobody is there");
    }

    #[test]
    fn the_seconds_to_say_no_count_from_when_the_window_is_seen() {
        let mut plan = ready(true);
        plan.window_is_seen(false, T0 + 9_000);
        assert_eq!(plan.next(&at(T0 + HOUR_MS)), None, "another window is in front of it");
        plan.window_is_seen(true, T0 + HOUR_MS);
        plan.window_is_seen(true, T0 + HOUR_MS + 5_000);
        assert_eq!(plan.next(&at(T0 + HOUR_MS + TIME_TO_SAY_NO_MS - 1)), None);
        assert_eq!(plan.next(&at(T0 + HOUR_MS + TIME_TO_SAY_NO_MS)), placing());
        let mut refused = ready(true);
        refused.not_now();
        refused.window_is_seen(true, T0);
        assert!(!refused.has_a_window());
    }

    #[test]
    fn the_window_comes_each_time_the_app_does() {
        let day = T0 + 24 * HOUR_MS;
        let mut plan = with_a_newer_one(false);
        plan.not_now();
        plan.opens_again(&in_a_call(day));
        assert!(!plan.has_a_window(), "not in the middle of a call");
        plan.opens_again(&at(day));
        assert!(plan.has_a_window());
        plan.window_is_seen(true, day);
        plan.leave_it_to_the_app(true);
        plan.fetched();
        plan.look_now();
        plan.next(&at(day));
        plan.looked(Ok(Some(release("0.3.0"))), &at(day));
        plan.opens_again(&at(day + 9_000));
        assert_eq!(plan.next(&at(day + TIME_TO_SAY_NO_MS)), placing(), "it is still the same window");

        let mut newest = opened(true);
        newest.next(&at(T0));
        newest.looked(Ok(None), &at(T0));
        newest.opens_again(&at(T0 + HOUR_MS));
        assert_eq!(newest.next(&at(T0 + HOUR_MS)), None, "it was looked at an hour ago");
        newest.opens_again(&at(day));
        assert_eq!(newest.next(&at(day)), Some(Step::Look));
        newest.opens_again(&at(day));
        newest.looked(Ok(Some(release("0.3.0"))), &at(day));
        assert!(newest.has_a_window());
        assert_eq!(newest.next(&at(day)), Some(Step::Fetch(release("0.3.0"))), "it was looked for once");
    }

    #[test]
    fn an_app_that_opens_before_the_network_is_there_says_it_a_little_later() {
        let not_yet = || {
            let mut plan = opened(true);
            plan.next(&at(T0));
            plan.looked(Err(Fault::Offline), &at(T0));
            plan
        };
        let finds_it = |mut plan: UpdatePlan, now: EpochMs| {
            assert_eq!(plan.next(&at(now)), Some(Step::Look));
            plan.looked(Ok(Some(release("0.3.0"))), &at(now));
            plan.has_a_window()
        };
        assert!(finds_it(not_yet(), T0 + 5 * MINUTE_MS));
        assert!(!finds_it(not_yet(), T0 + 10 * MINUTE_MS), "whoever opened it is long at something else");
        let mut again = not_yet();
        again.opens_again(&at(T0 + MINUTE_MS));
        assert!(finds_it(again, T0 + MINUTE_MS), "whoever opens it again does not wait for the next time");
        let mut lost = opened(true);
        for found in [Ok(None), Err(Fault::Offline)] {
            lost.look_now();
            lost.next(&at(T0));
            lost.looked(found, &at(T0));
        }
        lost.opens_again(&at(T0 + MINUTE_MS));
        assert!(finds_it(lost, T0 + MINUTE_MS), "nor when it was the last look that failed");
    }

    #[test]
    fn an_app_that_cannot_be_replaced_says_what_there_is_and_no_more() {
        let mut plan = opened(true).that_only_tells();
        assert_eq!(plan.next(&at(T0)), Some(Step::Look));
        plan.looked(Ok(Some(release("0.3.0"))), &at(T0));
        assert!(!plan.has_a_window(), "it would ask for what nobody there can say yes to");
        plan.update_now();
        assert!(!plan.is_asked_for() && !plan.is_taken_by_itself());
        assert_eq!((plan.next(&left_alone(T0 + HOUR_MS)), plan.how(&at(T0))), (None, How::Found));
        assert_eq!(plan.next(&at(T0 + 6 * HOUR_MS)), Some(Step::Look));
    }

    #[test]
    fn with_the_switch_off_it_waits_for_a_yes() {
        let mut plan = ready(false);
        plan.not_now();
        assert_eq!(plan.next(&left_alone(T0 + HOUR_MS)), None);
        plan.update_now();
        assert_eq!(plan.next(&at(T0 + HOUR_MS)), placing());
    }

    #[test]
    fn one_that_is_found_later_or_out_of_sight_waits_until_nobody_is_there() {
        let mut later = opened(true);
        later.next(&at(T0));
        later.looked(Ok(None), &at(T0));
        let mut unseen = UpdatePlan::new(version("0.2.0"), None, true, None);
        for plan in [&mut later, &mut unseen] {
            plan.look_now();
            assert_eq!(plan.next(&at(T0)), Some(Step::Look));
            plan.looked(Ok(Some(release("0.3.0"))), &at(T0));
            assert!(!plan.has_a_window());
            plan.next(&at(T0));
            plan.fetched();
            assert_eq!(plan.next(&at(T0 + HOUR_MS)), None);
            assert_eq!(plan.next(&Moment { untouched: Some(119_999), ..at(T0 + HOUR_MS) }), None);
            assert_eq!(plan.next(&left_alone(T0 + HOUR_MS)), placing());
        }
    }

    #[test]
    fn one_that_did_not_start_is_taken_again_only_when_the_user_asks() {
        let mut plan = UpdatePlan::new(version("0.2.0"), Some(version("0.3.0")), true, Some(T0));
        plan.next(&at(T0));
        plan.looked(Ok(Some(release("0.3.0"))), &at(T0));
        assert!(!plan.has_a_window() && !plan.is_taken_by_itself());
        assert_eq!(plan.next(&left_alone(T0)), None);
        assert_eq!(plan.how(&at(T0)), How::Found);
        let mut asked = plan.clone();
        asked.update_now();
        assert_eq!(asked.next(&at(T0)), Some(Step::Fetch(release("0.3.0"))));
        plan.look_now();
        plan.next(&at(T0));
        plan.looked(Ok(Some(release("0.3.1"))), &at(T0));
        assert_eq!(plan.next(&at(T0)), Some(Step::Fetch(release("0.3.1"))), "the next one is another");
    }

    #[test]
    fn what_could_not_be_put_in_place_is_tried_again_only_when_the_user_asks() {
        let mut plan = ready(true);
        plan.next(&left_alone(T0));
        plan.not_placed(Fault::NotAllowed);
        assert_eq!(plan.how(&at(T0)), How::Failed { at: Part::Placing, why: Fault::NotAllowed });
        assert_eq!(plan.next(&left_alone(T0 + HOUR_MS)), None);
        plan.update_now();
        assert_eq!(plan.next(&at(T0)), Some(Step::Fetch(release("0.3.0"))), "it is made ready once more");
        plan.fetched();
        assert_eq!(plan.next(&at(T0)), placing());
    }

    #[test]
    fn looking_again_gives_nobody_more_time_to_say_no() {
        let mut plan = ready(true);
        plan.look_now();
        plan.next(&at(T0 + 9_000));
        plan.looked(Ok(Some(release("0.3.0"))), &at(T0 + 9_000));
        assert_eq!(plan.next(&at(T0 + 10_000)), placing());
    }

    #[test]
    fn looking_again_keeps_what_is_here_of_the_same_one() {
        let mut plan = ready(true);
        plan.not_now();
        let mut look = |now: EpochMs, found: Result<Option<Release>, Fault>| {
            plan.look_now();
            assert_eq!(plan.next(&at(now)), Some(Step::Look));
            assert_ne!(plan.how(&at(now)), How::Looking, "there is more to say than that");
            plan.looked(found, &at(now));
            plan.how(&at(now))
        };
        assert_eq!(look(T0, Ok(Some(release("0.3.0")))), How::Ready);
        assert_eq!(look(T0, Err(Fault::Offline)), How::Ready);
        assert_eq!(look(T0, Ok(Some(release("0.4.0")))), How::Found);
        plan.update_now();
        plan.looked(Ok(Some(release("0.4.1"))), &at(T0));
        assert!(plan.is_asked_for(), "whoever wanted that one wants the newest");
        assert_eq!(plan.next(&at(T0)), Some(Step::Fetch(release("0.4.1"))));
        plan.stopped();
        plan.looked(Ok(None), &at(T0));
        assert!(!plan.is_asked_for() && plan.newer().is_none(), "it was taken back");
    }
}
