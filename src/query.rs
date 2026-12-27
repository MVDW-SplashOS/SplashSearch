//! Finds files: by name, by the words in them, and by what can be seen.

use crate::eye::{Way, SIZE};
use crate::store::{err, is_code, spaced, Kind, Store};
use crate::tags;
use splash_search_client::typo::wrong;
use rusqlite::params;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

/// How much a picture has to look like the words, and how much less than the
/// best one. Measured with labelled photos: see the README.
const LIKE: f32 = 0.062;
const BELOW_BEST: f32 = 0.045;
/// The same when the words themselves were found somewhere: then those are
/// most likely meant.
const LIKE_TOO: f32 = 0.072;
/// A part of a picture always looks like something.
const PART: f32 = 0.004;
/// A word in no more documents than this can be a mistake there too.
const FEW: usize = 5;
/// What a word may be the beginning of.
const MOST: usize = 200_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub path: String,
    pub kind: Kind,
    /// "name", "tag" (one that somebody gave it), "text" or "seen"
    pub why: &'static str,
    pub at: Option<f64>,
    /// the words around it
    pub text: String,
    pub score: f32,
    /// all the words are of who is in it, or of what they are from
    pub who: bool,
}

impl Found {
    pub fn json(&self) -> Value {
        json!({"path": self.path, "kind": self.kind.name(), "why": self.why, "at": self.at, "text": self.text, "score": self.score})
    }
}

