//! Makes `data/tags.bin` for `data/tags.txt`: `cargo run --release --example
//! tags -- PHOTOS`, a folder of any two hundred photos (COCO's were used).
//! Takes some ten minutes.

use splash_search::eye::{Eye, Way, SIZE};
use splash_search::{models, picture, scan, serve, store, tags};
use std::io::{Read, Write};
use std::process::{Command, Stdio};

/// The directions of every so-manieth photo and word, as numbers.
fn part(photos: &[std::path::PathBuf], words: &[(&str, bool)], i: usize, n: usize) {
    let mut out = std::io::stdout().lock();
    let mut put = |w: Way| w.iter().for_each(|n| out.write_all(&n.to_le_bytes()).unwrap());
    let eye = Eye::open(&models().join(scan::EYE)).unwrap();
    photos.iter().skip(i).step_by(n).for_each(|p| put(eye.look(&picture::open(p).unwrap()).unwrap()));
    drop(eye);
    let reader = serve::reader().unwrap();
    words.iter().skip(i).step_by(n).for_each(|w| put(reader.way(w.0).unwrap()));
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut photos: Vec<_> = std::fs::read_dir(args.first().expect("a folder of photos")).unwrap().map(|f| f.unwrap().path()).collect();
    photos.sort();
    let words: Vec<(&str, bool)> = tags::lines().collect();
    if let [_, i, n] = &args[..] {
        return part(&photos, &words, i.parse().unwrap(), n.parse().unwrap());
    }
    // a program for each processor: the threads of one share a model's
    let n = std::thread::available_parallelism().map_or(1, |n| n.get()).min(16);
    let one = |i: usize| Command::new(std::env::current_exe().unwrap()).args([&args[0], &i.to_string(), &n.to_string()]).env("RTEN_NUM_THREADS", "1").stdout(Stdio::piped()).spawn().unwrap();
    let parts: Vec<_> = (0..n).map(one).collect();
    let read = parts.into_iter().map(|mut c| {
        std::thread::spawn(move || {
            let mut b = vec![];
            c.stdout.take().unwrap().read_to_end(&mut b).unwrap();
            assert!(c.wait().unwrap().success());
            b.chunks_exact(4 * SIZE).map(|w| w.chunks_exact(4).map(|n| f32::from_le_bytes(n.try_into().unwrap())).collect()).collect::<Vec<Way>>()
        })
    });
    let (mut seen, mut ways) = (vec![], vec![vec![]; words.len()]);
    for (i, t) in read.collect::<Vec<_>>().into_iter().enumerate() {
        let mut all = t.join().unwrap().into_iter();
        seen.extend(all.by_ref().take(photos.len().saturating_sub(i).div_ceil(n)));
        all.enumerate().for_each(|(k, w)| ways[i + k * n] = w);
    }
    // how much a word looks like any photo at all
    let usual: Vec<f32> = ways.iter().map(|w| seen.iter().map(|s: &Way| s.iter().zip(w).map(|(a, b)| a * b).sum::<f32>()).sum::<f32>() / seen.len() as f32).collect();
    let mut sorted = usual.clone();
    sorted.sort_by(f32::total_cmp);
    let middle = sorted[sorted.len() / 2];
    let mut out = vec![];
    for ((way, usual), (_, rare)) in ways.iter().zip(&usual).zip(&words) {
        out.extend(tags::held(usual - middle, *rare).to_le_bytes());
        out.extend(store::pack(way));
    }
    std::fs::write("data/tags.bin", out).unwrap();
}
