//! Who is in a huddle and who speaks, read in Slack's windows. Slack's app is a web page, and what the system says of
//! its windows has the names that the page itself gives to its parts. Those are the same in every language. What people
//! read there is not, so nothing is found by its words but a name in its label.

use std::collections::{HashSet, VecDeque};
use std::hash::Hash;
use std::time::Duration;

use super::outline::{Outline, Spot};
use crate::domain::huddle::{Tile, Window};

/// The class of somebody's place in the huddle.
const TILE: &str = "p-huddle_peer_tile";
/// The id of each begins with this. Behind it stands a connection and then the person, and in the user's own `self` and
/// then the person.
const TILE_ID: &str = "huddle-grid-gridcell-";
const OWN: &str = "self";
/// The class of what shows a name in a tile. The user's own has none.
const NAME: &str = "p-huddle_peer_tile__name_overlay";
/// The class of what lies on a tile while its person speaks.
const SPEAKS: &str = "p-huddle_peer_tile__overlay--active_speaker";
/// What stands in the class of the video that somebody's screen is in. Its tile is nobody's.
const SCREEN: &str = "screenshare";
/// What the classes of everything that belongs to a huddle begin with.
const HUDDLES: &str = "p-huddle";
/// Slack's large window has more parts than this around the huddle: every channel and every message is some. A window of the
/// huddle's own has a few buttons.
const FEW: usize = 150;

/// How long the tiles that were found are enough. Somebody else can have come since.
const SWEEP_AGAIN: Duration = Duration::from_secs(3);
/// A sweep that takes longer tells of more than one moment.
const TOO_LONG: Duration = Duration::from_millis(600);
/// For all windows.
const SWEEP: Limits = Limits { questions: 4_000, time: Duration::from_millis(400) };
/// For the tiles that were found.
const GLANCE: Limits = Limits { questions: 512, time: Duration::from_millis(120) };
/// How many parts may stand in each other, in a window and in a tile.
const WINDOW_DEPTH: usize = 80;
const TILE_DEPTH: usize = 16;

/// A part of a window. Two of them are equal when they are the same part.
pub trait Element: Clone + Eq + Hash {
    /// `None` when it is not there any more.
    fn read(&self) -> Result<Option<Node<Self>>, Unanswered>;
    /// What a text says. This is asked for apart from the rest, so that a name is all that is read of what people
    /// write.
    fn words(&self) -> Result<String, Unanswered>;
}

/// Slack did not say, or there was no time left to ask it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unanswered;

/// What the system says of a part. What it does not say is empty.
#[derive(Debug, Clone)]
pub struct Node<E> {
    pub role: String,
    pub title: String,
    pub description: String,
    /// Its id and its classes in the page.
    pub id: String,
    pub classes: Vec<String>,
    pub children: Vec<E>,
}

impl<E> Node<E> {
    fn has(&self, class: &str) -> bool {
        self.classes.iter().any(|own| own == class)
    }

    fn is_tile(&self) -> bool {
        self.role == "AXCell" && (self.has(TILE) || self.id.starts_with(TILE_ID))
    }

    fn is_of_a_huddle(&self) -> bool {
        self.classes.iter().any(|class| class.starts_with(HUDDLES))
    }
}

/// Where in Slack's windows the huddle stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stage<E> {
    pub window: E,
    /// The part of the window that is the huddle's, when there is much else in it.
    pub part: Option<E>,
}

/// How much is asked of Slack in one look. It answers on the thread that draws its windows, and they stand still for
/// it.
struct Limits {
    questions: usize,
    time: Duration,
}

/// The questions that are left in a look.
struct Questions<'a> {
    clock: &'a dyn Fn() -> Duration,
    until: Duration,
    left: usize,
}

impl<'a> Questions<'a> {
    fn within(limits: Limits, clock: &'a dyn Fn() -> Duration) -> Self {
        Self { clock, until: clock() + limits.time, left: limits.questions }
    }

    fn ask<T>(&mut self, question: impl FnOnce() -> Result<T, Unanswered>) -> Result<T, Unanswered> {
        if self.left == 0 || (self.clock)() >= self.until {
            return Err(Unanswered);
        }
        self.left -= 1;
        question()
    }
}

/// All of Slack's windows.
pub struct Listed<E> {
    pub windows: Vec<E>,
    /// Slack has had the time to put into them everything that it shows.
    pub is_settled: bool,
}

/// Follows Slack's windows from one look to the next.
pub struct Eyes<E> {
    known: Option<Known<E>>,
    /// The window that the huddle was in last. The list can lack it while it is on another desktop.
    place: Option<E>,
    swept: Option<Duration>,
    /// One of the tiles is not there any more, so there may be others too.
    is_one_gone: bool,
    unknown: Vec<String>,
}

/// The last window that could be believed, which part of Slack it is, and which of its parts are tiles.
struct Known<E> {
    window: Window,
    /// `None` when there is nobody in any of them.
    stage: Option<Stage<E>>,
    tiles: Vec<E>,
}

/// What a sweep of all windows comes to.
enum Verdict<E> {
    Believed(Known<E>),
    /// Two windows show who is there. One of them may be of an earlier moment, and nobody knows which.
    Twice,
    Unsure,
}

impl<E: Element> Eyes<E> {
    pub fn new() -> Self {
        Self { known: None, place: None, swept: None, is_one_gone: false, unknown: Vec::new() }
    }

    /// `list` is only asked when all of them have to be read, and gives `None` when Slack does not say.
    pub fn look(&mut self, clock: &dyn Fn() -> Duration, list: impl FnOnce() -> Option<Listed<E>>) -> Option<Window> {
        let now = clock();
        let is_fresh = self.swept.is_some_and(|swept| now - swept < SWEEP_AGAIN);
        if is_fresh && !self.is_one_gone {
            return self.glance(clock);
        }
        self.swept = Some(now);
        let was_one_gone = std::mem::take(&mut self.is_one_gone);
        let mut questions = Questions::within(SWEEP, clock);
        let read = list().map(|listed| {
            let windows = listed.windows.into_iter().chain(self.place.clone());
            (read(windows, &mut questions), listed.is_settled)
        });
        self.unknown = read.as_ref().filter(|read| read.1).map(|(panes, _)| unknown(panes)).unwrap_or_default();
        let judged = read.map(|(panes, is_settled)| judge(panes, is_settled));
        let verdict = judged.filter(|_| clock() - now <= TOO_LONG).unwrap_or(Verdict::Unsure);
        match verdict {
            Verdict::Believed(known) => {
                self.place = known.stage.as_ref().map(|stage| stage.window.clone()).or(self.place.take());
                self.known = Some(known);
            }
            Verdict::Twice => (self.known, self.place) = (None, None),
            Verdict::Unsure => {
                // The tiles that were found before can still be read, unless one of them is gone.
                self.known.take_if(|known| known.tiles.is_empty() || was_one_gone);
                return None;
            }
        }
        self.known.as_ref().map(|known| known.window.clone())
    }

