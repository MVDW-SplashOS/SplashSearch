//! The models that see, run by RTen on the processor. Google's SigLIP 2 gives
//! what is in a picture as a direction, in a space where the words for it point
//! the same way; two others say what there is by number (`tags.rs`).

use crate::tokens::{Tokens, LONG};
use image::{imageops, RgbImage};
use rten::Model;
use rten_tensor::prelude::*;
use rten_tensor::NdTensor;
use std::path::Path;

/// Numbers in a direction.
pub const SIZE: usize = 1152;
pub type Way = Vec<f32>;

pub fn dot(a: &Way, b: impl Iterator<Item = f32>) -> f32 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

fn fail(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn load(file: &Path) -> Result<Model, String> {
    Model::load_file(file).map_err(|e| format!("{}: {e}", file.display()))
}

/// `long`: how many numbers it has to answer.
fn run(model: &Model, input: rten::Value, name: &str, answer: &str, long: usize) -> Result<Vec<f32>, String> {
    let id = |name: &str| model.node_id(name).map_err(fail);
    let out = model.run(vec![(id(name)?, input.into())], &[id(answer)?], None).map_err(fail)?;
    let all: NdTensor<f32, 2> = out.into_iter().next().and_then(|v| v.try_into().ok()).ok_or("another kind of model")?;
    if all.size(1) != long {
        return Err("another kind of model".into());
    }
    Ok(all.to_vec())
}

fn direction(model: &Model, input: rten::Value, name: &str) -> Result<Way, String> {
    let way = run(model, input, name, "pooler_output", SIZE)?;
    let long = way.iter().map(|n| n * n).sum::<f32>().sqrt().max(1e-9);
    Ok(way.iter().map(|n| n / long).collect())
}

/// The numbers of a square picture, as models want them.
fn numbers(p: &RgbImage, mean: [f32; 3], spread: [f32; 3]) -> rten::Value {
    let n = p.width() as usize;
    NdTensor::from_fn([1, 3, n, n], |[_, c, y, x]| (f32::from(p.get_pixel(x as u32, y as u32)[c]) / 255.0 - mean[c]) / spread[c]).into()
}

fn squeezed(p: &RgbImage, side: u32) -> RgbImage {
    imageops::resize(p, side, side, imageops::FilterType::Triangle)
}

/// As large as it fits, in the middle of black.
fn whole(p: &RgbImage, side: u32) -> RgbImage {
    let k = side as f32 / p.width().max(p.height()) as f32;
    let [w, h] = [p.width(), p.height()].map(|n| ((n as f32 * k).round() as u32).clamp(1, side));
    let mut out = RgbImage::new(side, side);
    imageops::replace(&mut out, &imageops::resize(p, w, h, imageops::FilterType::Triangle), i64::from(side - w) / 2, i64::from(side - h) / 2);
    out
}

/// What the model gets to see, whatever the shape of the picture.
const SEES: u32 = 384;

pub struct Eye(Model);

impl Eye {
    pub fn open(file: &Path) -> Result<Eye, String> {
        Ok(Eye(load(file)?))
    }

    pub fn look(&self, picture: &RgbImage) -> Result<Way, String> {
        direction(&self.0, numbers(&squeezed(picture, SEES), [0.5; 3], [0.5; 3]), "pixel_values")
    }
}

/// The models that name things.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Photo,
    Drawn,
}

impl Side {
    pub fn file(self) -> &'static str {
        match self {
            Side::Photo => "ram_plus_fp16.onnx",
            Side::Drawn => "pixai_tagger_fp16.onnx",
        }
    }

    /// What it needs, in MB.
    pub fn needs(self) -> u64 {
        match self {
            Side::Photo => 2600,
            Side::Drawn => 4400,
        }
    }
}

pub struct Namer(Model, Side);

impl Namer {
    pub fn open(folder: &Path, side: Side) -> Result<Namer, String> {
        Ok(Namer(load(&folder.join(side.file()))?, side))
    }

    pub fn side(&self) -> Side {
        self.1
    }

    /// A number for each of its words.
    pub fn look(&self, p: &RgbImage) -> Result<Vec<f32>, String> {
        match self.1 {
            Side::Photo => run(&self.0, numbers(&squeezed(p, 384), [0.485, 0.456, 0.406], [0.229, 0.224, 0.225]), "input", "output", 4585),
            Side::Drawn => run(&self.0, numbers(&whole(p, 1008), [0.5; 3], [0.5; 3]), "pixel_values", "probs", 30877),
        }
    }
}

pub struct Reader(Model, Tokens);

impl Reader {
    pub fn open(model: &Path, tokens: &Path) -> Result<Reader, String> {
        Ok(Reader(load(model)?, Tokens::open(tokens)?))
    }

    pub fn way(&self, text: &str) -> Result<Way, String> {
        let ids: Vec<i32> = self.1.of(text).into_iter().map(|n| n as i32).collect();
        direction(&self.0, NdTensor::from_data([1, LONG], ids).into(), "input_ids")
    }
}