/// A folder as the index calls it, whatever links lead to it.
pub fn place(dir: &str) -> String {
    let home = splash_search_client::home();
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
        let mut names = db.prepare_cached("SELECT id FROM files WHERE (name LIKE ?1 ESCAPE '\\' OR own LIKE ?1 ESCAPE '\\') AND path > ?2 AND path < ?3 LIMIT ?4")?;
        let mut shown = db.prepare_cached("SELECT file, max(sure), at FROM tags WHERE tag = ? GROUP BY file")?;
        let mut inside = db.prepare_cached("SELECT DISTINCT parts.file FROM texts JOIN parts ON parts.id = texts.rowid WHERE texts MATCH ? LIMIT ?")?;
        let mut ids = |w: &str| names.query_map(params![like(w), from, to, MOST], |r| r.get::<_, i64>(0))?.collect::<rusqlite::Result<HashSet<_>>>();
        let by_name = named.iter().map(|w| ids(w)).collect::<rusqlite::Result<Vec<_>>>()?.into_iter().reduce(|a, b| &a & &b).unwrap_or_default();
        let mut both: Option<HashSet<i64>> = None;
        // what pictures and films show, how surely, and when
        let mut sure: HashMap<i64, (f32, Option<f64>)> = HashMap::new();
        let mut who: Option<HashSet<i64>> = None;
        for w in &terms {
            let mut all = ids(w)?;
            let mut named = HashSet::new();
            for id in inside.query_map(params![format!("\"{w}\"*"), MOST], |r| r.get::<_, i64>(0))? {
                all.insert(id?);
            }
            for tag in tags::with(w) {
                for r in shown.query_map([tag], |r| Ok((r.get::<_, i64>(0)?, (r.get::<_, f32>(1)?, r.get(2)?))))? {
                    let (id, s) = r?;
                    all.insert(id);
                    if tags::is_name(tag) {
                        named.insert(id);
                    }
                    let e = sure.entry(id).or_insert(s);
                    if s.0 > e.0 {
                        *e = s;
                    }
                }
            }
            who = Some(who.map_or_else(|| named.clone(), |b| &b & &named));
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
        let mut row = db.prepare_cached("SELECT path, kind, name, own FROM files WHERE id = ? AND path > ? AND path < ?")?;
        let mut out = vec![];
        for id in by_name.iter().copied().chain(both.unwrap_or_default().into_iter().filter(|i| !by_name.contains(i))) {
            let Ok((path, kind, name, own)) = row.query_row(params![id, from, to], |r| Ok((r.get::<_, String>(0)?, Kind::from(r.get(1)?), r.get::<_, String>(2)?, r.get::<_, String>(3)?))) else { continue };
            let text = texts.get(&id);
            let named = by_name.contains(&id) && named.iter().all(|w| name.contains(w));
            let score = if by_name.contains(&id) && !named {
                // somebody said so
                3.5 + if own.split(',').any(|t| t.to_lowercase() == whole) { 1.0 } else { 0.0 }
            } else if named {
                let stem = name.rsplit_once('.').map_or(&name[..], |n| n.0);
                // (a short name says more)
                3.0 + if stem == whole { 1.0 } else if has_word(stem, &whole) { 0.7 } else if name.starts_with(&whole) { 0.4 } else { 0.0 } + 0.3 / (1.0 + name.chars().count() as f32 / 20.0)
            } else if let Some(t) = text {
                (if is_code(&name) { 1.6 } else { 2.0 }) + 0.9 * t.2 / (t.2 + 5.0) * if is_code(&name) { 0.4 } else { 1.0 }
            } else if let Some(s) = sure.get(&id) {
                tag_score(s.0)
            } else {
                1.5
            };
            let why = match () {
                _ if named => "name",
                _ if by_name.contains(&id) => "tag",
                _ if text.is_none() && sure.contains_key(&id) => "seen",
                _ => "text",
            };
            let (at, text) = text.map(|t| (t.0, t.1.clone())).unwrap_or_else(|| (sure.get(&id).filter(|_| why == "seen").and_then(|s| s.1), String::new()));
            let who = who.as_ref().is_some_and(|w| w.contains(&id));
            out.push(Found { path, kind, why, at, text, score, who });
        }
        best(&mut out, most);
        Ok(out)
    }

    /// What was most likely meant, when a word of the query is in no name and
    /// no tag, and in hardly any document.
    pub fn meant(&self, q: &str) -> Option<String> {
        self.meant_of(q).unwrap_or_else(|e| {
            eprintln!("splash-search: {}", err(e));
            None
        })
    }

    fn meant_of(&self, q: &str) -> rusqlite::Result<Option<String>> {
        let db = &self.store.0;
        let q = q.to_lowercase();
        let words: Vec<&str> = q.split_whitespace().collect();
        db.execute_batch("CREATE VIRTUAL TABLE IF NOT EXISTS temp.terms USING fts5vocab('main', 'texts', 'row')")?;
        let mut names: Option<HashMap<String, usize>> = None;
        let mut right = vec![];
        for (i, w) in words.iter().enumerate() {
            // in how many documents it is; None: it is a word for sure
            let known = |w: &str| -> rusqlite::Result<Option<usize>> {
                let like = format!("%{w}%");
                if !tags::with(w).is_empty() || db.prepare_cached("SELECT EXISTS (SELECT 1 FROM files WHERE name LIKE ?1 OR own LIKE ?1)")?.query_row([like], |r| r.get(0))? {
                    return Ok(None);
                }
                // (every mistake is in some source code)
                let mut said = db.prepare_cached("SELECT DISTINCT files.id, files.name FROM texts JOIN parts ON parts.id = texts.rowid JOIN files ON files.id = parts.file WHERE texts MATCH ? LIMIT 300")?;
                let said = said.query_map([format!("\"{w}\"*")], |r| r.get::<_, String>(1))?.collect::<rusqlite::Result<Vec<_>>>()?;
                let n = said.iter().filter(|n| !is_code(n)).count();
                Ok((n <= FEW).then_some(n))
            };
            let often = if w.chars().count() < 4 || !w.chars().all(char::is_alphabetic) { None } else { known(w)? };
            let Some(here) = often else {
                right.push(w.to_string());
                continue;
            };
            // (the one that is still typed may be the beginning of a word)
            let last = i + 1 == words.len();
            // the fewest mistakes, where a thing that can be seen may have one
            // more; then those things, whole words, and what is there often
            type Rank = (usize, usize, bool, bool, std::cmp::Reverse<usize>);
            let mut best: Option<(Rank, String)> = None;
            let mut could = |word: &str, common: bool, often: usize| {
                let whole = wrong(w, word, false);
                let Some(n) = whole.or_else(|| (last && common).then(|| wrong(w, word, true)).flatten()) else { return };
                // (among so many words there is always one with two others)
                if n == 0 || n > 1 && !common || !common && often < here * 10 {
                    return;
                }
                let rank = (n + usize::from(!common), n, !common, whole.is_none(), std::cmp::Reverse(often));
                if best.as_ref().is_none_or(|b| (&rank, word) < (&b.0, &b.1)) {
                    best = Some((rank, word.into()));
                }
            };
            tags::common().for_each(|t| could(t, true, 1));
            if names.is_none() {
                let mut all: HashMap<String, usize> = HashMap::new();
                let mut s = db.prepare_cached("SELECT name || ' ' || own FROM files UNION ALL SELECT tag FROM tags")?;
                let mut rows = s.query([])?;
                while let Some(r) = rows.next()? {
                    for n in r.get_ref(0)?.as_str().unwrap_or_default().split(|c: char| !c.is_alphabetic()).filter(|n| n.len() > 3) {
                        match all.get_mut(n) {
                            Some(k) => *k += 1,
                            None => drop(all.insert(n.to_lowercase(), 1)),
                        }
                    }
                }
                names = Some(all);
            }
            names.iter().flatten().for_each(|(n, k)| could(n, false, *k));
            // words in files, with the same first letter
            let from: String = w.chars().take(1).collect();
            let mut s = db.prepare_cached("SELECT term, doc FROM temp.terms WHERE term >= ?1 AND term < ?1 || char(1114111)")?;
            let mut rows = s.query([from])?;
            while let Some(r) = rows.next()? {
                // (one that is in one file only can be a mistake itself)
                if let (Ok(t), Ok(k)) = (r.get_ref(0)?.as_str(), r.get::<_, usize>(1)) {
                    if k > 1 && t.len().abs_diff(w.len()) < 12 {
                        could(t, false, k);
                    }
                }
            }
            match best {
                Some((_, b)) => right.push(b),
                // (it is there, and looks like nothing else)
                None if here > 0 => right.push(w.to_string()),
                None => return Ok(None),
            }
        }
        let right = right.join(" ");
        Ok((right != words.join(" ")).then_some(right))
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
                out.push(Found { path, kind, why: "seen", at, text: String::new(), score: seen_score(s), who: false });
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

/// Surely shown is as good as looking very much like it.
fn tag_score(sure: f32) -> f32 {
    1.3 + 0.6 * sure.clamp(0.0, 1.0)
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
