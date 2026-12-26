//! Fixed stereo offline VST3 fixture. No factory or controller class.

#[path = "component_state.rs"]
mod component_state;

use std::{
    any::Any,
    cell::RefCell,
    num::NonZeroU32,
    panic::{AssertUnwindSafe, catch_unwind},
};

use chassis_runtime::{
    audio::DEFAULT_EFFECT_CONFIGURATION,
    process::ProcessConfig,
    runtime::{BoundComponent, Component, Process, Processor},
    state::StateLimits,
};
use vst3::{
    Class,
    Steinberg::{
        TBool,
        Vst::{
            BusDirection, IAudioProcessor, IAudioProcessorTrait, IComponent, ProcessData,
            ProcessSetup, SpeakerArrangement,
        },
        kInternalError, kInvalidArgument, kNotImplemented, kNotInitialized, kResultFalse,
        kResultOk, tresult,
    },
};

pub use super::render::{F64, OFFLINE};
use super::{
    MAX_FRAMES,
    projection::Projection,
    render::{aligned, render},
};

enum Phase {
    New,
    Configured(ProcessConfig),
    Active {
        config: ProcessConfig,
        started: bool,
    },
}

struct State<P: Processor> {
    projection: Projection<P>,
    phase: Phase,
    // One terminal payload, reclaimed after stopping on the fixture's control side.
    panic: Option<Box<dyn Any + Send>>,
}

/// Only the test host may call this object. All calls (including the fixture's
/// control operations) are serialized on one thread. The COM bindings do not
/// make this `RefCell`-backed implementation safe for concurrent callers.
pub struct AudioProcessor<C: Component> {
    bound: BoundComponent<C>,
    state: RefCell<State<C::Processor>>,
}

impl<C: Component> AudioProcessor<C>
where
    C::Processor: Process<f64>,
{
    pub fn new(definition: C, seed: bool) -> Self {
        let bound = BoundComponent::new(definition).unwrap();
        let runtime = if seed {
            super::instantiate(&bound, true)
        } else {
            bound.instantiate()
        };
        Self {
            bound,
            state: RefCell::new(State {
                projection: Projection::new(runtime),
                phase: Phase::New,
                panic: None,
            }),
        }
    }

    // The test host substitutes this for IComponent::setActive(true).
    pub fn activate(&self)
    where
        C::ActivationError: std::fmt::Debug,
    {
        let mut state = self.state.borrow_mut();
        assert!(state.panic.is_none(), "fixture caught a control-side panic");
        let Phase::Configured(config) = state.phase else {
            panic!("fixture must configure before activation");
        };
        state
            .projection
            .runtime
            .activate(&self.bound, config, DEFAULT_EFFECT_CONFIGURATION)
            .unwrap();
        state.projection.prepare(config.max_frames().get());
        state.phase = Phase::Active {
            config,
            started: false,
        };
    }

    #[cfg(feature = "native-host")]
    pub fn activate_restored(&self)
    where
        C::ActivationError: std::fmt::Debug,
    {
        let anchor =
            super::projection::trim_position(self.state.borrow().projection.runtime.parameters())
                .expect("admitted trim has a source presentation");
        self.activate();
        self.state.borrow_mut().projection.restore_anchor = Some(anchor);
    }

    pub fn deactivate(&self) {
        let mut state = self.state.borrow_mut();
        let Phase::Active {
            config,
            started: false,
        } = state.phase
        else {
            panic!("fixture must stop before deactivation");
        };
        state.projection.runtime.deactivate().unwrap();
        state.projection.restore_anchor = None;
        state.phase = Phase::Configured(config);
        let payload = state.panic.take();
        drop(state);
        drop(payload);
    }

    pub fn state_bytes(&self) -> Vec<u8> {
        self.state
            .borrow()
            .projection
            .runtime
            .encode_state(StateLimits::default())
            .unwrap()
    }
}

impl<C: Component + 'static> Class for AudioProcessor<C>
where
    C::Processor: Process<f64>,
{
    type Interfaces = (IAudioProcessor, IComponent);
}

impl<C: Component> IAudioProcessorTrait for AudioProcessor<C>
where
    C::Processor: Process<f64>,
{
    unsafe fn setBusArrangements(
        &self,
        _: *mut SpeakerArrangement,
        _: i32,
        _: *mut SpeakerArrangement,
        _: i32,
    ) -> tresult {
        kNotImplemented
    }

    unsafe fn getBusArrangement(
        &self,
        _: BusDirection,
        _: i32,
        _: *mut SpeakerArrangement,
    ) -> tresult {
        kNotImplemented
    }

    unsafe fn canProcessSampleSize(&self, size: i32) -> tresult {
        if size == F64 { kResultOk } else { kResultFalse }
    }

    unsafe fn getLatencySamples(&self) -> u32 {
        0
    }

    unsafe fn getTailSamples(&self) -> u32 {
        0
    }

    unsafe fn setupProcessing(&self, setup: *mut ProcessSetup) -> tresult {
        if !aligned(setup) {
            return kInvalidArgument;
        }
        // SAFETY: The serialized host supplied an initialized readable SDK descriptor.
        let setup = unsafe { setup.read() };
        if setup.processMode != OFFLINE || setup.symbolicSampleSize != F64 {
            return kInvalidArgument;
        }
        let Some(max) = u32::try_from(setup.maxSamplesPerBlock)
            .ok()
            .filter(|n| *n <= MAX_FRAMES)
            .and_then(NonZeroU32::new)
        else {
            return kInvalidArgument;
        };
        let Ok(config) = ProcessConfig::new(setup.sampleRate, None, max, 2 * max.get()) else {
            return kInvalidArgument;
        };
        let Ok(mut state) = self.state.try_borrow_mut() else {
            return kResultFalse;
        };
        if state.panic.is_some() || matches!(state.phase, Phase::Active { .. }) {
            return kResultFalse;
        }
        state.phase = Phase::Configured(config);
        kResultOk
    }

    unsafe fn setProcessing(&self, started: TBool) -> tresult {
        if started > 1 {
            return kInvalidArgument;
        }
        let Ok(mut state) = self.state.try_borrow_mut() else {
            return kResultFalse;
        };
        let Phase::Active { config, .. } = state.phase else {
            return kNotInitialized;
        };
        if started != 0
            && (state.panic.is_some() || state.projection.runtime.check_processing().is_err())
        {
            return kResultFalse;
        }
        state.phase = Phase::Active {
            config,
            started: started != 0,
        };
        kResultOk
    }

    unsafe fn process(&self, data: *mut ProcessData) -> tresult {
        let Ok(mut state) = self.state.try_borrow_mut() else {
            return kResultFalse;
        };
        let Phase::Active {
            config,
            started: true,
        } = state.phase
        else {
            return kNotInitialized;
        };
        if state.panic.is_some() || state.projection.runtime.check_processing().is_err() {
            return kResultFalse;
        }
        // SAFETY: Only the serialized test host calls this ABI. See `render`
        // for its pointer, borrowing and foreign-callback contract.
        let outcome = catch_unwind(AssertUnwindSafe(|| unsafe {
            render::<f64, _>(
                &mut state.projection,
                &mut [0.0; 4 * super::MAX_FRAMES as usize]
                    [..4 * config.max_frames().get() as usize],
                super::render::ModeFamily::Offline,
                data,
            )
        }));
        match outcome {
            Ok(Ok(())) => kResultOk,
            Ok(Err(status)) => status,
            Err(payload) => {
                state.panic = Some(payload);
                kInternalError
            }
        }
    }
}
