//! Controller and control-side lifecycle bridge for the pinned C++ host fixture.

use std::{
    cell::Cell,
    ffi::c_void,
    panic::{AssertUnwindSafe, catch_unwind},
    ptr::null_mut,
};

use vst3::Steinberg::{
    FIDString, FUnknown, IBStream, IPlugView, IPluginBaseTrait,
    Vst::{
        IComponent, IComponentHandler, IEditController, IEditControllerTrait, ParamID,
        ParameterInfo, String128, TChar,
    },
    kInternalError, kInvalidArgument, kNotImplemented, kResultOk, tresult,
};

use super::{
    BoundComponent, Class, ComWrapper, ConformanceEffect, limits, preset,
    processor::AudioProcessor, projection::TRIM_ID, projection::trim_position,
    state_stream::StateStream,
};

struct Controller {
    bound: BoundComponent<ConformanceEffect>,
    position: Cell<Option<f64>>,
}

impl Class for Controller {
    type Interfaces = (IEditController,);
}

impl IPluginBaseTrait for Controller {
    unsafe fn initialize(&self, _: *mut FUnknown) -> tresult {
        kNotImplemented
    }
    unsafe fn terminate(&self) -> tresult {
        kNotImplemented
    }
}

impl IEditControllerTrait for Controller {
    unsafe fn setComponentState(&self, raw: *mut IBStream) -> tresult {
        // SAFETY: The serialized host lends a synchronous stream for this call only.
        let stream = match unsafe { StateStream::borrow(&raw) } {
            Ok(stream) => stream,
            Err(status) => return status,
        };
        let limits = limits();
        let bytes = match stream.read_state(limits.max_total_bytes) {
            Ok(bytes) => bytes,
            Err(status) => return status,
        };
        match catch_unwind(AssertUnwindSafe(|| {
            let state = self.bound.decode_state(&bytes, limits).ok()?;
            trim_position(state.parameters())
        })) {
            Ok(Some(position)) => {
                self.position.set(Some(position));
                kResultOk
            }
            Ok(None) => kInvalidArgument,
            Err(_) => kInternalError,
        }
    }

    unsafe fn getParamNormalized(&self, id: ParamID) -> f64 {
        if id == TRIM_ID {
            self.position.get().unwrap_or(f64::NAN)
        } else {
            f64::NAN
        }
    }

    // The host knows the fixture's one parameter ID; it does not enumerate
    // parameters, edit them through the controller, or persist controller state.
    unsafe fn getParameterCount(&self) -> i32 {
        0
    }
    unsafe fn setState(&self, _: *mut IBStream) -> tresult {
        kNotImplemented
    }
    unsafe fn getState(&self, _: *mut IBStream) -> tresult {
        kNotImplemented
    }
    unsafe fn getParameterInfo(&self, _: i32, _: *mut ParameterInfo) -> tresult {
        kNotImplemented
    }
    unsafe fn getParamStringByValue(&self, _: ParamID, _: f64, _: *mut String128) -> tresult {
        kNotImplemented
    }
    unsafe fn getParamValueByString(&self, _: ParamID, _: *mut TChar, _: *mut f64) -> tresult {
        kNotImplemented
    }
    unsafe fn normalizedParamToPlain(&self, _: ParamID, _: f64) -> f64 {
        f64::NAN
    }
    unsafe fn plainParamToNormalized(&self, _: ParamID, _: f64) -> f64 {
        f64::NAN
    }
    unsafe fn setParamNormalized(&self, _: ParamID, _: f64) -> tresult {
        kNotImplemented
    }
    unsafe fn setComponentHandler(&self, _: *mut IComponentHandler) -> tresult {
        kNotImplemented
    }
    unsafe fn createView(&self, _: FIDString) -> *mut IPlugView {
        null_mut()
    }
}

#[link(name = "chassis_vst3_host", kind = "static")]
unsafe extern "C" {
    fn chassis_probe_restore(
        component: *mut IComponent,
        controller: *mut IEditController,
        fixture: *const c_void,
        set_active: unsafe extern "C" fn(*const c_void, bool) -> tresult,
        preset: *const u8,
        size: usize,
        trim: ParamID,
    ) -> i32;
}

unsafe extern "C" fn set_active(fixture: *const c_void, active: bool) -> tresult {
    // SAFETY: Only our C++ fixture calls this with the same live shared pointer
    // we provided; those calls are serialized with all interface invocations.
    let fixture = unsafe { &*fixture.cast::<AudioProcessor<ConformanceEffect>>() };
    match catch_unwind(AssertUnwindSafe(|| {
        if active {
            fixture.activate_restored();
        } else {
            fixture.deactivate();
        }
    })) {
        Ok(()) => kResultOk,
        Err(_) => kInternalError,
    }
}

#[test]
fn cpp_host_and_controller_agree_on_the_first_implicit_ramp_after_recall() {
    let bound = BoundComponent::new(ConformanceEffect::new(2)).unwrap();
    let bytes = preset(&bound, 0.3);
    let completed = preset(&bound, 0.25);
    // Start with a different, exact source coordinate that load must not retain.
    let processor = ComWrapper::new(AudioProcessor::new(ConformanceEffect::new(2), true));
    let component = processor.as_com_ref::<IComponent>().unwrap();
    let controller = ComWrapper::new(Controller {
        bound,
        position: Cell::new(None),
    });
    let edit = controller.as_com_ref::<IEditController>().unwrap();
    // SAFETY: Both owners and the state bytes outlive this synchronous call.
    // The C++ host releases its queried interface and retains no pointers.
    let failure = unsafe {
        chassis_probe_restore(
            component.as_ptr(),
            edit.as_ptr(),
            std::ptr::from_ref(&*processor).cast(),
            set_active,
            bytes.as_ptr(),
            bytes.len(),
            TRIM_ID,
        )
    };
    assert_eq!(
        failure, 0,
        "native host check failed at native-host.cpp:{failure}"
    );
    assert_eq!(processor.state_bytes(), completed);
}
