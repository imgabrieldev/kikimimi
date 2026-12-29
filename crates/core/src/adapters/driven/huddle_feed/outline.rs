//! How a window of Slack's is built, for the day on which nobody is found in any of them: Slack has changed its page, or
//! shows something that this app does not know yet, as its card for a call that comes in. Whoever teaches it to the app
//! needs the parts and what they are called in the page. What people read there is not told, and nobody's id either.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

use super::slack::Node;

/// What the ids and the classes of what belongs to a huddle have in them.
const MARK: &str = "huddle";
/// A window with no more parts than this is told whole, since a card can be a window of its own that says nowhere what it
/// belongs to. Of a larger one only what belongs to huddles is told.
const MOST: usize = 300;
/// A button says what it does only in these words. Any other may be somebody's name.
const SAID: &str = "accept answer decline dismiss ignore join aceitar atender dispensar entrar ignorar recusar";
/// How long the file with all of them can get.
const LONGEST: usize = 200_000;

/// The parts of a window, each on a line of its own.
#[derive(Debug, Default)]
pub struct Outline {
    all: Vec<String>,
    marked: Vec<String>,
}

/// Where a part stands in both lists, for those that stand in it.
#[derive(Debug, Clone, Copy, Default)]
pub struct Spot {
    in_all: Option<usize>,
    in_marked: Option<usize>,
}

impl Outline {
    pub fn add<E>(&mut self, part: &Node<E>, inside: Spot) -> Spot {
        let is_marked = [&part.id].into_iter().chain(&part.classes).any(|name| name.contains(MARK));
        let belongs = is_marked || inside.in_marked.is_some();
        Spot {
            in_all: note(&mut self.all, part, inside.in_all),
            in_marked: if belongs { note(&mut self.marked, part, inside.in_marked) } else { None },
        }
    }

    /// `is_whole` when the window was read to its end.
    pub fn text(&self, is_whole: bool) -> String {
        let is_small = is_whole && self.all.len() <= MOST;
        if is_small { &self.all } else { &self.marked }.concat()
    }
}

/// Gives the number of its line, as long as there is room for one.
fn note<E>(lines: &mut Vec<String>, part: &Node<E>, inside: Option<usize>) -> Option<usize> {
    let number = lines.len();
    // One more shows that there were too many.
    if number > MOST {
        return None;
    }
    let mut line = number.to_string();
    if let Some(inside) = inside {
        line += &format!(" in {inside}");
    }
    line += &format!(": {}", part.role);
    if !part.id.is_empty() {
        line += &format!(" #{}", without_ids(&part.id, 1));
    }
    for class in &part.classes {
        line += &format!(" .{}", without_ids(class, 8));
    }
    let texts = [&part.title, &part.description].map(|text| text.trim().to_lowercase());
    let said = SAID.split(' ').find(|word| texts.iter().any(|text| text == word));
    if let Some(word) = said.filter(|_| part.role == "AXButton") {
        line += &format!(" \"{word}\"");
    }
    lines.push(line + "\n");
    Some(number)
}

/// A star stands for whatever may be the id of a person, a channel or a call, or a number that is another one each time:
/// a word with a digit in it, or with capitals only. In the name of a class such a word is long.
fn without_ids(name: &str, least: usize) -> String {
    let words = name.split_inclusive(|letter: char| !letter.is_alphanumeric());
    let clean = |word: &str| {
        let bare = word.trim_end_matches(|letter: char| !letter.is_alphanumeric());
        let is_an_id = bare.contains(|letter: char| letter.is_numeric()) || !bare.contains(char::is_lowercase);
        if bare.len() >= least && is_an_id {
            word.replace(bare, "*")
        } else {
            word.to_string()
        }
    };
    words.map(clean).collect()
}

