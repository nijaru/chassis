//! Host-side `IBStream` fixture and state-callback cases.

use std::{
    cell::RefCell,
    ffi::c_void,
    ptr::copy_nonoverlapping,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use chassis_runtime::{
    runtime::ComponentStateError,
    state::{StateDocument, StateEntry, StateValue},
};
use vst3::Steinberg::{
    IBStream, IBStreamTrait,
    Vst::{IComponent, IComponentTrait},
    kOutOfMemory,
};

use super::{
    ActivationConfig, AudioProcessor, BoundComponent, Changes, Class, ComRef, ComWrapper,
    Component, ComponentSchema, ComponentSchemaError, ConformanceEffect, ConformanceProcessor,
    IAudioProcessor, IAudioProcessorTrait, INITIAL_GAIN, Infallible, PanicWitness, ParameterStore,
    Process, StateLimits, configured, kInternalError, kInvalidArgument, kNotImplemented,
    kResultFalse, kResultOk, null_mut, preset, setup, tresult, with_block,
};

#[derive(Clone, Copy)]
enum Behavior {
    Normal,
    FailAt(usize, tresult),
    Count(i32),
}

enum Transfer {
    Copy(usize),
    Return(tresult),
}

struct Stream {
    data: RefCell<Vec<u8>>,
    position: std::cell::Cell<usize>,
    chunk: usize,
    behavior: Behavior,
}

impl Stream {
    fn new(data: Vec<u8>, chunk: usize, behavior: Behavior) -> ComWrapper<Self> {
        ComWrapper::new(Self {
            data: RefCell::new(data),
            position: std::cell::Cell::new(0),
            chunk,
            behavior,
        })
    }

    unsafe fn request(&self, buffer: *mut c_void, size: i32, result: *mut i32) -> Transfer {
        let Ok(size) = usize::try_from(size) else {
            return Transfer::Return(kInvalidArgument);
        };
        if buffer.is_null() || result.is_null() {
            return Transfer::Return(kInvalidArgument);
        }
        match self.behavior {
            Behavior::Normal => Transfer::Copy(size.min(self.chunk)),
            Behavior::FailAt(position, status) if self.position.get() >= position => {
                Transfer::Return(status)
            }
            Behavior::FailAt(position, _) => {
                Transfer::Copy(size.min(self.chunk).min(position - self.position.get()))
            }
            Behavior::Count(count) => {
                // SAFETY: Our state callback passes a writable count pointer.
                unsafe { result.write(count) };
                Transfer::Return(kResultOk)
            }
        }
    }
}

impl Class for Stream {
    type Interfaces = (IBStream,);
}

impl IBStreamTrait for Stream {
    unsafe fn read(&self, buffer: *mut c_void, size: i32, result: *mut i32) -> tresult {
        // SAFETY: Same borrowed buffer and count as in this read callback.
        let requested = match unsafe { self.request(buffer, size, result) } {
            Transfer::Copy(requested) => requested,
            Transfer::Return(status) => return status,
        };
        let Ok(data) = self.data.try_borrow() else {
            return kResultFalse;
        };
        let position = self.position.get();
        let Some(pending) = data.get(position..) else {
            return kInvalidArgument;
        };
        let n = requested.min(pending.len());
        let Ok(count) = i32::try_from(n) else {
            return kInvalidArgument;
        };
        // SAFETY: The caller supplied a writable buffer for size bytes and a
        // count slot. Both are distinct from the host stream's backing data.
        unsafe {
            copy_nonoverlapping(pending.as_ptr(), buffer.cast(), n);
            result.write(count);
        }
        self.position.set(position + n);
        kResultOk
    }

    unsafe fn write(&self, buffer: *mut c_void, size: i32, result: *mut i32) -> tresult {
        // SAFETY: Same borrowed buffer and count as in this write callback.
        let n = match unsafe { self.request(buffer, size, result) } {
            Transfer::Copy(n) => n,
            Transfer::Return(status) => return status,
        };
        let Ok(mut data) = self.data.try_borrow_mut() else {
            return kResultFalse;
        };
        let Ok(count) = i32::try_from(n) else {
            return kInvalidArgument;
        };
        let end = data.len();
        if data.try_reserve(n).is_err() {
            return kOutOfMemory;
        }
        // SAFETY: The caller supplies initialized source bytes. The distinct
        // vector has at least n spare bytes and grows only after the copy.
        unsafe {
            copy_nonoverlapping(
                buffer.cast(),
                data.spare_capacity_mut().as_mut_ptr().cast::<u8>(),
                n,
            );
            data.set_len(end + n);
            result.write(count);
        }
        self.position.set(end + n);
        kResultOk
    }

    unsafe fn seek(&self, _: i64, _: i32, _: *mut i64) -> tresult {
        kNotImplemented
    }
    unsafe fn tell(&self, _: *mut i64) -> tresult {
        kNotImplemented
    }
}

// The borrowed interfaces stay live for each synchronous test call.
type Fixture<C = ConformanceEffect> = ComWrapper<AudioProcessor<C>>;

fn transfer<C: Component + 'static>(
    component: &Fixture<C>,
    stream: &ComWrapper<Stream>,
    load: bool,
) -> tresult
where
    C::Processor: Process<f64>,
{
    let component: ComRef<'_, IComponent> = component.as_com_ref().unwrap();
    let stream: ComRef<'_, IBStream> = stream.as_com_ref().unwrap();
    // SAFETY: Live interfaces on this thread. The stream honors buffer extents
    // and does not retain pointers or reenter the component.
    unsafe {
        if load {
            component.setState(stream.as_ptr())
        } else {
            component.getState(stream.as_ptr())
        }
    }
}

