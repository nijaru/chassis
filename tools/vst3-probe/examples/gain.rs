#[path = "../../../examples/stereo-gain/gain.rs"]
mod gain;

use chassis_vst3_probe::{Bindings, Export, export_module};
use gain::{GAIN, Gain};
use vst3::{Steinberg::TUID, uid};

struct StereoGain;
impl Export for StereoGain {
    type Definition = Gain;
    fn create() -> Gain {
        Gain
    }
    const EFFECT: TUID = uid(0x7496_ca91, 0x5f20_411d, 0xb34a_0b13, 0xbb9c_2f16);
    const CONTROLLER: TUID = uid(0xb506_0497, 0x5253_46d0, 0x80cd_500a, 0x07c7_2c6e);
    const NAME: &'static str = "Stereo Gain";
    const CONTROLLER_NAME: &'static str = "Stereo Gain Controller";
    const BINDINGS: Bindings = Bindings {
        level: (GAIN.key(), 77),
        bypass: None,
        inert: &[],
    };
}

export_module!(StereoGain);
