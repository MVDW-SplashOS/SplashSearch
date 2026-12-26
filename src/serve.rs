//! Answers an app that has this program running while somebody searches: a
//! line of JSON for each question, one or two for each answer.

use crate::eye::Reader;
use crate::picture;
use crate::query::{place, together, Found, Query};
use crate::store::{Kind, Store};
use crate::film;
use image::imageops::FilterType;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::io::{BufRead, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};

/// Small pictures that are kept.
const KEPT: usize = 3000;

pub fn reader() -> Result<Reader, String> {
    let m = crate::models();
    Reader::open(&m.join("text_model_int8.onnx"), &m.join("tokenizer.model"))
}

/// One or two letters are the beginning of a word, a sign of Chinese is one.
fn shows(q: &str) -> bool {
    let q = q.trim();
    q.chars().filter(|c| c.is_alphabetic()).count() >= 3 || q.chars().any(|c| c.is_alphabetic() && c as u32 >= 0x2E80)
}

fn say(v: Value) -> bool {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{v}").and_then(|_| out.flush()).is_ok()
}

/// With the name of the folder that the app gave it.
fn named(f: &Found, below: Option<&str>, given: Option<&str>) -> Value {
    let mut v = f.json();
    if let Some((given, rest)) = given.zip(below.and_then(|b| f.path.strip_prefix(b))) {
        v["path"] = format!("{}{rest}", given.trim_end_matches('/')).into();
    }
    v
}

/// A small picture of a file, or of a moment in a film.
pub fn small(file: &Path, at: Option<f64>) -> Option<PathBuf> {
    let m = file.metadata().ok()?;
    let name = format!("{} {} {} {:?}", m.size(), m.mtime(), m.mtime_nsec(), at);
    let hash = file.as_os_str().as_bytes().iter().chain(name.as_bytes()).fold(0xcbf29ce484222325u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100000001b3));
    let dir = crate::cache();
    let to = dir.join(format!("{hash:016x}.png"));
    if to.exists() {
        return Some(to);
    }
    crate::private_dir(&dir).ok()?;
    let name = file.file_name()?.to_str()?;
    let p = match Kind::of(name) {
        // (of a film without a moment: not the black at its start)
        Kind::Film => film::moment(file, at.unwrap_or_else(|| film::about(file).map_or(0.0, |a| a.seconds * 0.1))).or_else(|| film::moment(file, 0.0))?,
        Kind::Picture => picture::open(file).ok()?,
        _ => return None,
    };
    let s = image::DynamicImage::ImageRgb8(p).resize(360, 360, FilterType::Triangle);
    let new = dir.join(format!("{hash:016x}.{:?}.part", std::thread::current().id()));
    s.save_with_format(&new, image::ImageFormat::Png).ok()?;
    std::fs::rename(&new, &to).ok()?;
    Some(to)
}

fn make_room() {
    let mut all: Vec<_> = std::fs::read_dir(crate::cache()).into_iter().flatten().flatten().filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f.path()))).collect();
    if all.len() > KEPT {
        all.sort();
        all.iter().take(all.len() - KEPT * 3 / 4).for_each(|f| drop(std::fs::remove_file(&f.1)));
    }
}

#[derive(Default)]
struct Asked {
    /// only the last question counts
    question: Option<Value>,
    pictures: VecDeque<Value>,
    over: bool,
}

/// `{"n", "q", "below", "most"}` is answered with `{"n", "found", "last", "scanning"}`,
/// first by the words and then (`last`) with what can be seen; `scanning`: there are
/// files that were not looked at yet. A question ends the wait for small pictures that
/// were asked for before it; `{"small", "at"}` with the same and
/// `"is"`, a file or null.
pub fn serve() -> Result<(), String> {
    let asked = Arc::new((Mutex::new(Asked::default()), Condvar::new()));
    let a = asked.clone();
    std::thread::spawn(move || {
        for l in std::io::stdin().lock().lines().map_while(Result::ok) {
            let Ok(v) = serde_json::from_str::<Value>(&l) else { continue };
            let mut now = a.0.lock().unwrap_or_else(|e| e.into_inner());
            if v["small"].is_string() {
                // (asked again after another question)
                if !now.pictures.contains(&v) {
                    now.pictures.push_back(v);
                }
            } else {
                now.question = Some(v);
                // nobody sees those any longer
                now.pictures.clear();
            }
            a.1.notify_all();
        }
        a.0.lock().unwrap_or_else(|e| e.into_inner()).over = true;
        a.1.notify_all();
    });
    for _ in 0..3 {
        let a = asked.clone();
        std::thread::spawn(move || loop {
            let v = {
                let mut now = a.0.lock().unwrap_or_else(|e| e.into_inner());
                loop {
                    if let Some(v) = now.pictures.pop_front() {
                        break v;
                    }
                    if now.over {
                        return;
                    }
                    now = a.1.wait(now).unwrap_or_else(|e| e.into_inner());
                }
            };
            let is = v["small"].as_str().and_then(|p| small(Path::new(p), v["at"].as_f64()));
            say(json!({"small": v["small"], "at": v["at"], "is": is}));
        });
    }
    std::thread::spawn(make_room);
    let mut query = Query::new(Store::open(&crate::data())?);
    // (the model opens while the first word is typed)
    let mut opening = crate::eyes().then(|| std::thread::spawn(reader));
    let mut reader = None;
    let newer = || {
        let now = asked.0.lock().unwrap_or_else(|e| e.into_inner());
        now.question.is_some() || now.over
    };
    loop {
        let v = {
            let mut now = asked.0.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if let Some(v) = now.question.take() {
                    break v;
                }
                if now.over {
                    return Ok(());
                }
                now = asked.1.wait(now).unwrap_or_else(|e| e.into_inner());
            }
        };
        let (q, given) = (v["q"].as_str().unwrap_or_default(), v["below"].as_str());
        let below = given.map(place);
        let below = below.as_deref();
        let most = v["most"].as_u64().unwrap_or(60) as usize;
        let scanning = query.scanning();
        let answer = |f: &[Found], last: bool| say(json!({"n": v["n"], "found": f.iter().map(|f| named(f, below, given)).collect::<Vec<_>>(), "last": last, "scanning": last && scanning}));
        if !crate::Settings::load().on {
            if !say(json!({"n": v["n"], "found": [], "last": true, "scanning": false})) {
                return Ok(());
            }
            continue;
        }
        let words = query.words(q, below, most).unwrap_or_else(|e| {
            eprintln!("splash-search: {e}");
            vec![]
        });
        let look = shows(q) && crate::eyes();
        if !answer(&words, !look) {
            return Ok(());
        }
        if !look || newer() {
            continue;
        }
        if let Some(o) = opening.take() {
            match o.join().unwrap_or_else(|_| Err("the model cannot be opened".into())) {
                Ok(r) => reader = Some(r),
                Err(e) => eprintln!("splash-search: {e}"),
            }
        }
        if newer() {
            continue;
        }
        let seen = reader.as_ref().map(|r: &Reader| r.way(q.trim()).and_then(|w| query.seen(&w, below, most))).unwrap_or(Ok(vec![])).unwrap_or_else(|e| {
            eprintln!("splash-search: {e}");
            vec![]
        });
        answer(&together(words, seen, most), true);
    }
}
