//! Finds files: by name, by the words in them, and by what can be seen.

use crate::eye::{Way, SIZE};
use crate::store::{err, is_code, spaced, Kind, Store};
use rusqlite::params;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

/// How much a picture has to look like the words, and how much less than the
/// best one. Measured with labelled photos: see the README.
const LIKE: f32 = 0.071;
const BELOW_BEST: f32 = 0.035;
/// The same when the words themselves were found somewhere: then those are
/// most likely meant.
const LIKE_TOO: f32 = 0.088;
/// A part of a picture always looks like something.
const PART: f32 = 0.004;
/// What a word may be the beginning of.
const MOST: usize = 200_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub path: String,
    pub kind: Kind,
    /// "name", "text" or "seen"
    pub why: &'static str,
    pub at: Option<f64>,
    /// the words around it
    pub text: String,
    pub score: f32,
}

impl Found {
    pub fn json(&self) -> Value {
        json!({"path": self.path, "kind": self.kind.name(), "why": self.why, "at": self.at, "text": self.text, "score": self.score})
    }
}

/// A folder as the index calls it, whatever links lead to it.
pub fn place(dir: &str) -> String {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
    let whole = |p: &std::path::Path| p.canonicalize().ok();
    match whole(dir.as_ref()).zip(whole(&home)).and_then(|(d, h)| Some(home.join(d.strip_prefix(h).ok()?))) {
        Some(p) => p.to_string_lossy().trim_end_matches('/').into(),
        None => dir.trim_end_matches('/').into(),
    }
}

/// The words of a query, as the index has them. (One letter is in every file.)
fn terms(q: &str) -> Vec<String> {
    let q = spaced(&q.to_lowercase());
    let mut out: Vec<String> = q.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 1).map(Into::into).collect();
    out.truncate(12);
    out
}

/// All that can be seen, in memory.
#[derive(Default)]
struct Ways {
    /// the index changed since
    version: i64,
    of: Vec<(i64, Option<f64>, bool)>,
    ways: Vec<i8>,
}

pub struct Query {
    store: Store,
    ways: Ways,
}

impl Query {
    pub fn new(store: Store) -> Query {
        Query { store, ways: Ways { version: -1, ..Ways::default() } }
    }

    /// Not everything was looked at yet.
    pub fn scanning(&self) -> bool {
        self.store.scanning(crate::eyes()).unwrap_or(false)
    }

    /// By name and by the words in it. `below`: only in this folder.
    pub fn words(&self, q: &str, below: Option<&str>, most: usize) -> Result<Vec<Found>, String> {
        self.words_of(q, below, most).map_err(err)
    }

