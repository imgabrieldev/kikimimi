//! The picture somebody has in Meet, where they have no camera on. It comes from a page, so nothing about it is
//! believed: neither what kind of file it is nor how much there is of it.

use serde::{Deserialize, Serialize};

/// The most people whose picture is kept.
const MOST: usize = 100;
/// The page gives 256 pixels a side, and a picture of that size takes far less than this.
pub const MOST_BYTES: usize = 200 * 1024;
const LONGEST_NAME: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Portrait {
    /// What stands on their tile. The user's can be Meet's word for them.
    pub name: String,
    /// In the recording's folder.
    pub file: String,
}

/// What a picture is kept as, beside the ones that are there. `None` for one that is not: the first of each person
/// stays.
pub fn portrait(kept: &[Portrait], name: &str, bytes: &[u8]) -> Option<Portrait> {
    let is_named = !name.trim().is_empty() && name.len() <= LONGEST_NAME;
    let is_new = kept.len() < MOST && kept.iter().all(|one| one.name != name);
    if !is_named || !is_new || bytes.len() > MOST_BYTES {
        return None;
    }
    let extension = extension(bytes)?;
    Some(Portrait { name: name.to_string(), file: format!("face-{:02}.{extension}", kept.len()) })
}

/// By its first bytes, whatever whoever sent it says it is.
fn extension(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0xff, 0xd8, 0xff, ..] => Some("jpg"),
        [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', ..] => Some("png"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const JPEG: &[u8] = &[0xff, 0xd8, 0xff, 0xe0, 1];
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n....";

    #[test]
    fn a_picture_is_a_file_that_nobody_outside_named() {
        let first = portrait(&[], "../Ana", JPEG).unwrap();
        assert_eq!(first, Portrait { name: "../Ana".into(), file: "face-00.jpg".into() });
        assert_eq!(portrait(&[first], "Bia", PNG).unwrap().file, "face-01.png");
    }

    #[test]
    fn only_a_jpeg_or_a_png_is_a_picture() {
        for other in [&b"<svg onload=x>"[..], b"GIF89a", b"\x89PNG", b"\xff\xd8", b""] {
            assert_eq!(portrait(&[], "Ana", other), None, "{other:?}");
        }
    }

    #[test]
    fn there_is_one_picture_of_each_and_an_end_to_them() {
        let mut kept: Vec<Portrait> = Vec::new();
        for i in 0..150 {
            kept.extend(portrait(&kept, &format!("Guest {i}"), JPEG));
        }
        assert_eq!((kept.len(), kept[99].file.as_str()), (100, "face-99.jpg"));
        assert_eq!(portrait(&kept[..1], "Guest 0", PNG), None, "the first one stays");
    }

    #[test]
    fn what_is_too_large_or_has_no_name_is_not_kept() {
        let of = |length: usize| [JPEG, &vec![0; length - JPEG.len()]].concat();
        assert!(portrait(&[], "Ana", &of(200 * 1024)).is_some());
        assert_eq!(portrait(&[], "Ana", &of(200 * 1024 + 1)), None);
        assert_eq!(portrait(&[], " ", JPEG), None);
        assert_eq!(portrait(&[], &"a".repeat(201), JPEG), None);
    }
}
