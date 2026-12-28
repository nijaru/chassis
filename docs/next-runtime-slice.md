# Current task — change a semantic note port without rebuilding the payload

[Milestone](roadmap.md#active-milestone--preserve-note-payloads-when-changing-ports) · [Control, note and sidechain routes](design/composition.md#control-note-and-sidechain-routes) · [Events](design/events-transport.md)

The [prepared route](../crates/chassis-runtime/src/composition/routing.rs) and [instrument processor](../crates/chassis-runtime/tests/routing.rs) reconstruct addresses and match every note kind just to replace a port. [MIDI](../crates/chassis-runtime/src/midi.rs) already offers `with_port`.

1. Add the smallest corresponding operation to [NoteEvent](../crates/chassis-runtime/src/events.rs). Preserve offset, kind, note ID, channel, key and all payloads. Keep route selection and schema/direction validation separate from changing an address.
2. Replace the duplicated reconstruction. Check other callers, notably [realtime output](../crates/chassis-runtime/tests/realtime_alloc.rs). Distinguish forwarding an event from creating voice-lifetime feedback: `End` refers to an input, not an ordinary output port.
3. Check all variants against independently constructed expected events, wildcard fields, equal offsets, output validation and allocation behavior. Retain direct versus routed checks. Run focused release and workspace gates and record the result.
