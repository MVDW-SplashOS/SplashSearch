//! The index: every file, and for each its parts (a picture, a page, a moment
//! of a film) with the words in it and what can be seen.

use crate::again::{by, mark};
use crate::eye::{Way, SIZE};
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;
use std::time::{Duration, Instant};

/// Another model or another way of reading: everything is looked at again.
const VERSION: i32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum Kind {
    Folder = 0,
    Other = 1,
    Document = 2,
    Picture = 3,
    Music = 4,
    Film = 5,
}

impl Kind {
    pub fn from(n: i64) -> Kind {
        [Kind::Folder, Kind::Other, Kind::Document, Kind::Picture, Kind::Music, Kind::Film].get(n as usize).copied().unwrap_or(Kind::Other)
    }

    pub fn name(self) -> &'static str {
        ["folder", "other", "document", "picture", "music", "film"][self as usize]
    }

    pub fn of(name: &str) -> Kind {
        let end = name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
        match end.as_str() {
            "jpg" | "jpeg" | "jpe" | "png" | "webp" | "gif" | "bmp" | "tif" | "tiff" | "avif" | "heic" | "heif" | "jxl" => Kind::Picture,
            "mp4" | "mkv" | "webm" | "mov" | "avi" | "m4v" | "mpg" | "mpeg" | "wmv" | "flv" | "ogv" | "3gp" | "mts" | "m2ts" => Kind::Film,
            "mp3" | "flac" | "ogg" | "opus" | "m4a" | "wav" | "aac" | "wma" | "oga" | "aiff" => Kind::Music,
            "pdf" | "txt" | "rtf" | "md" | "markdown" | "rst" | "org" | "tex" | "csv" | "tsv" | "srt" | "vtt" | "ics" | "vcf" | "html" | "htm" | "xhtml" | "docx" | "docm" | "dotx" | "xlsx" | "xlsm" | "pptx"
            | "pptm" | "ppsx" | "odt" | "ott" | "ods" | "odp" | "odg" | "epub" => Kind::Document,
            _ if is_code(name) => Kind::Document,
            _ => Kind::Other,
        }
    }
}

/// Text that programs read too: it is found by its words, after documents.
pub fn is_code(name: &str) -> bool {
    let name = name.to_lowercase();
    let end = name.rsplit_once('.').map_or("", |(_, e)| e);
    #[rustfmt::skip]
    const ENDS: &[&str] = &[
        "rs", "py", "js", "mjs", "cjs", "ts", "jsx", "tsx", "vue", "svelte", "c", "h", "cc", "cpp", "cxx", "hh", "hpp", "cs", "java", "kt", "kts", "go", "rb", "php",
        "pl", "pm", "lua", "swift", "scala", "hs", "ml", "ex", "exs", "erl", "clj", "dart", "zig", "vala", "r", "jl", "sql", "sh", "bash", "zsh", "fish", "ps1", "bat",
        "css", "scss", "less", "xml", "json", "jsonc", "yml", "yaml", "toml", "ini", "conf", "cfg", "desktop", "service", "cmake", "gradle", "diff", "patch", "log",
        "nix", "tf", "proto", "rhai", "glsl", "wgsl", "asm", "adoc", "bib",
    ];
    ENDS.contains(&end) || ["readme", "license", "licence", "copying", "changelog", "authors", "news", "todo", "notes", "makefile", "dockerfile"].contains(&&*name)
}

/// Where a film is whose tags were read, and nothing of it was looked at yet.
pub const TAGS_READ: f64 = 1e-6;

/// A picture, a page, or a moment of a film.
#[derive(Clone, Debug, Default)]
pub struct Part {
    /// seconds from the beginning of a film
    pub at: Option<f64>,
    pub way: Option<Way>,
    pub words: String,
    /// what it shows, as `tags.rs` calls it, and how surely (0 to 1)
    pub tags: Vec<(&'static str, f32)>,
}

pub struct Todo {
    pub id: i64,
    pub path: String,
    pub kind: Kind,
    pub size: i64,
    pub mtime: i64,
    /// how far into the film it got
    pub upto: f64,
}

impl Todo {
    /// What a film says about itself is read as quickly as that of music.
    pub fn work(&self) -> Kind {
        if self.kind == Kind::Film && self.upto == 0.0 { Kind::Music } else { self.kind }
    }
}

pub fn err(e: rusqlite::Error) -> String {
    format!("the index: {e}")
}

/// Words of scripts that are written without spaces are looked for sign by sign.
pub fn spaced(text: &str) -> String {
    let alone = |c: char| matches!(c as u32, 0x0E00..=0x0EFF | 0x1000..=0x109F | 0x1780..=0x17FF | 0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x3FFFF);
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if alone(c) {
            out.extend([' ', c, ' ']);
        } else {
            out.push(c);
        }
    }
    out
}

