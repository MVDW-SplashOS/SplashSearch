//! Opens a picture, whatever kind it is.

use image::{DynamicImage, ImageDecoder, ImageReader, RgbImage};
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Child, ChildStdout, Command, Stdio};

/// Pictures larger than this are not looked at.
pub const PIXELS: u64 = 200_000_000;

fn direct(file: &Path) -> Result<DynamicImage, String> {
    let text = |e: image::ImageError| e.to_string();
    let mut d = ImageReader::open(file).and_then(|r| r.with_guessed_format()).map_err(|e| e.to_string())?.into_decoder().map_err(text)?;
    let (w, h) = d.dimensions();
    if u64::from(w) * u64::from(h) > PIXELS {
        return Err("too large".into());
    }
    let turn = d.orientation().map_err(text)?;
    let mut p = DynamicImage::from_decoder(d).map_err(text)?;
    p.apply_orientation(turn);
    Ok(p)
}

/// What can be seen through is on white.
fn flat(p: DynamicImage) -> RgbImage {
    if !p.color().has_alpha() {
        return p.into_rgb8();
    }
    let p = p.into_rgba8();
    RgbImage::from_fn(p.width(), p.height(), |x, y| {
        let [r, g, b, a] = p.get_pixel(x, y).0;
        image::Rgb([r, g, b].map(|c| ((c as u32 * a as u32 + 255 * (255 - a as u32)) / 255) as u8))
    })
}

pub fn open(file: &Path) -> Result<RgbImage, String> {
    match direct(file) {
        Ok(p) => Ok(flat(p)),
        // (HEIC, AVIF, JPEG XL and what is slightly broken)
        Err(e) => Stream::new(ffmpeg().arg("-i").arg(address(file)).args(["-frames:v", "1", "-f", "image2pipe", "-c:v", "ppm", "-"]))?.next().ok_or(e),
    }
}

/// ffmpeg that reads nothing but files.
pub fn ffmpeg() -> Command {
    let mut c = Command::new("ffmpeg");
    c.args(["-nostdin", "-v", "error", "-threads", "2", "-protocol_whitelist", "file,pipe"]);
    c
}

/// A name with a colon is no address of something else.
pub fn address(file: &Path) -> std::ffi::OsString {
    let mut a = std::ffi::OsString::from("file:");
    a.push(file);
    a
}

/// Pictures that a program writes one after another, as PPM.
pub struct Stream {
    child: Child,
    from: BufReader<ChildStdout>,
}

impl Stream {
    pub fn new(c: &mut Command) -> Result<Stream, String> {
        let mut child = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| format!("{}: {e}", c.get_program().to_string_lossy()))?;
        let from = BufReader::with_capacity(1 << 18, child.stdout.take().ok_or("no output")?);
        Ok(Stream { child, from })
    }

    fn read(&mut self) -> Option<RgbImage> {
        let mut head = vec![];
        while head.len() < 4 {
            let mut line = String::new();
            if self.from.read_line(&mut line).ok()? == 0 {
                return None;
            }
            head.extend(line.split('#').next()?.split_whitespace().map(String::from));
        }
        let (w, h): (u32, u32) = (head[1].parse().ok()?, head[2].parse().ok()?);
        if head[0] != "P6" || head[3] != "255" || u64::from(w) * u64::from(h) > PIXELS {
            return None;
        }
        let mut data = vec![0; w as usize * h as usize * 3];
        self.from.read_exact(&mut data).ok()?;
        RgbImage::from_raw(w, h, data)
    }
}

impl Iterator for Stream {
    type Item = RgbImage;
    fn next(&mut self) -> Option<RgbImage> {
        self.read()
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