fn load_bytes(fixture: &Fixture, bytes: Vec<u8>) {
    let stream = Stream::new(bytes, 3, Behavior::Normal);
    assert_eq!(transfer(fixture, &stream, true), kResultOk);
    assert_eq!(stream.position.get(), stream.data.borrow().len());
}

fn save_bytes<C: Component + 'static>(fixture: &Fixture<C>) -> Vec<u8>
where
    C::Processor: Process<f64>,
{
    let stream = Stream::new(Vec::new(), 5, Behavior::Normal);
    assert_eq!(transfer(fixture, &stream, false), kResultOk);
    stream.data.borrow().clone()
}

fn processing(fixture: &Fixture, start: bool) {
    let audio: ComRef<'_, IAudioProcessor> = fixture.as_com_ref().unwrap();
    // SAFETY: Fixture is live, serialized and activated by the caller.
    assert_eq!(unsafe { audio.setProcessing(u8::from(start)) }, kResultOk);
}

fn render(fixture: &Fixture, changes: Option<&ComWrapper<Changes>>, expected: tresult) -> [u64; 4] {
    let audio: ComRef<'_, IAudioProcessor> = fixture.as_com_ref().unwrap();
    let input = [[1.0_f64; 4]; 2];
    let mut output = [[-99.0_f64; 4]; 2];
    let result = with_block(
        4,
        input.each_ref().map(|c| c.as_ptr().cast_mut()),
        output.each_mut().map(|c| c.as_mut_ptr()),
        changes,
        |data| {
            // SAFETY: Live, disjoint stereo f64 storage and live synchronous list.
            unsafe { audio.process(&raw mut *data) }
        },
    );
    assert_eq!(
        result,
        (expected, if expected == kResultOk { 0 } else { 3 })
    );
    assert_eq!(output[0].map(f64::to_bits), output[1].map(f64::to_bits));
    output[0].map(f64::to_bits)
}

