use super::*;
use crate::projection::{BYPASS_ID, TRIM_ID, bypass_on, trim_position};
use chassis_runtime::parameters::{ParameterDescriptor, ParameterStore, ParameterValue};
use vst3::Steinberg::Vst::ParameterInfo_::ParameterFlags_::{kCanAutomate, kIsBypass};

#[derive(Clone, Copy)]
struct Positions {
    trim: f64,
    bypass: bool,
}
impl Positions {
    fn from_store(store: &ParameterStore) -> Option<Self> {
        Some(Self {
            trim: trim_position(store)?,
            bypass: store.boolean_parameter("bypass").ok()?.value(store).ok()?,
        })
    }
}

struct Presentation {
    positions: Positions,
    initialized: bool,
}
pub(super) struct Controller {
    bound: BoundComponent<ConformanceEffect>,
    trim: ParameterDescriptor,
    defaults: Positions,
    presentation: Exclusive<Presentation>,
}
impl Controller {
    pub(super) fn new() -> Self {
        let bound = BoundComponent::new(ConformanceEffect::new(2)).expect("fixed schema");
        let parameters = bound.defaults().parameters();
        let defaults = Positions::from_store(parameters).expect("fixed trim and bypass");
        let trim = parameters
            .index("trim")
            .and_then(|index| parameters.descriptor(index))
            .expect("fixed trim")
            .clone();
        Self {
            bound,
            trim,
            defaults,
            presentation: Exclusive(Mutex::new(Presentation {
                positions: defaults,
                initialized: false,
            })),
        }
    }
}
impl Class for Controller {
    type Interfaces = (IEditController,);
}
impl IPluginBaseTrait for Controller {
    unsafe fn initialize(&self, _: *mut FUnknown) -> tresult {
        self.presentation.call(|s| {
            if s.initialized {
                return kResultFalse;
            }
            s.initialized = true;
            kResultOk
        })
    }
    unsafe fn terminate(&self) -> tresult {
        self.presentation.call(|s| {
            if !s.initialized {
                return kResultFalse;
            }
            s.positions = self.defaults;
            s.initialized = false;
            kResultOk
        })
    }
}
impl IEditControllerTrait for Controller {
    unsafe fn setComponentState(&self, raw: *mut IBStream) -> tresult {
        self.presentation.call(|s| {
            if !s.initialized {
                return kNotInitialized;
            }
            let limits = StateLimits::default();
            // SAFETY: host lends an independent synchronous read of component state.
            let bytes = match unsafe { StateStream::borrow(&raw) }
                .and_then(|stream| stream.read_state(limits.max_total_bytes))
            {
                Ok(bytes) => bytes,
                Err(status) => return status,
            };
            let Some(positions) = self
                .bound
                .decode_state(&bytes, limits)
                .ok()
                .and_then(|state| Positions::from_store(state.parameters()))
            else {
                return kInvalidArgument;
            };
            s.positions = positions;
            kResultOk
        })
    }
    unsafe fn getParameterCount(&self) -> i32 {
        2
    }
    unsafe fn getParameterInfo(&self, index: i32, info: *mut ParameterInfo) -> tresult {
        let (id, name, steps, default, flags) = match index {
            0 => (TRIM_ID, "Trim", 0, self.defaults.trim, kCanAutomate),
            1 => (
                BYPASS_ID,
                "Bypass",
                1,
                f64::from(self.defaults.bypass),
                kCanAutomate | kIsBypass,
            ),
            _ => return kInvalidArgument,
        };
        let value = ParameterInfo {
            id,
            title: wide(name),
            shortTitle: wide(name),
            units: wide(""),
            stepCount: steps,
            defaultNormalizedValue: default,
            unitId: 0,
            flags: i32::from_ne_bytes(flags.to_ne_bytes()),
        };
        unsafe { output(info, value) }
    }
    unsafe fn getParamNormalized(&self, id: ParamID) -> f64 {
        self.presentation.0.try_lock().map_or(0., |s| match id {
            TRIM_ID => s.positions.trim,
            BYPASS_ID => f64::from(s.positions.bypass),
            _ => 0.,
        })
    }
    unsafe fn setParamNormalized(&self, id: ParamID, value: f64) -> tresult {
        if !(0.0..=1.0).contains(&value) {
            return kInvalidArgument;
        }
        self.presentation.call(|s| {
            if !s.initialized {
                return kNotInitialized;
            }
            match id {
                TRIM_ID => s.positions.trim = value,
                BYPASS_ID => s.positions.bypass = bypass_on(value),
                _ => return kInvalidArgument,
            }
            kResultOk
        })
    }
    unsafe fn normalizedParamToPlain(&self, id: ParamID, value: f64) -> f64 {
        if id == BYPASS_ID {
            return f64::from(bypass_on(value));
        }
        if id != TRIM_ID {
            return 0.;
        }
        boundary(0., || match self.trim.normalized_to_value(value) {
            Ok(ParameterValue::Float(plain)) => plain,
            _ => 0.,
        })
    }
    unsafe fn plainParamToNormalized(&self, id: ParamID, value: f64) -> f64 {
        if id == BYPASS_ID {
            return f64::from(bypass_on(value));
        }
        if id != TRIM_ID {
            return 0.;
        }
        boundary(0., || {
            self.trim
                .value_to_normalized(&ParameterValue::Float(value))
                .unwrap_or_default()
        })
    }
    unsafe fn setState(&self, _: *mut IBStream) -> tresult {
        kNotImplemented
    }
    unsafe fn getState(&self, _: *mut IBStream) -> tresult {
        kNotImplemented
    }
    unsafe fn getParamStringByValue(&self, _: ParamID, _: f64, _: *mut String128) -> tresult {
        kNotImplemented
    }
    unsafe fn getParamValueByString(&self, _: ParamID, _: *mut TChar, _: *mut f64) -> tresult {
        kNotImplemented
    }
    unsafe fn setComponentHandler(&self, _: *mut IComponentHandler) -> tresult {
        kNotImplemented
    }
    unsafe fn createView(&self, _: FIDString) -> *mut IPlugView {
        null_mut()
    }
}