    fn words_of(&self, q: &str, below: Option<&str>, most: usize) -> rusqlite::Result<Vec<Found>> {
        let db = &self.store.0;
        let terms = terms(q);
        let named: Vec<String> = q.to_lowercase().split_whitespace().map(Into::into).collect();
        if named.is_empty() {
            return Ok(vec![]);
        }
        let (from, to) = below.map_or((String::new(), "\u{10FFFF}".into()), |b| (format!("{}/", b.trim_end_matches('/')), format!("{}0", b.trim_end_matches('/'))));
        let like = |w: &str| format!("%{}%", w.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
        // every word of it is in the name, or in the file
        let mut names = db.prepare_cached("SELECT id FROM files WHERE name LIKE ? ESCAPE '\\' AND path > ? AND path < ? LIMIT ?")?;
        let mut inside = db.prepare_cached("SELECT DISTINCT parts.file FROM texts JOIN parts ON parts.id = texts.rowid WHERE texts MATCH ? LIMIT ?")?;
        let mut ids = |w: &str| names.query_map(params![like(w), from, to, MOST], |r| r.get::<_, i64>(0))?.collect::<rusqlite::Result<HashSet<_>>>();
        let by_name = named.iter().map(|w| ids(w)).collect::<rusqlite::Result<Vec<_>>>()?.into_iter().reduce(|a, b| &a & &b).unwrap_or_default();
        let mut both: Option<HashSet<i64>> = None;
        for w in &terms {
            let mut all = ids(w)?;
            for id in inside.query_map(params![format!("\"{w}\"*"), MOST], |r| r.get::<_, i64>(0))? {
                all.insert(id?);
            }
            both = Some(both.map_or_else(|| all.clone(), |b| &b & &all));
        }
        // together in one part, with the words around them
        let mut texts: HashMap<i64, (Option<f64>, String, f32)> = HashMap::new();
        if !terms.is_empty() {
            let m = terms.iter().map(|t| format!("\"{t}\"*")).collect::<Vec<_>>().join(" ");
            let mut s = db.prepare_cached("SELECT parts.file, parts.at, snippet(texts, 0, '', '', '…', 14), texts.rank FROM texts JOIN parts ON parts.id = texts.rowid WHERE texts MATCH ? ORDER BY texts.rank LIMIT 2000")?;
            for r in s.query_map([m], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, String>(2)?, r.get::<_, f64>(3)?)))? {
                let (file, at, text, rank): (i64, _, _, _) = r?;
                texts.entry(file).or_insert((at, tidy(&text), -rank as f32));
            }
        }
        let whole = q.trim().to_lowercase();
        let mut row = db.prepare_cached("SELECT path, kind, name FROM files WHERE id = ? AND path > ? AND path < ?")?;
        let mut out = vec![];
        for id in by_name.iter().copied().chain(both.unwrap_or_default().into_iter().filter(|i| !by_name.contains(i))) {
            let Ok((path, kind, name)) = row.query_row(params![id, from, to], |r| Ok((r.get::<_, String>(0)?, Kind::from(r.get(1)?), r.get::<_, String>(2)?))) else { continue };
            let text = texts.get(&id);
            let score = if by_name.contains(&id) {
                let stem = name.rsplit_once('.').map_or(&name[..], |n| n.0);
                // (a short name says more)
                3.0 + if stem == whole { 1.0 } else if has_word(stem, &whole) { 0.7 } else if name.starts_with(&whole) { 0.4 } else { 0.0 } + 0.3 / (1.0 + name.chars().count() as f32 / 20.0)
            } else if let Some(t) = text {
                (if is_code(&name) { 1.6 } else { 2.0 }) + 0.9 * t.2 / (t.2 + 5.0) * if is_code(&name) { 0.4 } else { 1.0 }
            } else {
                1.5
            };
            let (at, text) = text.map(|t| (t.0, t.1.clone())).unwrap_or_default();
            out.push(Found { path, kind, why: if by_name.contains(&id) { "name" } else { "text" }, at, text, score });
        }
        best(&mut out, most);
        Ok(out)
    }

    fn load(&mut self) -> rusqlite::Result<()> {
        let version = self.store.0.query_row("PRAGMA data_version", [], |r| r.get(0))?;
        if version == self.ways.version {
            return Ok(());
        }
        let mut new = Ways { version, ..Ways::default() };
        let mut s = self.store.0.prepare_cached("SELECT file, at, way FROM parts WHERE way IS NOT NULL ORDER BY file, id")?;
        let mut rows = s.query([])?;
        while let Some(r) = rows.next()? {
            let way = r.get_ref(2)?.as_blob()?;
            if way.len() == SIZE {
                let (file, at) = (r.get(0)?, r.get::<_, Option<f64>>(1)?);
                let part = new.of.last().is_some_and(|l| (l.0, l.1) == (file, at));
                new.of.push((file, at, part));
                new.ways.extend(way.iter().map(|b| *b as i8));
            }
        }
        drop(rows);
        drop(s);
        self.ways = new;
        Ok(())
    }

    /// Pictures and films that show it.
    pub fn seen(&mut self, way: &Way, below: Option<&str>, most: usize) -> Result<Vec<Found>, String> {
        self.load().map_err(err)?;
        let of = &self.ways.of;
        let like = |w: &[i8]| {
            let (dot, long) = w.iter().zip(way).fold((0.0f32, 0i32), |(d, l), (a, b)| (d + f32::from(*a) * b, l + i32::from(*a) * i32::from(*a)));
            dot / (long as f32).sqrt().max(1.0)
        };
        let mut all: HashMap<i64, (f32, Option<f64>)> = HashMap::new();
        for ((file, at, part), w) in of.iter().zip(self.ways.ways.chunks_exact(SIZE)) {
            let s = like(w) - if *part { PART } else { 0.0 };
            let e = all.entry(*file).or_insert((s, *at));
            if s > e.0 {
                *e = (s, *at);
            }
        }
        let limit = all.values().fold(0.0f32, |m, v| m.max(v.0)) - BELOW_BEST;
        let from = below.map_or(String::new(), |b| format!("{}/", b.trim_end_matches('/')));
        let mut row = self.store.0.prepare_cached("SELECT path, kind FROM files WHERE id = ?").map_err(err)?;
        let mut out = vec![];
        for (id, (s, at)) in all.into_iter().filter(|(_, v)| v.0 >= LIKE.max(limit)) {
            let Ok((path, kind)) = row.query_row([id], |r| Ok((r.get::<_, String>(0)?, Kind::from(r.get(1)?)))) else { continue };
            if path.starts_with(&from) {
                out.push(Found { path, kind, why: "seen", at, text: String::new(), score: seen_score(s) });
            }
        }
        best(&mut out, most);
        Ok(out)
    }
}

/// As a whole word: not cat in catalog.
fn has_word(name: &str, word: &str) -> bool {
    name.match_indices(word).any(|(i, w)| !name[..i].ends_with(char::is_alphanumeric) && !name[i + w.len()..].starts_with(char::is_alphanumeric))
}

fn seen_score(like: f32) -> f32 {
    1.0 + (like * 5.0).min(0.99)
}

fn best(all: &mut Vec<Found>, most: usize) {
    all.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.path.cmp(&b.path)));
    all.truncate(most);
}

/// Both together: what was found twice is there once.
pub fn together(mut words: Vec<Found>, seen: Vec<Found>, most: usize) -> Vec<Found> {
    let from = if words.iter().any(|w| w.score >= 2.0) { seen_score(LIKE_TOO) } else { 0.0 };
    for s in seen {
        match words.iter_mut().find(|w| w.path == s.path) {
            Some(w) => {
                w.score += 0.2 * (s.score - 1.0);
                w.at = w.at.or(s.at);
            }
            None if s.score >= from => words.push(s),
            None => {}
        }
    }
    best(&mut words, most);
    words
}

/// Without the spaces that [`spaced`] put in, on one line.
fn tidy(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let sign = |w: &str| w.chars().count() == 1 && spaced(w).len() > w.len();
    let mut out = String::new();
    for (i, w) in words.iter().enumerate() {
        if i > 0 && !(sign(w) && sign(words[i - 1])) {
            out.push(' ');
        }
        out.push_str(w);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_of_a_query() {
        assert_eq!(terms("Red-car  \"x* 猫が"), ["red", "car", "猫", "が"]);
        assert!(terms("  %!").is_empty());
        assert!(has_word("my cat (2)", "cat") && has_word("cat_1", "cat") && !has_word("catalog of cats", "cat"));
        assert_eq!(tidy(&spaced("a 猫が好き b\nc")), "a 猫が好き b c");
    }
}