    /// Where the last window stands that could be believed. `None` when there is nobody in it.
    pub fn stage(&self) -> Result<Option<&Stage<E>>, Unanswered> {
        self.known.as_ref().map(|known| known.stage.as_ref()).ok_or(Unanswered)
    }

    /// How the windows are built, when they were read and nobody was found in them. This is told once.
    pub fn unknown(&mut self) -> Vec<String> {
        std::mem::take(&mut self.unknown)
    }

    /// Reads only the tiles again.
    fn glance(&mut self, clock: &dyn Fn() -> Duration) -> Option<Window> {
        let known = self.known.as_ref()?;
        let mut questions = Questions::within(GLANCE, clock);
        let mut seats = Vec::new();
        for tile in &known.tiles {
            let Some(node) = questions.ask(|| tile.read()).ok()?.filter(Node::is_tile) else {
                self.is_one_gone = true;
                return None;
            };
            seats.push(Seat::read(tile, &node, &mut questions).ok()?);
        }
        Some(Window { title: known.window.title.clone(), tiles: tiles(seats) })
    }
}

/// One window, as far as it was read.
struct Pane<E> {
    itself: E,
    title: String,
    tiles: Vec<E>,
    seats: Vec<Seat>,
    /// The outermost part of the huddle's around the first tile.
    huddle: Option<E>,
    /// How many parts are in none of the huddle's.
    others: usize,
    /// Whether there is something in its page. `None` as long as it has no page.
    page: Option<bool>,
    is_whole: bool,
    ahead: VecDeque<Ahead<E>>,
    outline: Outline,
}

/// What is still to be read.
struct Ahead<E> {
    part: E,
    depth: usize,
    inside: Spot,
    /// The outermost part of the huddle's that it is in, or else the part it is in.
    around: Option<Around<E>>,
}

#[derive(Clone)]
struct Around<E> {
    part: E,
    is_huddle: bool,
}

/// Reads one part of each window in turn. A huddle's own window is small, and is read to its end even when Slack's
/// large one is not.
fn read<E: Element>(windows: impl Iterator<Item = E>, questions: &mut Questions) -> Vec<Pane<E>> {
    let mut met = HashSet::new();
    let windows = windows.filter(|window| met.insert(window.clone()));
    let mut panes: Vec<Pane<E>> = windows.map(Pane::new).collect();
    while panes.iter().any(|pane| !pane.ahead.is_empty()) {
        for pane in &mut panes {
            pane.read_on(&mut met, questions);
        }
    }
    panes
}

impl<E: Element> Pane<E> {
    fn new(itself: E) -> Self {
        let first = Ahead { part: itself.clone(), depth: 0, inside: Spot::default(), around: None };
        Self {
            itself,
            title: String::new(),
            tiles: Vec::new(),
            seats: Vec::new(),
            huddle: None,
            others: 0,
            page: None,
            is_whole: true,
            ahead: VecDeque::from([first]),
            outline: Outline::default(),
        }
    }

    fn read_on(&mut self, met: &mut HashSet<E>, questions: &mut Questions) {
        let Some(Ahead { part, depth, inside, around }) = self.ahead.pop_front() else { return };
        match questions.ask(|| part.read()) {
            Ok(Some(node)) if node.is_tile() => {
                match Seat::read(&part, &node, questions) {
                    Ok(seat) => self.seats.push(seat),
                    Err(Unanswered) => self.is_whole = false,
                }
                self.huddle = self.huddle.take().or(around.map(|around| around.part));
                self.tiles.push(part);
            }
            Ok(Some(node)) => {
                let inside = self.outline.add(&node, inside);
                let known = around.filter(|around| around.is_huddle);
                let around = known.unwrap_or(Around { part, is_huddle: node.is_of_a_huddle() });
                self.others += usize::from(!around.is_huddle);
                let children = self.take(node, depth).into_iter().filter(|child| met.insert(child.clone()));
                let next = |part| Ahead { part, depth: depth + 1, inside, around: Some(around.clone()) };
                self.ahead.extend(children.map(next));
            }
            Ok(None) => {}
            Err(Unanswered) => self.is_whole = false,
        }
    }

    /// Gives what has to be read of it.
    fn take(&mut self, node: Node<E>, depth: usize) -> Vec<E> {
        if depth == 0 {
            // While the screen is locked the system can say that the whole app is one of its windows.
            if ["AXApplication", "AXMenuBar"].contains(&node.role.as_str()) {
                return Vec::new();
            }
            self.title = node.title;
        }
        if node.role == "AXWebArea" {
            self.page.get_or_insert(!node.children.is_empty());
        }
        if depth == WINDOW_DEPTH && !node.children.is_empty() {
            self.is_whole = false;
            return Vec::new();
        }
        node.children
    }
}

/// How the windows are built, unless there is somebody in one of them.
fn unknown<E>(panes: &[Pane<E>]) -> Vec<String> {
    let is_nobody_there = panes.iter().all(|pane| pane.tiles.is_empty());
    let texts = panes.iter().map(|pane| pane.outline.text(pane.is_whole));
    texts.filter(|text| is_nobody_there && !text.is_empty()).collect()
}

fn judge<E>(panes: Vec<Pane<E>>, is_settled: bool) -> Verdict<E> {
    let (mut huddles, others): (Vec<_>, Vec<_>) = panes.into_iter().partition(|pane| !pane.tiles.is_empty());
    let Some(huddle) = huddles.pop() else { return nobody(others, is_settled) };
    if !huddles.is_empty() {
        return Verdict::Twice;
    }
    if !huddle.is_whole {
        return Verdict::Unsure;
    }
    let window = Window { title: huddle.title, tiles: tiles(huddle.seats) };
    let stage = Stage { window: huddle.itself, part: huddle.huddle.filter(|_| huddle.others > FEW) };
    Verdict::Believed(Known { window, stage: Some(stage), tiles: huddle.tiles })
}

