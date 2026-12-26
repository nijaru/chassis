use super::*;
use crate::controls::{Controls, Publication};
use crate::lane::Lane;
use crate::{
    projection::{Projection, trim_position},
    render::{F32, F64, ModeFamily, render},
};
#[cfg(not(test))]
use chassis_conformance_dsp::{ConformanceEffect as Definition, ConformanceProcessor};
#[cfg(test)]
mod tests;
use chassis_runtime::runtime::InstanceRuntime;
use chassis_runtime::{
    audio::{
        AudioIoConfiguration, ChannelLayout, ConfiguredAudioPort, MAIN_INPUT, MAIN_OUTPUT,
        SIDECHAIN_INPUT,
    },
    process::ProcessConfig,
};
use std::num::NonZeroU32;
#[cfg(test)]
use tests::{Definition, TestProcessor as ConformanceProcessor};

enum Scratch {
    Single(Vec<f32>),
    Double(Vec<f64>),
}
struct Setup {
    process: ProcessConfig,
    scratch: Scratch,
    family: ModeFamily,
    run: Run,
}
#[derive(Clone, Copy)]
enum Run {
    Inactive,
    Active,
    Running,
}
// A DSP panic ends the activation. Keep its payload off the callback's drop
// path, including when the host releases the object without deactivation.
struct DeferredPanic(Option<Box<dyn std::any::Any + Send>>);
impl Drop for DeferredPanic {
    fn drop(&mut self) {
        boundary((), || drop(self.0.take()));
    }
}

struct Instance {
    panic: DeferredPanic,
    dsp: Projection<ConformanceProcessor>,
    setup: Option<Setup>,
    main: [bool; 2],
}
// The unexposed mode stays on the control side. The fixed processor never
// reads it and the default component policy rejects all custom payloads.
type Export = InstanceRuntime<ConformanceProcessor>;
pub(super) struct Effect {
    bound: BoundComponent<Definition>,
    controls: Controls,
    instance: Lane<Option<Instance>>,
    active_export: Exclusive<Option<Export>>,
    publication: Publication,
}

impl Effect {
    pub(super) fn new() -> Self {
        let bound = BoundComponent::new(Definition::new(2)).expect("fixed schema");
        Self {
            active_export: Exclusive(Mutex::new(None)),
            controls: Controls::bind(bound.defaults().parameters()),
            bound,
            publication: Publication::default(),
            instance: Lane::new(None),
        }
    }

    fn with_instance(&self, f: impl FnOnce(&mut Instance) -> tresult) -> tresult {
        self.instance
            .call(|slot| slot.as_mut().map_or(kNotInitialized, f))
    }

    // Non-processing setup and teardown use the same control gate as streams.
    // Reject them while active without contending with the processor.
    fn inactive_call(&self, f: impl FnOnce(&mut Instance) -> tresult) -> tresult {
        self.active_export.call(|slot| {
            if slot.is_some() {
                return kResultFalse;
            }
            self.with_instance(f)
        })
    }

