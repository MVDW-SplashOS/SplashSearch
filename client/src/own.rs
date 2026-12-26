//! The tags somebody gives a file. They are kept with the file itself, in
//! `user.xdg.tags`, where other file managers look for them too: they go
//! along when it moves, and nothing in the file changes.

use std::ffi::CString;
use std::io::{Error, ErrorKind, Result};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

const NAME: &std::ffi::CStr = c"user.xdg.tags";
/// No disk keeps more than 64 KB; this is plenty.
const LONG: usize = 100;

fn path(file: &Path) -> Result<CString> {
    CString::new(file.as_os_str().as_bytes()).map_err(|_| Error::from(ErrorKind::InvalidInput))
}

fn read(file: &Path) -> Result<Vec<String>> {
    let p = path(file)?;
    // (nearly every file has none: no room is made for that)
    let some = unsafe { libc::getxattr(p.as_ptr(), NAME.as_ptr(), std::ptr::null_mut(), 0) };
    let mut b = vec![0u8; if some > 0 { 1 << 16 } else { 0 }];
    let n = unsafe { libc::getxattr(p.as_ptr(), NAME.as_ptr(), b.as_mut_ptr().cast(), b.len()) };
    let Ok(n) = usize::try_from(n) else {
        let e = Error::last_os_error();
        // (none, or a disk that cannot keep any)
        return if matches!(e.raw_os_error(), Some(libc::ENODATA | libc::ENOTSUP)) { Ok(vec![]) } else { Err(e) };
    };
    let mut out: Vec<String> = vec![];
    for t in String::from_utf8_lossy(&b[..n]).split(',').filter_map(neat) {
        if !out.iter().any(|o| same(o, &t)) {
            out.push(t);
        }
    }
    Ok(out)
}

/// A tag as it is kept: on one line, and a comma ends it. None: nothing is left.
pub fn neat(tag: &str) -> Option<String> {
    let t = tag.replace([',', '\0'], " ").split_whitespace().collect::<Vec<_>>().join(" ").chars().take(LONG).collect::<String>();
    (!t.is_empty()).then_some(t)
}

pub fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// The tags somebody gave it.
pub fn own_tags(file: &Path) -> Vec<String> {
    read(file).unwrap_or_default()
}

fn write(file: &Path, tags: &[String]) -> Result<()> {
    let p = path(file)?;
    let all = tags.join(",");
    let r = if tags.is_empty() { unsafe { libc::removexattr(p.as_ptr(), NAME.as_ptr()) } } else { unsafe { libc::setxattr(p.as_ptr(), NAME.as_ptr(), all.as_ptr().cast(), all.len(), 0) } };
    match r {
        0 => Ok(()),
        _ if Error::last_os_error().raw_os_error() == Some(libc::ENODATA) => Ok(()),
        _ => Err(Error::last_os_error()),
    }
}

/// Gives it these too (more than one with commas); tells all it has now.
pub fn add_tags(file: &Path, tags: &str) -> Result<Vec<String>> {
    let mut all = read(file)?;
    let before = all.len();
    for t in tags.split(',').filter_map(neat) {
        if !all.iter().any(|a| same(a, &t)) {
            all.push(t);
        }
    }
    if all.len() > before {
        write(file, &all)?;
    }
    Ok(all)
}

pub fn remove_tag(file: &Path, tag: &str) -> Result<Vec<String>> {
    let mut all = read(file)?;
    let before = all.len();
    all.retain(|t| !same(t, tag));
    if all.len() < before {
        write(file, &all)?;
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn come_and_go() {
        // (not in /tmp: not every one can keep them)
        let f = std::env::current_exe().unwrap().with_file_name(format!("own-tags-{}", std::process::id()));
        std::fs::write(&f, "as it was").unwrap();
        assert!(own_tags(&f).is_empty());
        assert_eq!(add_tags(&f, " Oma's  tuin , holiday,, HOLIDAY").unwrap(), ["Oma's tuin", "holiday"]);
        assert_eq!(add_tags(&f, "Holiday").unwrap().len(), 2);
        assert_eq!(own_tags(&f), ["Oma's tuin", "holiday"]);
        let moved = f.with_extension("moved");
        std::fs::rename(&f, &moved).unwrap();
        assert_eq!(remove_tag(&moved, "oma's TUIN").unwrap(), ["holiday"]);
        assert_eq!(remove_tag(&moved, "not there").unwrap(), ["holiday"]);
        assert!(remove_tag(&moved, "holiday").unwrap().is_empty() && own_tags(&moved).is_empty());
        assert_eq!(std::fs::read(&moved).unwrap(), b"as it was");
        std::fs::remove_file(&moved).unwrap();
        assert!(own_tags(&moved).is_empty() && add_tags(&moved, "a").is_err());
    }
}
