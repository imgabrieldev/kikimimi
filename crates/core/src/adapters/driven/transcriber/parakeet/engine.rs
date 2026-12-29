//! The engine, a process of its own that writes down one piece of sound after another:
//!
//! ```text
//! samples ─ ear ─ encoder ─ a row of numbers for each step ─ decoder ─ tokens, each with its time ─ words
//! ```

use std::error::Error;
use std::fs;
use std::io::{self, Read, Write};
use std::path::Path;
use std::thread;

use ort::environment::Environment;
use ort::session::builder::{AutoDevicePolicy, GraphOptimizationLevel};
use ort::session::Session;
use ort::value::TensorRef;
use ort::LoadDynamicError;

use super::super::listening::Answer;
use super::files::{library_name, DECODER, EAR, ENCODER, VOCABULARY};
use crate::domain::speech::Word;
use crate::domain::OffsetMs;

/// How much of the sound is in one of the model's steps.
const STEP_MS: OffsetMs = 80;
/// The shape of each of the two arrays in which the decoder keeps what was said before.
const MEMORY: [usize; 3] = [2, 1, 640];
/// More tokens than this in one step come from a decoder that got stuck.
const MOST_IN_A_STEP: usize = 10;
/// The token for nothing said.
const NOTHING: &str = "<blk>";
/// What a token begins with that begins a word.
const WORD_MARK: char = '▁';
/// These are written and not spoken.
const SILENT: &str = ".,:?!¿¡-'";

type Failure = Box<dyn Error>;

/// All that the engine is: words for each piece that comes in, until no more come. `home` has the model.
pub fn serve(home: &Path) -> Result<(), String> {
    answer_all(home, io::stdin().lock(), io::stdout().lock()).map_err(|error| last_words(&error.to_string(), home))
}

/// On one line, since whoever started it looks at the last one. ⚠️ Only the beginning of that is kept, and a system can
/// write out where a library is more than once before it says what is wrong with it.
fn last_words(error: &str, home: &Path) -> String {
    error.replace(&format!("{}/", home.display()), "").replace('\n', " ")
}

fn answer_all(home: &Path, mut pieces: impl Read, mut answers: impl Write) -> Result<(), Failure> {
    let mut model = Model::load(home)?;
    while let Some(samples) = next_piece(&mut pieces)? {
        let answer = Answer { words: model.words(&samples)? };
        writeln!(answers, "{}", serde_json::to_string(&answer)?)?;
        answers.flush()?;
    }
    Ok(())
}

/// How many samples there are comes first, and then all of them. `None` when there is no other piece.
fn next_piece(pieces: &mut impl Read) -> io::Result<Option<Vec<f32>>> {
    let mut count = [0; 4];
    match pieces.read_exact(&mut count) {
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        read => read?,
    }
    let mut samples = vec![0; u32::from_le_bytes(count) as usize * 2];
    pieces.read_exact(&mut samples)?;
    let (samples, _) = samples.as_chunks::<2>();
    Ok(Some(samples.iter().map(|sample| f32::from(i16::from_le_bytes(*sample)) / 32_768.0).collect()))
}

struct Model {
    ear: Session,
    encoder: Session,
    decoder: Decoder,
    /// Every token, at the place that is its number.
    vocabulary: Vec<String>,
}

impl Model {
    fn load(home: &Path) -> Result<Self, Failure> {
        let library = library_name().ok_or("there is no engine for this kind of computer")?;
        // `ort` looks for any other path beside the program.
        let library = std::path::absolute(home.join(library))?;
        let environment = ort::init_from(library).map_err(why_not_loaded)?.with_name("kikimimi").with_telemetry(false);
        let environment = environment.build()?;
        let vocabulary = fs::read_to_string(home.join(VOCABULARY)).map_err(|error| format!("{VOCABULARY}: {error}"))?;
        let vocabulary: Vec<String> =
            vocabulary.lines().filter_map(|line| Some(line.rsplit_once(' ')?.0.to_string())).collect();
        let nothing = vocabulary.iter().position(|token| token == NOTHING).ok_or("the vocabulary has no end")?;
        let threads = threads(thread::available_parallelism().map_or(1, |all| all.get()));
        let open = |name: &str, threads| session(&environment, &home.join(name), threads);
        Ok(Self {
            ear: open(EAR, 1)?,
            encoder: open(ENCODER, threads)?,
            decoder: Decoder { session: open(DECODER, 1)?, tokens: vocabulary.len(), nothing },
            vocabulary,
        })
    }