/// A direction in a byte for each number: a search does not see the difference.
pub fn pack(way: &Way) -> Vec<u8> {
    let most = way.iter().fold(1e-9f32, |m, n| m.max(n.abs()));
    way.iter().map(|n| (n / most * 127.0).round() as i8 as u8).collect()
}

fn unpack(b: &[u8]) -> Way {
    let long = b.iter().map(|n| f32::from(*n as i8).powi(2)).sum::<f32>().sqrt().max(1.0);
    b.iter().map(|n| f32::from(*n as i8) / long).collect()
}

/// What pictures and films show, and where in a film most. Those somebody gave a file are in `files.own`.
const TAGS: &str = "CREATE TABLE tags (file INTEGER NOT NULL REFERENCES files ON DELETE CASCADE, tag TEXT NOT NULL, sure REAL NOT NULL, at REAL, PRIMARY KEY (file, tag)) WITHOUT ROWID;
    CREATE INDEX by_tag ON tags (tag);";

/// In the folders for pictures, films, what was downloaded, and the desktop, as
/// a condition.
fn mine() -> &'static str {
    static ALL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        let home = splash_search_client::home();
        let config = std::env::var_os("XDG_CONFIG_HOME").map_or_else(|| home.join(".config"), Into::into);
        let said = std::fs::read_to_string(config.join("user-dirs.dirs")).unwrap_or_default();
        let one = |(key, or): (&str, &str)| {
            let name = said.lines().find_map(|l| l.trim().strip_prefix(key)?.strip_prefix("=\"$HOME/")?.strip_suffix('"')).filter(|n| !n.is_empty()).unwrap_or(or);
            let dir = home.join(name).to_string_lossy().replace('\'', "''");
            format!("(path > '{dir}/' AND path < '{dir}0')")
        };
        let all = [("XDG_PICTURES_DIR", "Pictures"), ("XDG_VIDEOS_DIR", "Videos"), ("XDG_DOWNLOAD_DIR", "Downloads"), ("XDG_DESKTOP_DIR", "Desktop")].map(one);
        format!("AND ({})", all.join(" OR "))
    })
}

pub struct Store(pub Connection);

impl Store {
    pub fn open(dir: &Path) -> Result<Store, String> {
        crate::private_dir(dir)?;
        let db = Connection::open(dir.join("index.db")).map_err(err)?;
        let s = Store(db);
        // (a new file does not wait its turn everywhere, when two open it)
        let until = Instant::now() + Duration::from_secs(20);
        loop {
            match s.prepare() {
                Err(e) if e.sqlite_error_code() == Some(rusqlite::ErrorCode::DatabaseBusy) && Instant::now() < until => std::thread::sleep(Duration::from_millis(20)),
                r => return r.map(|_| s).map_err(err),
            }
        }
    }

