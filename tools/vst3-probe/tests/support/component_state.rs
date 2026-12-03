//! State methods on the fixture's actual `IComponent` vtable.

use std::panic::{AssertUnwindSafe, catch_unwind};

use chassis_runtime::{
    runtime::{Component, Process},
    state::StateLimits,
};
use vst3::Steinberg::{
    FUnknown, IBStream, IPluginBaseTrait, TBool, TUID,
    Vst::{BusDirection, BusInfo, IComponentTrait, IoMode, MediaType, RoutingInfo},
    kInternalError, kInvalidArgument, kNotImplemented, kResultFalse, kResultOk, tresult,
};

use super::super::state_stream::StateStream;
use super::{AudioProcessor, Phase};

// Construction and activation remain control-side fixture helpers. This is
// not a general VST3 component lifecycle or a bus/controller implementation.
impl<C: Component> IPluginBaseTrait for AudioProcessor<C> {
    unsafe fn initialize(&self, _: *mut FUnknown) -> tresult {
        kNotImplemented
    }
    unsafe fn terminate(&self) -> tresult {
        kNotImplemented
    }
}

impl<C: Component> IComponentTrait for AudioProcessor<C>
where
    C::Processor: Process<f64>,
{
    unsafe fn getControllerClassId(&self, _: *mut TUID) -> tresult {
        kNotImplemented
    }
    unsafe fn setIoMode(&self, _: IoMode) -> tresult {
        kNotImplemented
    }
    unsafe fn getBusCount(&self, _: MediaType, _: BusDirection) -> i32 {
        0
    }
    unsafe fn getBusInfo(&self, _: MediaType, _: BusDirection, _: i32, _: *mut BusInfo) -> tresult {
        kNotImplemented
    }
    unsafe fn getRoutingInfo(&self, _: *mut RoutingInfo, _: *mut RoutingInfo) -> tresult {
        kNotImplemented
    }
    unsafe fn activateBus(&self, _: MediaType, _: BusDirection, _: i32, _: TBool) -> tresult {
        kNotImplemented
    }
    unsafe fn setActive(&self, _: TBool) -> tresult {
        kNotImplemented
    }

    unsafe fn setState(&self, raw: *mut IBStream) -> tresult {
        let Ok(mut state) = self.state.try_borrow_mut() else {
            return kResultFalse;
        };
        if matches!(state.phase, Phase::Active { .. }) || state.panic.is_some() {
            return kResultFalse;
        }
        // SAFETY: The host lends a stream for the lifetime of this callback.
        let stream = match unsafe { StateStream::borrow(&raw) } {
            Ok(stream) => stream,
            Err(status) => return status,
        };
        let limits = StateLimits::default();
        let bytes = match stream.read_state(limits.max_total_bytes) {
            Ok(bytes) => bytes,
            Err(status) => return status,
        };
        // Complete stream I/O before admission. Never run an inverse or a
        // normalized scalar edit after the plain state has been installed.
        match catch_unwind(AssertUnwindSafe(|| {
            state
                .projection
                .runtime
                .apply_state_bytes(&self.bound, &bytes, limits)
        })) {
            Ok(Ok(())) => kResultOk,
            Ok(Err(_)) => kInvalidArgument,
            Err(payload) => {
                // No existing audio payload is possible in this inactive,
                // healthy fixture. Refuse further setup/load until teardown.
                state.panic = Some(payload);
                kInternalError
            }
        }
    }

    unsafe fn getState(&self, raw: *mut IBStream) -> tresult {
        // Exclusive callback borrow also rejects nested save/load before I/O.
        // This is a try-borrow in a serialized fixture, not a production lock.
        let Ok(state) = self.state.try_borrow_mut() else {
            return kResultFalse;
        };
        // SAFETY: The host lends a stream for the lifetime of this callback.
        let stream = match unsafe { StateStream::borrow(&raw) } {
            Ok(stream) => stream,
            Err(status) => return status,
        };
        let Ok(bytes) = state
            .projection
            .runtime
            .encode_state(StateLimits::default())
        else {
            return kResultFalse;
        };
        match stream.write_state(&bytes) {
            Ok(()) => kResultOk,
            Err(status) => status,
        }
    }
}
