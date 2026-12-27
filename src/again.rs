//! When a file has to be looked at again: it became another file, or this
//! program sees more in that kind of file than when it was looked at.
//!
//! A file is another one when its size or date is. When only its status
//! changed (it was replaced by one with the same date, or got other rights or
//! tags), its [`mark`] tells. How it was looked at is kept as [`by`].

use crate::eye::Side;
use crate::store::Kind;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::OnceLock;

/// Raise the number of a kind when more is read from it, or it is read better:
/// all files of that kind are looked at again, one by one, and are found as
/// before until it is their turn.
const HOW: [(Kind, u32); 4] = [(Kind::Document, 1), (Kind::Picture, 3), (Kind::Music, 1), (Kind::Film, 2)];

fn hash(from: u64, b: &[u8]) -> u64 {
    b.iter().fold(from, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100000001b3))
}
const START: u64 = 0xcbf29ce484222325;

/// A model: another one has another size. (Its date is that of the update.)
fn model(h: u64, file: &Path) -> u64 {
    let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
    hash(hash(h, name.as_bytes()), &file.metadata().map_or(0, |m| m.len()).to_le_bytes())
}

/// How files of this kind are looked at now: the rules, the models, and the
/// words for what can be seen. Never 0, which is: not looked at.
pub fn by(kind: Kind) -> i64 {
    static ALL: OnceLock<Vec<(Kind, i64)>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        let eye = [crate::scan::EYE, Side::Photo.file(), Side::Drawn.file()].iter().fold(START, |h, f| model(h, &crate::models().join(f)));
        let mut ocr: Vec<_> = std::fs::read_dir(splash_ocr::models()).into_iter().flatten().flatten().map(|f| f.path()).filter(|p| p.is_file()).collect();
        ocr.sort();
        let reads = ocr.iter().fold(START, |h, f| model(h, f));
        HOW.iter()
            .map(|(kind, n)| {
                let mut h = hash(START, &n.to_le_bytes());
                if *kind != Kind::Music {
                    h = hash(h, &reads.to_le_bytes());
                }
                if matches!(kind, Kind::Picture | Kind::Film) {
                    h = hash(h, &eye.to_le_bytes());
                    h = hash(h, &crate::tags::made().to_le_bytes());
                }
                (*kind, (h >> 1).max(1) as i64)
            })
            .collect()
    });
    all.iter().find(|a| a.0 == kind).map_or(0, |a| a.1)
}

/// What is at the beginning and at the end of a file. None: it cannot be read.
pub fn mark(file: &Path) -> Option<i64> {
    const SOME: u64 = 1 << 16;
    let mut f = std::fs::File::open(file).ok()?;
    let long = f.metadata().ok()?.len();
    let mut b = vec![];
    f.by_ref().take(SOME).read_to_end(&mut b).ok()?;
    if long > SOME {
        f.seek(SeekFrom::Start((long - SOME).max(SOME))).ok()?;
        f.take(SOME).read_to_end(&mut b).ok()?;
    }
    Some((hash(START, &b) >> 1) as i64)
}
