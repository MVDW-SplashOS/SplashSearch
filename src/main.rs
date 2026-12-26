use splash_search::query::{Found, Query};
use splash_search::store::Store;
use splash_search::{data, eyes, scan, serve, Settings};
use std::process::ExitCode;
use std::sync::atomic::Ordering::Relaxed;

const USAGE: &str = "usage: splash-search WORDS…       files with these words in their name or in them, or that show them
       splash-search --scan        look at what is new now, and tell about it
       splash-search --watch       the same, quietly, and go on with what changes
       splash-search --status      how far it is
       splash-search --tags FILE   what a picture shows, the surest first
       splash-search --rescan [PATH]  look again at a file, a folder, or everything
       splash-search --forget      delete all that was found out about the files
       splash-search --serve       answer an app (see client/)";

extern "C" fn stop(_: libc::c_int) {
    // (a second time: at once)
    if scan::STOP.swap(true, Relaxed) {
        unsafe { libc::_exit(1) };
    }
}

/// Everything else on this computer goes first, and half of the processors
/// stay free.
fn be_gentle() {
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, 19);
        let p: libc::sched_param = std::mem::zeroed();
        libc::sched_setscheduler(0, libc::SCHED_IDLE, &p);
        // (idle, for the disk; the programs it starts get the same)
        libc::syscall(libc::SYS_ioprio_set, 1, 0, 3 << 13);
    }
    let half = std::thread::available_parallelism().map_or(1, |n| n.get()).div_ceil(2).min(8);
    if std::env::var_os("RTEN_NUM_THREADS").is_none() {
        std::env::set_var("RTEN_NUM_THREADS", half.to_string());
    }
    std::env::set_var("SPLASH_OCR_GENTLE", "1");
}

fn look(forever: bool) -> Result<(), String> {
    let settings = Settings::load();
    if !settings.on {
        // (for the service that is all right: it is started again with other settings)
        return if forever { Ok(()) } else { Err("searching in files is switched off".into()) };
    }
    be_gentle();
    for s in [libc::SIGTERM, libc::SIGINT] {
        unsafe { libc::signal(s, stop as extern "C" fn(libc::c_int) as libc::sighandler_t) };
    }
    scan::run(&settings, forever, !forever)
}

fn status() -> Result<(), String> {
    for (kind, all, todo) in Store::open(&data())?.counts()? {
        println!("{:9} {all:8}{}", kind.name(), if todo > 0 { format!("  ({todo} to look at)") } else { String::new() });
    }
    Ok(())
}

/// The service sees by itself that there is something to do.
fn rescan(path: Option<&str>) -> Result<(), String> {
    let path = match path {
        None => String::new(),
        Some(p) => {
            let p = std::path::absolute(p).map_err(|e| e.to_string())?;
            let (dir, name) = (p.parent().unwrap_or(&p).to_string_lossy(), p.file_name().unwrap_or_default().to_string_lossy());
            format!("{}/{name}", splash_search::query::place(&dir))
        }
    };
    let n = Store::open(&data())?.again(&path)?;
    println!("{n} files will be looked at again");
    if n == 0 && !path.is_empty() { Err(format!("{path}: not in the index")) } else { Ok(()) }
}

/// From the index; a picture that is not in it is looked at now.
fn tags(file: &str) -> Result<(), String> {
    if !Settings::load().on || !eyes() {
        return Ok(());
    }
    for t in scan::tags(std::path::Path::new(file))? {
        println!("{t}");
    }
    Ok(())
}

fn find(q: &str) -> Result<(), String> {
    let mut query = Query::new(Store::open(&data())?);
    let words = query.words(q, None, 40)?;
    let reader = if eyes() {
        serve::reader().map_err(|e| eprintln!("{e}")).ok()
    } else {
        None
    };
    let (found, meant) = serve::all(&mut query, reader.as_ref(), q, words, None, 40);
    if let Some(m) = meant {
        println!("     “{m}”:");
    }
    show(found)
}

fn show(found: Vec<Found>) -> Result<(), String> {
    for f in found {
        let at = f.at.map(|a| format!(" at {}:{:02}", a as u64 / 60, a as u64 % 60)).unwrap_or_default();
        println!("{:4.2} {} {}{at}{}", f.score, f.why, f.path, if f.text.is_empty() { String::new() } else { format!("  “{}”", f.text) });
    }
    Ok(())
}

/// What was used by one thread is there for the next: else a scan takes twice
/// the memory, and keeps it.
fn be_small() {
    unsafe {
        libc::mallopt(libc::M_ARENA_MAX, 2);
        libc::mallopt(libc::M_MMAP_THRESHOLD, 1 << 18);
    }
}

fn main() -> ExitCode {
    be_small();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["--scan"] => look(false),
        ["--watch"] => look(true),
        ["--status"] => status(),
        ["--tags", file] => tags(file),
        ["--rescan"] => rescan(None),
        ["--rescan", path] => rescan(Some(path)),
        ["--forget"] => scan::forget(),
        ["--serve"] => serve::serve(),
        [] => Err(USAGE.into()),
        [a, ..] if a.starts_with("--") => Err(USAGE.into()),
        _ => find(&args.join(" ")),
    };
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
