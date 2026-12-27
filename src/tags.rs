//! What a picture shows, in words. First what kind of picture it is, as each
//! has a model of its own: RAM++ knows photos, PixAI Tagger drawings, and who
//! is in them. Both were taught to name things, so what they say is there.

use crate::eye::{dot, Side, Way};
use image::RgbImage;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// A word and from where on it counts, for each number of RAM++.
static PHOTO: &str = include_str!("../data/photo.txt");
/// For each number of PixAI Tagger: made by `data/drawn.py`, which says how.
static DRAWN: &str = include_str!("../data/drawn.txt");

pub type Tag = (&'static str, f32);

/// From where on words, somebody, and what they are from count. (The makers
/// say 0.17, 0.27 and 0.24, for as many as possible; a wrong name is worse
/// than none.)
const THING: f32 = 0.35;
const SOMEBODY: f32 = 0.45;
const FROM: f32 = 0.45;
/// More of what a small part of a photo shows is wrong.
const PART: f32 = 0.05;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    Photo,
    /// anime, games, cartoons, paintings
    Drawn,
    /// a screen or a page, on which there can be anything
    Screen,
}

struct Lists {
    photo: Vec<(&'static str, f32)>,
    drawn: Vec<&'static str>,
    /// each once, its words as they are looked for, and whether it is a name
    all: Vec<(&'static str, Vec<String>, bool)>,
    names: HashSet<&'static str>,
}

fn lists() -> &'static Lists {
    static ALL: OnceLock<Lists> = OnceLock::new();
    ALL.get_or_init(|| {
        let photo: Vec<_> = PHOTO.lines().filter_map(|l| l.split_once('\t')).map(|(w, n)| (w, n.trim().parse().unwrap_or(1.0))).collect();
        let drawn: Vec<_> = DRAWN.lines().collect();
        let mut all: Vec<&str> = photo.iter().map(|p| p.0).chain(drawn.iter().flat_map(|l| names(l))).chain(KINDS.iter().map(|k| k.0)).chain(SORTS.iter().flat_map(|s| s.1.iter().copied())).collect();
        all.sort();
        all.dedup();
        let names: HashSet<_> = drawn.iter().filter(|l| l.starts_with(['!', '='])).flat_map(|l| names(l)).collect();
        let all = all.into_iter().map(|t| (t, parts(t).map(|w| short(one(&w))).collect(), names.contains(t))).collect();
        Lists { photo, drawn, all, names }
    })
}

/// The tags of a line of `drawn.txt`; none for most of them.
fn names(line: &'static str) -> impl Iterator<Item = &'static str> {
    line.trim_start_matches(['!', '=']).split('|').filter(|n| !n.is_empty())
}

/// Another number for other words or other limits.
pub fn made() -> u64 {
    let limits = [THING, SOMEBODY, FROM, PART].map(f32::to_bits).into_iter().flat_map(u32::to_le_bytes);
    PHOTO.bytes().chain(DRAWN.bytes()).chain(limits).fold(0xcbf29ce484222325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100000001b3))
}

/// What people look for, without names.
pub fn common() -> impl Iterator<Item = &'static str> {
    let l = lists();
    let things = l.drawn.iter().copied().filter(|l| !l.starts_with(['!', '=']));
    l.photo.iter().map(|p| p.0).chain(things).flat_map(|t| t.split(|c: char| !c.is_alphanumeric())).filter(|w| w.len() > 3)
}

fn parts(tag: &str) -> impl Iterator<Item = String> + '_ {
    tag.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase)
}

/// Of one of them.
fn one(w: &str) -> &str {
    w.strip_suffix("es").filter(|s| s.ends_with(['s', 'x', 'h'])).or(w.strip_suffix('s').filter(|w| w.len() > 2 && !w.ends_with('s'))).unwrap_or(w)
}

/// Gojou, Gojoo or Gojo; Yuuji or Yuji.
fn short(w: &str) -> String {
    w.replace("ou", "o").replace("oo", "o").replace("uu", "u")
}

/// The tags with this word in them, one or many of it; if there are none,
/// those with a word that begins like it.
pub fn with(word: &str) -> Vec<&'static str> {
    let some = |f: &dyn Fn(&str) -> bool| lists().all.iter().filter(|t| t.1.iter().any(|w| f(w))).map(|t| t.0).collect::<Vec<_>>();
    if word.is_empty() {
        return vec![];
    }
    let word = word.to_lowercase();
    let this = short(one(&word));
    // (food is not fod, but both are looked for as that)
    let whole: Vec<_> = some(&|w| w == this).into_iter().filter(|t| parts(t).any(|w| one(&w) == one(&word)) || is_name(t)).collect();
    if whole.is_empty() && word.chars().count() > 2 {
        let begins = short(&word);
        // (there are so many names that one begins like any short word)
        return some(&|w| w.starts_with(&begins)).into_iter().filter(|t| parts(t).any(|w| w.starts_with(&word)) && !is_name(t) || is_name(t) && word.chars().count() > 3).collect();
    }
    whole
}

