#![forbid(unsafe_code)]

//! Component-independent DSP and measurement foundations.
//!
//! Utilities in this crate operate on caller-owned samples and require no
//! component, runtime, deployment format, or backend.

pub mod dynamics;
pub mod eq;
pub mod gain;
pub mod meter;
pub mod repair;
#[cfg(feature = "spectral")]
pub mod spectral;
