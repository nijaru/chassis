#![forbid(unsafe_code)]

//! Component-independent DSP and measurement foundations.
//!
//! Utilities in this crate operate on caller-owned samples and require no
//! component, runtime, deployment format, or backend.

pub mod delay;
pub mod dynamics;
pub mod eq;
pub mod fir;
mod fourier;
pub mod gain;
pub mod meter;
pub mod phase;
pub mod repair;
pub mod response;
pub mod smooth;
#[cfg(feature = "spectral")]
pub mod spectral;
pub mod stereo;
pub mod tone;
