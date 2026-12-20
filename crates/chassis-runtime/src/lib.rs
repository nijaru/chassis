#![forbid(unsafe_code)]

//! Format-independent component definitions, instance lifecycle, and processing.
//!
//! Domain modules expose deliberate pre-alpha contracts without plugin-format
//! or platform dependencies. [`schema::SemanticSchema`] validates standalone
//! controls and presets without a processor. For audio components, the instance
//! owns durable state and its active processor owns DSP history.

pub mod audio;
pub mod automation;
pub mod buffer;
pub mod composition;
pub mod controls;
pub mod events;
pub mod midi;
pub mod modulation;
pub mod parameters;
pub mod prepared;
pub mod process;
pub mod render;
pub mod runtime;
pub mod schema;
pub mod semantics;
pub mod state;
pub mod telemetry;
pub mod transport;
