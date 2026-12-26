//! Films and music: what they say about themselves, and the pictures of a film.

use crate::picture::{address, ffmpeg, Stream};
use image::{imageops, RgbImage};
use serde_json::Value;
use std::path::Path;
use std::process::Command;

#[derive(Default, Debug)]
pub struct About {
    pub seconds: f64,
    /// title, artist, album and the like
    pub words: String,
    pub pictures: bool,
}

pub fn about(file: &Path) -> Result<About, String> {
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-protocol_whitelist", "file,pipe", "-of", "json", "-show_entries", "format=duration:format_tags:stream=codec_type:stream_disposition=attached_pic:stream_tags"])
        .arg(address(file))
        .output()
        .map_err(|e| format!("ffprobe: {e}"))?;
    let v: Value = serde_json::from_slice(&out.stdout).map_err(|_| "nothing that can be played")?;
    let mut words: Vec<&str> = vec![];
    let streams = || v["streams"].as_array().into_iter().flatten();
    // (Ogg has them with the stream)
    for tags in std::iter::once(&v["format"]["tags"]).chain(streams().map(|s| &s["tags"])) {
        for (name, value) in tags.as_object().into_iter().flatten() {
            let wanted = ["title", "artist", "album", "album_artist", "composer", "genre", "date", "comment", "description", "show", "performer"].contains(&name.to_lowercase().as_str());
            if let Some(t) = value.as_str().filter(|t| wanted && !words.contains(t)) {
                words.push(t);
            }
        }
    }
    Ok(About {
        seconds: v["format"]["duration"].as_str().and_then(|d| d.parse().ok()).unwrap_or(0.0),
        words: words.join("\n").chars().take(20_000).collect(),
        pictures: streams().any(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1),
    })
}

/// How far apart the moments are that are looked at: a second in a short
/// film, a few in a long one.
pub fn step(seconds: f64) -> f64 {
    (seconds / 1500.0).clamp(1.0, 10.0).ceil()
}

/// The pictures of a film from there on, one every `step` seconds.
pub fn moments(file: &Path, from: f64, step: f64) -> Result<impl Iterator<Item = (f64, RgbImage)>, String> {
    let filter = format!("fps=1/{step}:round=up,scale='min(1280,iw)':-2");
    let s = Stream::new(ffmpeg().args(["-ss", &from.to_string(), "-i"]).arg(address(file)).args(["-map", "0:V:0", "-vf", &filter, "-f", "image2pipe", "-c:v", "ppm", "-"]))?;
    Ok(s.enumerate().map(move |(i, p)| (from + i as f64 * step, p)))
}

/// One picture, as at that moment.
pub fn moment(file: &Path, at: f64) -> Option<RgbImage> {
    Stream::new(ffmpeg().args(["-ss", &at.to_string(), "-i"]).arg(address(file)).args(["-map", "0:V:0", "-frames:v", "1", "-vf", "scale='min(640,iw)':-2", "-f", "image2pipe", "-c:v", "ppm", "-"])).ok()?.next()
}

/// A few pixels of it, to see that nothing changed.
pub struct Glance(Vec<u8>);

impl Glance {
    pub fn of(p: &RgbImage) -> Glance {
        Glance(imageops::thumbnail(p, 48, 27).into_raw())
    }

    pub fn like(&self, other: &Glance) -> bool {
        let far: u32 = self.0.iter().zip(&other.0).map(|(a, b)| u32::from(a.abs_diff(*b))).sum();
        // on average, and nowhere much (a subtitle)
        far < 3 * self.0.len() as u32 && self.0.chunks(48 * 3 * 3).zip(other.0.chunks(48 * 3 * 3)).all(|(a, b)| a.iter().zip(b).map(|(a, b)| u32::from(a.abs_diff(*b))).sum::<u32>() < 7 * a.len() as u32)
    }
}
