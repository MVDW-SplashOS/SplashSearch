//! Which files there are in the home folder, and what changed since.

use crate::query::place;
use crate::store::{err, Kind, Store};
use rusqlite::params;
use std::collections::{HashMap, HashSet};
use std::ffi::CString;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

/// More than this many files are not kept.
const MOST: usize = 1_000_000;

struct Seen {
    path: String,
    parent: String,
    name: String,
    kind: Kind,
    size: i64,
    mtime: i64,
    ino: i64,
    /// the tags somebody gave it, with commas
    own: String,
    /// when anything about it changed, its name or rights too
    ctime: i64,
    /// there is something to look at
    look: bool,
}

struct Known {
    id: i64,
    kind: Kind,
    size: i64,
    mtime: i64,
    ino: i64,
    own: String,
    ctime: i64,
    mark: Option<i64>,
}

/// Folders that say so, or that programs fill and nobody looks into.
fn closed(dir: &Path) -> bool {
    let name = dir.file_name().unwrap_or_default().to_string_lossy();
    matches!(&*name, "node_modules" | "__pycache__" | "lost+found") || [".nomedia", ".trackerignore", "CACHEDIR.TAG", "pyvenv.cfg"].iter().any(|f| dir.join(f).exists())
}

/// The pictures of a program somebody works on are its icons and tests.
fn project(root: &Path, dir: &Path) -> bool {
    dir.ancestors().take_while(|d| *d != root && d.starts_with(root)).any(|d| d.join(".git").exists())
}

pub struct Walk {
    /// the folders to look in
    roots: Vec<PathBuf>,
    without: HashSet<PathBuf>,
    watch: Option<Watch>,
}

impl Walk {
    pub fn new(folders: &[PathBuf], without: &[PathBuf]) -> Walk {
        // (/home is a link to /var/home on SplashOS: the names as people know them)
        let known = |all: &[PathBuf]| all.iter().filter_map(|p| Some(PathBuf::from(place(p.to_str()?)))).collect::<HashSet<_>>();
        let without = known(without);
        Walk { roots: known(folders).into_iter().filter(|r| !without.contains(r)).collect(), without, watch: Watch::new() }
    }

    /// Which of the chosen folders it is in: the closest.
    fn root(&self, dir: &Path) -> Option<&PathBuf> {
        self.roots.iter().filter(|r| dir.starts_with(r)).max_by_key(|r| r.as_os_str().len())
    }

