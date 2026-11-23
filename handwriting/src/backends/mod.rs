//! The recognizers we're trying, one module per feature.
//!
//! | backend | feature | reads | runs | languages |
//! |---|---|---|---|---|
//! | [`claude::Claude`] | `claude` | images (ink via [`crate::Rasterized`]) | Anthropic's servers | any, math and chemistry too |
//! | [`google::GoogleInputTools`] | `google` | ink | Google's servers | ~100, CJK too |
//! | [`vision::AppleVision`] | `vision` | images (ink via [`crate::Rasterized`]) | on device, Apple only | ~20 incl. CJK |
//! | [`trocr::TrOcr`] | `trocr` | one line per image | on device, CPU or Metal | English |
//! | [`ocrs::Ocrs`] | `ocrs` | images, whole pages | on device, pure Rust | Latin script, printed |
//! | [`tesseract::Tesseract`] | `tesseract` | images, whole pages | on device, C++ library | 100+, printed |

#[cfg(feature = "claude")]
pub mod claude;
#[cfg(feature = "google")]
pub mod google;
#[cfg(feature = "ocrs")]
pub mod ocrs;
#[cfg(feature = "tesseract")]
pub mod tesseract;
#[cfg(feature = "trocr")]
pub mod trocr;
#[cfg(all(feature = "vision", target_vendor = "apple"))]
pub mod vision;

#[cfg(any(feature = "ocrs", feature = "trocr"))]
mod fetch;