/// Windows without a tile. Right after an app was asked to say what is in them it says that there is nothing, and the
/// same goes for a page that is still to be shown.
fn nobody<E>(panes: Vec<Pane<E>>, is_settled: bool) -> Verdict<E> {
    let is_read = panes.iter().all(|pane| pane.is_whole && pane.page != Some(false));
    let has_page = panes.iter().any(|pane| pane.page.is_some());
    if !is_settled || !is_read || !has_page {
        return Verdict::Unsure;
    }
    let mut windows = panes.into_iter().map(|pane| Window { title: pane.title, tiles: Vec::new() });
    let window = windows.find(|window| !window.subject().is_empty()).unwrap_or_default();
    Verdict::Believed(Known { window, stage: None, tiles: Vec::new() })
}

/// A tile and whose it is. That is an id of Slack's, and it goes no further than this.
struct Seat {
    who: String,
    tile: Tile,
    is_screen: bool,
}

impl Seat {
    fn read<E: Element>(cell: &E, node: &Node<E>, questions: &mut Questions) -> Result<Self, Unanswered> {
        let mut signs = Signs::default();
        signs.read(cell, node, false, 0, questions)?;
        let (who, is_user) = whose(&node.id);
        let name = if signs.shown.is_empty() { signs.label } else { signs.shown };
        let tile = Tile { name, is_user, speaks: signs.speaks };
        Ok(Self { who: who.to_string(), tile, is_screen: signs.is_screen })
    }
}

fn whose(id: &str) -> (&str, bool) {
    let Some(place) = id.strip_prefix(TILE_ID) else { return (id, false) };
    let person = place.rsplit_once('_').map_or(id, |(_, person)| person);
    (person, place.starts_with(OWN))
}

/// What there is to see in a tile.
#[derive(Default)]
struct Signs {
    shown: String,
    label: String,
    speaks: bool,
    is_screen: bool,
}

impl Signs {
    fn read<E: Element>(
        &mut self,
        part: &E,
        node: &Node<E>,
        is_in_name: bool,
        depth: usize,
        questions: &mut Questions,
    ) -> Result<(), Unanswered> {
        let is_name = is_in_name || node.has(NAME);
        self.speaks |= node.has(SPEAKS);
        self.is_screen |= node.classes.iter().any(|class| class.contains(SCREEN));
        if is_name && node.role == "AXStaticText" && self.shown.is_empty() {
            self.shown = questions.ask(|| part.words())?.trim().to_string();
        }
        if self.label.is_empty() {
            let name = name_in(&node.title).or_else(|| name_in(&node.description));
            self.label = name.unwrap_or_default().to_string();
        }
        if depth == TILE_DEPTH && !node.children.is_empty() {
            return Err(Unanswered);
        }
        for child in &node.children {
            if let Some(node) = questions.ask(|| child.read())? {
                self.read(child, &node, is_name, depth + 1, questions)?;
            }
        }
        Ok(())
    }
}

/// The name in "View Ana's profile" or "Ver o perfil de Ana".
fn name_in(label: &str) -> Option<&str> {
    let label = label.trim();
    let english = label.strip_prefix("View ").and_then(|rest| {
        let ends = ["'s profile", "\u{2019}s profile"];
        ends.iter().find_map(|end| rest.strip_suffix(end))
    });
    let portuguese = || ["perfil de ", "Perfil de "].iter().find_map(|frame| Some(label.split_once(frame)?.1));
    english.or_else(portuguese).map(str::trim).filter(|name| !name.is_empty())
}

