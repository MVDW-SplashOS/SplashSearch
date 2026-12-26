//! What is in a picture, as a direction in a space where the words for it
//! point the same way: Google's SigLIP 2, run by RTen on the processor.

use crate::tokens::{Tokens, LONG};
use image::{imageops, RgbImage};
use rten::Model;
use rten_tensor::prelude::*;
use rten_tensor::NdTensor;
use std::path::Path;

/// Numbers in a direction.
pub const SIZE: usize = 768;
pub type Way = Vec<f32>;

fn fail(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn load(file: &Path) -> Result<Model, String> {
    Model::load_file(file).map_err(|e| format!("{}: {e}", file.display()))
}

fn run(model: &Model, input: rten::Value, name: &str) -> Result<Way, String> {
    let id = |name: &str| model.node_id(name).map_err(fail);
    let out = model.run(vec![(id(name)?, input.into())], &[id("pooler_output")?], None).map_err(fail)?;
    let all: NdTensor<f32, 2> = out.into_iter().next().and_then(|v| v.try_into().ok()).ok_or("another kind of model")?;
    if all.size(1) != SIZE {
        return Err("another kind of model".into());
    }
    let way = all.to_vec();
    let long = way.iter().map(|n| n * n).sum::<f32>().sqrt().max(1e-9);
    Ok(way.iter().map(|n| n / long).collect())
}

/// What the model gets to see, whatever the shape of the picture.
const SEES: u32 = 224;

pub struct Eye(Model);

impl Eye {
    pub fn open(file: &Path) -> Result<Eye, String> {
        Ok(Eye(load(file)?))
    }

    pub fn look(&self, picture: &RgbImage) -> Result<Way, String> {
        let small = imageops::resize(picture, SEES, SEES, imageops::FilterType::Triangle);
        let n = SEES as usize;
        let input = NdTensor::from_fn([1, 3, n, n], |[_, c, y, x]| small.get_pixel(x as u32, y as u32)[c] as f32 / 127.5 - 1.0);
        run(&self.0, input.into(), "pixel_values")
    }
}

pub struct Reader(Model, Tokens);

impl Reader {
    pub fn open(model: &Path, tokens: &Path) -> Result<Reader, String> {
        Ok(Reader(load(model)?, Tokens::open(tokens)?))
    }

    pub fn way(&self, text: &str) -> Result<Way, String> {
        let ids: Vec<i32> = self.1.of(text).into_iter().map(|n| n as i32).collect();
        run(&self.0, NdTensor::from_data([1, LONG], ids).into(), "input_ids")
    }
}
