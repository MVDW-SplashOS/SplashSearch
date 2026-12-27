//! Looks at every file once, when nobody needs the computer for something
//! else, and keeps what it found.

use crate::eye::{dot, Eye, Namer, Side, Way};
use crate::film::Glance;
use crate::picture::open;
use crate::store::{Kind, Part, Store, Todo, TAGS_READ};
use crate::walk::Walk;
use crate::{content, film, tags};
use image::{imageops, RgbImage};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// Set by the signal that ends it.
pub static STOP: AtomicBool = AtomicBool::new(false);

/// The model that sees.
pub const EYE: &str = "siglip2_vision_fp16.onnx";

/// How a picture is cut up, for what is small in it: so many parts next to
/// each other and above each other, and how much of the picture each has.
const CUT: (u32, f32) = (2, 0.6);
/// A scene of a film like one before shows nothing new.
const SAME_SCENE: f32 = 0.9;

/// Smaller pictures are icons.
const SMALL: u32 = 64;
/// The models are let go after this long without work.
const REST: Duration = Duration::from_secs(20);
/// Something else may still be writing the file.
const SETTLED: Duration = Duration::from_secs(3);
/// Everything is compared again, in case a change was not told.
const ALL_AGAIN: Duration = Duration::from_secs(6 * 3600);
const ALL_AGAIN_UNTOLD: Duration = Duration::from_secs(600);

/// One of the models at a time: together they take 8 GB.
enum Loaded {
    Eye(Eye),
    Namer(Namer),
}

pub struct Looker {
    model: Option<Loaded>,
    used: Instant,
}

/// It has to end; the file stays to be done.
const STOPPED: &str = "stopped";

impl Default for Looker {
    fn default() -> Self {
        Looker { model: None, used: Instant::now() }
    }
}

/// How much memory there is, and how much of it is free, in MB.
fn memory() -> (u64, u64) {
    let all = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let of = |name: &str| all.lines().find_map(|l| l.strip_prefix(name)?.split_whitespace().next()?.parse::<u64>().ok()).map_or(u64::MAX, |n| n / 1024);
    (of("MemTotal:"), of("MemAvailable:"))
}

/// Four parts of a picture, unless it is small.
fn parts(p: &RgbImage) -> Vec<RgbImage> {
    let (w, h) = p.dimensions();
    if w.min(h) < 300 {
        return vec![];
    }
    let (n, part) = CUT;
    let (cw, ch) = ((w as f32 * part) as u32, (h as f32 * part) as u32);
    (0..n).flat_map(|y| (0..n).map(move |x| (y, x))).map(|(y, x)| imageops::crop_imm(p, (w - cw) * x / (n - 1), (h - ch) * y / (n - 1), cw, ch).to_image()).collect()
}

impl Looker {
    fn rest(&mut self) {
        if self.model.take().is_some() {
            unsafe { libc::malloc_trim(0) };
        }
    }

    fn eye(&mut self) -> Result<&Eye, String> {
        self.used = Instant::now();
        if !matches!(self.model, Some(Loaded::Eye(_))) {
            self.rest();
            self.model = Some(Loaded::Eye(Eye::open(&crate::models().join(EYE))?));
        }
        match &self.model {
            Some(Loaded::Eye(e)) => Ok(e),
            _ => Err("no model".into()),
        }
    }

    /// None: there is no such model, or never the memory for it.
    fn namer(&mut self, side: Side, go: &mut dyn FnMut() -> bool) -> Result<Option<&Namer>, String> {
        self.used = Instant::now();
        if !matches!(&self.model, Some(Loaded::Namer(n)) if n.side() == side) {
            self.rest();
            if !crate::models().join(side.file()).exists() || memory().0 < side.needs() + 2000 {
                return Ok(None);
            }
            // (somebody is using it: later)
            while memory().1 < side.needs() + 500 {
                if !go() || stopped() {
                    return Err(STOPPED.into());
                }
                std::thread::sleep(Duration::from_secs(2));
            }
            self.model = Some(Loaded::Namer(Namer::open(&crate::models(), side)?));
            self.used = Instant::now();
        }
        match &self.model {
            Some(Loaded::Namer(n)) => Ok(Some(n)),
            _ => Err("no model".into()),
        }
    }