#[test]
fn state_round_trips_between_processors_and_plain_load_requires_new_source_provenance() {
    let bound = BoundComponent::new(ConformanceEffect::new(1)).unwrap();
    let producer = configured(ConformanceEffect::new(1), 4);
    processing(&producer, true);
    let trajectory = Changes::one(vec![(3, 0.75)]);
    render(&producer, Some(&trajectory), kResultOk);
    let saved = save_bytes(&producer);
    assert_eq!(saved, preset(&bound, 0.5625));

    // This fixture deliberately does not support active loads (even between
    // callbacks). Refusal is checked before any stream byte is consumed.
    let active = Stream::new(saved.clone(), 3, Behavior::Normal);
    assert_eq!(transfer(&producer, &active, true), kResultFalse);
    assert_eq!(active.position.get(), 0);
    processing(&producer, false);
    producer.deactivate();

    let recalled = ComWrapper::new(AudioProcessor::new(ConformanceEffect::new(1), false));
    load_bytes(&recalled, saved.clone());
    assert_eq!(save_bytes(&recalled), saved);
    let audio: ComRef<'_, IAudioProcessor> = recalled.as_com_ref().unwrap();
    let mut config = setup(4);
    // SAFETY: Live fixture and initialized control-side descriptor.
    assert_eq!(unsafe { audio.setupProcessing(&raw mut config) }, kResultOk);
    recalled.activate();
    processing(&recalled, true);
    assert_eq!(
        render(&recalled, None, kResultOk),
        [0.5625_f64.to_bits(); 4]
    );
    processing(&recalled, false);
    recalled.deactivate();

    // Reload into the producer, which still had an exact normalized endpoint
    // before the load. 0.3 need not round trip through sqrt and square.
    let plain = preset(&bound, 0.3);
    load_bytes(&producer, plain.clone());
    assert_eq!(save_bytes(&producer), plain);
    producer.activate();
    processing(&producer, true);
    assert_eq!(
        render(&producer, Some(&trajectory), kInvalidArgument),
        [(-99.0_f64).to_bits(); 4]
    );
    assert_eq!(render(&producer, None, kResultOk), [0.3_f64.to_bits(); 4]);
    assert_eq!(save_bytes(&producer), plain);

    let reseed = Changes::one(vec![(0, 0.5)]);
    assert_eq!(
        render(&producer, Some(&reseed), kResultOk),
        [0.25_f64.to_bits(); 4]
    );
    assert_eq!(
        render(&producer, Some(&trajectory), kResultOk)[0],
        (0.5625_f64 * 0.5625).to_bits()
    );
    assert_eq!(save_bytes(&producer), saved);
    processing(&producer, false);
    producer.deactivate();
}

#[test]
fn bad_reads_and_failed_chss_admission_keep_the_previous_state_and_anchor() {
    let bound = BoundComponent::new(ConformanceEffect::new(1)).unwrap();
    let fixture = configured(ConformanceEffect::new(1), 4);
    fixture.deactivate();
    let initial = preset(&bound, INITIAL_GAIN);
    let candidate = preset(&bound, 0.25);
    let parsed = StateDocument::decode(&candidate).unwrap();
    let mut invalid = StateDocument::new(parsed.component_id(), parsed.schema_version()).unwrap();
    for entry in parsed.entries() {
        invalid
            .insert(if entry.parameter_key() == Some("trim") {
                StateEntry::parameter("trim", StateValue::Float(1.25))
            } else {
                entry.clone()
            })
            .unwrap();
    }
    let mut trailing = candidate.clone();
    trailing.push(0);
    let too_large = StateLimits::default().max_total_bytes;
    for (bytes, behavior, status, consumed) in [
        (
            candidate.clone(),
            Behavior::FailAt(6, kInternalError),
            kInternalError,
            6,
        ),
        (
            candidate.clone(),
            Behavior::FailAt(candidate.len(), kResultFalse),
            kResultFalse,
            candidate.len(),
        ),
        (
            candidate[..candidate.len() - 1].to_vec(),
            Behavior::Normal,
            kInvalidArgument,
            candidate.len() - 1,
        ),
        (
            trailing,
            Behavior::Normal,
            kInvalidArgument,
            candidate.len() + 1,
        ),
        (
            invalid.encode().unwrap(),
            Behavior::Normal,
            kInvalidArgument,
            candidate.len(),
        ),
        (candidate.clone(), Behavior::Count(-1), kInvalidArgument, 0),
        (candidate, Behavior::Count(i32::MAX), kInvalidArgument, 0),
        (
            vec![0; too_large + 12],
            Behavior::Normal,
            kInvalidArgument,
            too_large + 1,
        ),
    ] {
        let stream = Stream::new(bytes, 4096, behavior);
        assert_eq!(transfer(&fixture, &stream, true), status);
        assert_eq!(stream.position.get(), consumed);
        assert_eq!(save_bytes(&fixture), initial);
    }
    fixture.activate();
    processing(&fixture, true);
    let implicit = Changes::one(vec![(3, 0.5)]);
    assert_eq!(
        render(&fixture, Some(&implicit), kResultOk)[0],
        (0.3125_f64 * 0.3125).to_bits()
    );
    processing(&fixture, false);
    fixture.deactivate();
}