    /// One folder: its files, and the folders in it that are on the same disk.
    fn list(&mut self, dir: &Path, project: bool, dev: u64, to: &mut Vec<Seen>) -> Vec<PathBuf> {
        if let Some(w) = &mut self.watch {
            // (before reading it: what comes in between is told)
            w.add(dir);
        }
        let mut dirs = vec![];
        let Some(parent) = dir.to_str() else { return dirs };
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = e.file_name();
            let Some(name) = name.to_str().filter(|n| !n.starts_with('.') && !n.ends_with('~')) else { continue };
            // (not of what a link points at)
            let Ok(m) = e.metadata() else { continue };
            let path = e.path();
            let kind = if m.is_dir() {
                if m.dev() != dev || closed(&path) || self.without.contains(&path) {
                    continue;
                }
                dirs.push(path.clone());
                Kind::Folder
            } else if m.is_file() && ![".part", ".crdownload", ".tmp", ".swp"].iter().any(|e| name.ends_with(e)) {
                Kind::of(name)
            } else {
                continue;
            };
            let look = kind >= Kind::Document && m.size() > 0 && (kind == Kind::Document || !project);
            let mtime = m.mtime().saturating_mul(1_000_000_000).saturating_add(m.mtime_nsec());
            let ctime = m.ctime().saturating_mul(1_000_000_000).saturating_add(m.ctime_nsec());
            let own = if kind == Kind::Folder { String::new() } else { splash_search_client::own_tags(&path).join(",") };
            to.push(Seen { path: format!("{}/{name}", parent.trim_end_matches('/')), parent: parent.into(), name: name.to_lowercase(), kind, size: m.size() as i64, mtime, ino: m.ino() as i64, own, ctime, look });
        }
        dirs
    }

    /// Brings the index up to date with these folders, or with all of them.
    pub fn sync(&mut self, store: &mut Store, only: Option<&HashSet<PathBuf>>) -> Result<(), String> {
        let mut known: HashMap<String, Known> = HashMap::new();
        let mut read = |sql: &str, with: &[&dyn rusqlite::ToSql]| -> rusqlite::Result<()> {
            let mut s = store.0.prepare_cached(sql)?;
            let mut rows = s.query(with)?;
            while let Some(r) = rows.next()? {
                known.insert(r.get(0)?, Known { id: r.get(1)?, kind: Kind::from(r.get(2)?), size: r.get(3)?, mtime: r.get(4)?, ino: r.get(5)?, own: r.get(6)?, ctime: r.get(7)?, mark: r.get(8)? });
            }
            Ok(())
        };
        const ROW: &str = "SELECT path, id, kind, size, mtime, ino, own, ctime, mark FROM files";
        let mut todo = vec![];
        match only {
            None => {
                read(ROW, &[]).map_err(err)?;
                // what is on a disk that is not there now stays known
                let away: Vec<&PathBuf> = self.roots.iter().filter(|r| !r.is_dir()).collect();
                known.retain(|p, _| !self.root(Path::new(p)).is_some_and(|r| away.contains(&r)));
                todo.extend(self.roots.iter().filter(|r| r.is_dir()).cloned());
            }
            Some(dirs) => {
                for d in dirs {
                    let Some(p) = d.to_str() else { continue };
                    let Some(root) = self.root(d) else { continue };
                    read(&format!("{ROW} WHERE parent = ?"), &[&p]).map_err(err)?;
                    // (one that is hidden, closed or gone has nothing to show)
                    let shown = d.is_dir() && d.ancestors().take_while(|a| *a != root.as_path()).all(|a| !self.without.contains(a) && !a.file_name().unwrap_or_default().as_bytes().starts_with(b".") && !closed(a));
                    if shown {
                        todo.push(d.clone());
                    } else {
                        read(&format!("{ROW} WHERE path > ? || '/' AND path < ? || '0'"), &[&p, &p]).map_err(err)?;
                    }
                }
                // what was below a folder that is no longer there
                let gone: Vec<String> = known.iter().filter(|(p, k)| k.kind == Kind::Folder && !Path::new(p).is_dir()).map(|(p, _)| p.clone()).collect();
                let mut read = |p: &String| -> rusqlite::Result<()> {
                    let mut s = store.0.prepare_cached(&format!("{ROW} WHERE path > ? || '/' AND path < ? || '0'"))?;
                    let mut rows = s.query([p, p])?;
                    while let Some(r) = rows.next()? {
                        known.insert(r.get(0)?, Known { id: r.get(1)?, kind: Kind::from(r.get(2)?), size: r.get(3)?, mtime: r.get(4)?, ino: r.get(5)?, own: r.get(6)?, ctime: r.get(7)?, mark: r.get(8)? });
                    }
                    Ok(())
                };
                gone.iter().try_for_each(&mut read).map_err(err)?;
            }
        }
        let mut now = vec![];
        let mut been = HashSet::new();
        while let Some(d) = todo.pop() {
            if now.len() > MOST || !been.insert(d.clone()) {
                continue;
            }
            let Some(root) = self.root(&d) else { continue };
            let Ok(dev) = root.metadata().map(|m| m.dev()) else { continue };
            let p = project(root, &d);
            for sub in self.list(&d, p, dev, &mut now) {
                if only.is_none() || sub.to_str().is_some_and(|s| !known.contains_key(s)) {
                    todo.push(sub);
                }
            }
        }
        let mut new = vec![];
        let mut other = vec![];
        let mut tagged = vec![];
        for s in now {
            match known.remove(&s.path) {
                None => new.push(s),
                Some(k) if k.kind != s.kind || (s.kind != Kind::Folder && (k.size, k.mtime) != (s.size, s.mtime)) => other.push((k.id, s)),
                // (replaced by one with the same date and size)
                Some(k) if s.kind != Kind::Folder && (k.ctime, k.ino) != (s.ctime, s.ino) && k.mark.is_some_and(|m| crate::again::mark(Path::new(&s.path)).is_some_and(|n| n != m)) => other.push((k.id, s)),
                Some(k) if s.kind != Kind::Folder && (&k.own, k.ctime, k.ino) != (&s.own, s.ctime, s.ino) => tagged.push((k.id, s)),
                Some(_) => {}
            }
        }
        if tagged.is_empty() && new.is_empty() && other.is_empty() && known.is_empty() {
            return Ok(());
        }
        // the same file at another place needs no second look
        // (several names can be one file)
        let mut moved: HashMap<(i64, Kind), Vec<Known>> = HashMap::new();
        for k in known.into_values() {
            moved.entry((k.ino, k.kind)).or_default().push(k);
        }
        let work = || -> rusqlite::Result<()> {
            let tx = store.0.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            {
                let mut put = tx.prepare_cached("INSERT OR REPLACE INTO files (path, parent, name, kind, size, mtime, ino, done, own, ctime) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")?;
                let mut change = tx.prepare_cached("UPDATE files SET kind = ?, size = ?, mtime = ?, ino = ?, done = ?, tries = 0, upto = 0, own = ?, ctime = ? WHERE id = ?")?;
                let mut shift = tx.prepare_cached("UPDATE OR REPLACE files SET path = ?, parent = ?, name = ?, own = ?, ctime = ? WHERE id = ?")?;
                let mut tag = tx.prepare_cached("UPDATE files SET own = ?, ctime = ?, ino = ? WHERE id = ?")?;
                let mut old = tx.prepare_cached("DELETE FROM parts WHERE file = ?")?;
                let mut old_tags = tx.prepare_cached("DELETE FROM tags WHERE file = ?")?;
                let mut gone = tx.prepare_cached("DELETE FROM files WHERE id = ?")?;
                for s in new {
                    let same = moved.get_mut(&(s.ino, s.kind)).and_then(|all| {
                        let at = all.iter().position(|k| s.kind == Kind::Folder || (k.size, k.mtime) == (s.size, s.mtime))?;
                        Some(all.swap_remove(at).id)
                    });
                    if let Some(id) = same {
                        shift.execute(params![s.path, s.parent, s.name, s.own, s.ctime, id])?;
                    } else {
                        put.execute(params![s.path, s.parent, s.name, s.kind as i64, s.size, s.mtime, s.ino, !s.look, s.own, s.ctime])?;
                    }
                }
                for (id, s) in other {
                    change.execute(params![s.kind as i64, s.size, s.mtime, s.ino, !s.look, s.own, s.ctime, id])?;
                    if !s.look {
                        old.execute([id])?;
                        old_tags.execute([id])?;
                    }
                }
                for (id, s) in tagged {
                    tag.execute(params![s.own, s.ctime, s.ino, id])?;
                }
                for k in moved.values().flatten() {
                    gone.execute([k.id])?;
                }
            }
            tx.commit()
        };
        work().map_err(err)
    }

    /// Folders in which something changed, after waiting for it at most this
    /// long. None: something was missed, or cannot be told; look everywhere.
    pub fn changed(&mut self, wait: std::time::Duration) -> Option<HashSet<PathBuf>> {
        match &mut self.watch {
            Some(w) => w.changed(wait),
            None => {
                std::thread::sleep(wait);
                Some(HashSet::new())
            }
        }
    }

    /// Every change is told.
    pub fn sees_all(&self) -> bool {
        self.watch.as_ref().is_some_and(|w| !w.full)
    }
}

