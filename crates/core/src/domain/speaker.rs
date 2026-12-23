//! Whose words a caption row holds, whatever language Meet is in.

/// What Meet writes over the local user's own captions. The label follows the language of the interface,
/// so several count and nothing has to be configured. Labels that are also people's names ("Ty", "Du") are
/// left out: losing a colleague's words to the local user is worse than showing "Du" as a name.
const SELF_LABELS: &[&str] = &["you", "você", "voce", "tú", "vous", "вы", "あなた", "您", "你", "나"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Speaker {
    /// The name shown. For the local user it is whatever name Meet gave, or empty when it gave only a label.
    pub name: String,
    pub is_self: bool,
}

pub fn read_speaker(label: &str) -> Speaker {
    let label = label.split_whitespace().collect::<Vec<_>>().join(" ");
    if is_self_label(&label) {
        return Speaker { name: String::new(), is_self: true };
    }
    // "Davi Melo (You)"
    if let Some((name, inside)) = label.strip_suffix(')').and_then(|l| l.rsplit_once(" (")) {
        if is_self_label(inside) {
            return Speaker { name: name.to_string(), is_self: true };
        }
    }
    Speaker { name: label, is_self: false }
}

fn is_self_label(text: &str) -> bool {
    SELF_LABELS.contains(&text.to_lowercase().as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_local_user_is_recognised_in_english_and_in_portuguese() {
        for label in ["You", "Você", " you ", "VOCÊ"] {
            assert_eq!(read_speaker(label), Speaker { name: String::new(), is_self: true }, "{label}");
        }
        assert_eq!(read_speaker("Ana Lima (You)"), Speaker { name: "Ana Lima".into(), is_self: true });
    }

    #[test]
    fn a_name_that_only_resembles_a_label_is_a_person() {
        for name in ["Youssef Lima", "Tuane", "Ana (Vendas)", "Ty"] {
            assert_eq!(read_speaker(name), Speaker { name: name.into(), is_self: false });
        }
    }
}