    fn words(&mut self, samples: &[f32]) -> Result<Vec<Word>, Failure> {
        let count = [samples.len() as i64];
        let heard = self.ear.run(ort::inputs![
            "waveforms" => TensorRef::from_array_view(([1, samples.len()], samples))?,
            "waveforms_lens" => TensorRef::from_array_view(([1], &count[..]))?,
        ])?;
        let encoded = self.encoder.run(ort::inputs![
            "audio_signal" => &heard["features"],
            "length" => &heard["features_lens"],
        ])?;
        let (shape, rows) = encoded["outputs"].try_extract_tensor::<f32>()?;
        let (_, steps) = encoded["encoded_lengths"].try_extract_tensor::<i64>()?;
        // It has all of one number for every step, then all of the next, and room for more steps than there are.
        let room = shape[2] as usize;
        let row = |step: usize| rows.iter().skip(step).step_by(room).copied().collect::<Vec<f32>>();
        let (nothing, mut before) = (self.decoder.nothing, self.decoder.nothing_before());
        let said = walk(steps[0] as usize, nothing, |step| self.decoder.likeliest(&row(step), &mut before))?;
        let token = |said: &Said| Token {
            text: &self.vocabulary[said.token],
            start: said.step as OffsetMs * STEP_MS,
            end: (said.step + said.length) as OffsetMs * STEP_MS,
            is_sure: said.is_sure,
        };
        let tokens: Vec<_> = said.iter().map(token).collect();
        Ok(if is_speech(&tokens) { words(&tokens) } else { Vec::new() })
    }
}

/// How many of the computer's to use.
fn threads(all: usize) -> usize {
    (all / 2).clamp(1, 4)
}

/// What the system says of it. `ort` says only that it did not work.
fn why_not_loaded(error: LoadDynamicError) -> String {
    match &error {
        LoadDynamicError::Dlopen { error, .. } => error.source().map_or(error.to_string(), ToString::to_string),
        error => error.to_string(),
    }
}

fn session(environment: &Environment, model: &Path, threads: usize) -> Result<Session, Failure> {
    let session = Session::builder(environment)?
        .with_optimization_level(GraphOptimizationLevel::Level3)?
        .with_intra_threads(threads)?
        // ⚠️ Without this `ort` asks for the most efficient device there is, and a Mac has some that are not the
        // processor. The words of this model are known to be right on the processor alone.
        .with_auto_device(AutoDevicePolicy::PreferCPU)?
        .commit_from_file(model)?;
    Ok(session)
}

/// What was said before in the same piece: the last token, and what the decoder made of all of them.
struct Before {
    last: usize,
    memory: [Vec<f32>; 2],
}

struct Decoder {
    session: Session,
    /// How many tokens there are. After them come the lengths a token can have.
    tokens: usize,
    nothing: usize,
}

impl Decoder {
    /// As it is where a piece begins.
    fn nothing_before(&self) -> Before {
        Before { last: self.nothing, memory: [(); 2].map(|()| vec![0.0; MEMORY.iter().product()]) }
    }

    /// The token that is likeliest at a step after all that was said before, how many steps long it is, and whether it
    /// is sure.
    fn likeliest(&mut self, row: &[f32], before: &mut Before) -> Result<(usize, usize, bool), Failure> {
        let outputs = self.session.run(ort::inputs![
            "encoder_outputs" => TensorRef::from_array_view(([1, row.len(), 1], row))?,
            "targets" => TensorRef::from_array_view(([1, 1], &[before.last as i32][..]))?,
            "target_length" => TensorRef::from_array_view(([1], &[1_i32][..]))?,
            "input_states_1" => TensorRef::from_array_view((MEMORY, &before.memory[0][..]))?,
            "input_states_2" => TensorRef::from_array_view((MEMORY, &before.memory[1][..]))?,
        ])?;
        let (_, scores) = outputs["outputs"].try_extract_tensor::<f32>()?;
        let (tokens, lengths) = scores.split_at(self.tokens);
        let best = |scores: &[f32]| (0..scores.len()).max_by(|a, b| scores[*a].total_cmp(&scores[*b])).unwrap_or(0);
        let token = best(tokens);
        if token != self.nothing {
            before.last = token;
            for (memory, name) in before.memory.iter_mut().zip(["output_states_1", "output_states_2"]) {
                memory.copy_from_slice(outputs[name].try_extract_tensor::<f32>()?.1);
            }
        }
        Ok((token, best(lengths), is_sure(tokens, token)))
    }
}

/// Whether it is likelier than all the others together. Their scores are logarithms.
fn is_sure(scores: &[f32], token: usize) -> bool {
    scores.iter().map(|score| (score - scores[token]).exp()).sum::<f32>() < 2.0
}

