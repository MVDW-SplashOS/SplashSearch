//! Splits a query into the pieces the model knows: SentencePiece's BPE with
//! the vocabulary of `tokenizer.model`, as Gemma and SigLIP 2 use it.

use std::collections::HashMap;
use std::path::Path;

const PAD: i64 = 0;
const END: i64 = 1;
const UNKNOWN: i64 = 3;
/// What the model reads, always as many.
pub const LONG: usize = 64;

pub struct Tokens {
    /// piece: its number, and how early it is put together
    pieces: HashMap<String, (i64, f32)>,
}

/// One field of a protobuf message: its number, and a number or bytes.
fn field<'a>(b: &mut &'a [u8]) -> Option<(u64, u64, &'a [u8])> {
    fn number(b: &mut &[u8]) -> Option<u64> {
        let mut n = 0;
        for i in 0..10 {
            let (c, rest) = b.split_first()?;
            *b = rest;
            n |= u64::from(c & 127) << (7 * i).min(63);
            if c & 128 == 0 {
                return Some(n);
            }
        }
        None
    }
    fn take<'a>(b: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
        let (a, rest) = b.split_at_checked(n)?;
        *b = rest;
        Some(a)
    }
    let key = number(b)?;
    Some(match key & 7 {
        0 => (key >> 3, number(b)?, &[]),
        1 => (key >> 3, 0, take(b, 8)?),
        2 => {
            let n = number(b)? as usize;
            (key >> 3, 0, take(b, n)?)
        }
        5 => (key >> 3, 0, take(b, 4)?),
        _ => return None,
    })
}

impl Tokens {
    pub fn open(file: &Path) -> Result<Tokens, String> {
        let data = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
        let (mut b, mut pieces, mut n) = (&data[..], HashMap::new(), 0);
        while !b.is_empty() {
            let (key, _, mut piece) = field(&mut b).ok_or_else(|| format!("{}: damaged", file.display()))?;
            if key != 1 {
                continue;
            }
            let (mut text, mut score, mut kind) = (String::new(), 0.0, 1);
            while let Some((key, number, bytes)) = field(&mut piece) {
                match key {
                    1 => text = String::from_utf8_lossy(bytes).into_owned(),
                    2 => score = f32::from_le_bytes(bytes.try_into().unwrap_or_default()),
                    3 => kind = number,
                    _ => {}
                }
            }
            // control signs (3) are never typed
            if kind != 3 {
                pieces.insert(text, (n, score));
            }
            n += 1;
        }
        Ok(Tokens { pieces })
    }

    /// The numbers of the pieces, with the end and what fills up the rest.
    pub fn of(&self, text: &str) -> Vec<i64> {
        let text = text.to_lowercase().split_whitespace().collect::<Vec<_>>().join("▁");
        let mut parts: Vec<String> = text.chars().map(String::from).collect();
        // the two neighbours that belong together most, until there are none
        while let Some((at, _)) = (0..parts.len().saturating_sub(1))
            .filter_map(|i| Some((i, self.pieces.get(&(parts[i].clone() + &parts[i + 1]))?.1)))
            .reduce(|a, b| if b.1 > a.1 { b } else { a })
        {
            let next = parts.remove(at + 1);
            parts[at].push_str(&next);
        }
        let mut out = Vec::with_capacity(LONG);
        for p in parts {
            match self.pieces.get(&p) {
                Some((n, _)) => out.push(*n),
                None => out.extend(p.bytes().map(|b| self.pieces.get(&format!("<0x{b:02X}>")).map_or(UNKNOWN, |p| p.0))),
            }
        }
        out.truncate(LONG - 1);
        out.push(END);
        out.resize(LONG, PAD);
        out
    }
}