#[test]
fn failed_writes_are_visible_and_only_the_host_stream_can_be_partial() {
    let bound = BoundComponent::new(ConformanceEffect::new(1)).unwrap();
    let fixture = configured(ConformanceEffect::new(1), 4);
    let expected = preset(&bound, INITIAL_GAIN);
    for (behavior, status, prefix) in [
        (Behavior::FailAt(7, kInternalError), kInternalError, 7),
        (Behavior::Count(0), kResultFalse, 0),
        (Behavior::Count(-1), kInvalidArgument, 0),
        (Behavior::Count(i32::MAX), kInvalidArgument, 0),
    ] {
        let stream = Stream::new(Vec::new(), 3, behavior);
        assert_eq!(transfer(&fixture, &stream, false), status);
        assert_eq!(*stream.data.borrow(), expected[..prefix]);
        assert_eq!(save_bytes(&fixture), expected);
    }
    let component: ComRef<'_, IComponent> = fixture.as_com_ref().unwrap();
    // SAFETY: These calls intentionally pass null; the component rejects it.
    assert_eq!(unsafe { component.getState(null_mut()) }, kInvalidArgument);
    fixture.deactivate();
    // SAFETY: Now inactive; nullness is checked before any stream use.
    assert_eq!(unsafe { component.setState(null_mut()) }, kInvalidArgument);
}

struct PanicOnCustom(ConformanceEffect, Arc<AtomicUsize>);

impl Component for PanicOnCustom {
    type Processor = ConformanceProcessor;
    type ActivationError = Infallible;

    fn schema(&self) -> Result<ComponentSchema, ComponentSchemaError> {
        self.0.schema()
    }

    fn validate_custom_state(&self, custom: &[StateEntry]) -> Result<(), ComponentStateError> {
        if !custom.is_empty() {
            std::panic::panic_any(PanicWitness(Arc::clone(&self.1)));
        }
        Ok(())
    }

    fn activate(
        &self,
        config: &ActivationConfig<'_>,
        parameters: &ParameterStore,
        custom: &[StateEntry],
    ) -> Result<Self::Processor, Self::ActivationError> {
        self.0.activate(config, parameters, custom)
    }
}

#[test]
fn admission_panic_does_not_unwind_or_publish_state() {
    let drops = Arc::new(AtomicUsize::new(0));
    let fixture = ComWrapper::new(AudioProcessor::new(
        PanicOnCustom(ConformanceEffect::new(1), Arc::clone(&drops)),
        true,
    ));
    let original = save_bytes(&fixture);
    let mut invalid = StateDocument::decode(&original).unwrap();
    invalid
        .insert(StateEntry::new("fault", StateValue::Boolean(true)))
        .unwrap();
    let stream = Stream::new(invalid.encode().unwrap(), 4, Behavior::Normal);
    assert_eq!(transfer(&fixture, &stream, true), kInternalError);
    assert_eq!(drops.load(Ordering::Relaxed), 0);
    assert_eq!(save_bytes(&fixture), original);
    let retry = Stream::new(original, 4, Behavior::Normal);
    assert_eq!(transfer(&fixture, &retry, true), kResultFalse);
    assert_eq!(retry.position.get(), 0);
    drop(fixture);
    assert_eq!(drops.load(Ordering::Relaxed), 1);
}