/// Somebody can be there from two devices, and is one person who speaks when either of them does.
fn tiles(seats: Vec<Seat>) -> Vec<Tile> {
    let mut all: Vec<Seat> = Vec::new();
    for seat in seats.into_iter().filter(|seat| !seat.is_screen) {
        let Some(known) = all.iter_mut().find(|known| !seat.who.is_empty() && known.who == seat.who) else {
            all.push(seat);
            continue;
        };
        known.tile.speaks |= seat.tile.speaks;
        known.tile.is_user |= seat.tile.is_user;
        if known.tile.name.is_empty() {
            known.tile.name = seat.tile.name;
        }
    }
    all.into_iter().map(|seat| seat.tile).collect()
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::hash::Hasher;
    use std::rc::Rc;

    use super::*;

    const MS: Duration = Duration::from_millis(1);

    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Answer {
        Says,
        IsGone,
        SaysNothing,
    }

    /// The app that answers, and how long that takes it.
    struct Slack {
        now: Cell<Duration>,
        takes: Cell<Duration>,
        asked: Cell<usize>,
        asked_for_words: Cell<usize>,
    }

    /// A part of a window that can change between two looks.
    #[derive(Debug, Clone)]
    struct Fake(Rc<Part>);

    struct Part {
        slack: Rc<Slack>,
        node: RefCell<Node<Fake>>,
        words: RefCell<String>,
        answer: Cell<Answer>,
        takes: Cell<Duration>,
    }

    impl std::fmt::Debug for Part {
        fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            write!(f, "{}", self.node.borrow().role)
        }
    }

    impl PartialEq for Fake {
        fn eq(&self, other: &Self) -> bool {
            Rc::ptr_eq(&self.0, &other.0)
        }
    }

    impl Eq for Fake {}

    impl Hash for Fake {
        fn hash<H: Hasher>(&self, state: &mut H) {
            Rc::as_ptr(&self.0).hash(state);
        }
    }

    impl Element for Fake {
        fn read(&self) -> Result<Option<Node<Self>>, Unanswered> {
            let slack = &self.0.slack;
            slack.wait(slack.takes.get() + self.0.takes.get());
            slack.asked.set(slack.asked.get() + 1);
            match self.0.answer.get() {
                Answer::Says => Ok(Some(self.0.node.borrow().clone())),
                Answer::IsGone => Ok(None),
                Answer::SaysNothing => Err(Unanswered),
            }
        }

        fn words(&self) -> Result<String, Unanswered> {
            let slack = &self.0.slack;
            slack.asked_for_words.set(slack.asked_for_words.get() + 1);
            Ok(self.0.words.borrow().clone())
        }
    }

    impl Slack {
        fn new() -> Rc<Self> {
            let (now, takes) = (Cell::new(Duration::from_secs(100)), Cell::default());
            Rc::new(Self { now, takes, asked: Cell::default(), asked_for_words: Cell::default() })
        }

        fn part<const N: usize>(self: &Rc<Self>, role: &str, children: [&Fake; N]) -> Fake {
            let children = children.map(Clone::clone).into();
            let [title, description, id] = [(); 3].map(|()| String::new());
            let node = Node { role: role.into(), title, description, id, classes: Vec::new(), children };
            let (words, answer, takes) = (RefCell::default(), Cell::new(Answer::Says), Cell::default());
            Fake(Rc::new(Part { slack: self.clone(), node: RefCell::new(node), words, answer, takes }))
        }

        /// Somebody's place as it is in a huddle's own window, where a button's label has the name.
        fn tile(self: &Rc<Self>, id: &str, label: &str) -> Fake {
            let picture = self.part("AXButton", []);
            picture.0.node.borrow_mut().description = label.into();
            let sound = self.part("AXStaticText", []).with_words("audio is off");
            let overlay = self.part("AXGroup", []).with_class("p-huddle_peer_tile__overlay");
            let tile = self.part("AXCell", [&picture, &sound, &overlay]).with_class("p-huddle_peer_tile");
            tile.0.node.borrow_mut().id = format!("huddle-grid-gridcell-{id}");
            tile
        }

        fn window<const N: usize>(self: &Rc<Self>, title: &str, parts: [&Fake; N]) -> Fake {
            let page = self.part("AXWebArea", parts);
            let window = self.part("AXWindow", [&self.part("AXGroup", [&page]), &self.part("AXCloseButton", [])]);
            window.0.node.borrow_mut().title = title.into();
            window
        }

        fn huddle<const N: usize>(self: &Rc<Self>, tiles: [&Fake; N]) -> Fake {
            let grid = self.part("AXGroup", tiles).with_class("p-huddle_grid");
            self.window("Huddle: #design - Acme - Slack", [&grid, &self.part("AXButton", [])])
        }

        /// Slack's own window with so many lines in it.
        fn main_window(self: &Rc<Self>, lines: usize) -> Fake {
            let list = self.part("AXList", []);
            let line = |_| self.part("AXGroup", []);
            list.0.node.borrow_mut().children = (0..lines).map(line).collect();
            self.window("deploy (Channel) - Acme - Slack", [&list])
        }

        fn wait(&self, time: Duration) {
            self.now.set(self.now.get() + time);
        }

        fn look(&self, eyes: &mut Eyes<Fake>, windows: &[&Fake]) -> Option<Window> {
            let windows = windows.iter().copied().cloned().collect();
            eyes.look(&|| self.now.get(), || Some(Listed { windows, is_settled: true }))
        }

        /// What somebody sees who looks for the first time.
        fn first_look(&self, windows: &[&Fake]) -> Option<Window> {
            self.look(&mut Eyes::new(), windows)
        }
    }

    impl Fake {
        fn with_class(self, class: &str) -> Self {
            self.0.node.borrow_mut().classes.push(class.into());
            self
        }

        fn with_words(self, words: &str) -> Self {
            *self.0.words.borrow_mut() = words.into();
            self
        }

        fn child(&self, which: usize) -> Fake {
            self.0.node.borrow().children[which].clone()
        }

        /// Puts the sign that its person speaks on a tile, or takes it off.
        fn speaks(&self, speaks: bool) {
            let overlay = self.child(2);
            let classes = &mut overlay.0.node.borrow_mut().classes;
            classes.truncate(1);
            classes.extend(speaks.then(|| "p-huddle_peer_tile__overlay--active_speaker".to_string()));
        }

        fn answers(&self, answer: Answer) {
            self.0.answer.set(answer);
        }
    }

    /// `Ana` for somebody in sight, `Ana!` for somebody who speaks, and a star before the user.
    fn shown(window: Option<Window>) -> Option<Vec<String>> {
        let tile = |tile: Tile| {
            let (own, speaks) = (if tile.is_user { "*" } else { "" }, if tile.speaks { "!" } else { "" });
            format!("{own}{}{speaks}", tile.name)
        };
        window.map(|window| window.tiles.into_iter().map(tile).collect())
    }

    fn people<const N: usize>(names: [&str; N]) -> Option<Vec<String>> {
        Some(names.map(String::from).into())
    }

    const MIRA: [&str; 2] = ["self_U0AAAAAAA01", "View Mira Okonkwo's profile"];
    const TEODOR: [&str; 2] = ["5b1f0c52-7d1e-4a55-9a37-0d6f6f3c2e10_U0BBBBBBB02", "View Teodor Blanc's profile"];

    #[test]
    fn a_huddles_own_window_shows_who_is_there_and_who_speaks() {
        let slack = Slack::new();
        let [mira, teodor] = [MIRA, TEODOR].map(|[id, label]| slack.tile(id, label));
        teodor.speaks(true);
        let mini = slack.part("AXWindow", [&slack.part("AXGroup", [])]);
        let window = slack.first_look(&[&slack.huddle([&mira, &teodor]), &mini, &slack.main_window(10)]);
        assert_eq!(window.as_ref().unwrap().title, "Huddle: #design - Acme - Slack");
        assert_eq!(shown(window), people(["*Mira Okonkwo", "Teodor Blanc!"]));
    }

    #[test]
    fn a_huddle_can_stand_in_slacks_main_window() {
        let slack = Slack::new();
        let [mira, teodor] = [MIRA, TEODOR].map(|[id, label]| slack.tile(id, label));
        mira.speaks(true);
        let beside = slack.part("AXGroup", [&mira, &teodor]);
        let window = slack.window("deploy (Channel) - Acme - Slack", [&slack.part("AXList", []), &beside]);
        let seen = slack.first_look(&[&window]);
        assert_eq!(seen.as_ref().unwrap().subject(), "");
        assert_eq!(shown(seen), people(["*Mira Okonkwo!", "Teodor Blanc"]));
    }

    #[test]
    fn a_name_is_what_the_tile_shows_and_else_stands_in_its_label() {
        for (label, name) in [
            ("View Ana Lima's profile", "Ana Lima"),
            (" View Ana Lima\u{2019}s profile ", "Ana Lima"),
            ("View Ana's profile's profile", "Ana's profile"),
            ("Ver o perfil de Ana Lima", "Ana Lima"),
            ("Perfil de Ana de Lima", "Ana de Lima"),
            ("View 's profile", ""),
            ("Mute Ana Lima", ""),
            ("View channel", ""),
        ] {
            let slack = Slack::new();
            let tile = slack.tile(TEODOR[0], label);
            assert_eq!(shown(slack.first_look(&[&slack.huddle([&tile])])), people([name]), "{label}");
            let picture = tile.child(0);
            let words = std::mem::take(&mut picture.0.node.borrow_mut().description);
            picture.0.node.borrow_mut().title = words;
            assert_eq!(shown(slack.first_look(&[&slack.huddle([&tile])])), people([name]), "{label} as a title");
            let image = slack.part("AXImage", []).with_words("a flag");
            let texts = ["", " Bia (you) ", "muted"].map(|words| slack.part("AXStaticText", []).with_words(words));
            let shows = slack.part("AXGroup", [&image, &texts[0], &texts[1], &texts[2]]);
            tile.0.node.borrow_mut().children.push(shows.with_class("p-huddle_peer_tile__name_overlay"));
            assert_eq!(shown(slack.first_look(&[&slack.huddle([&tile])])), people(["Bia (you)"]), "{label}");
        }
    }

    #[test]
    fn somebody_speaks_wherever_in_the_tile_the_sign_of_it_stands() {
        let slack = Slack::new();
        let teodor = slack.tile(TEODOR[0], TEODOR[1]);
        let sign = slack.part("AXGroup", []).with_class("p-huddle_peer_tile__overlay--active_speaker");
        teodor.0.node.borrow_mut().children.insert(1, slack.part("AXGroup", [&sign]));
        assert_eq!(shown(slack.first_look(&[&slack.huddle([&teodor])])), people(["Teodor Blanc!"]));
    }

    #[test]
    fn no_text_is_read_but_a_name() {
        let slack = Slack::new();
        let message = slack.part("AXStaticText", []).with_words("The password is 1234");
        let [mira, teodor] = [MIRA, TEODOR].map(|[id, label]| slack.tile(id, label));
        slack.first_look(&[&slack.window("", [&message, &mira, &teodor])]);
        assert_eq!(slack.asked_for_words.get(), 0);
    }

    /// Where the huddle stands for who looks at this window and nothing else.
    fn stage(slack: &Slack, window: &Fake) -> Option<Stage<Fake>> {
        let mut eyes = Eyes::new();
        slack.look(&mut eyes, &[window]);
        eyes.stage().unwrap().cloned()
    }

    #[test]
    fn a_window_of_its_own_is_the_huddles_and_in_slacks_large_one_only_a_part_is() {
        let slack = Slack::new();
        let teodor = || slack.tile(TEODOR[0], TEODOR[1]);
        let own = slack.huddle([&teodor()]);
        assert_eq!(stage(&slack, &own), Some(Stage { window: own, part: None }));
        // Beside the lines there are the window, two parts of its frame, the page and the list.
        for (lines, is_large) in [(FEW - 5, false), (FEW - 4, true)] {
            let grid = slack.part("AXGroup", [&teodor()]).with_class("p-huddle_grid");
            let bar = slack.part("AXGroup", [&slack.part("AXButton", [])]);
            let huddle = slack.part("AXGroup", [&bar, &grid]).with_class("c-panel").with_class("p-huddle_window");
            let window = slack.main_window(lines);
            window.child(0).child(0).0.node.borrow_mut().children.push(huddle.clone());
            let part = is_large.then_some(huddle);
            assert_eq!(stage(&slack, &window), Some(Stage { window, part }), "{lines}");
        }
    }

    #[test]
    fn a_huddle_that_slack_calls_by_another_name_is_what_its_tiles_stand_in() {
        let slack = Slack::new();
        let row = slack.part("AXRow", [&slack.tile(MIRA[0], MIRA[1]), &slack.tile(TEODOR[0], TEODOR[1])]);
        let window = slack.main_window(FEW);
        window.child(0).child(0).0.node.borrow_mut().children.push(slack.part("AXGroup", [&row]));
        assert_eq!(stage(&slack, &window), Some(Stage { window, part: Some(row) }));
    }

    #[test]
    fn a_shared_screen_is_nobody() {
        let slack = Slack::new();
        let [mira, teodor] = [MIRA, TEODOR].map(|[id, label]| slack.tile(id, label));
        let video = slack.part("AXGroup", []).with_class("p-calls_video").with_class("p-huddle_screenshare__video");
        let screen = slack.part("AXCell", [&video]);
        screen.0.node.borrow_mut().id = "huddle-grid-gridcell-9c2d4e61-3b7f-4f0a-8a55-1e0c7b9d2f04".into();
        let window = slack.huddle([&screen, &mira, &teodor]);
        let mut eyes = Eyes::new();
        for look in ["a sweep", "a glance"] {
            assert_eq!(shown(slack.look(&mut eyes, &[&window])), people(["*Mira Okonkwo", "Teodor Blanc"]), "{look}");
        }
    }

    #[test]
    fn a_huddle_stands_nowhere_when_nobody_is_in_it() {
        let slack = Slack::new();
        assert_eq!(stage(&slack, &slack.main_window(3)), None);
        let (window, main) = (slack.huddle([&slack.tile(TEODOR[0], TEODOR[1])]), slack.main_window(3));
        let mut eyes = Eyes::new();
        assert_eq!(eyes.stage(), Err(Unanswered), "nobody has looked");
        slack.look(&mut eyes, &[&window]);
        // It is out of sight, and stands there all the same.
        slack.wait(SWEEP_AGAIN);
        eyes.look(&|| slack.now.get(), || None);
        assert_eq!(eyes.stage().unwrap().map(|stage| &stage.window), Some(&window));
        window.answers(Answer::IsGone);
        slack.wait(SWEEP_AGAIN);
        slack.look(&mut eyes, &[&main]);
        assert_eq!(eyes.stage(), Ok(None));
    }

    #[test]
    fn a_tile_is_a_cell_with_the_class_or_the_id_of_one() {
        let slack = Slack::new();
        let [class, id, group, neither] = [(); 4].map(|()| slack.tile(TEODOR[0], TEODOR[1]));
        class.0.node.borrow_mut().id = "cell-7".into();
        id.0.node.borrow_mut().classes.clear();
        group.0.node.borrow_mut().role = "AXGroup".into();
        neither.0.node.borrow_mut().classes = vec!["p-huddle_peer_tile__overlay".into()];
        neither.0.node.borrow_mut().id = String::new();
        for (tile, is_one) in [(class, true), (id, true), (group, false), (neither, false)] {
            let names = if is_one { people(["Teodor Blanc"]) } else { people([]) };
            let found = tile.0.node.borrow().clone();
            assert_eq!(shown(slack.first_look(&[&slack.huddle([&tile])])), names, "{found:?}");
        }
    }

    #[test]
    fn somebody_with_two_devices_is_there_once_and_speaks_when_either_does() {
        let slack = Slack::new();
        let [phone, computer] = ["a1_U1", "b2self_U1"].map(|id| slack.tile(id, "View Ana's profile"));
        let [own, own_phone] = ["self_U2", "c3_U2"].map(|id| slack.tile(id, "View Davi's profile"));
        for without_name in [&phone, &own] {
            without_name.child(0).0.node.borrow_mut().description = String::new();
        }
        computer.speaks(true);
        let window = slack.huddle([&own_phone, &phone, &computer, &own]);
        assert_eq!(shown(slack.first_look(&[&window])), people(["*Davi", "Ana!"]));
        for tile in [&phone, &computer] {
            tile.0.node.borrow_mut().id = String::new();
        }
        let apart = people(["*Davi", "", "Ana!"]);
        assert_eq!(shown(slack.first_look(&[&window])), apart, "nothing says that they are the same");
    }

    #[test]
    fn windows_that_nobody_is_found_in_are_told_once() {
        let slack = Slack::new();
        let answer = slack.part("AXButton", []).with_class("c-button");
        let card = slack.part("AXGroup", [&answer]).with_class("p-huddle_card");
        let large = slack.main_window(2_000);
        large.child(0).child(0).0.node.borrow_mut().children.push(card.clone());
        let small = slack.part("AXWindow", [&slack.part("AXButton", [])]);
        let mut eyes = Eyes::new();
        let early = Listed { windows: vec![large.clone(), small.clone()], is_settled: false };
        eyes.look(&|| slack.now.get(), || Some(early));
        assert_eq!(eyes.unknown(), [""; 0], "there may be more in them a moment later");
        slack.wait(SWEEP_AGAIN);
        slack.look(&mut eyes, &[&large, &small]);
        let told = ["0: AXGroup .p-huddle_card\n1 in 0: AXButton .c-button\n", "0: AXWindow\n1 in 0: AXButton\n"];
        assert_eq!(eyes.unknown(), told, "of the large one only what has to do with huddles");
        slack.wait(MS);
        slack.look(&mut eyes, &[&large, &small]);
        assert_eq!(eyes.unknown(), [""; 0], "they were not read again");
        slack.wait(SWEEP_AGAIN);
        slack.look(&mut eyes, &[&large, &slack.huddle([&slack.tile(TEODOR[0], TEODOR[1])])]);
        assert_eq!(eyes.unknown(), [""; 0], "somebody was found");
    }

    #[test]
    fn two_windows_with_tiles_are_not_believed() {
        let slack = Slack::new();
        let [mira, teodor, again] = [MIRA, TEODOR, TEODOR].map(|[id, label]| slack.tile(id, label));
        let (own, main) = (slack.huddle([&mira, &teodor]), slack.window("Acme", [&again]));
        assert_eq!(slack.first_look(&[&own, &main]), None);
        again.child(0).answers(Answer::SaysNothing);
        assert_eq!(slack.first_look(&[&own, &main]), None, "nor when one could not be read to the end");
        let mut eyes = Eyes::new();
        assert!(slack.look(&mut eyes, &[&own]).is_some());
        slack.wait(SWEEP_AGAIN);
        assert_eq!(slack.look(&mut eyes, &[&own, &main]), None);
        slack.wait(MS);
        assert_eq!(slack.look(&mut eyes, &[&own, &main]), None, "and the tiles of before are not either");
        again.child(0).answers(Answer::Says);
        slack.wait(SWEEP_AGAIN);
        assert_eq!(shown(slack.look(&mut eyes, &[&main])), people(["Teodor Blanc"]), "only the one that is listed is");
    }

    #[test]
    fn a_window_that_slack_names_twice_is_read_once() {
        let slack = Slack::new();
        let (own, main) = (slack.huddle([&slack.tile(TEODOR[0], TEODOR[1])]), slack.main_window(1));
        let asked = |windows: &[&Fake]| {
            slack.asked.set(0);
            assert_eq!(shown(slack.first_look(windows)), people(["Teodor Blanc"]));
            slack.asked.get()
        };
        assert_eq!(asked(&[&own, &own, &main, &own]), asked(&[&own, &main]));
    }

    #[test]
    fn a_part_that_stands_in_two_places_is_read_once() {
        let slack = Slack::new();
        let teodor = slack.tile(TEODOR[0], TEODOR[1]);
        let [first, second] = [(); 2].map(|()| slack.part("AXGroup", [&teodor]));
        let window = slack.huddle([&first, &second]);
        second.0.node.borrow_mut().children.push(window.clone());
        assert_eq!(shown(slack.first_look(&[&window])), people(["Teodor Blanc"]));
    }

    #[test]
    fn a_large_main_window_does_not_hide_a_huddles_own() {
        let slack = Slack::new();
        let own = slack.huddle([&slack.tile(TEODOR[0], TEODOR[1])]);
        assert_eq!(shown(slack.first_look(&[&slack.main_window(5000), &own])), people(["Teodor Blanc"]));
    }

    #[test]
    fn what_was_not_read_to_the_end_is_not_a_window_without_tiles() {
        let slack = Slack::new();
        let nobody = Some(Vec::new());
        // The window, its group, its button, the page and the list are asked for too.
        assert_eq!(shown(slack.first_look(&[&slack.main_window(3995)])), nobody);
        assert_eq!(slack.first_look(&[&slack.main_window(3996)]), None, "too many parts");
        slack.takes.set(MS);
        assert_eq!(shown(slack.first_look(&[&slack.main_window(395)])), nobody);
        assert_eq!(slack.first_look(&[&slack.main_window(396)]), None, "it took too long");
        slack.takes.set(Duration::ZERO);
        let nested =
            |depth: usize| (0..depth).fold(slack.part("AXGroup", []), |inner, _| slack.part("AXGroup", [&inner]));
        assert_eq!(shown(slack.first_look(&[&slack.window("", [&nested(77)])])), nobody);
        assert_eq!(slack.first_look(&[&slack.window("", [&nested(78)])]), None, "too deep");
        let window = slack.main_window(3);
        window.child(0).child(0).child(0).child(1).answers(Answer::SaysNothing);
        assert_eq!(slack.first_look(&[&window]), None, "it did not answer");
        window.child(0).child(0).child(0).child(1).answers(Answer::IsGone);
        assert_eq!(shown(slack.first_look(&[&window])), nobody, "what is gone needs no answer");
    }

    #[test]
    fn a_tile_that_was_not_read_to_the_end_is_not_believed() {
        let slack = Slack::new();
        let [mira, teodor] = [MIRA, TEODOR].map(|[id, label]| slack.tile(id, label));
        let window = slack.huddle([&mira, &teodor]);
        teodor.child(2).answers(Answer::SaysNothing);
        assert_eq!(slack.first_look(&[&window]), None);
        teodor.child(2).answers(Answer::IsGone);
        assert!(slack.first_look(&[&window]).is_some());
        let nested =
            |depth: usize| (1..depth).fold(slack.part("AXGroup", []), |inner, _| slack.part("AXGroup", [&inner]));
        teodor.0.node.borrow_mut().children = vec![nested(16)];
        assert!(slack.first_look(&[&window]).is_some());
        teodor.0.node.borrow_mut().children = vec![nested(17)];
        assert_eq!(slack.first_look(&[&window]), None);
    }

    #[test]
    fn a_sweep_that_takes_too_long_is_of_more_than_one_moment() {
        let slack = Slack::new();
        let [first, last] = [(); 2].map(|()| slack.part("AXGroup", []));
        let window = slack.window("", [&first, &last]);
        first.0.takes.set(MS * 399);
        last.0.takes.set(MS * 201);
        assert!(slack.first_look(&[&window]).is_some());
        last.0.takes.set(MS * 202);
        assert_eq!(slack.first_look(&[&window]), None);
    }

    #[test]
    fn nobody_is_there_only_when_every_page_has_something_in_it() {
        let slack = Slack::new();
        let main = slack.main_window(3);
        let empty = slack.window("Huddle: #design - Acme - Slack", []);
        let mini = slack.part("AXWindow", [&slack.part("AXGroup", [])]);
        assert_eq!(slack.first_look(&[&main, &mini]), Some(Window::default()));
        assert_eq!(slack.first_look(&[&main, &empty]), None, "one is still to be shown");
        assert_eq!(slack.first_look(&[&mini]), None, "there is no page at all");
        assert_eq!(slack.first_look(&[]), None);
        for role in ["AXApplication", "AXMenuBar"] {
            assert_eq!(slack.first_look(&[&slack.part(role, [&main])]), None, "that is no window");
        }
        let clock = || slack.now.get();
        let early = Listed { windows: vec![main.clone()], is_settled: false };
        assert_eq!(Eyes::new().look(&clock, || Some(early)), None, "it has only begun to say");
        assert_eq!(Eyes::<Fake>::new().look(&clock, || None), None, "it does not say what windows it has");
        let frame = slack.window("", [&slack.part("AXWebArea", [])]);
        assert_eq!(slack.first_look(&[&frame]), Some(Window::default()), "a page in a page may be empty");
    }

    #[test]
    fn a_window_without_tiles_can_still_say_whom_the_huddle_is_with() {
        let slack = Slack::new();
        let window = slack.first_look(&[&slack.main_window(3), &slack.huddle([])]).unwrap();
        assert_eq!((window.subject(), window.tiles.len()), ("#design", 0));
    }

    #[test]
    fn between_two_sweeps_only_the_tiles_are_read() {
        let slack = Slack::new();
        let [mira, teodor, ana] =
            [MIRA, TEODOR, ["c3_U3", "View Ana's profile"]].map(|[id, label]| slack.tile(id, label));
        let (window, main) = (slack.huddle([&mira, &teodor]), slack.main_window(1000));
        let mut eyes = Eyes::new();
        let mut look = || shown(slack.look(&mut eyes, &[&window, &main]));
        assert_eq!(look(), people(["*Mira Okonkwo", "Teodor Blanc"]));
        let grid = window.child(0).child(0).child(0);
        grid.0.node.borrow_mut().children.push(ana);
        teodor.speaks(true);
        slack.asked.set(0);
        slack.wait(MS * 2999);
        assert_eq!(look(), people(["*Mira Okonkwo", "Teodor Blanc!"]));
        assert_eq!(slack.asked.get(), 8, "two tiles with three parts each");
        teodor.speaks(false);
        slack.wait(MS);
        assert_eq!(look(), people(["*Mira Okonkwo", "Teodor Blanc", "Ana"]), "and then it sees who came");
    }

    #[test]
    fn between_two_sweeps_a_window_without_tiles_stays_one() {
        let slack = Slack::new();
        let (main, tile) = (slack.main_window(3), slack.tile(TEODOR[0], TEODOR[1]));
        let mut eyes = Eyes::new();
        let nobody = slack.look(&mut eyes, &[&main]);
        assert_eq!(nobody, Some(Window::default()));
        slack.asked.set(0);
        slack.wait(SWEEP_AGAIN - MS);
        assert_eq!(slack.look(&mut eyes, &[&main]), nobody);
        assert_eq!(slack.asked.get(), 0);
        slack.wait(MS);
        assert_eq!(slack.look(&mut eyes, &[&slack.part("AXWindow", [])]), None);
        slack.wait(MS);
        assert_eq!(slack.look(&mut eyes, &[&main]), None, "until it cannot be believed any more");
        slack.wait(SWEEP_AGAIN);
        assert_eq!(shown(slack.look(&mut eyes, &[&main, &slack.huddle([&tile])])), people(["Teodor Blanc"]));
    }

    #[test]
    fn a_tile_that_is_gone_brings_a_sweep() {
        let slack = Slack::new();
        let [mira, teodor] = [MIRA, TEODOR].map(|[id, label]| slack.tile(id, label));
        let window = slack.huddle([&mira, &teodor]);
        let mut eyes = Eyes::new();
        let mut look = || {
            slack.wait(MS);
            shown(slack.look(&mut eyes, &[&window]))
        };
        assert!(look().is_some());
        teodor.answers(Answer::IsGone);
        assert_eq!(look(), None, "somebody else may have come in the same moment");
        assert_eq!(look(), people(["*Mira Okonkwo"]));
        mira.0.node.borrow_mut().role = "AXGroup".into();
        assert_eq!(look(), None, "a part that is no tile any more is gone too");
        assert_eq!(look(), people([]));
    }

    #[test]
    fn a_huddle_that_is_gone_does_not_bring_one_sweep_after_the_other() {
        let slack = Slack::new();
        let teodor = slack.tile(TEODOR[0], TEODOR[1]);
        let (window, main) = (slack.huddle([&teodor]), slack.main_window(5000));
        let mut eyes = Eyes::new();
        assert!(slack.look(&mut eyes, &[&window, &main]).is_some());
        for part in [&window, &teodor] {
            part.answers(Answer::IsGone);
        }
        let mut sweeps = 0;
        for _ in 0..24 {
            slack.asked.set(0);
            slack.wait(MS * 250);
            assert_eq!(slack.look(&mut eyes, &[&main]), None);
            sweeps += usize::from(slack.asked.get() > 1);
        }
        assert_eq!(sweeps, 2, "in six seconds, of a window that is too large to be read to its end");
    }

    #[test]
    fn a_huddle_goes_on_in_a_window_that_slack_does_not_list() {
        let slack = Slack::new();
        let [mira, teodor, ana] =
            [MIRA, TEODOR, ["c3_U3", "View Ana's profile"]].map(|[id, label]| slack.tile(id, label));
        let (window, main) = (slack.huddle([&mira, &teodor]), slack.main_window(3));
        let mut eyes = Eyes::new();
        let mut look = |windows: &[&Fake]| {
            slack.wait(SWEEP_AGAIN);
            slack.look(&mut eyes, windows)
        };
        let grid = window.child(0).child(0).child(0);
        let show = |tiles: &[Fake]| grid.0.node.borrow_mut().children = tiles.into();
        assert!(look(&[&window, &main]).is_some());
        show(&[]);
        assert_eq!(shown(look(&[&main])), people([]));
        show(&[mira, ana]);
        let seen = look(&[&main]);
        assert_eq!(seen.as_ref().map(Window::subject), Some("#design"));
        assert_eq!(shown(seen), people(["*Mira Okonkwo", "Ana"]), "with who came and without who left");
        window.answers(Answer::SaysNothing);
        assert_eq!(look(&[&main]), None);
        window.answers(Answer::Says);
        assert_eq!(shown(look(&[&main])), people(["*Mira Okonkwo", "Ana"]));
        window.answers(Answer::IsGone);
        assert_eq!(shown(look(&[&main])), people([]));
        let next = slack.huddle([&teodor]);
        assert!(look(&[&next, &main]).is_some());
        assert_eq!(shown(look(&[&main])), people(["Teodor Blanc"]), "and so does the next one");
    }

    #[test]
    fn a_tile_that_does_not_answer_is_asked_again() {
        let slack = Slack::new();
        let [mira, teodor] = [MIRA, TEODOR].map(|[id, label]| slack.tile(id, label));
        let window = slack.huddle([&mira, &teodor]);
        let mut eyes = Eyes::new();
        assert!(slack.look(&mut eyes, &[&window]).is_some());
        for part in [&teodor, &teodor.child(1)] {
            part.answers(Answer::SaysNothing);
            assert_eq!(slack.look(&mut eyes, &[&window]), None);
            part.answers(Answer::Says);
            slack.asked.set(0);
            assert_eq!(shown(slack.look(&mut eyes, &[&window])), people(["*Mira Okonkwo", "Teodor Blanc"]));
            assert_eq!(slack.asked.get(), 8, "without a sweep");
        }
    }

    #[test]
    fn the_tiles_are_not_read_for_longer_than_a_blink() {
        let slack = Slack::new();
        let teodor = slack.tile(TEODOR[0], TEODOR[1]);
        let window = slack.huddle([&teodor]);
        let mut eyes = Eyes::new();
        assert!(slack.look(&mut eyes, &[&window]).is_some());
        slack.takes.set(MS * 39);
        assert!(slack.look(&mut eyes, &[&window]).is_some());
        slack.takes.set(MS * 40);
        assert_eq!(slack.look(&mut eyes, &[&window]), None);
        slack.takes.set(Duration::ZERO);
        let parts = |count: usize| (0..count).map(|_| slack.part("AXGroup", [])).collect();
        teodor.0.node.borrow_mut().children = parts(511);
        assert!(slack.look(&mut eyes, &[&window]).is_some());
        teodor.0.node.borrow_mut().children = parts(512);
        assert_eq!(slack.look(&mut eyes, &[&window]), None);
    }

    #[test]
    fn a_sweep_that_fails_does_not_lose_the_tiles() {
        let slack = Slack::new();
        let teodor = slack.tile(TEODOR[0], TEODOR[1]);
        let window = slack.huddle([&teodor]);
        let mut eyes = Eyes::new();
        assert!(slack.look(&mut eyes, &[&window]).is_some());
        slack.wait(SWEEP_AGAIN);
        assert_eq!(eyes.look(&|| slack.now.get(), || None), None);
        teodor.speaks(true);
        slack.wait(MS);
        let seen = slack.look(&mut eyes, &[&window]);
        assert_eq!(seen.as_ref().map(Window::subject), Some("#design"));
        assert_eq!(shown(seen), people(["Teodor Blanc!"]));
    }
}