    fn prepare(&self) -> rusqlite::Result<()> {
        let db = &self.0;
        db.busy_timeout(Duration::from_secs(20))?;
        db.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
        db.execute_batch("PRAGMA synchronous = NORMAL; PRAGMA foreign_keys = ON;")?;
        let right = || Ok::<_, rusqlite::Error>(db.query_row("PRAGMA user_version", [], |r| r.get::<_, i32>(0))? == VERSION);
        if right()? {
            return Ok(());
        }
        let tx = rusqlite::Transaction::new_unchecked(db, rusqlite::TransactionBehavior::Immediate)?;
        // (somebody else may have made it while this waited)
        if right()? {
            return Ok(());
        }
        let was = tx.query_row("PRAGMA user_version", [], |r| r.get::<_, i32>(0))?;
        if was == 2 {
            // what was found stays until better is known (`again.rs`)
            tx.execute_batch(&format!("ALTER TABLE tags ADD COLUMN at REAL; PRAGMA user_version = {VERSION};"))?;
            return tx.commit();
        }
        if was == 1 {
            // what was found stays; pictures had no tags yet (`again.rs`)
            tx.execute_batch(&format!(
                "ALTER TABLE files ADD COLUMN own TEXT NOT NULL DEFAULT ''; ALTER TABLE files ADD COLUMN ctime INTEGER NOT NULL DEFAULT 0;
                 ALTER TABLE files ADD COLUMN by INTEGER NOT NULL DEFAULT 0; ALTER TABLE files ADD COLUMN mark INTEGER; {TAGS}
                 UPDATE files SET by = 1 WHERE kind = 3 AND done = 1 AND id IN (SELECT file FROM parts);
                 PRAGMA user_version = {VERSION};"
            ))?;
            for kind in [Kind::Document, Kind::Music, Kind::Film] {
                tx.execute("UPDATE files SET by = ? WHERE kind = ? AND id IN (SELECT file FROM parts)", params![by(kind), kind as i64])?;
            }
            return tx.commit();
        }
        tx.execute_batch(&format!(
            "DROP TABLE IF EXISTS tags; DROP TABLE IF EXISTS texts; DROP TABLE IF EXISTS parts; DROP TABLE IF EXISTS files;
             CREATE TABLE files (id INTEGER PRIMARY KEY, path TEXT NOT NULL UNIQUE, parent TEXT NOT NULL, name TEXT NOT NULL,
                 kind INTEGER NOT NULL, size INTEGER NOT NULL, mtime INTEGER NOT NULL, ino INTEGER NOT NULL,
                 done INTEGER NOT NULL, tries INTEGER NOT NULL DEFAULT 0, upto REAL NOT NULL DEFAULT 0, own TEXT NOT NULL DEFAULT '',
                 ctime INTEGER NOT NULL DEFAULT 0, by INTEGER NOT NULL DEFAULT 0, mark INTEGER);
             CREATE INDEX by_parent ON files (parent);
             CREATE INDEX to_do ON files (kind, mtime) WHERE done = 0;
             CREATE TABLE parts (id INTEGER PRIMARY KEY, file INTEGER NOT NULL REFERENCES files ON DELETE CASCADE, at REAL, way BLOB, words TEXT NOT NULL);
             CREATE INDEX by_file ON parts (file);
             CREATE VIRTUAL TABLE texts USING fts5 (words, content = 'parts', content_rowid = 'id', tokenize = 'unicode61 remove_diacritics 2', prefix = '2 3');
             CREATE TRIGGER part_new AFTER INSERT ON parts WHEN new.words != '' BEGIN INSERT INTO texts (rowid, words) VALUES (new.id, new.words); END;
             CREATE TRIGGER part_gone AFTER DELETE ON parts WHEN old.words != '' BEGIN INSERT INTO texts (texts, rowid, words) VALUES ('delete', old.id, old.words); END;
             {TAGS}
             PRAGMA application_id = 0;
             PRAGMA user_version = {VERSION};"
        ))?;
        tx.commit()
    }

    /// What to look at next, and of that the newest: first all that takes no
    /// model (words in documents, the tags of music and films), then what
    /// pictures show, then films; those where people keep them (`mine`) before
    /// all others, as each takes long. `eyes`: there is a model to see with.
    /// `heavy`: also what takes long.
    pub fn next(&self, eyes: bool, heavy: bool) -> Result<Option<Todo>, String> {
        let mine = mine();
        let film = format!("AND upto > 0 {mine}");
        let steps = [
            (Kind::Document, "", true),
            (Kind::Music, "", true),
            (Kind::Film, "AND upto = 0", true),
            (Kind::Picture, mine, eyes),
            (Kind::Film, &film, eyes && heavy),
            (Kind::Picture, "", eyes),
            (Kind::Film, "AND upto > 0", eyes && heavy),
        ];
        for (kind, more, _) in steps.into_iter().filter(|s| s.2) {
            // (a file that ended this program twice is left alone)
            let sql = format!("SELECT id, path, kind, size, mtime, upto FROM files WHERE done = 0 AND tries < 2 AND kind = ? {more} ORDER BY mtime DESC LIMIT 1");
            let one = self.0.prepare_cached(&sql).and_then(|mut s| {
                s.query_row([kind as i64], |r| Ok(Todo { id: r.get(0)?, path: r.get(1)?, kind: Kind::from(r.get(2)?), size: r.get(3)?, mtime: r.get(4)?, upto: r.get(5)? })).optional()
            });
            if let Some(t) = one.map_err(err)? {
                return Ok(Some(t));
            }
        }
        Ok(None)
    }

    /// All names are there.
    pub fn listed(&self) -> Result<(), String> {
        self.0.execute_batch("PRAGMA application_id = 1").map_err(err)
    }

