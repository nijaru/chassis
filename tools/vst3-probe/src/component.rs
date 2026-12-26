use super::*;
use crate::{
    projection::{Projection, trim_position},
    render::{F32, F64, OFFLINE, render},
};
use chassis_conformance_dsp::ConformanceProcessor;
use chassis_runtime::{audio::DEFAULT_EFFECT_CONFIGURATION, process::ProcessConfig};
use std::num::NonZeroU32;

#[derive(Clone, Copy)]
enum Precision {
    Single,
    Double,
}
impl Precision {
    fn from_sdk(size: i32) -> Option<Self> {
        match size {
            F32 => Some(Self::Single),
            F64 => Some(Self::Double),
            _ => None,
        }
    }
}
#[derive(Clone, Copy)]
struct Setup {
    process: ProcessConfig,
    precision: Precision,
}
#[derive(Clone, Copy)]
enum Phase {
    New,
    Ready,
    Configured(Setup),
    Active(Setup),
    Running(Setup),
    Terminated,
}
impl Phase {
    fn inactive(self) -> bool {
        matches!(self, Self::Ready | Self::Configured(_))
    }
}
struct Instance {
    bound: BoundComponent<ConformanceEffect>,
    dsp: Projection<ConformanceProcessor>,
    phase: Phase,
    main: [bool; 2],
}
pub(super) struct Effect(Exclusive<Instance>);
impl Effect {
    pub(super) fn new() -> Self {
        let bound = BoundComponent::new(ConformanceEffect::new(2)).expect("fixed schema");
        let dsp = Projection::new(bound.instantiate());
        Self(Exclusive(Mutex::new(Instance {
            bound,
            dsp,
            phase: Phase::New,
            main: [true; 2],
        })))
    }
}
impl Class for Effect {
    type Interfaces = (IComponent, IAudioProcessor);
}
impl IPluginBaseTrait for Effect {
    unsafe fn initialize(&self, _: *mut FUnknown) -> tresult {
        self.0.call(|s| {
            if !matches!(s.phase, Phase::New) {
                return kResultFalse;
            }
            s.phase = Phase::Ready;
            kResultOk
        })
    }
    unsafe fn terminate(&self) -> tresult {
        self.0.call(|s| {
            if !s.phase.inactive() {
                return kResultFalse;
            }
            s.phase = Phase::Terminated;
            kResultOk
        })
    }
}
// SDK audio=0, input=0, output=1; the auxiliary input is advertised but
// cannot be enabled in this main-only rendering experiment.
fn buses(media: MediaType, dir: BusDirection) -> i32 {
    match (media, dir) {
        (0, 0) => INPUT_BUSES,
        (0, 1) => 1,
        _ => 0,
    }
}
impl IComponentTrait for Effect {
    unsafe fn getControllerClassId(&self, id: *mut TUID) -> tresult {
        unsafe { output(id, CONTROLLER) }
    }
    unsafe fn setIoMode(&self, _: IoMode) -> tresult {
        kNotImplemented
    }
    unsafe fn getBusCount(&self, media: MediaType, dir: BusDirection) -> i32 {
        buses(media, dir)
    }
    unsafe fn getBusInfo(
        &self,
        media: MediaType,
        dir: BusDirection,
        index: i32,
        info: *mut BusInfo,
    ) -> tresult {
        if !(0..buses(media, dir)).contains(&index) {
            return kInvalidArgument;
        }
        let bus = BusInfo {
            mediaType: media,
            direction: dir,
            channelCount: 2,
            name: wide(if index == 0 { "Main" } else { "Sidechain" }),
            busType: index,
            flags: u32::from(index == 0),
        };
        unsafe { output(info, bus) }
    }
    unsafe fn getRoutingInfo(&self, _: *mut RoutingInfo, _: *mut RoutingInfo) -> tresult {
        kNotImplemented
    }
    unsafe fn activateBus(
        &self,
        media: MediaType,
        dir: BusDirection,
        index: i32,
        on: TBool,
    ) -> tresult {
        if !(0..buses(media, dir)).contains(&index) || on > 1 {
            return kInvalidArgument;
        }
        self.0.call(|s| {
            if !s.phase.inactive() || (index == 1 && on == 1) {
                return kResultFalse;
            }
            if index == 0 {
                s.main[usize::from(dir == 1)] = on == 1;
            }
            kResultOk
        })
    }
    unsafe fn setActive(&self, on: TBool) -> tresult {
        self.0.call(|s| {
            s.phase = match (s.phase, on) {
                (Phase::Configured(config), 1) if s.main == [true; 2] => {
                    let Some(anchor) = trim_position(s.dsp.runtime.parameters()) else {
                        return kResultFalse;
                    };
                    if s.dsp
                        .runtime
                        .activate(&s.bound, config.process, DEFAULT_EFFECT_CONFIGURATION)
                        .is_err()
                    {
                        return kResultFalse;
                    }
                    s.dsp.restore_anchor = Some(anchor);
                    Phase::Active(config)
                }
                (Phase::Active(config), 0) => {
                    if s.dsp.runtime.deactivate().is_err() {
                        return kResultFalse;
                    }
                    Phase::Configured(config)
                }
                _ => return kResultFalse,
            };
            kResultOk
        })
    }
    unsafe fn setState(&self, raw: *mut IBStream) -> tresult {
        self.0.call(|s| {
            if !s.phase.inactive() {
                return kResultFalse;
            }
            let limits = StateLimits::default();
            // SAFETY: host lends a live stream only for this state call.
            let bytes = match unsafe { StateStream::borrow(&raw) }
                .and_then(|stream| stream.read_state(limits.max_total_bytes))
            {
                Ok(bytes) => bytes,
                Err(status) => return status,
            };
            if s.dsp
                .runtime
                .apply_state_bytes(&s.bound, &bytes, limits)
                .is_err()
            {
                return kInvalidArgument;
            }
            s.dsp.restore_anchor = None;
            kResultOk
        })
    }
    unsafe fn getState(&self, raw: *mut IBStream) -> tresult {
        self.0.call(|s| {
            if matches!(s.phase, Phase::New | Phase::Terminated) {
                return kNotInitialized;
            }
            let Ok(bytes) = s.dsp.runtime.encode_state(StateLimits::default()) else {
                return kResultFalse;
            };
            // SAFETY: host lends a live stream only for this state call.
            unsafe { StateStream::borrow(&raw) }
                .and_then(|stream| stream.write_state(&bytes))
                .err()
                .unwrap_or(kResultOk)
        })
    }
}
const STEREO: SpeakerArrangement = 3;
impl IAudioProcessorTrait for Effect {
    unsafe fn setBusArrangements(
        &self,
        inputs: *mut SpeakerArrangement,
        n: i32,
        outputs: *mut SpeakerArrangement,
        m: i32,
    ) -> tresult {
        if (n, m) != (INPUT_BUSES, 1) || !aligned(inputs) || !aligned(outputs) {
            return kInvalidArgument;
        }
        // SAFETY: SDK supplies initialized arrays of the declared lengths.
        if unsafe {
            inputs.cast::<[SpeakerArrangement; 2]>().read() == [STEREO; 2]
                && outputs.read() == STEREO
        } {
            kResultOk
        } else {
            kResultFalse
        }
    }
    unsafe fn getBusArrangement(
        &self,
        dir: BusDirection,
        index: i32,
        out: *mut SpeakerArrangement,
    ) -> tresult {
        if !(0..buses(0, dir)).contains(&index) {
            return kInvalidArgument;
        }
        unsafe { output(out, STEREO) }
    }
    unsafe fn canProcessSampleSize(&self, size: i32) -> tresult {
        if Precision::from_sdk(size).is_some() {
            kResultOk
        } else {
            kResultFalse
        }
    }
    unsafe fn getLatencySamples(&self) -> u32 {
        0
    }
    unsafe fn getTailSamples(&self) -> u32 {
        0
    }
    unsafe fn setupProcessing(&self, raw: *mut ProcessSetup) -> tresult {
        if !aligned(raw) {
            return kInvalidArgument;
        }
        // SAFETY: host supplies one initialized setup for this call.
        let setup = unsafe { raw.read() };
        let Some(precision) = Precision::from_sdk(setup.symbolicSampleSize) else {
            return kResultFalse;
        };
        if setup.processMode != OFFLINE {
            return kResultFalse;
        }
        let Some(frames) = u32::try_from(setup.maxSamplesPerBlock)
            .ok()
            .filter(|n| *n <= MAX_FRAMES)
            .and_then(NonZeroU32::new)
        else {
            return kInvalidArgument;
        };
        self.0.call(|s| {
            if !s.phase.inactive() {
                return kResultFalse;
            }
            let Ok(config) = ProcessConfig::new(setup.sampleRate, None, frames, 2 * frames.get())
            else {
                return kInvalidArgument;
            };
            s.phase = Phase::Configured(Setup {
                process: config,
                precision,
            });
            kResultOk
        })
    }
    unsafe fn setProcessing(&self, on: TBool) -> tresult {
        self.0.call(|s| {
            s.phase = match (s.phase, on) {
                (Phase::Active(config), 1) if s.dsp.runtime.check_processing().is_ok() => {
                    Phase::Running(config)
                }
                (Phase::Running(config), 0) => Phase::Active(config),
                _ => return kResultFalse,
            };
            kResultOk
        })
    }
    unsafe fn process(&self, data: *mut ProcessData) -> tresult {
        self.0.call(|s| {
            let Phase::Running(config) = s.phase else {
                return kNotInitialized;
            };
            if s.dsp.runtime.check_processing().is_err() {
                return kResultFalse;
            }
            let max = config.process.max_frames().get();
            // SAFETY: the external offline host supplies the live descriptor
            // tables and synchronous borrows specified by render. Dispatch by
            // negotiated precision, never by the unverified block tag.
            unsafe {
                match config.precision {
                    Precision::Single => render::<f32, _>(&mut s.dsp, max, data),
                    Precision::Double => render::<f64, _>(&mut s.dsp, max, data),
                }
            }
            .err()
            .unwrap_or(kResultOk)
        })
    }
}
