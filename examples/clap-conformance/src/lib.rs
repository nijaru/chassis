//! CLAP export of the same runtime-only DSP used by the embedding example.

use chassis_clap::{ClapExport, F32AndF64, SingleComponentEntry, clack_export_entry};
use chassis_conformance_dsp::ConformanceEffect;

struct ConformanceExport;

impl ClapExport for ConformanceExport {
    type Component = ConformanceEffect;

    fn create_component() -> ConformanceEffect {
        ConformanceEffect::new(1)
    }

    const CLAP_DESCRIPTOR: chassis_clap::ClapDescriptor = chassis_clap::ClapDescriptor {
        features: &[c"audio-effect", c"stereo"],
        vendor: "Nijaru",
        version: env!("CARGO_PKG_VERSION"),
        description: "Deterministic stereo effect for Chassis CLAP conformance qualification",
        ..chassis_clap::ClapDescriptor::new("com.nijaru.chassis.conformance", "Chassis Conformance")
    };
    const CLAP_PARAMETER_IDS: &'static [(&'static str, u32)] =
        &[("mode", 7001), ("trim", 7002), ("bypass", 7003)];
    const CLAP_MAX_PARAMETER_EVENTS: u32 = 512;
}

clack_export_entry!(SingleComponentEntry<ConformanceExport, F32AndF64>);
