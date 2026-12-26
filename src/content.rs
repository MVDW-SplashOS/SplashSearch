//! The words in a document.

use crate::picture::Stream;
use crate::store::Part;
use image::RgbImage;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};

/// More of a file is not read.
const MOST: u64 = 8 << 20;
/// Nor is more text of one kept: some 400 pages.
const KEPT: usize = 2 << 20;
/// Pages that are pictures of paper.
const PAGES: &str = "60";

fn output(c: &mut Command) -> Result<String, String> {
    let name = c.get_program().to_string_lossy().into_owned();
    let mut child = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| format!("{name}: {e}"))?;
    let mut out = vec![];
    let read = child.stdout.take().ok_or("no output")?.take(MOST).read_to_end(&mut out);
    let _ = child.kill();
    let _ = child.wait();
    read.map_err(|e| format!("{name}: {e}"))?;
    Ok(String::from_utf8_lossy(&out).into_owned())
}

/// `read`: the words in a picture, for scanned paper.
pub fn parts(file: &Path, read: &mut dyn FnMut(&RgbImage) -> Result<String, String>) -> Result<Vec<Part>, String> {
    let end = file.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let mut text = match end.as_str() {
        "pdf" => {
            let text = output(Command::new("pdftotext").args(["-q", "-enc", "UTF-8"]).arg(file).arg("-"))?;
            if text.chars().filter(|c| c.is_alphanumeric()).count() < 40 {
                let mut out = vec![];
                for page in Stream::new(Command::new("pdftoppm").args(["-q", "-r", "130", "-l", PAGES]).arg(file))? {
                    out.push(Part { words: read(&page)?, ..Part::default() });
                }
                return Ok(out);
            }
            text
        }
        "docx" | "docm" | "dotx" | "xlsx" | "xlsm" | "pptx" | "pptm" | "ppsx" | "odt" | "ott" | "ods" | "odp" | "odg" | "epub" => packed(file)?,
        _ => {
            let mut b = vec![];
            std::fs::File::open(file).and_then(|f| f.take(MOST).read_to_end(&mut b)).map_err(|e| e.to_string())?;
            let text = match &b[..] {
                [0xFF, 0xFE, b @ ..] => String::from_utf16_lossy(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()),
                b if b.contains(&0) => return Err("no text".into()),
                b => String::from_utf8_lossy(b).into_owned(),
            };
            match end.as_str() {
                "html" | "htm" | "xhtml" => bare(&text),
                "rtf" => rich(&text),
                _ => text,
            }
        }
    };
    if text.len() > KEPT {
        text.truncate((0..=KEPT).rev().find(|i| text.is_char_boundary(*i)).unwrap_or(0));
    }
    Ok(vec![Part { words: text, ..Part::default() }])
}

/// The files with text in a document that is a zip.
fn packed(file: &Path) -> Result<String, String> {
    let f = std::fs::File::open(file).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(std::io::BufReader::new(f)).map_err(|e| e.to_string())?;
    let mut out = String::new();
    for i in 0..z.len() {
        let Ok(f) = z.by_index(i) else { continue };
        let n = f.name().map(|n| n.to_lowercase()).unwrap_or_default();
        let wanted = n == "content.xml"
            || n == "xl/sharedstrings.xml"
            || (n.starts_with("word/") && ["document", "footnotes", "endnotes", "header", "footer", "comments"].iter().any(|p| n[5..].starts_with(p)) && n.ends_with(".xml"))
            || ((n.starts_with("ppt/slides/slide") || n.starts_with("ppt/notesslides/")) && n.ends_with(".xml"))
            || [".xhtml", ".html", ".htm"].iter().any(|e| n.ends_with(e));
        let room = MOST.saturating_sub(out.len() as u64);
        if !wanted || room == 0 {
            continue;
        }
        let mut b = vec![];
        // (what was packed can be endless)
        if f.take(MOST * 4).read_to_end(&mut b).is_ok() {
            out += &bare(&String::from_utf8_lossy(&b));
            out.push('\n');
        }
    }
    Ok(out)
}

