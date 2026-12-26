//! Asks `splash-search` for files, by name and by what is in them. Without
//! GTK: the apps have different versions. The answers come on a thread of
//! their own.

mod own;
mod settings;
pub mod typo;
pub use own::{add_tags, neat, own_tags, remove_tag, same};
pub use settings::{home, Settings};

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Folder,
    Other,
    Document,
    Picture,
    Music,
    Film,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// the words are in its name
    Name,
    /// or in a tag somebody gave it
    Tag,
    /// or in the file
    Text,
    /// or it shows what they say
    Seen,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub path: PathBuf,
    pub kind: Kind,
    pub why: Why,
    /// the moment of a film, in seconds
    pub at: Option<f64>,
    /// the words around those that were looked for
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// To the question with that number. Not `last`: what can be seen in
    /// pictures comes after it, with these again.
    /// `scanning` (with the last): not every file was looked at yet.
    /// `meant`: what was typed looks like a mistake; those for these words are
    /// there too.
    Found { n: u64, found: Vec<Found>, last: bool, scanning: bool, meant: Option<String> },
    /// A small picture of a file (a PNG), if there is one.
    Small { path: PathBuf, at: Option<f64>, is: Option<PathBuf> },
}

fn program() -> PathBuf {
    std::env::var_os("SPLASH_SEARCH").map_or("splash-search".into(), PathBuf::from)
}

/// The program is there, and somebody wants it.
pub fn available() -> bool {
    installed() && Settings::load().on
}

pub fn installed() -> bool {
    let p = program();
    if p.components().count() > 1 {
        return p.exists();
    }
    std::env::var_os("PATH").is_some_and(|all| std::env::split_paths(&all).any(|d| d.join(&p).exists()))
}

/// What can be seen in a picture, the surest first, as words it is found by.
/// Takes seconds for one that was not looked at before. Empty when nobody
/// wants pictures to be looked at.
pub fn seen_tags(file: &Path) -> Vec<String> {
    if !available() {
        return vec![];
    }
    let out = Command::new(program()).arg("--tags").arg(file).stdin(Stdio::null()).stderr(Stdio::null()).output();
    out.map(|o| String::from_utf8_lossy(&o.stdout).lines().map(Into::into).collect()).unwrap_or_default()
}

/// The program, for as long as somebody searches.
pub struct Search {
    child: Child,
    to: ChildStdin,
    n: u64,
}

impl Search {
    /// `answer` is called on another thread, for each answer.
    pub fn start(answer: impl Fn(Answer) + Send + 'static) -> Option<Search> {
        let mut c = Command::new(program());
        c.arg("--serve").stdin(Stdio::piped()).stdout(Stdio::piped());
        unsafe {
            c.pre_exec(|| {
                // (a search does not outlive its app)
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                Ok(())
            });
        }
        let mut child = c.spawn().ok()?;
        let (to, from) = (child.stdin.take()?, child.stdout.take()?);
        std::thread::spawn(move || BufReader::new(from).lines().map_while(Result::ok).filter_map(|l| parse(&l)).for_each(answer));
        Some(Search { child, to, n: 0 })
    }

    fn say(&mut self, v: Value) -> bool {
        writeln!(self.to, "{v}").and_then(|_| self.to.flush()).is_ok()
    }

    /// Asks; a question before it that was not answered yet is forgotten. The
    /// number that its answers have, or None when the program is gone.
    pub fn ask(&mut self, q: &str, below: Option<&Path>, most: usize) -> Option<u64> {
        self.n += 1;
        let n = self.n;
        self.say(json!({"n": n, "q": q, "below": below.and_then(Path::to_str), "most": most})).then_some(n)
    }

    /// A question ends the wait for those asked before it: ask again for what
    /// is still wanted.
    pub fn small(&mut self, path: &Path, at: Option<f64>) {
        if let Some(p) = path.to_str() {
            self.say(json!({"small": p, "at": at}));
        }
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn parse(line: &str) -> Option<Answer> {
    let v: Value = serde_json::from_str(line).ok()?;
    if let Some(p) = v["small"].as_str() {
        return Some(Answer::Small { path: p.into(), at: v["at"].as_f64(), is: v["is"].as_str().map(Into::into) });
    }
    let one = |f: &Value| {
        Some(Found {
            path: f["path"].as_str()?.into(),
            kind: match f["kind"].as_str()? {
                "folder" => Kind::Folder,
                "document" => Kind::Document,
                "picture" => Kind::Picture,
                "music" => Kind::Music,
                "film" => Kind::Film,
                _ => Kind::Other,
            },
            why: match f["why"].as_str()? {
                "name" => Why::Name,
                "tag" => Why::Tag,
                "text" => Why::Text,
                _ => Why::Seen,
            },
            at: f["at"].as_f64(),
            text: f["text"].as_str().unwrap_or_default().into(),
        })
    };
    Some(Answer::Found { n: v["n"].as_u64()?, found: v["found"].as_array()?.iter().filter_map(one).collect(), last: v["last"].as_bool().unwrap_or(true), scanning: v["scanning"].as_bool().unwrap_or(false), meant: v["meant"].as_str().map(Into::into) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers() {
        let a = parse(r#"{"n":3,"found":[{"path":"/a/b.mp4","kind":"film","why":"seen","at":12.0,"text":"","score":1.4},{"path":"/c"}],"last":true,"scanning":true,"meant":"cat"}"#).unwrap();
        assert_eq!(a, Answer::Found { n: 3, found: vec![Found { path: "/a/b.mp4".into(), kind: Kind::Film, why: Why::Seen, at: Some(12.0), text: String::new() }], last: true, scanning: true, meant: Some("cat".into()) });
        assert_eq!(parse(r#"{"small":"/a","at":null,"is":"/b.png"}"#), Some(Answer::Small { path: "/a".into(), at: None, is: Some("/b.png".into()) }));
        assert_eq!(parse("nothing"), None);
    }
}
