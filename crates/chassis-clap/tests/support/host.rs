//! Minimal host for actual-entry tests that need no host extensions.

use clack_host::prelude::*;

// Deliberately no HostNotePortsImpl: the pinned upstream host vtable is defective.
pub struct Host;
impl SharedHandler<'_> for Host {
    fn request_restart(&self) {}
    fn request_process(&self) {}
    fn request_callback(&self) {}
}
impl MainThreadHandler<'_> for Host {}
impl AudioProcessorHandler<'_> for Host {}
impl HostHandlers for Host {
    type Shared<'a> = Host;
    type MainThread<'a> = Host;
    type AudioProcessor<'a> = Host;
}