    /// There are files that were not looked at yet, or it has not begun.
    pub fn scanning(&self, eyes: bool) -> Result<bool, String> {
        let todo = "SELECT EXISTS (SELECT 1 FROM files WHERE done = 0 AND tries < 2 AND (? OR kind IN (2, 4) OR (kind = 5 AND upto = 0))) OR (SELECT application_id = 0 FROM pragma_application_id)";
        self.0.prepare_cached(todo).and_then(|mut s| s.query_row([eyes], |r| r.get(0))).map_err(err)
    }

    pub fn begin(&self, t: &Todo) -> Result<(), String> {
        if t.upto == 0.0 {
            self.0.execute("DELETE FROM parts WHERE file = ?", [t.id]).map_err(err)?;
            self.0.execute("DELETE FROM tags WHERE file = ?", [t.id]).map_err(err)?;
        }
        self.0.execute("UPDATE files SET tries = tries + 1, by = ?, mark = ? WHERE id = ?", params![by(t.kind), mark(Path::new(&t.path)), t.id]).map_err(err).map(|_| ())
    }

    /// Keeps parts, and that a film was seen up to there. False: the file is
    /// gone or another one by now.
    pub fn add(&mut self, t: &Todo, parts: &[Part], upto: f64) -> Result<bool, String> {
        let mut work = || {
            let tx = self.0.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            let same = tx.execute("UPDATE files SET tries = 0, upto = ? WHERE id = ? AND size = ? AND mtime = ?", params![upto, t.id, t.size, t.mtime])? == 1;
            if same {
                let mut new = tx.prepare_cached("INSERT INTO parts (file, at, way, words) VALUES (?, ?, ?, ?)")?;
                let mut tag_it = tx.prepare_cached("INSERT INTO tags (file, tag, sure, at) VALUES (?, ?, ?, ?) ON CONFLICT DO UPDATE SET sure = excluded.sure, at = excluded.at WHERE excluded.sure > sure")?;
                for p in parts {
                    new.execute(params![t.id, p.at, p.way.as_ref().map(pack), spaced(p.words.trim())])?;
                    for (tag, sure) in &p.tags {
                        tag_it.execute(params![t.id, tag, sure, p.at])?;
                    }
                }
            }
            tx.commit()?;
            Ok(same)
        };
        work().map_err(err)
    }

