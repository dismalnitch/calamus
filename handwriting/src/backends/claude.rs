//! Claude reading pictures of handwriting, through the Anthropic Messages
//! API.
//!
//! The only backend here that reads mixed notes (prose with Greek, math and
//! chemistry) in one pass. It **sends the image to Anthropic** and costs
//! money per call, so it suits background indexing rather than live
//! Scribble. The endpoint and key are configurable: the user's own key
//! (BYOK), or our proxy and a session token.

use std::sync::Mutex;

use base64::Engine;
use image::codecs::png::PngEncoder;
use image::{GrayImage, ImageEncoder};
use serde_json::{Value, json};

use crate::recognize::{Candidate, Error, Hints, ImageRecognizer, TextLine};

const PROMPT: &str = "Transcribe the handwriting in this image exactly as written. \
Write symbols as Unicode, not LaTeX: Greek letters (α, Δ), superscripts and subscripts \
(x², H₂O), arrows (→), operators (∫, ∑, ∂, ≠, ±, ∞, °). Keep the writer's spelling. \
Give one entry in `lines` per line of handwriting, top to bottom. Where a word or symbol could \
reasonably be read another way (ß or β, rn or m, l or 1, v or ν), add it to that line's \
`ambiguous`: `written` is the text exactly as it appears in `text`, and `alternatives` are the \
other readings, most likely first. Leave `ambiguous` empty when the reading is clear.";

pub const PAGE_PROMPT: &str = "This is a page of someone's notes: printed or typed text, \
possibly with highlighter marks, and handwritten annotations. Transcribe it as Markdown. \
Printed text goes in reading order (finish a column before starting the next), as paragraphs. \
Wrap highlighted passages in ==double equals==. Put each handwritten note in a blockquote \
starting with ✍, right after the printed passage it sits next to or points at. Write symbols \
as Unicode (α, Δ, ², ₂, →). For a figure or table, write one line in square brackets saying \
what it shows instead of transcribing it. Output only the transcription.";

/// Only the writer's own handwriting on a page, with where it sits.
pub const NOTES_PROMPT: &str = "This is a page of someone's notes over printed material. \
Transcribe only the handwritten annotations, not the printed text. For each, one Markdown list \
item: the transcription, then in parentheses where it is on the page (for example \"right margin, \
next to the abstract\") and whether it is an arrow, circle or underline pointing at something. \
Write symbols as Unicode (α, Δ, ², ₂, →). Output only the list.";

/// What we ask the model to fill in, enforced by structured outputs.
fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "lines": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "text": { "type": "string" },
                        "ambiguous": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "written": { "type": "string" },
                                    "alternatives": { "type": "array", "items": { "type": "string" } },
                                },
                                "required": ["written", "alternatives"],
                                "additionalProperties": false,
                            },
                        },
                    },
                    "required": ["text", "ambiguous"],
                    "additionalProperties": false,
                },
            },
        },
        "required": ["lines"],
        "additionalProperties": false,
    })
}

/// Token counts summed over every call, for working out cost.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Usage {
    pub calls: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
}

pub struct Claude {
    /// `claude-haiku-5-5`, `claude-sonnet-5-5`, `claude-opus-5-5`.
    pub model: String,
    pub api_key: String,
    /// The Messages endpoint: Anthropic's, or a proxy that speaks the same API.
    pub endpoint: String,
    /// `low`, `medium` or `high`. Transcription rarely needs more than low.
    pub effort: String,
    usage: Mutex<Usage>,
}

impl Claude {
    pub fn new(model: impl Into<String>, api_key: impl Into<String>) -> Claude {
        Claude {
            model: model.into(),
            api_key: api_key.into(),
            endpoint: "https://api.anthropic.com/v1/messages".into(),
            effort: "low".into(),
            usage: Mutex::new(Usage::default()),
        }
    }

    /// With the key in `ANTHROPIC_API_KEY`.
    pub fn from_env(model: impl Into<String>) -> Result<Claude, Error> {
        let key = std::env::var("ANTHROPIC_API_KEY")
            .map_err(|_| Error::Setup("ANTHROPIC_API_KEY is not set".into()))?;
        Ok(Claude::new(model, key))
    }

    pub fn usage(&self) -> Usage {
        *self.usage.lock().expect("not poisoned")
    }

    fn body(&self, png: &[u8], hints: &Hints) -> Value {
        let mut prompt = PROMPT.to_string();
        if !hints.languages.is_empty() {
            prompt.push_str(&format!(
                " The writing is probably in: {}.",
                hints.languages.join(", ")
            ));
        }
        self.message(png, &prompt, Some(schema()))
    }

    /// A one-image, one-prompt request, with an output schema or without.
    fn message(&self, png: &[u8], prompt: &str, schema: Option<Value>) -> Value {
        let mut output_config = json!({ "effort": self.effort });
        if let Some(schema) = schema {
            output_config["format"] = json!({ "type": "json_schema", "schema": schema });
        }
        let mut body = json!({
            "model": self.model,
            "max_tokens": 16000,
            "output_config": output_config,
            "messages": [{
                "role": "user",
                "content": [
                    { "type": "image", "source": {
                        "type": "base64",
                        "media_type": "image/png",
                        "data": base64::engine::general_purpose::STANDARD.encode(png),
                    }},
                    { "type": "text", "text": prompt },
                ],
            }],
        });
        // Opus and Sonnet may decline on a safety classifier; let the API
        // retry on a fallback model instead of returning nothing.
        if self.model.starts_with("claude-opus") || self.model.starts_with("claude-sonnet") {
            body["fallbacks"] = json!("default");
        }
        body
    }

