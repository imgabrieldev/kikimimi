//! How much of a recorded file is whole, after a crash can have left the end of it torn.
//!
//! An engine writes the header of an MP4 and then one self-contained fragment a second (`moof` and `mdat`). Players
//! disagree about a torn file, so it is cut back to the end of the last whole fragment. In a file of samples each has two
//! bytes, and with half of one there no other can come after it.

use super::recording::Track;

/// The size and kind of the box at an offset, from its first 16 bytes. `None` when it cannot be a box.
fn box_at(head: &[u8]) -> Option<(u64, [u8; 4])> {
    let size = u32::from_be_bytes(head.get(..4)?.try_into().ok()?);
    let kind: [u8; 4] = head.get(4..8)?.try_into().ok()?;
    let size = match size {
        1 => u64::from_be_bytes(head.get(8..16)?.try_into().ok()?),
        size => u64::from(size),
    };
    (size >= 8).then_some((size, kind))
}

/// How long the file of a track is without its torn end. `head` gives up to 16 bytes at an offset, so a file of hours is
/// walked without being read.
pub fn whole(track: &Track, length: u64, head: impl FnMut(u64) -> Vec<u8>) -> u64 {
    match track.extension() {
        "mp4" => whole_length(length, head),
        "pcm" => length / 2 * 2,
        _ => length,
    }
}

fn whole_length(length: u64, mut head: impl FnMut(u64) -> Vec<u8>) -> u64 {
    let (mut at, mut whole) = (0, 0);
    while at < length {
        let Some((size, kind)) = box_at(&head(at)) else { break };
        let Some(end) = at.checked_add(size).filter(|&end| end <= length) else { break };
        at = end;
        // A `moof` without its `mdat` has no pictures, so it does not count as an end.
        if &kind != b"moof" {
            whole = at;
        }
    }
    whole
}

#[cfg(test)]
mod tests {
    use super::super::huddle::Side;
    use super::*;

    fn boxed(kind: &[u8; 4], body: usize) -> Vec<u8> {
        let mut out = ((body + 8) as u32).to_be_bytes().to_vec();
        out.extend_from_slice(kind);
        out.resize(body + 8, 0);
        out
    }

    fn kept(file: &[u8]) -> u64 {
        whole_length(file.len() as u64, |at| file[at as usize..].iter().take(16).copied().collect())
    }

    #[test]
    fn a_torn_fragment_is_cut_wherever_the_tear_is() {
        let header = [boxed(b"ftyp", 16), boxed(b"moov", 100)].concat();
        let fragment = [boxed(b"moof", 40), boxed(b"mdat", 300)].concat();
        let one = [header.clone(), fragment.clone()].concat();
        let two = [one.clone(), fragment.clone()].concat();
        assert_eq!(kept(&two), two.len() as u64);
        for torn in 1..fragment.len() {
            assert_eq!(kept(&two[..one.len() + torn]), one.len() as u64, "torn after {torn} bytes");
        }
    }

    #[test]
    fn a_box_with_a_64_bit_size_is_followed() {
        let mut big = 1u32.to_be_bytes().to_vec();
        big.extend_from_slice(b"mdat");
        big.extend_from_slice(&24u64.to_be_bytes());
        big.resize(24, 0);
        assert_eq!(kept(&[big.clone(), big].concat()), 48);
    }

    #[test]
    fn a_sample_is_whole_or_gone() {
        let own = Track::of_side(Side::User, "own".into(), 48_000, 0);
        let kept = |length| whole(&own, length, |_| Vec::new());
        assert_eq!([0, 1, 2, 7, 96_000].map(kept), [0, 0, 2, 6, 96_000]);
        let webm = Track { mime: "audio/webm".into(), ..own.clone() };
        assert_eq!(whole(&webm, 7, |_| Vec::new()), 7, "nobody here knows how one of these is made");
    }

    #[test]
    fn what_is_not_an_mp4_has_no_whole_part() {
        assert_eq!(kept(b"\0\0\0\0garbage that never ends"), 0);
        assert_eq!(kept(b""), 0);
    }
}
