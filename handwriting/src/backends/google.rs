//! Google Input Tools' handwriting endpoint: the recognizer behind Google's
//! web handwriting keyboards.
//!
//! Strong, fast, and it reads stroke order and timing, so it's the bar to
//! beat for Scribble. But it is **unofficial and undocumented** (it can change
//! or vanish), it needs the network, and it **sends the ink to Google**.
//! Fine for trying; not something to ship without a decision. Google's
//! supported on-device version of the same models is ML Kit Digital Ink
//! Recognition, which is Android and iOS only and has no Rust bindings.

use serde_json::{Value, json};

use crate::ink::Ink;
use crate::recognize::{Candidate, Error, Hints, InkRecognizer};

pub struct GoogleInputTools {
    pub endpoint: String,
    /// The language when the hints give none.
    pub default_language: String,
}

impl Default for GoogleInputTools {
    fn default() -> GoogleInputTools {
        GoogleInputTools {
            endpoint: "https://inputtools.google.com/request?ime=handwriting&app=mobilesearch&cs=1&oe=UTF-8".into(),
            default_language: "en".into(),
        }
    }
}

impl GoogleInputTools {
    fn request_body(&self, ink: &Ink, hints: &Hints) -> Value {
        let b = ink.bounds().expect("ink isn't empty");
        let t0 = ink.points().next().map_or(0.0, |p| p.t);
        let strokes: Vec<Value> = ink
            .strokes
            .iter()
            .filter(|s| !s.points.is_empty())
            .map(|s| {
                let xs: Vec<f32> = s.points.iter().map(|p| p.x - b.x).collect();
                let ys: Vec<f32> = s.points.iter().map(|p| p.y - b.y).collect();
                let ts: Vec<i64> = s.points.iter().map(|p| (p.t - t0).round() as i64).collect();
                json!([xs, ys, ts])
            })
            .collect();
        let language = hints.primary_language().unwrap_or(&self.default_language);
        let mut request = json!({
            "writing_guide": { "writing_area_width": b.width.max(1.0), "writing_area_height": b.height.max(1.0) },
            "ink": strokes,
            "language": language,
        });
        if !hints.pre_context.is_empty() {
            request["pre_context"] = json!(hints.pre_context);
        }
        if hints.max_candidates > 0 {
            request["max_num_results"] = json!(hints.max_candidates);
        }
        json!({ "options": "enable_pre_space", "requests": [request] })
    }
}

impl InkRecognizer for GoogleInputTools {
    fn recognize_ink(&self, ink: &Ink, hints: &Hints) -> Result<Vec<Candidate>, Error> {
        if ink.is_empty() {
            return Ok(Vec::new());
        }
        let body = self.request_body(ink, hints).to_string();
        let text = ureq::post(&self.endpoint)
            .header("Content-Type", "application/json")
            .send(body)
            .map_err(Error::backend)?
            .body_mut()
            .read_to_string()
            .map_err(Error::backend)?;
        parse_response(&text)
    }
}

/// `["SUCCESS", [["<id>", ["best", "next", …], [], {…}]]]`
fn parse_response(text: &str) -> Result<Vec<Candidate>, Error> {
    let v: Value = serde_json::from_str(text).map_err(Error::backend)?;
    if v[0] != "SUCCESS" {
        return Err(Error::Backend(format!("Google Input Tools said {}", v[0])));
    }
    let candidates = v[1][0][1]
        .as_array()
        .ok_or_else(|| Error::Backend(format!("unexpected response: {text}")))?;
    Ok(candidates
        .iter()
        .filter_map(Value::as_str)
        .map(Candidate::new)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_candidates() {
        let got = parse_response(
            r#"["SUCCESS",[["abc",["hello","hullo"],[],{"is_html_escaped":false}]]]"#,
        )
        .unwrap();
        assert_eq!(got, vec![Candidate::new("hello"), Candidate::new("hullo")]);
    }

    #[test]
    fn reports_failure() {
        assert!(parse_response(r#"["FAILED_TO_PARSE_REQUEST_BODY"]"#).is_err());
    }
}