    /// The whole picture and its parts.
    fn ways(&mut self, p: &RgbImage, parts: &[RgbImage], go: &mut dyn FnMut() -> bool) -> Result<Vec<Way>, String> {
        let eye = self.eye()?;
        let mut out = vec![eye.look(p)?];
        for part in parts {
            if !go() {
                return Err(STOPPED.into());
            }
            out.push(eye.look(part)?);
        }
        Ok(out)
    }

    /// `way`: of the whole picture.
    fn named(&mut self, p: &RgbImage, parts: &[RgbImage], way: &Way, go: &mut dyn FnMut() -> bool) -> Result<Vec<tags::Tag>, String> {
        tags::of(p, parts, tags::how(way), &mut |side, p| {
            if !go() {
                return Err(STOPPED.into());
            }
            self.namer(side, go)?.map(|n| n.look(p)).transpose()
        })
    }

    /// What it shows, as tags, with all there is to see from close by.
    pub fn tags(&mut self, p: &RgbImage) -> Result<Vec<&'static str>, String> {
        let way = self.eye()?.look(p)?;
        Ok(self.named(p, &parts(p), &way, &mut || !stopped())?.into_iter().map(|t| t.0).collect())
    }

    /// `go`: waits while the computer has something better to do. False: there
    /// is more to do, when it is its turn again.
    pub fn file(&mut self, store: &mut Store, t: &Todo, go: &mut dyn FnMut(Kind) -> bool) -> Result<bool, String> {
        let path = Path::new(&t.path);
        match t.kind {
            Kind::Document => {
                let parts = content::parts(path, &mut |p| if go(Kind::Picture) { words(p) } else { Err(STOPPED.into()) })?;
                store.add(t, &parts, 0.0)?;
            }
            Kind::Picture => {
                let p = open(path)?;
                if p.width().min(p.height()) >= SMALL {
                    let mut words = words(&p)?;
                    let cut = parts(&p);
                    let ways = self.ways(&p, &cut, &mut || go(Kind::Picture))?;
                    let mut tags = self.named(&p, &cut, &ways[0], &mut || go(Kind::Picture))?;
                    let parts: Vec<Part> = ways.into_iter().map(|w| Part { way: Some(w), words: std::mem::take(&mut words), tags: std::mem::take(&mut tags), ..Part::default() }).collect();
                    store.add(t, &parts, 0.0)?;
                }
            }
            Kind::Music => {
                let words = film::about(path)?.words;
                store.add(t, &[Part { words, ..Part::default() }], 0.0)?;
            }
            Kind::Film => return self.film(store, t, path, go),
            Kind::Folder | Kind::Other => {}
        }
        Ok(true)
    }

    fn film(&mut self, store: &mut Store, t: &Todo, path: &Path, go: &mut dyn FnMut(Kind) -> bool) -> Result<bool, String> {
        let about = film::about(path)?;
        if t.upto == 0.0 {
            let same = store.add(t, &[Part { words: about.words, ..Part::default() }], TAGS_READ)?;
            return Ok(!same || !about.pictures);
        }
        let from = if t.upto > TAGS_READ { t.upto } else { 0.0 };
        let step = film::step(about.seconds);
        let (mut glance, mut way, mut said): (Option<Glance>, Option<Way>, String) = (None, None, String::new());
        let (mut parts, mut kept) = (vec![], Instant::now());
        // the scenes whose things have a name, also before a restart
        let mut scenes = store.ways(t)?;
        // moments that wait for that: each model is opened once for many
        let mut wait: Vec<(usize, RgbImage)> = vec![];
        for (at, p) in film::moments(path, from, step)? {
            if !go(Kind::Film) {
                return Err(STOPPED.into());
            }
            let g = Glance::of(&p);
            if !glance.as_ref().is_some_and(|o| o.like(&g)) {
                glance = Some(g);
                let words = words(&p)?;
                let mut now = Part { at: Some(at), way: Some(self.eye()?.look(&p)?), words, ..Part::default() };
                if now.words == said {
                    now.words.clear();
                } else {
                    said = now.words.clone();
                }
                // the same scene from a little further on says nothing new
                let same = |a: &Way, b: &Way, much: f32| dot(a, b.iter().copied()) > much;
                if way.as_ref().zip(now.way.as_ref()).is_some_and(|(a, b)| same(a, b, 0.96)) {
                    now.way = None;
                } else {
                    way = now.way.clone();
                }
                if now.way.is_some() || !now.words.is_empty() {
                    if let Some(w) = now.way.as_ref().filter(|w| !scenes.iter().any(|s| same(s, w, SAME_SCENE))) {
                        scenes.push(w.clone());
                        wait.push((parts.len(), p));
                    }
                    parts.push(now);
                }
            }
            // so that a long one goes on where it was
            if kept.elapsed() > Duration::from_secs(60) || wait.len() >= 32 {
                self.scenes(&mut parts, &mut wait, go)?;
                if !store.add(t, &parts, at + step)? {
                    return Ok(true);
                }
                parts.clear();
                kept = Instant::now();
            }
        }
        self.scenes(&mut parts, &mut wait, go)?;
        store.add(t, &parts, about.seconds.max(t.upto)).map(|_| true)
    }

    /// Gives moments of a film their tags.
    fn scenes(&mut self, parts: &mut [Part], wait: &mut Vec<(usize, RgbImage)>, go: &mut dyn FnMut(Kind) -> bool) -> Result<(), String> {
        for (i, p) in wait.drain(..) {
            if let Some(way) = parts[i].way.clone() {
                parts[i].tags = self.named(&p, &[], &way, &mut || go(Kind::Film))?;
            }
        }
        Ok(())
    }
}

