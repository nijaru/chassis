//! Offline-only VST3 module for the isolated native host, not an SDK adapter.
//! Host obligations: live COM owners throughout calls, valid SDK pointer extents,
//! disjoint out slots, synchronous non-throwing callbacks, and no calls after exit.
#![allow(non_snake_case, clippy::wildcard_imports)]

mod component;
mod controller;
mod controls;
#[cfg(test)]
#[path = "../tests/support/heap.rs"]
mod heap;
mod lane;
mod projection;
#[cfg(test)]
#[path = "../tests/support/queue.rs"]
mod queue;
mod render;
mod state_stream;

use chassis_conformance_dsp::ConformanceEffect;
use chassis_runtime::{runtime::BoundComponent, state::StateLimits};
use render::aligned;
use state_stream::StateStream;
use std::{
    ffi::{c_char, c_void},
    panic::{AssertUnwindSafe, catch_unwind},
    ptr::null_mut,
    sync::Mutex,
};
use vst3::{
    Class, ComWrapper,
    Steinberg::{Vst::*, *},
    uid,
};

const MAX_FRAMES: u32 = 512;
// The disabled auxiliary bus still has a descriptor and channel slots.
const INPUT_BUSES: i32 = 2;
const EFFECT: TUID = uid(0x6691_14ea, 0x41af_415a, 0xac63_8cce, 0xd020_d822);
const CONTROLLER: TUID = uid(0x5333_7299, 0x8df1_4868, 0x97ef_fcc5, 0x7267_381a);

// No unknown product destructors: this module constructs only ConformanceEffect.
// A panic while holding an instance poisons it. Never retry damaged processing.
fn boundary<T>(failure: T, f: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|payload| {
        // An arbitrary panic payload may itself panic in Drop.
        std::mem::forget(payload);
        failure
    })
}

// Control-only domains. Processing and start/stop use the separate lane.
struct Exclusive<T: Send>(Mutex<T>);
impl<T: Send> Exclusive<T> {
    fn call(&self, f: impl FnOnce(&mut T) -> tresult) -> tresult {
        boundary(kInternalError, || match self.0.try_lock() {
            Ok(mut state) => f(&mut state),
            Err(_) => kResultFalse,
        })
    }
}

fn text<const N: usize>(value: &str) -> [c_char; N] {
    let mut out = [0; N];
    for (slot, byte) in out.iter_mut().zip(value.bytes()) {
        *slot = c_char::from_ne_bytes([byte]);
    }
    out
}

fn wide(value: &str) -> String128 {
    let mut out = [0; 128];
    for (slot, unit) in out.iter_mut().zip(value.encode_utf16()) {
        *slot = unit;
    }
    out
}

// SAFETY contract for all output methods: the SDK caller supplies an exclusive
// writable slot of the indicated type. Check null/alignment before writing.
unsafe fn output<T>(slot: *mut T, value: T) -> tresult {
    if !aligned(slot) {
        return kInvalidArgument;
    }
    unsafe { slot.write(value) };
    kResultOk
}

struct Factory;
impl Class for Factory {
    type Interfaces = (IPluginFactory,);
}
impl IPluginFactoryTrait for Factory {
    unsafe fn getFactoryInfo(&self, info: *mut PFactoryInfo) -> tresult {
        let value = PFactoryInfo {
            vendor: text("Chassis"),
            url: text("https://github.com/nijaru/chassis"),
            email: text(""),
            flags: 0,
        };
        unsafe { output(info, value) }
    }
    unsafe fn countClasses(&self) -> i32 {
        2
    }
    unsafe fn getClassInfo(&self, index: i32, info: *mut PClassInfo) -> tresult {
        let (cid, category, name) = match index {
            0 => (EFFECT, "Audio Module Class", "Chassis Offline Trim"),
            1 => (
                CONTROLLER,
                "Component Controller Class",
                "Chassis Trim Controller",
            ),
            _ => return kInvalidArgument,
        };
        unsafe {
            output(
                info,
                PClassInfo {
                    cid,
                    cardinality: i32::MAX,
                    category: text(category),
                    name: text(name),
                },
            )
        }
    }
    unsafe fn createInstance(
        &self,
        cid: FIDString,
        iid: FIDString,
        obj: *mut *mut c_void,
    ) -> tresult {
        if !aligned(obj) {
            return kInvalidArgument;
        }
        unsafe { obj.write(null_mut()) };
        if cid.is_null() || iid.is_null() {
            return kInvalidArgument;
        }
        // Both IDs are binary 16-byte SDK identifiers, not terminated strings.
        let id = unsafe { cid.cast::<TUID>().read() };
        boundary(kInternalError, || {
            let owner = match id {
                EFFECT => ComWrapper::new(component::Effect::new()).to_com_ptr::<FUnknown>(),
                CONTROLLER => {
                    ComWrapper::new(controller::Controller::new()).to_com_ptr::<FUnknown>()
                }
                _ => return kNoInterface,
            };
            let Some(owner) = owner else {
                return kInternalError;
            };
            let raw = owner.as_ptr();
            // Query adds one host reference on success. Drop our temporary owner
            // on both paths, including unsupported interface requests.
            unsafe { ((*(*raw).vtbl).queryInterface)(raw, iid.cast(), obj) }
        })
    }
}

// The module owns no global SDK state. The host must release every object and
// finish all calls before exiting and unloading this private module.
#[unsafe(no_mangle)]
extern "system" fn GetPluginFactory() -> *mut IPluginFactory {
    boundary(null_mut(), || {
        ComWrapper::new(Factory)
            .to_com_ptr::<IPluginFactory>()
            .map_or(null_mut(), vst3::ComPtr::into_raw)
    })
}
#[cfg(target_os = "macos")]
#[unsafe(no_mangle)]
extern "C" fn bundleEntry(_: *mut c_void) -> bool {
    true
}
#[cfg(target_os = "macos")]
#[unsafe(no_mangle)]
extern "C" fn bundleExit() -> bool {
    true
}
#[cfg(target_os = "linux")]
#[unsafe(no_mangle)]
extern "C" fn ModuleEntry(_: *mut c_void) -> bool {
    true
}
#[cfg(target_os = "linux")]
#[unsafe(no_mangle)]
extern "C" fn ModuleExit() -> bool {
    true
}
