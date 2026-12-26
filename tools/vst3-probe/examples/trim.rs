use chassis_conformance_dsp::ConformanceEffect;
use chassis_vst3_probe::{Bindings, Export, export_module};
use vst3::{Steinberg::TUID, uid};

struct Trim;
impl Export for Trim {
    type Definition = ConformanceEffect;
    fn create() -> ConformanceEffect {
        ConformanceEffect::new(2)
    }
    const EFFECT: TUID = uid(0x6691_14ea, 0x41af_415a, 0xac63_8cce, 0xd020_d822);
    const CONTROLLER: TUID = uid(0x5333_7299, 0x8df1_4868, 0x97ef_fcc5, 0x7267_381a);
    const NAME: &'static str = "Chassis Trim";
    const CONTROLLER_NAME: &'static str = "Chassis Trim Controller";
    const BINDINGS: Bindings = Bindings {
        level: ("trim", 7002),
        bypass: Some(("bypass", 7003)),
        inert: &["mode"],
    };
}

export_module!(Trim);
