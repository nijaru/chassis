use super::*;
use crate::{
    projection::{Projection, trim_position},
    render::{F32, F64, OFFLINE, render},
};
use chassis_conformance_dsp::ConformanceProcessor;
use chassis_runtime::{audio::DEFAULT_EFFECT_CONFIGURATION, process::ProcessConfig};
use chassis_runtime::{parameters::ParameterValue, runtime::InstanceRuntime};
use std::{
    num::NonZeroU32,
    sync::atomic::{AtomicU64, Ordering},
};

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
// Only trim and bypass change during activation. The control side retains
// the other admitted values (including mode) in a never-activated runtime.
type Export = InstanceRuntime<ConformanceProcessor>;
pub(super) struct Effect {
    instance: Exclusive<Instance>,
    active_export: Exclusive<Option<Export>>,
    completed: AtomicU64,
}

// Bit 62 is clear for every binary64 trim in [0, 1], including -0.
// Publish both plain values without rounding, retries or shared owners.
const BYPASS: u64 = 1 << 62;
impl Effect {
    pub(super) fn new() -> Self {
        let bound = BoundComponent::new(ConformanceEffect::new(2)).expect("fixed schema");
        let dsp = Projection::new(bound.instantiate());
        Self {
            active_export: Exclusive(Mutex::new(None)),
            completed: AtomicU64::new(0),
            instance: Exclusive(Mutex::new(Instance {
                bound,
                dsp,
                phase: Phase::New,
                main: [true; 2],
            })),
        }
    }

    // Non-processing setup and teardown use the same control gate as streams.
    // Reject them while active without contending with the processor.
    fn inactive_call(&self, f: impl FnOnce(&mut Instance) -> tresult) -> tresult {
        self.active_export.call(|slot| {
            if slot.is_some() {
                return kResultFalse;
            }
            self.instance.call(f)
        })
    }

    fn publish(&self, dsp: &Projection<ConformanceProcessor>) {
        let params = dsp.runtime.parameters();
        let Some(ParameterValue::Float(trim)) = params.get_index(dsp.trim) else {
            unreachable!("bound trim")
        };
        let Some(ParameterValue::Boolean(bypass)) = params.get_index(dsp.bypass) else {
            unreachable!("bound bypass")
        };
        assert_eq!(trim.to_bits() & BYPASS, 0);
        self.completed.store(
            trim.to_bits() | if *bypass { BYPASS } else { 0 },
            Ordering::Release,
        );
    }

    fn save(&self, export: Option<&mut Export>) -> Result<Vec<u8>, tresult> {
        let limits = StateLimits::default();
        let Some(export) = export else {
            let instance = self.instance.0.try_lock().map_err(|_| kResultFalse)?;
            if !instance.phase.inactive() {
                return Err(kNotInitialized);
            }
            return instance
                .dsp
                .runtime
                .encode_state(limits)
                .map_err(|_| kResultFalse);
        };
        let word = self.completed.load(Ordering::Acquire);
        let params = export.parameters();
        let trim = params.float_parameter("trim").expect("bound trim").index();
        let bypass = params
            .boolean_parameter("bypass")
            .expect("bound bypass")
            .index();
        let mut values = export.parameters_mut();
        values
            .set_index(trim, ParameterValue::Float(f64::from_bits(word & !BYPASS)))
            .expect("published trim");
        values
            .set_index(bypass, ParameterValue::Boolean(word & BYPASS != 0))
            .expect("published bypass");
        export.encode_state(limits).map_err(|_| kResultFalse)
    }
}
impl Class for Effect {
    type Interfaces = (IComponent, IAudioProcessor);
}
impl IPluginBaseTrait for Effect {
    unsafe fn initialize(&self, _: *mut FUnknown) -> tresult {
        self.inactive_call(|s| {
            if !matches!(s.phase, Phase::New) {
                return kResultFalse;
            }
            s.phase = Phase::Ready;
            kResultOk
        })
    }
    unsafe fn terminate(&self) -> tresult {
        self.inactive_call(|s| {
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
        self.inactive_call(|s| {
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
        self.active_export.call(|slot| {
            self.instance.call(|s| {
                s.phase = match (s.phase, on) {
                    (Phase::Configured(config), 1) if s.main == [true; 2] => {
                        let Some(anchor) = trim_position(s.dsp.runtime.parameters()) else {
                            return kResultFalse;
                        };
                        let mut export = s.bound.instantiate();
                        let Ok(document) = s.dsp.runtime.state_document() else {
                            return kResultFalse;
                        };
                        if export.apply_state(&s.bound, &document).is_err() {
                            return kResultFalse;
                        }
                        if s.dsp
                            .runtime
                            .activate(&s.bound, config.process, DEFAULT_EFFECT_CONFIGURATION)
                            .is_err()
                        {
                            return kResultFalse;
                        }
                        s.dsp.restore_anchor = Some(anchor);
                        self.publish(&s.dsp);
                        *slot = Some(export);
                        Phase::Active(config)
                    }
                    (Phase::Active(config), 0) => {
                        if s.dsp.runtime.deactivate().is_err() {
                            return kResultFalse;
                        }
                        *slot = None;
                        Phase::Configured(config)
                    }
                    _ => return kResultFalse,
                };
                kResultOk
            })
        })
    }
    unsafe fn setState(&self, raw: *mut IBStream) -> tresult {
        self.inactive_call(|s| {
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
        self.active_export.call(|slot| {
            let bytes = match self.save(slot.as_mut()) {
                Ok(bytes) => bytes,
                Err(status) => return status,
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
        self.inactive_call(|s| {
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
        self.instance.call(|s| {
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
        self.instance.call(|s| {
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
            let result = unsafe {
                match config.precision {
                    Precision::Single => render::<f32, _>(&mut s.dsp, max, data),
                    Precision::Double => render::<f64, _>(&mut s.dsp, max, data),
                }
            };
            if let Err(status) = result {
                return status;
            }
            self.publish(&s.dsp);
            kResultOk
        })
    }
}