/// inotify, a watch for each folder.
struct Watch {
    fd: OwnedFd,
    dirs: HashMap<i32, PathBuf>,
    /// there may be no more watches
    full: bool,
}

impl Watch {
    fn new() -> Option<Watch> {
        let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC | libc::IN_NONBLOCK) };
        (fd >= 0).then(|| Watch { fd: unsafe { OwnedFd::from_raw_fd(fd) }, dirs: HashMap::new(), full: false })
    }

    fn add(&mut self, dir: &Path) {
        const WHAT: u32 = libc::IN_CLOSE_WRITE | libc::IN_ATTRIB | libc::IN_CREATE | libc::IN_DELETE | libc::IN_MOVED_FROM | libc::IN_MOVED_TO | libc::IN_ONLYDIR | libc::IN_DONT_FOLLOW;
        let Ok(p) = CString::new(dir.as_os_str().as_bytes()) else { return };
        let n = unsafe { libc::inotify_add_watch(self.fd.as_raw_fd(), p.as_ptr(), WHAT) };
        if n >= 0 {
            self.dirs.insert(n, dir.to_path_buf());
        } else if std::io::Error::last_os_error().raw_os_error() == Some(libc::ENOSPC) {
            self.full = true;
        }
    }

    fn changed(&mut self, wait: std::time::Duration) -> Option<HashSet<PathBuf>> {
        let mut out = HashSet::new();
        let mut p = libc::pollfd { fd: self.fd.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        if unsafe { libc::poll(&mut p, 1, wait.as_millis().min(i32::MAX as u128) as i32) } <= 0 {
            return Some(out);
        }
        let (mut buffer, mut missed) = (vec![0u8; 1 << 16], false);
        loop {
            let n = unsafe { libc::read(p.fd, buffer.as_mut_ptr().cast(), buffer.len()) };
            let Some(mut b) = usize::try_from(n).ok().filter(|n| *n > 0).and_then(|n| buffer.get(..n)) else { break };
            while b.len() >= 16 {
                let number = |at: usize| u32::from_ne_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
                let (wd, mask, long) = (number(0) as i32, number(4), number(12) as usize);
                let name = &b[16..(16 + long).min(b.len())];
                missed |= mask & libc::IN_Q_OVERFLOW != 0;
                if mask & libc::IN_IGNORED != 0 {
                    self.dirs.remove(&wd);
                } else if let Some(d) = self.dirs.get(&wd).filter(|_| !name.starts_with(b".") || name.starts_with(b".nomedia") || name.starts_with(b".trackerignore")) {
                    out.insert(d.clone());
                }
                b = &b[(16 + long).min(b.len())..];
            }
        }
        (!missed).then_some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_looked_at_again() {
        use crate::again::by;
        use crate::store::Part;
        let dir = std::env::current_exe().unwrap().with_file_name(format!("again-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let home = dir.join("home");
        std::fs::create_dir_all(&home).unwrap();
        let (a, b) = (home.join("a.txt"), home.join("b.jpg"));
        std::fs::write(&a, "one").unwrap();
        std::fs::write(&b, "two").unwrap();
        std::fs::write(home.join("c.bin"), "nothing to look at").unwrap();
        let mut store = Store::open(&dir).unwrap();
        let mut walk = Walk::new(&[home.clone()], &[]);
        // looks at all there is to do, and says what that was
        let mut turn = |store: &mut Store| {
            walk.sync(store, None).unwrap();
            let mut did = vec![];
            while let Some(t) = store.next(true, true).unwrap() {
                store.begin(&t).unwrap();
                assert!(store.add(&t, &[Part { words: "walrus".into(), ..Part::default() }], 0.0).unwrap());
                store.finish(&t).unwrap();
                did.push(t.path.rsplit('/').next().unwrap().to_string());
            }
            did
        };
        assert_eq!(turn(&mut store), ["a.txt", "b.jpg"]);
        assert!(turn(&mut store).is_empty() && store.renew(true).unwrap() == 0);
        // other rights, another name for it, a tag: the same file
        std::fs::set_permissions(&a, std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();
        splash_search_client::add_tags(&a, "mine").unwrap();
        std::fs::hard_link(&b, dir.join("b2")).unwrap();
        assert!(turn(&mut store).is_empty());
        assert_eq!(store.0.query_row("SELECT own FROM files WHERE name = 'a.txt'", [], |r| r.get::<_, String>(0)).unwrap(), "mine");
        // another file with the same date and size in its place, and a copy of itself
        let swap = |p: &Path, what: &str| {
            let (new, date) = (dir.join("new"), p.metadata().unwrap().modified().unwrap());
            std::fs::write(&new, what).unwrap();
            std::fs::File::options().write(true).open(&new).unwrap().set_modified(date).unwrap();
            std::fs::rename(&new, p).unwrap();
        };
        swap(&a, "ONE");
        swap(&b, "two");
        assert_eq!(turn(&mut store), ["a.txt"]);
        assert!(turn(&mut store).is_empty());
        // this program sees more in pictures than it did
        store.0.execute("UPDATE files SET by = by - 1 WHERE by != 0 AND kind = 3", []).unwrap();
        assert_eq!((store.renew(false).unwrap(), store.renew(true).unwrap()), (0, 1));
        // (it is found until it has its turn)
        assert_eq!(store.0.query_row("SELECT count(*) FROM parts", [], |r| r.get::<_, i64>(0)).unwrap(), 2);
        assert_eq!(turn(&mut store), ["b.jpg"]);
        assert_eq!(store.0.query_row("SELECT by FROM files WHERE kind = 3", [], |r| r.get::<_, i64>(0)).unwrap(), by(Kind::Picture));
        // somebody asks
        assert_eq!((store.again(a.to_str().unwrap()).unwrap(), turn(&mut store)), (1, vec!["a.txt".to_string()]));
        assert_eq!(store.again(&format!("{}/", home.display())).unwrap(), 2);
        assert_eq!(turn(&mut store).len(), 2);
        assert_eq!((store.again("").unwrap(), store.again("/none").unwrap()), (2, 0));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn names_come_and_go() {
        let dir = std::env::temp_dir().join(format!("splash-search-walk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let home = dir.join("home");
        std::fs::create_dir_all(home.join("a/b")).unwrap();
        std::fs::write(home.join("a/b/one.txt"), "1").unwrap();
        // three names of one file
        for n in ["a/two.txt", "a/b/three.txt"] {
            std::fs::hard_link(home.join("a/b/one.txt"), home.join(n)).unwrap();
        }
        let mut store = Store::open(&dir).unwrap();
        let mut walk = Walk::new(&[home.clone()], &[]);
        let all = |s: &Store| {
            let mut q = s.0.prepare("SELECT path, id FROM files ORDER BY path").unwrap();
            let rows = q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))).unwrap().map(Result::unwrap);
            rows.map(|(p, id)| (p[home.to_str().unwrap().len() + 1..].to_string(), id)).collect::<Vec<_>>()
        };
        let names = |s: &Store| all(s).into_iter().map(|a| a.0).collect::<Vec<_>>();
        walk.sync(&mut store, None).unwrap();
        assert_eq!(names(&store), ["a", "a/b", "a/b/one.txt", "a/b/three.txt", "a/two.txt"]);
        let ids = |s: &Store| all(s).into_iter().map(|a| a.1).collect::<HashSet<_>>();
        let before = ids(&store);
        // another name for the folder: the same files
        std::fs::rename(home.join("a"), home.join("z")).unwrap();
        walk.sync(&mut store, Some(&HashSet::from([home.clone()]))).unwrap();
        assert_eq!(names(&store), ["z", "z/b", "z/b/one.txt", "z/b/three.txt", "z/two.txt"]);
        assert_eq!(ids(&store), before);
        // closed, and all of it gone
        std::fs::write(home.join("z/.nomedia"), "").unwrap();
        walk.sync(&mut store, Some(&HashSet::from([home.join("z")]))).unwrap();
        assert_eq!(names(&store).iter().filter(|n| n.contains(".txt")).count(), 0);
        std::fs::remove_dir_all(home.join("z")).unwrap();
        walk.sync(&mut store, None).unwrap();
        assert!(names(&store).is_empty());
        // two folders, one of them hidden in the other, and one left out
        for f in ["in/a.txt", "in/not/b.txt", "in/.hidden/c.txt", "other/d.txt"] {
            let f = home.join(f);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, "1").unwrap();
        }
        let mut walk = Walk::new(&[home.join("in"), home.join("in/.hidden/")], &[home.join("in/not")]);
        walk.sync(&mut store, None).unwrap();
        assert_eq!(names(&store), ["in/.hidden/c.txt", "in/a.txt"]);
        walk.sync(&mut store, Some(&HashSet::from([home.join("in/not"), home.join("other"), home.join("in/.hidden")]))).unwrap();
        assert_eq!(names(&store), ["in/.hidden/c.txt", "in/a.txt"]);
        // a disk that is taken out, and a folder that is no longer wanted
        std::fs::rename(home.join("in"), home.join("away")).unwrap();
        walk.sync(&mut store, None).unwrap();
        assert_eq!(names(&store), ["in/.hidden/c.txt", "in/a.txt"]);
        Walk::new(&[home.join("other")], &[]).sync(&mut store, None).unwrap();
        assert_eq!(names(&store), ["other/d.txt"]);
        Walk::new(&[], &[]).sync(&mut store, None).unwrap();
        assert!(names(&store).is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
