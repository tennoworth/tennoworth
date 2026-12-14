//! Seeing the game: capturing its window and reading text off the frame.
//!
//! A capability, not a feature: this layer only captures, crops and recognizes,
//! and knows none of its callers.

pub(crate) mod capture;
pub(crate) mod focus;
pub(crate) mod frame;
pub(crate) mod ocr;
pub(crate) mod ocr_models;
