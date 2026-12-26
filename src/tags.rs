//! The things a picture can show, by name: some ten thousand words, and the
//! direction the model gives each. `examples/tags.rs` makes `data/tags.bin`.

use crate::eye::{Way, SIZE};
use std::collections::HashMap;
use std::sync::OnceLock;

static WORDS: &str = include_str!("../data/tags.txt");
/// For each word how much it is held back, and its direction.
static WAYS: &[u8] = include_bytes!("../data/tags.bin");
const ONE: usize = 4 + SIZE;

/// How much a picture has to look like a word, and how much less a part does
/// that it is cut in, in two, three or four.
const LIKE: f32 = 0.085;
const PARTS: [f32; 4] = [0.0, 0.004, 0.006, 0.008];
/// As sure as it gets.
const SURE: f32 = 0.16;
/// More tags than this say nothing.
const MOST: usize = 250;

/// The words, and whether each is a rare one (`~` in the file).
pub fn lines() -> impl Iterator<Item = (&'static str, bool)> {
    WORDS.lines().map(|l| l.strip_prefix('~').map_or((l, false), |w| (w, true)))
}

/// Some words are like any picture, and rare ones are seldom meant.
pub fn held(usual: f32, rare: bool) -> f32 {
    0.25 * usual + if rare { 0.02 } else { 0.0 }
}

/// Another number for other words, or other directions of them.
pub fn made() -> u64 {
    WORDS.bytes().chain(WAYS.iter().copied()).fold(u64::from(LIKE.to_bits()), |h, b| (h ^ u64::from(b)).wrapping_mul(0x100000001b3))
}

fn all() -> &'static [&'static str] {
    static ALL: OnceLock<Vec<&'static str>> = OnceLock::new();
    ALL.get_or_init(|| lines().map(|l| l.0).collect())
}

/// The words that are not rare: what people look for.
pub fn common() -> impl Iterator<Item = &'static str> {
    lines().filter(|l| !l.1).flat_map(|l| parts(l.0)).filter(|w| w.len() > 3)
}

fn parts(tag: &str) -> impl Iterator<Item = &str> {
    tag.split(|c: char| !c.is_alphanumeric())
}

/// Of one of them.
fn one(w: &str) -> &str {
    w.strip_suffix("es").filter(|s| s.ends_with(['s', 'x', 'h'])).or(w.strip_suffix('s').filter(|w| w.len() > 2 && !w.ends_with('s'))).unwrap_or(w)
}

/// The tags with this word in them, one or many of it; if there are none,
/// those with a word that begins like it.
pub fn with(word: &str) -> Vec<&'static str> {
    let some = |f: &dyn Fn(&str) -> bool| all().iter().copied().filter(|t| parts(t).any(f)).collect::<Vec<_>>();
    if word.is_empty() {
        return vec![];
    }
    let whole = some(&|w| one(w) == one(word));
    if whole.is_empty() && word.chars().count() > 2 { some(&|w| w.starts_with(word)) } else { whole }
}

/// What a picture shows, the surest first, and how sure that is (0 to 1).
/// `ways`: of the whole picture, and of its 4, 9 and 16 parts.
pub fn of(ways: &[Way]) -> Vec<(&'static str, f32)> {
    let mut out: Vec<(&str, f32)> = vec![];
    for (tag, b) in all().iter().zip(WAYS.chunks_exact(ONE)) {
        let held = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        let long = b[4..].iter().map(|n| i32::from(*n as i8).pow(2)).sum::<i32>() as f32;
        let like = |w: &Way| w.iter().zip(&b[4..]).map(|(a, b)| a * f32::from(*b as i8)).sum::<f32>() / long.sqrt().max(1.0);
        let best = ways.iter().enumerate().map(|(i, w)| like(w) - PARTS[match i { 0 => 0, 1..=4 => 1, 5..=13 => 2, _ => 3 }]).fold(-1.0, f32::max) - held;
        if best >= LIKE {
            out.push((tag, ((best - LIKE) / (SURE - LIKE)).min(1.0)));
        }
    }
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    out.truncate(MOST);
    // somebody who looks for a person means the skater too
    let mut kinds: HashMap<&str, f32> = HashMap::new();
    for (kind, of) in KINDS {
        for (_, sure) in out.iter().filter(|t| of.contains(&t.0)) {
            let e = kinds.entry(kind).or_insert(0.0);
            *e = e.max(*sure);
        }
    }
    for (kind, sure) in kinds {
        if !out.iter().any(|t| t.0 == kind) {
            out.push((kind, sure));
        }
    }
    out.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));
    out
}

#[rustfmt::skip]
const KINDS: [(&str, &[&str]); 3] = [
    ("person", &["man", "woman", "boy", "girl", "child", "baby", "toddler", "couple", "crowd", "family", "pedestrian", "hiker", "cyclist", "skateboarder", "skater", "skier", "snowboarder", "surfer", "swimmer", "runner", "football player", "soccer player", "tennis player", "baseball player", "basketball player", "player", "chef", "bride", "groom", "musician", "guitarist", "singer", "dancer", "farmer", "fisherman", "policeman", "firefighter", "soldier", "nurse", "doctor", "student", "tourist", "spectator", "grandfather", "grandmother", "father", "mother"]),
    ("animal", &["dog", "cat", "puppy", "kitten", "horse", "cow", "sheep", "goat", "pig", "bird", "chicken", "duck", "elephant", "giraffe", "zebra", "lion", "tiger", "bear", "polar bear", "monkey", "rabbit", "squirrel", "deer", "fish", "fox", "wolf", "camel", "kangaroo", "koala", "panda", "seal", "dolphin", "whale", "shark", "parrot", "owl", "eagle", "penguin", "swan", "seagull", "pigeon"]),
    ("vehicle", &["car", "suv", "truck", "bus", "van", "taxi", "motorcycle", "motorbike", "tractor", "train", "pickup truck", "minivan", "sports car", "convertible", "ambulance", "fire truck", "double-decker bus", "race car", "police car"]),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_and_their_ways() {
        assert_eq!(WAYS.len(), all().len() * ONE, "make data/tags.bin again");
        assert!(with("bench").contains(&"park bench") && with("benches").contains(&"bench"));
        assert!(!with("cat").contains(&"cattle") && with("bicycl").contains(&"bicycle"));
        assert!(with("glass").contains(&"glass") && with("qqq").is_empty() && with("").is_empty());
        let known = |k: &str| all().contains(&k);
        for (kind, of) in KINDS {
            assert!(known(kind), "{kind}");
            assert!(of.iter().filter(|t| known(t)).count() * 10 > of.len() * 8, "{kind}: {:?}", of.iter().filter(|t| !known(t)).collect::<Vec<_>>());
        }
    }
}