    fn save(&self, export: Option<&mut Export>) -> Result<Vec<u8>, tresult> {
        let limits = StateLimits::default();
        let Some(export) = export else {
            return self
                .instance
                .try_with(|slot| {
                    let instance = slot.as_ref().ok_or(kNotInitialized)?;
                    instance
                        .dsp
                        .runtime
                        .encode_state(limits)
                        .map_err(|_| kResultFalse)
                })
                .ok_or(kResultFalse)?;
        };
        self.controls.apply(export, self.publication.latest());
        export.encode_state(limits).map_err(|_| kResultFalse)
    }
}
impl Class for Effect {
    type Interfaces = (IComponent, IAudioProcessor);
}
impl IPluginBaseTrait for Effect {
    unsafe fn initialize(&self, _: *mut FUnknown) -> tresult {
        self.active_export.call(|active| {
            if active.is_some() {
                return kResultFalse;
            }
            self.instance.call(|slot| {
                if slot.is_some() {
                    return kResultFalse;
                }
                *slot = Some(Instance {
                    panic: DeferredPanic(None),
                    dsp: Projection::new(self.bound.instantiate()),
                    setup: None,
                    main: [true; 2],
                });
                kResultOk
            })
        })
    }
    unsafe fn terminate(&self) -> tresult {
        self.active_export.call(|active| {
            if active.is_some() {
                return kResultFalse;
            }
            self.instance.call(|slot| {
                if slot.take().is_none() {
                    return kResultFalse;
                }
                kResultOk
            })
        })
    }
}
const PORTS: [ConfiguredAudioPort; 3] = [
    ConfiguredAudioPort::new(MAIN_INPUT, ChannelLayout::Stereo),
    ConfiguredAudioPort::new(MAIN_OUTPUT, ChannelLayout::Stereo),
    ConfiguredAudioPort::new(SIDECHAIN_INPUT, ChannelLayout::Stereo),
];
// SDK audio=0, input=0, output=1.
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
            if index == 0 {
                s.main[usize::from(dir == 1)] = on == 1;
            } else {
                s.dsp.sidechain = (on == 1).then(|| {
                    s.dsp
                        .runtime
                        .schema()
                        .audio_port_index(&SIDECHAIN_INPUT)
                        .expect("fixed auxiliary input")
                });
            }
            kResultOk
        })
    }
    unsafe fn setActive(&self, on: TBool) -> tresult {
        self.active_export.call(|slot| {
            self.with_instance(|s| {
                let Some(config) = &mut s.setup else {
                    return if on == 0 { kResultOk } else { kResultFalse };
                };
                config.run = match (config.run, on) {
                    (Run::Inactive, 0) => Run::Inactive,
                    (Run::Inactive, 1) if s.main == [true; 2] => {
                        let Some(anchor) = trim_position(s.dsp.runtime.parameters()) else {
                            return kResultFalse;
                        };
                        let mut export = self.bound.instantiate();
                        let Ok(document) = s.dsp.runtime.state_document() else {
                            return kResultFalse;
                        };
                        if export.apply_state(&self.bound, &document).is_err() {
                            return kResultFalse;
                        }
                        let ports = if s.dsp.sidechain.is_some() { 3 } else { 2 };
                        if s.dsp
                            .runtime
                            .activate(
                                &self.bound,
                                config.process,
                                AudioIoConfiguration::new(&PORTS[..ports]),
                            )
                            .is_err()
                        {
                            return kResultFalse;
                        }
                        s.dsp.restore_anchor = Some(anchor);
                        self.publication
                            .activate(self.controls.read(s.dsp.runtime.parameters()));
                        *slot = Some(export);
                        Run::Active
                    }
                    (Run::Active, 0) => {
                        if s.dsp.runtime.deactivate().is_err() {
                            return kResultFalse;
                        }
                        s.panic = DeferredPanic(None);
                        // Stopped handback. Preserve normalized provenance
                        // unless a load is still pending.
                        let (latest, pending) = self.publication.begin();
                        if pending {
                            self.controls.apply(&mut s.dsp.runtime, latest);
                        }
                        let export = slot.take().expect("active export");
                        let mode = export.parameters().get("mode").expect("fixed mode").clone();
                        s.dsp
                            .runtime
                            .parameters_mut()
                            .set("mode", mode)
                            .expect("admitted mode");
                        Run::Inactive
                    }
                    _ => return kResultFalse,
                };
                kResultOk
            })
        })
    }
    unsafe fn setState(&self, raw: *mut IBStream) -> tresult {
        self.active_export.call(|slot| {
            let limits = StateLimits::default();
            let load = |runtime: &mut Export| {
                // SAFETY: the host lends this stream for the synchronous call.
                let bytes =
                    unsafe { StateStream::borrow(&raw) }?.read_state(limits.max_total_bytes)?;
                runtime
                    .apply_state_bytes(&self.bound, &bytes, limits)
                    .map_err(|_| kInvalidArgument)
            };
            if let Some(export) = slot {
                if let Err(status) = load(export) {
                    return status;
                }
                // All foreign reads and admission precede the commit. The
                // control gate keeps saves paired with this preset's mode.
                self.publication
                    .replace(self.controls.read(export.parameters()));
                return kResultOk;
            }
            self.with_instance(|s| {
                if let Err(status) = load(&mut s.dsp.runtime) {
                    return status;
                }
                s.dsp.restore_anchor = None;
                kResultOk
            })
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
        if matches!(size, F32 | F64) {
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
        let Some((family, _)) = ModeFamily::decode(setup.processMode) else {
            return kResultFalse;
        };
        let Some(frames) = u32::try_from(setup.maxSamplesPerBlock)
            .ok()
            .filter(|n| *n <= MAX_FRAMES)
            .and_then(NonZeroU32::new)
        else {
            return kInvalidArgument;
        };
        self.inactive_call(|s| {
            let Ok(config) = ProcessConfig::new(setup.sampleRate, None, frames, 2 * frames.get())
            else {
                return kInvalidArgument;
            };
            // The host may enable the auxiliary stereo pair after setup.
            let len = 4 * frames.get() as usize;
            let scratch = match setup.symbolicSampleSize {
                F32 => Scratch::Single(vec![0.; len]),
                F64 => Scratch::Double(vec![0.; len]),
                _ => return kResultFalse,
            };
            s.dsp.prepare(frames.get());
            s.setup = Some(Setup {
                process: config,
                scratch,
                family,
                run: Run::Inactive,
            });
            kResultOk
        })
    }
    unsafe fn setProcessing(&self, on: TBool) -> tresult {
        self.with_instance(|s| {
            let Some(config) = &mut s.setup else {
                return kNotInitialized;
            };
            config.run = match (config.run, on) {
                (Run::Active, 1) if s.dsp.runtime.check_processing().is_ok() => Run::Running,
                (Run::Running, 0) => Run::Active,
                _ => return kResultFalse,
            };
            kResultOk
        })
    }
    unsafe fn process(&self, data: *mut ProcessData) -> tresult {
        self.with_instance(|s| {
            let Some(Setup {
                run: Run::Running,
                scratch,
                family,
                ..
            }) = &mut s.setup
            else {
                return kNotInitialized;
            };
            if s.dsp.runtime.check_processing().is_err() {
                return kResultFalse;
            }
            // A load belongs to this boundary even if host input is later
            // rejected. Keep its plain bits and reseed the first implicit ramp.
            let (start, pending) = self.publication.begin();
            if pending {
                self.controls.apply(&mut s.dsp.runtime, start);
                s.dsp.restore_anchor = Some(
                    s.dsp
                        .runtime
                        .parameters()
                        .normalized_value(self.controls.trim)
                        .expect("fixed mapping"),
                );
            }
            // SAFETY: the external host supplies the live descriptor
            // tables and synchronous borrows specified by render. Dispatch by
            // negotiated precision, never by the unverified block tag.
            let result = catch_unwind(AssertUnwindSafe(|| unsafe {
                match scratch {
                    Scratch::Single(samples) => render(&mut s.dsp, samples, *family, data),
                    Scratch::Double(samples) => render(&mut s.dsp, samples, *family, data),
                }
            }));
            match result {
                Ok(Ok(())) => {}
                Ok(Err(status)) => return status,
                Err(payload) if s.dsp.runtime.check_processing().is_err() => {
                    // Runtime marked DSP failed before entry. Only stop and
                    // deactivation can recover; never run this processor again.
                    s.panic.0 = Some(payload);
                    return kInternalError;
                }
                Err(payload) => std::panic::resume_unwind(payload),
            }
            self.publication
                .finish(start, self.controls.read(s.dsp.runtime.parameters()));
            kResultOk
        })
    }
}