struct Said {
    token: usize,
    step: usize,
    /// In steps. Two tokens can share one.
    length: usize,
    is_sure: bool,
}

/// Goes through the steps of a sound and takes what is likeliest at each. A token says itself how far it goes.
fn walk(
    steps: usize,
    nothing: usize,
    mut likeliest: impl FnMut(usize) -> Result<(usize, usize, bool), Failure>,
) -> Result<Vec<Said>, Failure> {
    let mut said = Vec::new();
    let (mut step, mut here) = (0, 0);
    while step < steps {
        let (token, length, is_sure) = likeliest(step)?;
        if token != nothing {
            said.push(Said { token, step, length, is_sure });
            here += 1;
        }
        if length > 0 || token == nothing || here == MOST_IN_A_STEP {
            step += length.max(1);
            here = 0;
        }
    }
    Ok(said)
}

/// A piece of a word, as the vocabulary has it.
struct Token<'a> {
    text: &'a str,
    start: OffsetMs,
    end: OffsetMs,
    is_sure: bool,
}

/// Whether the model is sure how at least one of the words begins. It makes words of a noise too, and it is sure of how
/// they go on all the same: after `Ye` comes `ah`, whatever there was to hear.
fn is_speech(tokens: &[Token]) -> bool {
    tokens.iter().any(|token| token.is_sure && token.text.starts_with(WORD_MARK))
}

/// What the tokens spell. ⚠️ A full stop counts as long as the silence it stands in, and comes late: with its time a
/// word would seem to last until the next one, and nobody could tell where somebody stopped.
fn words(tokens: &[Token]) -> Vec<Word> {
    let mut words: Vec<Word> = Vec::new();
    // `<unk>`, `<|pt|>` and the like are notes of the model.
    for token in tokens.iter().filter(|token| !token.text.starts_with('<')) {
        let text = token.text.trim_start_matches(WORD_MARK);
        if text.len() < token.text.len() || words.is_empty() {
            words.push(Word { start: token.start, end: token.start, text: String::new() });
        }
        if let Some(word) = words.last_mut() {
            word.text.push_str(text);
            if is_spoken(text) {
                word.end = token.end;
            }
        }
    }
    let mut spoken: Vec<Word> = Vec::new();
    for word in words {
        match spoken.last_mut() {
            _ if is_spoken(&word.text) => spoken.push(word),
            // A dash that stands alone goes with the word before it.
            Some(before) if !word.text.is_empty() => before.text += &format!(" {}", word.text),
            _ => {}
        }
    }
    spoken
}