/// Of somebody, or of what they are from.
pub fn is_name(tag: &str) -> bool {
    lists().names.contains(tag)
}

/// The surest of each, the surest first.
fn best(all: impl IntoIterator<Item = Tag>) -> Vec<Tag> {
    let mut of: HashMap<&str, f32> = HashMap::new();
    for (tag, sure) in all {
        let e = of.entry(tag).or_insert(sure);
        *e = e.max(sure);
    }
    let mut out: Vec<Tag> = of.into_iter().collect();
    // somebody who looks for an animal means the dog too
    for (kind, of) in KINDS {
        let sure = out.iter().filter(|t| of.contains(&t.0)).fold(0.0, |m: f32, t| m.max(t.1));
        if sure > 0.0 && !out.iter().any(|t| t.0 == kind) {
            out.push((kind, sure));
        }
    }
    // who it is comes first
    out.sort_by(|a, b| is_name(b.0).cmp(&is_name(a.0)).then(b.1.total_cmp(&a.1)).then(a.0.cmp(b.0)));
    out
}

fn of_photo(said: &[f32], more: f32) -> impl Iterator<Item = Tag> + '_ {
    lists().photo.iter().zip(said).filter_map(move |((tag, from), n)| {
        let n = 1.0 / (1.0 + (-n).exp());
        (n >= from + more).then(|| (*tag, (0.4 + 1.6 * (n - from)).min(1.0)))
    })
}

fn of_drawn(said: &[f32], things: bool) -> impl Iterator<Item = Tag> + '_ {
    lists().drawn.iter().zip(said).filter(move |(l, n)| {
        let from = match l.as_bytes().first() {
            Some(b'!') => SOMEBODY,
            Some(b'=') => FROM,
            _ => THING,
        };
        **n >= from && (things || from != THING)
    }).flat_map(|(l, n)| names(l).map(|t| (t, *n)))
}

/// The kinds of pictures: what the likeness is measured with, and the tags
/// that this gives.
#[rustfmt::skip]
const SORTS: [(Sort, &[&str], &[&str]); 3] = [
    (Sort::Photo, &["photo"], &["a photo taken with a camera", "a photo of people in real life", "a photo of a place outdoors", "a photo of an object", "a photo of an animal"]),
    (Sort::Drawn, &["drawing"], &["an anime drawing", "an anime girl", "a cartoon character", "a character from a video game", "an illustration", "a painting", "a manga page"]),
    (Sort::Screen, &["screenshot"], &["a screenshot of a computer program", "a screenshot of a website", "a scanned page with text", "a screenshot of a phone", "an icon or a logo", "a chart or a diagram"]),
];

/// The words of [`SORTS`], one after another, for `examples/sorts.rs`.
pub fn sorts() -> impl Iterator<Item = &'static str> {
    SORTS.iter().flat_map(|s| s.2.iter().copied())
}

static SORT_WAYS: &[u8] = include_bytes!("../data/sorts.bin");

/// How much it is of each kind; together 1.
pub fn how(way: &Way) -> [f32; 3] {
    let mut ways = SORT_WAYS.chunks_exact(4 * crate::eye::SIZE);
    let mut out = SORTS.map(|s| {
        let like = |b: &[u8]| dot(way, b.chunks_exact(4).map(|n| f32::from_le_bytes([n[0], n[1], n[2], n[3]])));
        ways.by_ref().take(s.2.len()).map(like).fold(f32::MIN, f32::max)
    });
    let most = out.iter().copied().fold(f32::MIN, f32::max);
    out.iter_mut().for_each(|n| *n = ((*n - most) * 100.0).exp());
    let all: f32 = out.iter().sum();
    out.map(|n| n / all)
}

/// Of 160 photos none was less of a photo than this, and of 40 drawings none
/// more than 0.01.
const A_PHOTO: f32 = 0.18;

pub fn sort([photo, drawn, screen]: [f32; 3]) -> Sort {
    if photo >= A_PHOTO {
        Sort::Photo
    } else if drawn >= screen {
        Sort::Drawn
    } else {
        Sort::Screen
    }
}

/// Which models to ask: also the other one for a photo of something drawn, and
/// for a screen, where there can be both.
fn asks(sort: Sort, [_, drawn, screen]: [f32; 3]) -> (bool, bool) {
    (sort != Sort::Drawn || screen > 0.1, sort != Sort::Photo || drawn > 0.2)
}

