//! TrOCR (Li et al., 2021): a vision transformer encoder and a text decoder,
//! fine-tuned by Microsoft on the IAM handwriting database.
//!
//! The only backend here trained on handwriting that runs on device on
//! every platform, in pure Rust (candle). It reads **one line** per image:
//! put a line finder in front for pages ([`crate::LineByLine`]). English
//! only, about 334M parameters: ~1.3 GB to download once, and around a
//! second per line on a laptop CPU (`trocr-metal` for the GPU).

use std::collections::HashMap;
use std::sync::Mutex;

use candle_core::{D, DType, Device, Tensor};
use candle_nn::VarBuilder;
use candle_transformers::models::{trocr, vit};
use image::GrayImage;
use image::imageops::{FilterType, resize};

use super::fetch;
use crate::recognize::{Candidate, Error, Hints, ImageRecognizer, TextLine};

/// `microsoft/trocr-base-handwritten`, pinned.
const REPO: &str = "microsoft/trocr-base-handwritten";
const REVISION: &str = "eaacaf452b06415df8f10bb6fad3a4c11e609406";
const IMAGE_SIZE: u32 = 384;
const MAX_TOKENS: usize = 256;

#[derive(serde::Deserialize)]
struct Config {
    encoder: vit::Config,
    decoder: trocr::TrOCRConfig,
}

pub struct TrOcr {
    model: Mutex<trocr::TrOCRModel>,
    decoder: trocr::TrOCRConfig,
    vocab: Vocab,
    device: Device,
}

fn hf_file(name: &str) -> Result<std::path::PathBuf, Error> {
    let url = format!("https://huggingface.co/{REPO}/resolve/{REVISION}/{name}");
    fetch::cached(
        &url,
        &format!("trocr-base-handwritten-{}/{name}", &REVISION[..8]),
    )
}

impl TrOcr {
    /// Loads the model, downloading it the first time.
    pub fn new() -> Result<TrOcr, Error> {
        let config: Config =
            serde_json::from_slice(&std::fs::read(hf_file("config.json")?).map_err(Error::setup)?)
                .map_err(Error::setup)?;
        let vocab = Vocab::load(&std::fs::read(hf_file("vocab.json")?).map_err(Error::setup)?)?;
        let weights = hf_file("model.safetensors")?;
        let device = device()?;
        let vb = unsafe { VarBuilder::from_mmaped_safetensors(&[weights], DType::F32, &device) }
            .map_err(Error::setup)?;
        let model =
            trocr::TrOCRModel::new(&config.encoder, &config.decoder, vb).map_err(Error::setup)?;
        Ok(TrOcr {
            model: Mutex::new(model),
            decoder: config.decoder,
            vocab,
            device,
        })
    }

    /// The image as the encoder wants it: 384 × 384 RGB, scaled to -1..=1.
    fn pixels(&self, image: &GrayImage) -> candle_core::Result<Tensor> {
        let img = resize(image, IMAGE_SIZE, IMAGE_SIZE, FilterType::Triangle);
        let gray: Vec<f32> = img
            .as_raw()
            .iter()
            .map(|&v| v as f32 / 127.5 - 1.0)
            .collect();
        let n = (IMAGE_SIZE * IMAGE_SIZE) as usize;
        let mut rgb = Vec::with_capacity(3 * n);
        for _ in 0..3 {
            rgb.extend_from_slice(&gray);
        }
        Tensor::from_vec(
            rgb,
            (1, 3, IMAGE_SIZE as usize, IMAGE_SIZE as usize),
            &self.device,
        )
    }