fn is_spoken(text: &str) -> bool {
    text.chars().any(|letter| !SILENT.contains(letter))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Out of `(token, when it begins, when it ends)`: `text start-end`, for each word.
    fn spelled(tokens: &[(&str, OffsetMs, OffsetMs)]) -> Vec<String> {
        let token = |&(text, start, end)| Token { text, start, end, is_sure: true };
        let tokens: Vec<_> = tokens.iter().map(token).collect();
        words(&tokens).iter().map(|word| format!("{} {}-{}", word.text, word.start, word.end)).collect()
    }

    #[test]
    fn a_word_goes_from_its_mark_to_the_next_one() {
        let tokens =
            [("▁cer", 1280, 1440), ("ve", 1440, 1600), ("ja", 1600, 1760), ("▁loc", 1840, 1920), ("al", 1920, 2000)];
        assert_eq!(spelled(&tokens), ["cerveja 1280-1760", "local 1840-2000"]);
        assert_eq!(spelled(&tokens[1..]), ["veja 1440-1760", "local 1840-2000"], "the first needs no mark");
        assert_eq!(spelled(&[]), [""; 0]);
    }

    #[test]
    fn a_full_stop_is_in_the_word_before_it_and_the_silence_after_the_word_is_not() {
        let tokens = [("▁bol", 0, 240), ("as", 240, 400), (".", 1200, 1520), ("▁E", 1520, 1600), (",", 1600, 1840)];
        assert_eq!(spelled(&tokens), ["bolas. 0-400", "E, 1520-1600"]);
        for mark in [".", ",", ":", "?", "!", "¿", "¡", "-", "'"] {
            assert_eq!(spelled(&[("▁E", 0, 80), (mark, 80, 320)]), [format!("E{mark} 0-80")]);
        }
    }

    #[test]
    fn a_number_is_one_word_with_all_that_is_in_it() {
        let tokens =
            [("▁", 0, 80), ("1", 80, 240), (",", 240, 320), ("5", 320, 480), ("%", 480, 560), ("▁de", 560, 640)];
        assert_eq!(spelled(&tokens), ["1,5% 0-560", "de 560-640"]);
        assert_eq!(spelled(&[("▁sk", 0, 80), ("i", 80, 160), ("-", 160, 160), ("b", 160, 240)]), ["ski-b 0-240"]);
    }

    #[test]
    fn what_nobody_spoke_is_no_word() {
        let tokens = [
            ("<|pt|>", 0, 80),
            ("▁Sim", 80, 160),
            ("<unk>", 160, 240),
            ("▁", 240, 320),
            ("▁-", 320, 400),
            ("▁não", 400, 480),
        ];
        assert_eq!(spelled(&tokens), ["Sim - 80-160", "não 400-480"]);
        assert_eq!(spelled(&[(".", 0, 80), ("▁-", 80, 160)]), [""; 0]);
    }

    #[test]
    fn a_noise_is_no_speech_however_sure_the_end_of_its_word_is() {
        let token = |(text, is_sure)| Token { text, start: 0, end: 80, is_sure };
        assert!(!is_speech(&[("▁Ye", false), ("ah", true), (".", true)].map(token)));
        assert!(is_speech(&[("▁Si", true), ("m", false), (".", false)].map(token)));
        assert!(is_speech(&[("▁Não", false), ("▁sei", true)].map(token)), "a sure word is enough for all of them");
        assert!(!is_speech(&[]));
    }

    #[test]
    fn a_token_is_sure_when_it_is_likelier_than_all_the_others_together() {
        let score = |chances: &[f32]| chances.iter().map(|chance| chance.ln()).collect::<Vec<_>>();
        assert!(is_sure(&score(&[0.24, 0.51, 0.25]), 1));
        assert!(!is_sure(&score(&[0.26, 0.49, 0.25]), 1));
    }

    /// Goes through ten steps in which these are the likeliest, one after the other, and then nothing any more.
    fn walked(likeliest: &[(usize, usize)]) -> Vec<(usize, usize, usize)> {
        let mut likeliest = likeliest.iter().copied();
        let likeliest = |_| {
            let (token, length) = likeliest.next().unwrap_or((0, 1));
            Ok((token, length, true))
        };
        let said = walk(10, 0, likeliest).unwrap();
        said.iter().map(|said| (said.token, said.step, said.length)).collect()
    }

    #[test]
    fn a_token_says_how_far_it_goes_and_two_can_be_in_one_step() {
        assert_eq!(walked(&[(7, 2), (0, 3), (8, 0), (9, 1), (6, 4)]), [(7, 0, 2), (8, 5, 0), (9, 5, 1), (6, 6, 4)]);
        assert_eq!(
            walked(&[(0, 0), (0, 0), (7, 1)]),
            [(7, 2, 1)],
            "silence goes on even when it says that it does not"
        );
    }

    #[test]
    fn a_decoder_that_gets_stuck_is_taken_to_the_next_step() {
        let stuck = walked(&[(7, 0); 1000]);
        assert_eq!(stuck.len(), 10 * MOST_IN_A_STEP);
        assert_eq!(stuck[MOST_IN_A_STEP], (7, 1, 0));
    }

    #[test]
    fn half_of_the_computer_is_for_everybody_else_and_four_threads_are_enough() {
        assert_eq!([1, 2, 3, 4, 8, 10, 64].map(threads), [1, 1, 1, 2, 4, 4, 4]);
    }

    #[test]
    fn what_went_wrong_is_on_one_line_that_does_not_say_where_everything_is() {
        let said = "dlopen(/Users/ana/speech/lib.dylib): tried: '/Users/ana/speech/lib.dylib' (not valid)\nand more";
        let last = last_words(said, Path::new("/Users/ana/speech"));
        assert_eq!(last, "dlopen(lib.dylib): tried: 'lib.dylib' (not valid) and more");
    }

    #[test]
    fn pieces_come_one_after_the_other_until_there_are_no_more() {
        let mut input = &[2, 0, 0, 0, 0, 0x80, 0, 0x40, 0, 0, 0, 0, 1, 0, 0, 0, 0][..];
        assert_eq!(next_piece(&mut input).unwrap(), Some(vec![-1.0, 0.5]));
        assert_eq!(next_piece(&mut input).unwrap(), Some(vec![]));
        assert!(next_piece(&mut input).is_err(), "a piece that was cut is none");
        assert_eq!(next_piece(&mut &[][..]).unwrap(), None);
    }
}