/// Writes one down at the end of the file, unless it is there already.
pub fn keep(outline: &str, file: &Path) -> io::Result<()> {
    let (known, new) = (fs::read_to_string(file).unwrap_or_default(), format!("{outline}\n"));
    if known.split_inclusive("\n\n").any(|other| other == new) || known.len() + new.len() > LONGEST {
        return Ok(());
    }
    OpenOptions::new().create(true).append(true).open(file)?.write_all(new.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(role: &str, id: &str, classes: &[&str]) -> Node<()> {
        Node {
            role: role.into(),
            title: String::new(),
            description: "Ana Lima".into(),
            id: id.into(),
            classes: classes.iter().map(|class| class.to_string()).collect(),
            children: Vec::new(),
        }
    }

    /// A window with a card in it, and as many other parts.
    fn window(others: usize) -> Outline {
        let mut outline = Outline::default();
        let window = outline.add(&part("AXWindow", "", &[]), Spot::default());
        let card = outline.add(&part("AXGroup", "", &["c-card", "p-huddle_card"]), window);
        let button = outline.add(&part("AXButton", "answer", &["c-button"]), card);
        outline.add(&part("AXImage", "", &[]), button);
        for _ in 0..others {
            outline.add(&part("AXGroup", "", &[]), window);
        }
        outline
    }

    #[test]
    fn a_small_window_is_told_whole_and_a_large_one_only_where_it_has_to_do_with_huddles() {
        let whole = "0: AXWindow\n1 in 0: AXGroup .c-card .p-huddle_card\n2 in 1: AXButton #answer .c-button\n3 in 2: AXImage\n";
        let card = "0: AXGroup .c-card .p-huddle_card\n1 in 0: AXButton #answer .c-button\n2 in 1: AXImage\n";
        assert_eq!(window(0).text(true), whole);
        assert_eq!(window(0).text(false), card, "nobody knows how large it is");
        assert_eq!(window(MOST - 4).text(true).lines().count(), MOST);
        assert_eq!(window(MOST - 3).text(true), card);
    }

    #[test]
    fn a_large_window_with_nothing_of_huddles_says_nothing() {
        let mut outline = Outline::default();
        for _ in 0..=MOST {
            outline.add(&part("AXGroup", "", &["p-view"]), Spot::default());
        }
        assert_eq!(outline.text(true), "");
    }

    #[test]
    fn nobodys_id_is_in_it() {
        let of = |id: &str, classes: &[&str]| {
            let mut outline = Outline::default();
            outline.add(&part("AXCell", id, classes), Spot::default());
            outline.text(true)
        };
        let tile = "huddle-grid-gridcell-5b1f0c52-7d1e-4a55-9a37-0d6f6f3c2e10_U0BBBBBBB02";
        assert_eq!(of(tile, &[]), "0: AXCell #huddle-grid-gridcell-*-*-*-*-*_*\n");
        assert_eq!(of("card_UKTPQMLRZ", &["p-UKTPQMLRZ"]), "0: AXCell #card_* .p-*\n", "not each has a digit");
        assert_eq!(of(":r5:", &["p-ia4_card", "size_2"]), "0: AXCell #:*: .p-ia4_card .size_2\n");
    }

    #[test]
    fn a_button_says_what_it_does_and_nobodys_name() {
        let of = |role: &str, title: &str, description: &str| {
            let (title, description) = (title.to_string(), description.to_string());
            let mut outline = Outline::default();
            outline.add(&Node { title, description, ..part(role, "", &[]) }, Spot::default());
            outline.text(true)
        };
        assert_eq!(of("AXButton", "Entrar ", ""), "0: AXButton \"entrar\"\n");
        assert_eq!(of("AXButton", "", "Decline"), "0: AXButton \"decline\"\n");
        assert_eq!(of("AXButton", "Ana Lima", "Answer Ana"), "0: AXButton\n");
        assert_eq!(of("AXStaticText", "Join", ""), "0: AXStaticText\n");
    }

    #[test]
    fn each_is_written_down_once_and_the_file_has_an_end() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("windows.txt");
        let [card, button] = ["0: AXGroup\n1 in 0: AXButton\n", "0: AXButton\n"];
        for outline in [card, button, card, button] {
            keep(outline, &file).unwrap();
        }
        assert_eq!(fs::read_to_string(&file).unwrap(), format!("{card}\n{button}\n"));
        fs::write(&file, vec![b' '; LONGEST - 5]).unwrap();
        keep("0: AXImage\n", &file).unwrap();
        assert_eq!(fs::metadata(&file).unwrap().len(), LONGEST as u64 - 5);
    }
}
