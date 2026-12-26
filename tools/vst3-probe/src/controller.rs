use super::*;
use crate::{controls::Controls, projection::bypass_on};
use chassis_runtime::parameters::{ParameterDescriptor, ParameterStore, ParameterValue};
use vst3::Steinberg::Vst::ParameterInfo_::ParameterFlags_::{kCanAutomate, kIsBypass};

#[derive(Clone, Copy)]
struct Positions {
    level: f64,
    bypass: Option<bool>,
}
impl Positions {
    fn from_store(store: &ParameterStore, controls: Controls) -> Option<Self> {
        Some(Self {
            level: store.normalized_value(controls.level).ok()?,
            bypass: match controls.bypass {
                None => None,
                Some(index) => match store.get_index(index)? {
                    ParameterValue::Boolean(value) => Some(*value),
                    _ => return None,
                },
            },
        })
    }
}

struct Presentation {
    positions: Positions,
    initialized: bool,
}
pub(super) struct Controller<E: Export> {
    bound: BoundComponent<E::Definition>,
    controls: Controls,
    level: ParameterDescriptor,
    defaults: Positions,
    presentation: Exclusive<Presentation>,
}
impl<E: Export> Controller<E> {
    pub(super) fn new() -> Self {
        let bound = BoundComponent::new(E::create()).expect("component schema");
        let parameters = bound.defaults().parameters();
        let controls = Controls::bind(parameters, E::BINDINGS);
        let defaults = Positions::from_store(parameters, controls).expect("bound controls");
        Self {
            level: parameters.descriptor(controls.level).unwrap().clone(),
            bound,
            controls,
            defaults,
            presentation: Exclusive(Mutex::new(Presentation {
                positions: defaults,
                initialized: false,
            })),
        }
    }
}
impl<E: Export> Class for Controller<E> {
    type Interfaces = (IEditController,);
}
impl<E: Export> IPluginBaseTrait for Controller<E> {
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
impl<E: Export> IEditControllerTrait for Controller<E> {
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
                .and_then(|state| Positions::from_store(state.parameters(), self.controls))
            else {
                return kInvalidArgument;
            };
            s.positions = positions;
            kResultOk
        })
    }
    unsafe fn getParameterCount(&self) -> i32 {
        1 + i32::from(self.controls.bypass.is_some())
    }
    unsafe fn getParameterInfo(&self, index: i32, info: *mut ParameterInfo) -> tresult {
        let (id, name, steps, default, flags) = match index {
            0 => (
                E::BINDINGS.level.1,
                self.level.name(),
                0,
                self.defaults.level,
                kCanAutomate,
            ),
            1 => {
                let (Some((_, id)), Some(slot), Some(default)) = (
                    E::BINDINGS.bypass,
                    self.controls.bypass,
                    self.defaults.bypass,
                ) else {
                    return kInvalidArgument;
                };
                (
                    id,
                    self.bound
                        .defaults()
                        .parameters()
                        .descriptor(slot)
                        .unwrap()
                        .name(),
                    1,
                    f64::from(default),
                    kCanAutomate | kIsBypass,
                )
            }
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
            id if id == E::BINDINGS.level.1 => s.positions.level,
            id if E::BINDINGS.is_bypass(id) => f64::from(s.positions.bypass.unwrap_or(false)),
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
                id if id == E::BINDINGS.level.1 => s.positions.level = value,
                id if E::BINDINGS.is_bypass(id) => s.positions.bypass = Some(bypass_on(value)),
                _ => return kInvalidArgument,
            }
            kResultOk
        })
    }
    unsafe fn normalizedParamToPlain(&self, id: ParamID, value: f64) -> f64 {
        if E::BINDINGS.is_bypass(id) {
            return f64::from(bypass_on(value));
        }
        if id != E::BINDINGS.level.1 {
            return 0.;
        }
        boundary(0., || match self.level.normalized_to_value(value) {
            Ok(ParameterValue::Float(plain)) => plain,
            _ => 0.,
        })
    }
    unsafe fn plainParamToNormalized(&self, id: ParamID, value: f64) -> f64 {
        if E::BINDINGS.is_bypass(id) {
            return f64::from(bypass_on(value));
        }
        if id != E::BINDINGS.level.1 {
            return 0.;
        }
        boundary(0., || {
            self.level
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
