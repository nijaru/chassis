//! Bounded, sequential CHSS I/O through a borrowed `IBStream`.

use vst3::{
    ComRef,
    Steinberg::{
        IBStream, IBStreamTrait, kInvalidArgument, kOutOfMemory, kResultFalse, kResultOk, tresult,
    },
};

const CHUNK: usize = 4096;

pub struct StateStream<'a>(ComRef<'a, IBStream>);

impl<'a> StateStream<'a> {
    /// # Safety
    /// A non-null, aligned pointer must lend a live, callable stream for the
    /// enclosing synchronous state callback. The host must honor the given
    /// extents and out slots, not retain them, and not unwind through the ABI.
    pub unsafe fn borrow(raw: &'a *mut IBStream) -> Result<Self, tresult> {
        if raw.is_null() || !raw.is_aligned() {
            return Err(kInvalidArgument);
        }
        // SAFETY: The state callback's caller lends the valid COM interface.
        Ok(Self(unsafe { ComRef::from_raw_unchecked(*raw) }))
    }

    pub fn read_state(&self, limit: usize) -> Result<Vec<u8>, tresult> {
        let mut bytes = Vec::new();
        // One extra byte distinguishes exact-limit EOF from excess data.
        let mut remaining = limit.checked_add(1).ok_or(kInvalidArgument)?;
        let mut scratch = [0_u8; CHUNK];
        loop {
            let requested = remaining.min(CHUNK);
            let mut count = -1;
            // SAFETY: Writable scratch/out slots for this synchronous read.
            let status = unsafe {
                self.0.read(
                    scratch.as_mut_ptr().cast(),
                    byte_count(requested)?,
                    &raw mut count,
                )
            };
            let count = transferred(status, count, requested)?;
            if count == 0 {
                return Ok(bytes);
            }
            if count == remaining {
                return Err(kInvalidArgument);
            }
            bytes.try_reserve(count).map_err(|_| kOutOfMemory)?;
            bytes.extend_from_slice(&scratch[..count]);
            remaining -= count;
        }
    }

    pub fn write_state(&self, bytes: &[u8]) -> Result<(), tresult> {
        let mut scratch = [0_u8; CHUNK];
        for chunk in bytes.chunks(CHUNK) {
            let mut pending = &mut scratch[..chunk.len()];
            pending.copy_from_slice(chunk);
            while !pending.is_empty() {
                let mut count = -1;
                // SAFETY: IBStream's source parameter is a mutable void pointer.
                // Lend private scratch and a writable count for the call only.
                let status = unsafe {
                    self.0.write(
                        pending.as_mut_ptr().cast(),
                        byte_count(pending.len())?,
                        &raw mut count,
                    )
                };
                let count = transferred(status, count, pending.len())?;
                if count == 0 {
                    return Err(kResultFalse);
                }
                pending = &mut pending[count..];
            }
        }
        Ok(())
    }
}

fn byte_count(size: usize) -> Result<i32, tresult> {
    i32::try_from(size).map_err(|_| kInvalidArgument)
}

fn transferred(status: tresult, count: i32, requested: usize) -> Result<usize, tresult> {
    // The SDK MemoryStream reports EOF as success with zero bytes. Do not
    // silently swallow another status, even after a seemingly complete CHSS.
    if status != kResultOk {
        return Err(status);
    }
    usize::try_from(count)
        .ok()
        .filter(|count| *count <= requested)
        .ok_or(kInvalidArgument)
}
