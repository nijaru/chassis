pub(crate) const TRIM_ID: u32 = 7002;
pub(crate) const BYPASS_ID: u32 = 7003;
pub(crate) const BINDINGS: crate::controls::Bindings = crate::controls::Bindings {
    level: ("trim", TRIM_ID),
    bypass: Some(("bypass", BYPASS_ID)),
    inert: &["mode"],
};
use std::cell::Cell;
use vst3::{
    Class,
    Steinberg::{
        Vst::{IParamValueQueue, IParamValueQueueTrait, ParamID},
        kInvalidArgument, kNotImplemented, kResultOk, tresult,
    },
};

pub(crate) struct Queue {
    pub(crate) id: ParamID,
    pub(crate) points: Vec<(i32, f64)>,
    pub(crate) count: Option<i32>,
    pub(crate) reject_read: bool,
    pub(crate) reads: Cell<usize>,
}

impl Queue {
    pub(crate) fn new(points: Vec<(i32, f64)>) -> Self {
        Self {
            id: TRIM_ID,
            points,
            count: None,
            reject_read: false,
            reads: Cell::new(0),
        }
    }
}

impl Class for Queue {
    type Interfaces = (IParamValueQueue,);
}

impl IParamValueQueueTrait for Queue {
    unsafe fn getParameterId(&self) -> ParamID {
        self.id
    }

    unsafe fn getPointCount(&self) -> i32 {
        self.count
            .unwrap_or_else(|| i32::try_from(self.points.len()).unwrap_or(i32::MAX))
    }

    unsafe fn getPoint(&self, index: i32, offset: *mut i32, value: *mut f64) -> tresult {
        self.reads.set(self.reads.get().saturating_add(1));
        let Some(&(sample, coordinate)) =
            usize::try_from(index).ok().and_then(|i| self.points.get(i))
        else {
            return kInvalidArgument;
        };
        if self.reject_read || offset.is_null() || value.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: The VST3 getPoint caller supplies two writable out slots.
        unsafe {
            offset.write(sample);
            value.write(coordinate);
        }
        kResultOk
    }

    unsafe fn addPoint(&self, _: i32, _: f64, _: *mut i32) -> tresult {
        kNotImplemented
    }
}