/// What a picture shows, the surest first, and how sure that is (0 to 1).
/// `ask` runs the model of a side on a picture, or says that there is none.
pub fn of(p: &RgbImage, parts: &[RgbImage], how: [f32; 3], ask: &mut dyn FnMut(Side, &RgbImage) -> Result<Option<Vec<f32>>, String>) -> Result<Vec<Tag>, String> {
    let sort = sort(how);
    let (photo, drawn) = asks(sort, how);
    let mut out: Vec<Tag> = vec![];
    if photo {
        if let Some(said) = ask(Side::Photo, p)? {
            out.extend(of_photo(&said, 0.0));
        }
        // what is small in it
        for part in parts.iter().filter(|_| sort == Sort::Photo) {
            if let Some(said) = ask(Side::Photo, part)? {
                out.extend(of_photo(&said, PART));
            }
        }
    }
    if drawn {
        if let Some(said) = ask(Side::Drawn, p)? {
            // of a photo or a screen it knows who is on it, and little more
            out.extend(of_drawn(&said, sort == Sort::Drawn));
        }
    }
    out.extend(SORTS.iter().find(|s| s.0 == sort).into_iter().flat_map(|s| s.1).map(|t| (*t, 0.4)));
    Ok(best(out))
}

#[rustfmt::skip]
const KINDS: [(&str, &[&str]); 3] = [
    ("person", &["man", "woman", "boy", "girl", "boys", "girls", "child", "baby", "toddler", "couple", "crowd", "family", "pedestrian", "hiker", "skateboarder", "skater", "skier", "snowboarder", "surfer", "swimmer", "runner", "football player", "tennis player", "baseball player", "basketball player", "player", "chef", "bride", "groom", "musician", "guitarist", "singer", "dancer", "farmer", "fisherman", "officer", "policewoman", "fireman", "soldier", "nurse", "doctor", "student", "tourist", "spectator"]),
    ("animal", &["dog", "cat", "horse", "cow", "sheep", "goat", "pig", "bird", "chicken", "duck", "elephant", "giraffe", "zebra", "lion", "tiger", "bear", "polar bear", "monkey", "rabbit", "squirrel", "deer", "fish", "fox", "wolf", "camel", "kangaroo", "koala", "panda", "seal", "dolphin", "whale", "shark", "parrot", "owl", "eagle", "penguin", "swan", "seagull", "pigeon"]),
    ("vehicle", &["car", "suv", "truck", "bus", "van", "taxi", "motorcycle", "motorbike", "tractor", "train", "minivan", "sports car", "convertible", "ambulance", "fire truck", "race car", "police car"]),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_for_what_is_seen() {
        let l = lists();
        assert_eq!((l.photo.len(), l.drawn.len()), (4585, 30877));
        assert_eq!(SORT_WAYS.len(), sorts().count() * 4 * crate::eye::SIZE, "make data/sorts.bin again");
        assert!(with("benches").contains(&"bench") && with("bicycl").contains(&"bicycle"));
        assert!(!with("cat").contains(&"cattle") && with("glass").contains(&"glass"));
        assert!(with("qqq").is_empty() && with("").is_empty());
        for (kind, of) in KINDS {
            assert!(of.iter().all(|t| l.all.iter().any(|a| a.0 == *t)), "{kind}: {:?}", of.iter().filter(|t| !l.all.iter().any(|a| a.0 == **t)).collect::<Vec<_>>());
        }
    }

    #[test]
    fn who_is_asked() {
        let ask = |how| (sort(how), asks(sort(how), how));
        assert_eq!(ask([0.9, 0.05, 0.05]), (Sort::Photo, (true, false)));
        // a photo of a poster; a picture book; a drawing on a page; a program
        assert_eq!(ask([0.3, 0.7, 0.0]), (Sort::Photo, (true, true)));
        assert_eq!(ask([0.0, 0.98, 0.02]), (Sort::Drawn, (false, true)));
        assert_eq!(ask([0.0, 0.78, 0.22]), (Sort::Drawn, (true, true)));
        assert_eq!(ask([0.0, 0.1, 0.9]), (Sort::Screen, (true, true)));
    }

    #[test]
    fn somebody_by_any_spelling() {
        for (typed, is) in [("lumine", "Lumine"), ("gojo", "Gojo Satoru"), ("satoru", "Gojo Satoru"), ("yuuji", "Itadori Yuji"), ("miku", "Hatsune Miku"), ("yaiba", "Kimetsu no Yaiba"), ("slayer", "Demon Slayer"), ("genshin", "Genshin Impact")] {
            assert!(with(typed).contains(&is), "{typed}: {:?}", with(typed));
        }
        // no name for the beginning of a short word, and no fod for food
        assert!(with("kat").iter().all(|t| !is_name(t)), "{:?}", with("kat"));
        assert!(with("fod").iter().all(|t| *t != "food"));
    }

    #[test]
    fn nothing_for_grown_ups() {
        for l in lists().drawn.iter().filter(|l| !l.starts_with(['!', '='])) {
            for no in ["sex", "nude", "nipple", "penis", "pussy", "breast", "panties", "cum ", "loli ", "clitor", "bondage", "underwear"] {
                assert!(!format!("{l} ").contains(no) || *l == "double-breasted", "{l}");
            }
        }
    }
}