/// The words in a picture, a line for each.
fn words(p: &RgbImage) -> Result<String, String> {
    let lines = splash_ocr::text_in(p, &splash_ocr::models())?;
    Ok(lines.into_iter().map(|l| l.text).collect::<Vec<_>>().join("\n"))
}

/// On the mains, and how full the battery is.
fn power(dir: &Path) -> (bool, u32) {
    let say = |p: &Path, n: &str| std::fs::read_to_string(p.join(n)).map(|t| t.trim().to_string()).unwrap_or_default();
    let (mut mains, mut battery) = (false, None);
    for p in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()) {
        match say(&p, "type").as_str() {
            "Mains" | "USB" => mains |= say(&p, "online") == "1",
            // (that of a mouse has the scope Device)
            "Battery" if say(&p, "scope") != "Device" => battery = Some(battery.unwrap_or(100).min(say(&p, "capacity").parse().unwrap_or(100))),
            _ => {}
        }
    }
    (mains || battery.is_none(), battery.unwrap_or(100))
}

/// May this be done now? A film empties a battery.
fn may(kind: Kind) -> bool {
    let (mains, left) = power(Path::new("/sys/class/power_supply"));
    mains || (kind != Kind::Film && left > 40)
}

fn stopped() -> bool {
    STOP.load(Relaxed)
}

fn wait_for_power(kind: Kind) -> bool {
    while !stopped() && !may(kind) {
        std::thread::sleep(Duration::from_secs(5));
    }
    !stopped()
}

/// Only one at a time.
fn lock() -> Result<std::fs::File, String> {
    crate::private_dir(&crate::data())?;
    let lock = std::fs::File::create(crate::data().join("lock")).map_err(|e| e.to_string())?;
    // (one that was told to end needs a moment)
    let until = Instant::now() + Duration::from_secs(3);
    while lock.try_lock().is_err() {
        if Instant::now() > until {
            return Err("the files are being scanned already".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(lock)
}

/// Deletes the index and the small pictures.
pub fn forget() -> Result<(), String> {
    let _lock = lock()?;
    let small = std::fs::read_dir(crate::cache()).into_iter().flatten().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "png" || e == "part"));
    for f in ["index.db-wal", "index.db-shm", "index.db"].iter().map(|n| crate::data().join(n)).chain(small) {
        if let Err(e) = std::fs::remove_file(&f).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) }) {
            return Err(format!("{}: {e}", f.display()));
        }
    }
    Ok(())
}

