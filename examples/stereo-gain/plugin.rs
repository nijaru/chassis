use chassis_clap::{
    ClapAudioPort, ClapDescriptor, ClapExport, F32AndF64, STEREO_MAIN_AUDIO_PORTS,
    SingleComponentEntry, clack_export_entry,
};
use stereo_gain::{GAIN, Gain};

pub struct Export;

impl ClapExport for Export {
    type Component = Gain;

    fn create_component() -> Gain {
        Gain
    }

    const CLAP_DESCRIPTOR: ClapDescriptor = ClapDescriptor {
        features: &[c"audio-effect", c"stereo"],
        vendor: "Example",
        version: env!("CARGO_PKG_VERSION"),
        ..ClapDescriptor::new("org.example.stereo-gain", "Stereo Gain")
    };
    const CLAP_AUDIO_PORTS: &'static [ClapAudioPort] = &STEREO_MAIN_AUDIO_PORTS;
    const CLAP_PARAMETER_IDS: &'static [(&'static str, u32)] = &[(GAIN.key(), 77)];
    const CLAP_MAX_PARAMETER_EVENTS: u32 = 512;
}

clack_export_entry!(SingleComponentEntry<Export, F32AndF64>);

#[test]
fn audio_ports_match_component() {
    chassis_clap::validate_audio_ports::<Export>().unwrap_or_else(|error| panic!("{error}"));
}
