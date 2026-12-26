use super::*;
use crate::projection::{TRIM_ID, trim_position};
use chassis_runtime::parameters::{ParameterDescriptor, ParameterValue};

struct Presentation {
    position: f64,
    initialized: bool,
}
pub(super) struct Controller {
    bound: BoundComponent<ConformanceEffect>,
    trim: ParameterDescriptor,
    default_position: f64,
    presentation: Exclusive<Presentation>,
}
impl Controller {
    pub(super) fn new() -> Self {
        let bound = BoundComponent::new(ConformanceEffect::new(2)).expect("fixed schema");
        let parameters = bound.defaults().parameters();
        let position = trim_position(parameters).expect("fixed trim");
        let trim = parameters
            .index("trim")
            .and_then(|index| parameters.descriptor(index))
            .expect("fixed trim")
            .clone();
        Self {
            bound,
            trim,
            default_position: position,
            presentation: Exclusive(Mutex::new(Presentation {
                position,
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
            let Some(position) = self
                .bound
                .decode_state(&bytes, limits)
                .ok()
                .and_then(|state| trim_position(state.parameters()))
            else {
                return kInvalidArgument;
            };
            s.position = position;
            kResultOk
        })
    }
    unsafe fn getParameterCount(&self) -> i32 {
        1
    }
    unsafe fn getParameterInfo(&self, index: i32, info: *mut ParameterInfo) -> tresult {
        if index != 0 {
            return kInvalidArgument;
        }
        let value = ParameterInfo {
            id: TRIM_ID,
            title: wide("Trim"),
            shortTitle: wide("Trim"),
            units: wide(""),
            stepCount: 0,
            defaultNormalizedValue: self.default_position,
            unitId: 0,
            flags: 1,
        };
        unsafe { output(info, value) }
    }
    unsafe fn getParamNormalized(&self, id: ParamID) -> f64 {
        if id != TRIM_ID {
            return 0.;
        }
        self.presentation.0.try_lock().map_or(0., |s| s.position)
    }
    unsafe fn setParamNormalized(&self, id: ParamID, value: f64) -> tresult {
        if id != TRIM_ID || !(0.0..=1.0).contains(&value) {
            return kInvalidArgument;
        }
        self.presentation.call(|s| {
            if !s.initialized {
                return kNotInitialized;
            }
            s.position = value;
            kResultOk
        })
    }
    unsafe fn normalizedParamToPlain(&self, id: ParamID, value: f64) -> f64 {
        if id != TRIM_ID {
            return 0.;
        }
        boundary(0., || match self.trim.normalized_to_value(value) {
            Ok(ParameterValue::Float(plain)) => plain,
            _ => 0.,
        })
    }
    unsafe fn plainParamToNormalized(&self, id: ParamID, value: f64) -> f64 {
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
