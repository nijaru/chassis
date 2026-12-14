//! Test-only heap instrumentation for realtime telemetry publication.

#[path = "../../test-support/heap.rs"]
mod heap;
use chassis_runtime::telemetry::F32Telemetry;
use heap::HeapProbe;

#[test]
fn repeated_realtime_publication_does_not_allocate_or_deallocate() {
    let telemetry = F32Telemetry::new(&[0.0; 8]);

    let heap = HeapProbe::start();

    for index in 0_u16..10_000 {
        let value = f32::from(index);
        telemetry
            .try_publish(&[value; 8])
            .expect("single realtime publisher should not contend");
    }

    heap.assert_empty();
}