    /// Greedy decoding. The confidence is the geometric mean of the chosen
    /// tokens' probabilities.
    fn read(&self, image: &GrayImage) -> candle_core::Result<Candidate> {
        let mut model = self.model.lock().expect("not poisoned");
        model.reset_kv_cache();
        let encoded = model.encoder().forward(&self.pixels(image)?)?;
        let mut tokens = vec![self.decoder.decoder_start_token_id];
        let mut log_prob = 0.0f32;
        for i in 0..MAX_TOKENS {
            let context = if i == 0 { tokens.len() } else { 1 };
            let start = tokens.len() - context;
            let input = Tensor::new(&tokens[start..], &self.device)?.unsqueeze(0)?;
            let logits = model.decode(&input, &encoded, start)?.squeeze(0)?;
            let logits = logits.get(logits.dim(0)? - 1)?;
            let probs = candle_nn::ops::softmax(&logits, D::Minus1)?;
            let token = probs.argmax(D::Minus1)?.to_scalar::<u32>()?;
            log_prob += probs
                .get(token as usize)?
                .to_scalar::<f32>()?
                .max(1e-9)
                .ln();
            tokens.push(token);
            if token == self.decoder.eos_token_id {
                break;
            }
        }
        let generated = tokens.len() - 1;
        let confidence = (log_prob / generated.max(1) as f32).exp();
        Ok(Candidate::with_confidence(
            self.vocab.decode(&tokens[1..]),
            confidence,
        ))
    }
}

fn device() -> Result<Device, Error> {
    #[cfg(feature = "trocr-metal")]
    return Device::new_metal(0).map_err(Error::setup);
    #[cfg(not(feature = "trocr-metal"))]
    Ok(Device::Cpu)
}

impl ImageRecognizer for TrOcr {
    /// Reads the whole image as one line.
    fn recognize_image(&self, image: &GrayImage, _hints: &Hints) -> Result<Vec<TextLine>, Error> {
        let candidate = self.read(image).map_err(Error::backend)?;
        if candidate.text.trim().is_empty() {
            return Ok(Vec::new());
        }
        Ok(vec![TextLine {
            candidates: vec![candidate],
            bounds: None,
        }])
    }
}

/// RoBERTa's byte-level BPE, decode direction only: each token is a run of
/// bytes, each byte spelled as one printable character (GPT-2's
/// `bytes_to_unicode`).
struct Vocab {
    tokens: Vec<Option<Vec<u8>>>,
}

impl Vocab {
    fn load(json: &[u8]) -> Result<Vocab, Error> {
        let map: HashMap<String, u32> = serde_json::from_slice(json).map_err(Error::setup)?;
        let unbyte = byte_decoder();
        let mut tokens = vec![None; map.values().max().map_or(0, |&m| m as usize + 1)];
        for (piece, id) in map {
            // Special tokens (<s>, </s>, <pad>, <unk>, <mask>) decode to nothing.
            if piece.starts_with('<') && piece.ends_with('>') && piece.len() > 2 {
                continue;
            }
            tokens[id as usize] = piece.chars().map(|c| unbyte.get(&c).copied()).collect();
        }
        Ok(Vocab { tokens })
    }

    fn decode(&self, ids: &[u32]) -> String {
        let bytes: Vec<u8> = ids
            .iter()
            .filter_map(|&id| self.tokens.get(id as usize)?.as_ref())
            .flatten()
            .copied()
            .collect();
        String::from_utf8_lossy(&bytes).trim().to_string()
    }
}

fn byte_decoder() -> HashMap<char, u8> {
    let printable = |b: u8| {
        (b'!'..=b'~').contains(&b) || (0xA1..=0xAC).contains(&b) || (0xAE..=0xFF).contains(&b)
    };
    let mut n = 0u32;
    (0..=255u8)
        .map(|b| {
            let c = if printable(b) {
                char::from(b)
            } else {
                n += 1;
                char::from_u32(255 + n).expect("valid")
            };
            (c, b)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_byte_level_tokens() {
        let vocab =
            Vocab::load(r#"{"<s>":0,"</s>":2,"Hello":10,"Ġworld":11,"!":12}"#.as_bytes()).unwrap();
        assert_eq!(vocab.decode(&[10, 11, 12, 2]), "Hello world!");
    }

    #[test]
    fn byte_decoder_is_a_bijection() {
        let d = byte_decoder();
        assert_eq!(d.len(), 256);
        assert_eq!(d[&'Ġ'], b' ');
    }
}