/// The text of RTF.
fn rich(text: &str) -> String {
    let mut out = String::new();
    // for each group: nothing of it is text; signs to skip after a \\u
    let mut groups = vec![(false, 1usize)];
    let mut skip = 0;
    let mut c = text.chars().peekable();
    let mut put = |t: char, hidden: bool, skip: &mut usize| {
        if *skip > 0 {
            *skip -= 1;
        } else if !hidden {
            out.push(t);
        }
    };
    while let Some(t) = c.next() {
        let (hidden, after) = groups.last().copied().unwrap_or((false, 1));
        match t {
            '{' => groups.push((hidden, after)),
            '}' => {
                groups.pop();
                skip = 0;
            }
            '\r' | '\n' => {}
            '\\' => match c.next() {
                Some('\'') => {
                    let hex: String = c.by_ref().take(2).collect();
                    // (Latin-1, but for the signs of Windows-1252 people type)
                    let sign = match u8::from_str_radix(&hex, 16).unwrap_or(b' ') {
                        0x80 => '€',
                        0x85 => '…',
                        0x91 | 0x92 => '\'',
                        0x93 | 0x94 => '"',
                        0x96 | 0x97 => '-',
                        b => char::from(b),
                    };
                    put(sign, hidden, &mut skip);
                }
                Some('*') => groups.iter_mut().last().into_iter().for_each(|g| g.0 = true),
                Some('~') => put(' ', hidden, &mut skip),
                Some(s @ ('\\' | '{' | '}')) => put(s, hidden, &mut skip),
                Some(s) if s.is_ascii_alphabetic() => {
                    let mut word = String::from(s);
                    while let Some(s) = c.next_if(char::is_ascii_alphabetic) {
                        word.push(s);
                    }
                    let mut number = String::new();
                    while let Some(s) = c.next_if(|s| s.is_ascii_digit() || (*s == '-' && number.is_empty())) {
                        number.push(s);
                    }
                    c.next_if_eq(&' ');
                    match &*word {
                        "par" | "line" | "row" | "sect" | "page" => put('\n', hidden, &mut 0),
                        "tab" | "cell" => put(' ', hidden, &mut 0),
                        "fonttbl" | "colortbl" | "stylesheet" | "info" | "pict" | "object" => groups.iter_mut().last().into_iter().for_each(|g| g.0 = true),
                        "uc" => groups.iter_mut().last().into_iter().for_each(|g| g.1 = number.parse().unwrap_or(1)),
                        "u" => {
                            let n = number.parse::<i32>().unwrap_or(32);
                            put(char::from_u32(if n < 0 { n + 65536 } else { n } as u32).unwrap_or(' '), hidden, &mut 0);
                            skip = after;
                        }
                        _ => {}
                    }
                }
                _ => {}
            },
            t => put(t, hidden, &mut skip),
        }
    }
    out
}

/// Text without its marks: words stay whole when only their look changes.
pub fn bare(text: &str) -> String {
    let mut out = String::with_capacity(text.len() / 2);
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        plain(&rest[..at], &mut out);
        rest = &rest[at..];
        if let Some(r) = rest.strip_prefix("<!--") {
            rest = r.split_once("-->").map_or("", |r| r.1);
            continue;
        }
        let Some((tag, after)) = rest[1..].split_once('>') else { return out };
        rest = after;
        let name: String = tag.trim_start_matches('/').chars().take_while(|c| !c.is_whitespace() && *c != '/').collect::<String>().to_lowercase();
        if ["script", "style"].contains(&name.as_str()) && !tag.starts_with('/') && !tag.ends_with('/') {
            let end = format!("</{name}");
            // (as ASCII: the places stay the same)
            rest = rest.to_ascii_lowercase().find(&end).map_or("", |i| &rest[i..]);
        }
        if !["span", "b", "i", "u", "em", "strong", "font", "a", "small", "sub", "sup"].contains(&name.as_str()) && !["w:r", "w:t", "w:rpr", "w:proof", "w:lang", "w:book", "a:r", "a:t", "a:rpr", "text:span", "text:a", "r", "t", "rpr"].iter().any(|n| name == *n || (n.starts_with("w:") && n.len() > 4 && name.starts_with(n))) && !(name.starts_with("w:") && !["w:p", "w:tab", "w:br", "w:tc", "w:tr"].contains(&name.as_str())) {
            if !out.ends_with([' ', '\n']) {
                out.push(if ["p", "div", "w:p", "a:p", "text:p", "text:h", "li", "tr", "br", "si"].contains(&name.as_str()) { '\n' } else { ' ' });
            }
        }
    }
    plain(rest, &mut out);
    out
}

fn plain(t: &str, out: &mut String) {
    let mut rest = t;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let sign = rest[1..].char_indices().take(10).find(|c| c.1 == ';').map(|(end, _)| (&rest[1..=end], end + 2));
        let c = sign.and_then(|(name, _)| match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            n => {
                let n = n.strip_prefix('#')?;
                char::from_u32(n.strip_prefix(['x', 'X']).map_or_else(|| n.parse().ok(), |h| u32::from_str_radix(h, 16).ok())?)
            }
        });
        out.push(c.unwrap_or('&'));
        rest = &rest[if c.is_some() { sign.map_or(1, |s| s.1) } else { 1 }..];
    }
    out.push_str(rest);
}

#[cfg(test)]
mod tests {
    use super::{bare, rich};

    #[test]
    fn marks_go_and_words_stay() {
        assert_eq!(bare("<w:p><w:r><w:rPr><w:b/></w:rPr><w:t>Rek</w:t></w:r><w:r><w:t>ening &amp; meer</w:t></w:r></w:p><w:p>two</w:p>").trim(), "Rekening & meer\ntwo");
        assert_eq!(bare("<style>p{a:b}</style><p>caf&#233; &x; <b>go</b>ne<script>if(a<b)</script><!-- <p>no --> on").split_whitespace().collect::<Vec<_>>(), ["café", "&x;", "gone", "on"]);
        assert_eq!(bare("a < b"), "a ");
    }

    #[test]
    fn rich_text() {
        let t = r"{\rtf1\ansi{\fonttbl{\f0 Arial;}}{\*\generator Word;}\f0\b Rek\b0 ening caf\'e9 \u8364?5\par two\tab\{x\}}";
        assert_eq!(rich(t), "Rekening café €5\ntwo {x}");
        assert_eq!(rich(r"}}\"), "");
    }
}
