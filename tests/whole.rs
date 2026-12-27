//! The program itself, on a home folder of its own.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Home {
    dir: PathBuf,
    watch: Option<Child>,
}

fn models(var: &str, sub: &str) -> PathBuf {
    std::env::var_os(var).map_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join(sub), PathBuf::from)
}

impl Home {
    fn new(name: &str) -> Home {
        let dir = std::env::temp_dir().join(format!("splash-search-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("home")).unwrap();
        Home { dir, watch: None }
    }

    fn put(&self, name: &str, what: impl AsRef<[u8]>) -> PathBuf {
        let p = self.dir.join("home").join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, what).unwrap();
        p
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_splash-search"));
        c.args(args).env("HOME", self.dir.join("home")).env("XDG_DATA_HOME", self.dir.join("data")).env("XDG_CACHE_HOME", self.dir.join("cache")).env("XDG_CONFIG_HOME", self.dir.join("config"));
        c.env("SPLASH_SEARCH_MODELS", models("SPLASH_SEARCH_MODELS", "models")).env("SPLASH_OCR_MODELS", models("SPLASH_OCR_MODELS", "models/ocr"));
        c
    }

    fn scan(&self) -> String {
        let out = self.command(&["--scan"]).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap()
    }

    /// What is found, as "why name", the best first.
    fn find(&self, q: &str) -> Vec<String> {
        let out = self.command(&[q]).output().unwrap();
        assert!(out.status.success() && out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
        let home = format!("{}/", self.dir.join("home").display());
        String::from_utf8(out.stdout).unwrap().lines().map(|l| l[5..].replace(&home, "")).collect()
    }

    fn until(&self, q: &str, right: impl Fn(&[String]) -> bool) {
        let end = Instant::now() + Duration::from_secs(40);
        loop {
            let f = self.find(q);
            if right(&f) {
                return;
            }
            assert!(Instant::now() < end, "{q}: {f:?}");
            std::thread::sleep(Duration::from_millis(300));
        }
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        if let Some(mut w) = self.watch.take() {
            let _ = w.kill();
            let _ = w.wait();
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn names_and_words() {
    let h = Home::new("words");
    h.put("Papers/Tax return 2025.txt", "nothing special");
    h.put("Papers/letter.html", "<p>Dear <b>Zo</b>\u{eb}, the <i>rhu</i>barb is ripe &amp; red</p><script>var hiddenword</script>");
    h.put("Papers/100%_sure.txt", "x");
    h.put("work/.git/config", "");
    h.put("work/docs/guide.md", "frobnicate it");
    h.put("work/node_modules/a/readme.md", "frobnicate this too");
    h.put(".secret/a.txt", "frobnicate");
    h.put("shut/.nomedia", "");
    h.put("shut/b.txt", "frobnicate");
    h.put("binary.txt", b"frob\0nicate");
    h.put("damaged.docx", "no zip");
    h.put("damaged.pdf", "no pdf");
    h.put("damaged.jpg", "no picture");
    h.put("damaged.mp4", "no film");
    std::os::unix::fs::symlink("/", h.dir.join("home/round")).unwrap();
    h.scan();
    assert_eq!(h.scan(), "", "everything was looked at once");
    assert_eq!(h.find("tax RETURN"), ["name Papers/Tax return 2025.txt"]);
    assert_eq!(h.find("zoe rhubarb"), ["text Papers/letter.html  “Dear Zoë, the rhubarb is ripe & red”"]);
    // one word in the name, the other in the file
    assert_eq!(h.find("letter ripe"), ["text Papers/letter.html"]);
    assert_eq!(h.find("frobnicate"), ["text work/docs/guide.md  “frobnicate it”"]);
    assert_eq!(h.find("0%_s"), ["name Papers/100%_sure.txt"]);
    assert_eq!(h.find("papers"), ["name Papers"]);
    for none in ["hiddenword", "\"", "* ORQ", "%", "zzz"] {
        assert!(h.find(none).iter().all(|f| none == "%" && f.contains("100%")), "{none}");
    }
}

#[test]
fn what_changes_is_followed() {
    let mut h = Home::new("changes");
    let a = h.put("a/first.txt", "walrus");
    h.watch = Some(h.command(&["--watch"]).stdout(Stdio::null()).spawn().unwrap());
    h.until("walrus", |f| f == ["text a/first.txt  “walrus”"]);
    // there may be only one
    assert!(!h.command(&["--scan"]).output().unwrap().status.success());
    h.put("b/c/second.txt", "a second walrus");
    h.until("walrus", |f| f.len() == 2);
    std::fs::write(&a, "a narwhal").unwrap();
    h.until("narwhal", |f| f == ["text a/first.txt  “a narwhal”"]);
    // a folder gets another name, with all that is in it
    std::fs::rename(h.dir.join("home/b"), h.dir.join("home/new")).unwrap();
    h.until("walrus", |f| f == ["text new/c/second.txt  “a second walrus”"]);
    // and what is in it is still followed
    h.put("new/c/third.txt", "walrus three");
    h.until("walrus", |f| f.len() == 2);
    std::fs::remove_dir_all(h.dir.join("home/new")).unwrap();
    h.until("walrus", |f| f.is_empty());
    h.until("second", |f| f.is_empty());
}

#[test]
fn without_a_model() {
    let h = Home::new("blind");
    h.put("one.jpg", photo("cat.jpg"));
    h.put("budget.rtf", r"{\rtf1 the walrus costs \'80 5}");
    h.put("src/main.rs", "// the walrus is drawn here");
    h.put("Makefile", "walrus: main.o");
    h.put("animals.txt", "a walrus");
    let made = |args: &[&str], name: &str| {
        assert!(Command::new("ffmpeg").args(["-nostdin", "-v", "error"]).args(args).arg(h.dir.join("home").join(name)).status().unwrap().success());
    };
    made(&["-f", "lavfi", "-i", "sine=d=1", "-metadata", "artist=The Walruses"], "song.ogg");
    made(&["-f", "lavfi", "-i", "color=d=1", "-metadata", "title=Walrus holiday"], "film.mkv");
    let run = |args: &[&str]| {
        let out = h.command(args).env("SPLASH_SEARCH_MODELS", h.dir.join("none")).output().unwrap();
        assert!(out.status.success());
        String::from_utf8(out.stdout).unwrap()
    };
    assert!(!run(&["--scan"]).contains("one.jpg"));
    let found = run(&["walrus"]);
    for name in ["budget.rtf", "main.rs", "Makefile", "animals.txt", "song.ogg", "film.mkv"] {
        assert!(found.contains(name), "{name}: {found}");
    }
    // documents before what is written for programs
    let at = |n: &str| found.find(n).unwrap();
    assert!(at("animals.txt") < at("Makefile") && at("budget.rtf") < at("main.rs"), "{found}");
    assert!(run(&["one"]).contains("name "));
    // and with one the picture still has its turn, and the film goes on
    let more = h.scan();
    assert!(more.contains("one.jpg") && more.contains("film.mkv") && !more.contains("song.ogg"), "{more}");
    assert_eq!(h.find("cat"), ["seen one.jpg"]);
    assert_eq!(h.scan(), "");
}

#[test]
fn as_somebody_wants_it() {
    let h = Home::new("settings");
    h.put("here/one.txt", "walrus");
    h.put("here/not/two.txt", "walrus");
    h.put("there/three.txt", "walrus");
    h.put("here/cat.jpg", photo("cat.jpg"));
    let far = h.dir.join("disk");
    std::fs::create_dir_all(&far).unwrap();
    std::fs::write(far.join("four.txt"), "walrus").unwrap();
    let set = |v: serde_json::Value| {
        std::fs::create_dir_all(h.dir.join("config/splash-search")).unwrap();
        std::fs::write(h.dir.join("config/splash-search/settings.json"), v.to_string()).unwrap();
    };
    let serve = |q: &str| {
        use std::io::Write;
        let mut c = h.command(&["--serve"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        writeln!(c.stdin.as_mut().unwrap(), "{}", serde_json::json!({"n": 1, "q": q})).unwrap();
        use std::io::BufRead;
        let mut lines = std::io::BufReader::new(c.stdout.take().unwrap()).lines();
        let last = loop {
            let v: serde_json::Value = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
            if v["last"] == true {
                break v;
            }
        };
        drop(c.stdin.take());
        c.wait().unwrap();
        last
    };
    let home = h.dir.join("home");
    set(serde_json::json!({"see": false, "folders": [home.join("here"), far], "without": [home.join("here/not")]}));
    assert!(!h.scan().contains("cat.jpg"));
    let found = h.find("walrus").join("\n");
    assert!(found.contains("one.txt") && found.contains("disk/four.txt") && !found.contains("two") && !found.contains("three"), "{found}");
    // nothing is waited for that nobody wants
    assert!(serve("cat")["scanning"] == false && serve("cat")["last"] == true);
    // off: no scan, no answers; the service ends well
    set(serde_json::json!({"on": false}));
    assert!(!h.command(&["--scan"]).output().unwrap().status.success());
    assert!(h.command(&["--watch"]).status().unwrap().success());
    assert_eq!(serve("cat"), serde_json::json!({"n": 1, "found": [], "last": true, "scanning": false}));
    assert!(h.dir.join("data/splash-search/index.db").exists());
    assert!(h.command(&["--forget"]).status().unwrap().success());
    assert!(!h.dir.join("data/splash-search/index.db").exists());
    // on again
    set(serde_json::json!({}));
    h.scan();
    assert_eq!(h.find("cat")[0], "name here/cat.jpg");
    assert_eq!(h.find("walrus").len(), 3);
}

#[test]
fn tags_and_mistakes() {
    let h = Home::new("tags");
    let cat = h.put("Pictures/one.jpg", photo("cat.jpg"));
    h.put("Pictures/two.jpg", photo("train.jpg"));
    h.put("Umbrella plan.txt", "the rhubarb is ripe");
    h.put("letter.txt", "more rhubarb");
    h.put("mail.txt", "I will recieve it");
    for i in 0..10 {
        h.put(&format!("mails/{i}.txt"), "you receive this");
    }
    // (every mistake is somewhere in source code)
    h.put("words.py", "['rhubrab', 'umberlla', 'nowheer']");
    let tags = |p: &Path| {
        let out = h.command(&["--tags", p.to_str().unwrap()]).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap().lines().map(String::from).collect::<Vec<_>>()
    };
    // one that was not looked at yet, or is no part of the index: now
    let now = tags(&cat);
    assert!(now.len() > 3 && now.contains(&"cat".into()) && now.contains(&"animal".into()) && !now.contains(&"train".into()), "{now:?}");
    h.scan();
    assert_eq!(tags(&cat), now);
    assert!(tags(&h.dir.join("home/letter.txt")).is_empty());
    assert!(h.find("animal").contains(&"seen Pictures/one.jpg".into()));
    // one's own come first, and nothing has to be looked at again
    match splash_search_client::add_tags(&cat, "Oma's Minoes, rhubarb") {
        Ok(_) => {
            assert_eq!(h.scan(), "");
            assert_eq!(h.find("minoes"), ["tag Pictures/one.jpg"]);
            assert_eq!(h.find("rhubarb")[0], "tag Pictures/one.jpg");
            assert_eq!(h.find("mineos"), ["“minoes”:", "tag Pictures/one.jpg"]);
            splash_search_client::remove_tag(&cat, "oma's minoes").unwrap();
            splash_search_client::remove_tag(&cat, "rhubarb").unwrap();
            h.scan();
            assert!(!h.find("minoes").contains(&"tag Pictures/one.jpg".into()));
        }
        // (a disk that keeps none)
        Err(e) => eprintln!("no tags of one's own here: {e}"),
    }
    // not typed quite right: in files, in a name, and both; the source code last
    let f = h.find("rhubrab");
    assert!(f[0] == "“rhubarb”:" && f.len() == 4 && f[3].starts_with("text words.py"), "{f:?}");
    assert_eq!(h.find("umberlla")[..2], ["“umbrella”:", "name Umbrella plan.txt"]);
    assert_eq!(h.find("umbrela rhubarb")[..2], ["“umbrella rhubarb”:", "text Umbrella plan.txt"]);
    // the mistake is somewhere: that first, and then what was meant
    let f = h.find("recieve");
    assert!(f[0] == "“receive”:" && f[1].starts_with("text mail.txt") && f[2].starts_with("text mails/") && f.len() == 12, "{f:?}");
    // right, or no word at all
    for q in ["rhubarb", "kat", "trein", "nowheer", "qqqqqq", "2026", "one.jpg"] {
        assert!(!h.find(q).iter().any(|f| f.starts_with('“')), "{q}: {:?}", h.find(q));
    }
    // looked at again when somebody asks
    assert!(h.command(&["--rescan", cat.parent().unwrap().to_str().unwrap()]).status().unwrap().success());
    let again = h.scan();
    assert!(again.lines().count() == 2 && again.contains("one.jpg") && again.contains("two.jpg"), "{again}");
    assert!(!h.command(&["--rescan", "/none"]).output().unwrap().status.success());
    assert_eq!(h.scan(), "");
}

#[test]
fn what_takes_no_model_goes_first() {
    let h = Home::new("order");
    for n in ["a.jpg", "b.jpg"] {
        h.put(n, photo("cat.jpg"));
    }
    h.put("c.txt", "words");
    let old = h.put("Pictures/old.jpg", photo("cat.jpg"));
    std::fs::File::options().write(true).open(old).unwrap().set_modified(std::time::SystemTime::now() - Duration::from_secs(1_000_000)).unwrap();
    assert!(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "color=d=1"]).arg(h.dir.join("home/d.mkv")).status().unwrap().success());
    let said = h.scan();
    let order: Vec<&str> = said.lines().filter_map(|l| l.rsplit('/').next()).collect();
    // and the pictures that people keep before others, however old
    assert_eq!((order[0], order[1], order[2], order[5], order.len()), ("c.txt", "d.mkv", "old.jpg", "d.mkv", 6), "{said}");
}

fn photo(n: &str) -> Vec<u8> {
    std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pictures").join(n)).unwrap()
}

/// A film of pictures, three seconds each.
fn film(h: &Home, name: &str, of: &[&str]) {
    let each = |p: &&str| ["-loop", "1", "-t", "3", "-i"].map(String::from).into_iter().chain([h.dir.join("home").join(p).display().to_string()]);
    let same: String = (0..of.len()).map(|i| format!("[{i}]scale=320:240,setsar=1,fps=10[p{i}];")).collect();
    let all: String = (0..of.len()).map(|i| format!("[p{i}]")).collect();
    let mut c = Command::new("ffmpeg");
    c.args(["-nostdin", "-v", "error"]).args(of.iter().flat_map(each)).args(["-filter_complex", &format!("{same}{all}concat=n={}", of.len()), "-metadata", "title=Holiday in Zanzibar"]);
    assert!(c.arg(h.dir.join("home").join(name)).status().unwrap().success());
}

#[test]
fn a_drawing_and_its_film() {
    let h = Home::new("drawn");
    h.put("one.jpg", photo("drawing.jpg"));
    h.put("two.jpg", photo("train.jpg"));
    film(&h, "a film.mkv", &["two.jpg", "one.jpg"]);
    h.scan();
    let tags = |n: &str| {
        let out = h.command(&["--tags", h.dir.join("home").join(n).to_str().unwrap()]).output().unwrap();
        String::from_utf8(out.stdout).unwrap().lines().map(String::from).collect::<Vec<_>>()
    };
    let (drawn, seen, both) = (tags("one.jpg"), tags("two.jpg"), tags("a film.mkv"));
    for t in ["girl", "blue hair", "twintails", "drawing", "person"] {
        assert!(drawn.contains(&t.into()) && !seen.contains(&t.into()) && both.contains(&t.into()), "{t}: {drawn:?} {seen:?} {both:?}");
    }
    assert!(seen.contains(&"train".into()) && !drawn.contains(&"train".into()) && both.contains(&"train".into()), "{seen:?} {both:?}");
    // at the moment that it is there
    let f = h.find("twintails");
    assert!(f.contains(&"seen one.jpg".into()) && f.contains(&"seen a film.mkv at 0:03".into()) && f.len() == 2, "{f:?}");
}

#[test]
fn pictures_and_films() {
    let h = Home::new("seen");
    h.put("one.jpg", photo("cat.jpg"));
    h.put("two.jpg", photo("train.jpg"));
    h.put("three.png", photo("text.png"));
    // the train for three seconds, then the cat
    film(&h, "a film.mkv", &["two.jpg", "one.jpg"]);
    h.scan();
    for q in ["cat", "kat", "猫"] {
        let f = h.find(q);
        assert!(f.contains(&"seen one.jpg".into()) && f.contains(&"seen a film.mkv at 0:03".into()) && f.len() == 2, "{q}: {f:?}");
    }
    let f = h.find("train");
    assert!(f.contains(&"seen two.jpg".into()) && f.iter().any(|f| f.starts_with("seen a film.mkv at 0:00")) && f.len() == 2, "{f:?}");
    assert!(h.find("quick brown fox")[0].starts_with("text three.png  “The quick brown fox"));
    assert!(h.find("zanzibar")[0].starts_with("text a film.mkv"));
    // the small picture of a moment
    let mut c = h.command(&["--serve"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    use std::io::{BufRead, Write};
    let ask = format!("{{\"small\":\"{}\",\"at\":4}}\n", h.dir.join("home/a film.mkv").display());
    c.stdin.as_mut().unwrap().write_all(ask.as_bytes()).unwrap();
    let mut line = String::new();
    std::io::BufReader::new(c.stdout.as_mut().unwrap()).read_line(&mut line).unwrap();
    let v: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(image::open(v["is"].as_str().unwrap()).unwrap().width(), 360);
    drop(c.stdin.take());
    assert!(c.wait().unwrap().success());
}