/// Everything there is; `forever`: and then what changes.
pub fn run(settings: &crate::Settings, forever: bool, talk: bool) -> Result<(), String> {
    let _lock = lock()?;
    let eyes = crate::eyes();
    let mut store = Store::open(&crate::data())?;
    let mut walk = Walk::new(&settings.folders, &settings.without);
    walk.sync(&mut store, None)?;
    store.listed()?;
    let old = store.renew(eyes)?;
    if talk && old > 0 {
        println!("{old} files are looked at again: more can be found in them now");
    }
    let (mut all, mut looker) = (Instant::now(), Looker::default());
    let mut dirty: HashSet<PathBuf> = HashSet::new();
    let mut since = Instant::now();
    while !stopped() {
        let t = store.next(eyes, may(Kind::Film))?.filter(|t| may(t.work()));
        let wait = if t.is_some() { Duration::ZERO } else if dirty.is_empty() { Duration::from_secs(5) } else { Duration::from_millis(500) };
        if t.is_none() && !forever {
            return Ok(());
        }
        match walk.changed(wait) {
            None => all = Instant::now() - ALL_AGAIN,
            Some(d) => {
                if dirty.is_empty() {
                    since = Instant::now();
                }
                dirty.extend(d);
            }
        }
        if all.elapsed() >= if walk.sees_all() { ALL_AGAIN } else { ALL_AGAIN_UNTOLD } {
            walk.sync(&mut store, None)?;
            (all, dirty) = (Instant::now(), HashSet::new());
        } else if !dirty.is_empty() && since.elapsed() > Duration::from_secs(1) {
            walk.sync(&mut store, Some(&std::mem::take(&mut dirty)))?;
        }
        let Some(t) = t else {
            if looker.used.elapsed() > REST {
                looker.rest();
            }
            continue;
        };
        let age = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |n| n.as_nanos() as i64) - t.mtime;
        if (0..SETTLED.as_nanos() as i64).contains(&age) {
            std::thread::sleep(Duration::from_millis(300));
            continue;
        }
        store.begin(&t)?;
        let began = Instant::now();
        let r = looker.file(&mut store, &t, &mut wait_for_power);
        if r.as_ref().is_err_and(|e| e == STOPPED) || (stopped() && r.is_err()) {
            store.later(&t);
            return Ok(());
        }
        if talk {
            println!("{:6} ms  {}{}", began.elapsed().as_millis(), t.path, r.as_ref().err().map(|e| format!(": {e}")).unwrap_or_default());
        }
        // (one that cannot be read is not tried again until it changes)
        if r != Ok(false) {
            store.finish(&t)?;
        }
    }
    Ok(())
}

/// What a picture shows, the surest first. (Nothing is kept: only the
/// scanner writes, when it is its turn.)
pub fn tags(file: &Path) -> Result<Vec<String>, String> {
    use std::os::unix::fs::MetadataExt;
    if Kind::of(&file.file_name().unwrap_or_default().to_string_lossy()) < Kind::Picture {
        return Ok(vec![]);
    }
    let m = file.metadata().map_err(|e| format!("{}: {e}", file.display()))?;
    let folder = file.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let path = format!("{}/{}", crate::query::place(&folder.to_string_lossy()), file.file_name().unwrap_or_default().to_string_lossy());
    let known = Store::open(&crate::data())?.tags(&path, m.size() as i64, m.mtime().saturating_mul(1_000_000_000).saturating_add(m.mtime_nsec()))?;
    if let Some(t) = known {
        return Ok(t);
    }
    // (a film takes too long for somebody who waits)
    if Kind::of(&path) != Kind::Picture {
        return Ok(vec![]);
    }
    let p = open(file)?;
    if p.width().min(p.height()) < SMALL {
        return Ok(vec![]);
    }
    Ok(Looker::default().tags(&p)?.into_iter().map(Into::into).collect())
}