    /// What was seen of a file so far.
    pub fn ways(&self, t: &Todo) -> Result<Vec<Way>, String> {
        let work = || {
            let mut s = self.0.prepare("SELECT way FROM parts WHERE file = ? AND way IS NOT NULL")?;
            let all = s.query_map([t.id], |r| r.get::<_, Vec<u8>>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(all.iter().filter(|b| b.len() == SIZE).map(|b| unpack(b)).collect())
        };
        work().map_err(err)
    }

    pub fn finish(&self, t: &Todo) -> Result<(), String> {
        self.0.execute("UPDATE files SET done = 1, tries = 0, upto = 0 WHERE id = ? AND size = ? AND mtime = ?", params![t.id, t.size, t.mtime]).map_err(err).map(|_| ())
    }

    /// Files that were looked at in another way than now have their turn
    /// again. How many.
    pub fn renew(&self, eyes: bool) -> Result<usize, String> {
        let mut n = 0;
        // (without a model nothing better comes of it)
        for kind in [Kind::Document, Kind::Music, Kind::Picture, Kind::Film].into_iter().filter(|k| eyes || *k < Kind::Picture || *k == Kind::Music) {
            n += self.0.execute("UPDATE files SET done = 0, tries = 0, upto = 0 WHERE kind = ?1 AND by NOT IN (0, ?2) AND (done = 1 OR tries > 0 OR upto > 0)", params![kind as i64, by(kind)]).map_err(err)?;
        }
        Ok(n)
    }

    /// The same for a file, or all in a folder, because somebody asks.
    pub fn again(&self, path: &str) -> Result<usize, String> {
        let path = path.trim_end_matches('/');
        let sql = "UPDATE files SET done = 0, tries = 0, upto = 0 WHERE (path = ?1 OR (path > ?1 || '/' AND path < ?1 || '0')) AND kind >= 2 AND (by != 0 OR done = 0)";
        self.0.execute(sql, [path]).map_err(err)
    }

    /// It was stopped, which is not the file's fault.
    pub fn later(&self, t: &Todo) {
        let _ = self.0.execute("UPDATE files SET tries = 0 WHERE id = ?", [t.id]);
    }

    /// What a file shows, the surest first. None: it was not looked at yet, or
    /// it is another file by now.
    pub fn tags(&self, path: &str, size: i64, mtime: i64) -> Result<Option<Vec<String>>, String> {
        let work = || {
            let id: Option<i64> = self.0.query_row("SELECT id FROM files WHERE path = ? AND size = ? AND mtime = ? AND done = 1", params![path, size, mtime], |r| r.get(0)).optional()?;
            let Some(id) = id else { return Ok(None) };
            let mut s = self.0.prepare("SELECT tag FROM tags WHERE file = ? ORDER BY sure DESC")?;
            let all = s.query_map([id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
            Ok(Some(all))
        };
        work().map_err(err)
    }

    /// For each kind: how many there are, and how many still have to be looked at.
    pub fn counts(&self) -> Result<Vec<(Kind, i64, i64)>, String> {
        let mut s = self.0.prepare("SELECT kind, count(*), sum(done = 0 AND tries < 2) FROM files GROUP BY kind").map_err(err)?;
        let all = s.query_map([], |r| Ok((Kind::from(r.get(0)?), r.get(1)?, r.get(2)?))).map_err(err)?;
        all.collect::<Result<_, _>>().map_err(err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_index_of_before() {
        let dir = std::env::temp_dir().join(format!("splash-search-old-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // as version 1 made it, with a document, a photo, an icon and a new file
        Connection::open(dir.join("index.db")).unwrap().execute_batch(
            "CREATE TABLE files (id INTEGER PRIMARY KEY, path TEXT NOT NULL UNIQUE, parent TEXT NOT NULL, name TEXT NOT NULL,
                 kind INTEGER NOT NULL, size INTEGER NOT NULL, mtime INTEGER NOT NULL, ino INTEGER NOT NULL,
                 done INTEGER NOT NULL, tries INTEGER NOT NULL DEFAULT 0, upto REAL NOT NULL DEFAULT 0);
             CREATE TABLE parts (id INTEGER PRIMARY KEY, file INTEGER NOT NULL REFERENCES files ON DELETE CASCADE, at REAL, way BLOB, words TEXT NOT NULL);
             CREATE VIRTUAL TABLE texts USING fts5 (words, content = 'parts', content_rowid = 'id', tokenize = 'unicode61 remove_diacritics 2', prefix = '2 3');
             INSERT INTO files (path, parent, name, kind, size, mtime, ino, done) VALUES ('/a.txt', '', 'a.txt', 2, 1, 1, 1, 1), ('/b.jpg', '', 'b.jpg', 3, 1, 1, 2, 1), ('/i.png', '', 'i.png', 3, 1, 1, 3, 1), ('/n.txt', '', 'n.txt', 2, 1, 1, 4, 0);
             INSERT INTO parts (file, words) VALUES (1, 'walrus'), (2, '');
             PRAGMA application_id = 1; PRAGMA user_version = 1;").unwrap();
        let s = Store::open(&dir).unwrap();
        assert_eq!(s.0.query_row("SELECT count(*) FROM parts", [], |r| r.get::<_, i64>(0)).unwrap(), 2);
        // only the photo
        assert_eq!(s.renew(true).unwrap(), 1);
        assert_eq!(s.counts().unwrap(), [(Kind::Document, 2, 1), (Kind::Picture, 2, 1)]);
        assert_eq!((s.tags("/b.jpg", 1, 1).unwrap(), s.tags("/i.png", 1, 1).unwrap()), (None, Some(vec![])));
        assert_eq!(Store::open(&dir).unwrap().renew(true).unwrap(), 0);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn many_open_a_new_one() {
        let dir = std::env::temp_dir().join(format!("splash-search-store-{}", std::process::id()));
        for _ in 0..60 {
            let _ = std::fs::remove_dir_all(&dir);
            std::thread::scope(|s| {
                for i in 0..12 {
                    let dir = &dir;
                    s.spawn(move || {
                        let new = Store::open(dir).unwrap();
                        new.0.execute("INSERT INTO files (path, parent, name, kind, size, mtime, ino, done) VALUES (?, '', '', 1, 0, 0, 0, 1)", [i.to_string()]).unwrap();
                    });
                }
            });
            assert_eq!(Store::open(&dir).unwrap().counts().unwrap(), [(Kind::Other, 12, 0)]);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