    /// Sends a request body; the response, after counting its tokens.
    fn send(&self, body: &Value) -> Result<Value, Error> {
        let mut request = ureq::post(&self.endpoint)
            .header("content-type", "application/json")
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", "2026-10-21");
        if body.get("fallbacks").is_some() {
            request = request.header("anthropic-beta", "server-side-fallback-2026-07-01");
        }
        let text = request
            .config()
            .http_status_as_error(false)
            .build()
            .send(body.to_string())
            .map_err(Error::backend)?
            .body_mut()
            .read_to_string()
            .map_err(Error::backend)?;
        let response: Value = serde_json::from_str(&text).map_err(Error::backend)?;
        if let Some(err) = response.get("error") {
            return Err(Error::Backend(format!("Anthropic API: {}", err["message"])));
        }
        {
            let mut usage = self.usage.lock().expect("not poisoned");
            usage.calls += 1;
            usage.input_tokens += response["usage"]["input_tokens"].as_u64().unwrap_or(0);
            usage.output_tokens += response["usage"]["output_tokens"].as_u64().unwrap_or(0);
        }
        if response["stop_reason"] == "refusal" {
            return Err(Error::Backend(format!(
                "refused: {}",
                response["stop_details"]
            )));
        }
        Ok(response)
    }

    /// A whole page of notes, in color, as Markdown: printed text in reading
    /// order with highlights marked, and handwriting set apart.
    ///
    /// An experiment: plain text out, nothing parsed yet, to see what a
    /// page-level reading gets right before building structure on it.
    pub fn read_page(&self, png: &[u8], prompt: &str) -> Result<String, Error> {
        let response = self.send(&self.message(png, prompt, None))?;
        Ok(response["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|b| b["type"] == "text")
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"))
    }
}

impl ImageRecognizer for Claude {
    fn recognize_image(&self, image: &GrayImage, hints: &Hints) -> Result<Vec<TextLine>, Error> {
        let mut png = Vec::new();
        PngEncoder::new(&mut png)
            .write_image(
                image.as_raw(),
                image.width(),
                image.height(),
                image::ExtendedColorType::L8,
            )
            .map_err(Error::backend)?;
        let response = self.send(&self.body(&png, hints))?;
        parse_lines(&response, hints.max_candidates)
    }
}

/// With `CALAMUS_HANDWRITING_USAGE` set, reports token use on stderr when
/// dropped, for measuring cost from the command line.
impl Drop for Claude {
    fn drop(&mut self) {
        let u = self.usage();
        if u.calls > 0 && std::env::var_os("CALAMUS_HANDWRITING_USAGE").is_some() {
            eprintln!(
                "usage {}: {} calls, {} in, {} out",
                self.model, u.calls, u.input_tokens, u.output_tokens
            );
        }
    }
}

/// The lines of a structured response. Each line's best reading comes
/// first, then one candidate per alternative, with that one span swapped.
/// `max` caps the candidates per line (0 means no cap).
fn parse_lines(response: &Value, max: usize) -> Result<Vec<TextLine>, Error> {
    let text = response["content"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|b| b["type"] == "text")
        .and_then(|b| b["text"].as_str())
        .ok_or_else(|| Error::Backend("no text in the response".into()))?;
    let parsed: Value = serde_json::from_str(text).map_err(Error::backend)?;
    let mut out = Vec::new();
    for line in parsed["lines"].as_array().into_iter().flatten() {
        let best = line["text"].as_str().unwrap_or("").trim();
        if best.is_empty() {
            continue;
        }
        let mut candidates = vec![Candidate::new(best)];
        for amb in line["ambiguous"].as_array().into_iter().flatten() {
            let Some(written) = amb["written"].as_str().filter(|w| !w.is_empty()) else {
                continue;
            };
            let Some(at) = best.find(written) else {
                continue;
            };
            for alt in amb["alternatives"].as_array().into_iter().flatten() {
                let Some(alt) = alt.as_str() else { continue };
                let reading = format!("{}{alt}{}", &best[..at], &best[at + written.len()..]);
                if !candidates.iter().any(|c| c.text == reading) {
                    candidates.push(Candidate::new(reading));
                }
            }
        }
        if max > 0 {
            candidates.truncate(max);
        }
        out.push(TextLine {
            candidates,
            bounds: None,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_lines_and_turns_ambiguities_into_candidates() {
        let lines = json!({ "lines": [
            { "text": "Straße", "ambiguous": [
                { "written": "ß", "alternatives": ["β", "B"] },
                { "written": "not there", "alternatives": ["x"] },
            ]},
            { "text": "  ", "ambiguous": [] },
            { "text": "E = mc²", "ambiguous": [] },
        ]});
        let response = json!({
            "content": [
                { "type": "thinking", "thinking": "" },
                { "type": "text", "text": lines.to_string() },
            ],
        });
        let got = parse_lines(&response, 0).unwrap();
        let texts = |l: &TextLine| {
            l.candidates
                .iter()
                .map(|c| c.text.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(texts(&got[0]), ["Straße", "Straβe", "StraBe"]);
        assert_eq!(texts(&got[1]), ["E = mc²"]);
        assert_eq!(parse_lines(&response, 2).unwrap()[0].candidates.len(), 2);
    }

    #[test]
    fn asks_for_fallbacks_only_where_supported() {
        let png = [0u8; 4];
        assert!(
            Claude::new("claude-sonnet-5-5", "k")
                .body(&png, &Hints::default())
                .get("fallbacks")
                .is_some()
        );
        assert!(
            Claude::new("claude-haiku-5-5", "k")
                .body(&png, &Hints::default())
                .get("fallbacks")
                .is_none()
        );
    }
}
