# Current task — CLAP terminal failure recovery

[Milestone](roadmap.md#active-milestone--clap-failure-recovery) · [Failure rules](design/runtime.md#failure-rules) · [Pinned adapter audit](research/clack-pinned-adapter-audit.md)

An invalid input block can be corrected. Once processor history may be damaged, only deactivation and fresh activation can restore processing. Decide how the [adapter](../crates/chassis-clap/src/lib.rs) should communicate that distinction, including when reset has no return status.

1. Trace pre-DSP rejection, returned processor errors, contained process panics and reset or tail panics in both precision wrappers. Check where the adapter can safely observe failure. Distinguish publication faults and ordinary latency or state restart requests.
2. Choose and document when to request reactivation and when to stay failed without a request. Account for ignored or deferred requests and a processor that fails again after each activation. Do not call the host during unwinding or treat a request as recovery.
3. Extend the [panic](../crates/chassis-clap/tests/host_panic_containment.rs) and [restart](../crates/chassis-clap/tests/host_restart.rs) checks with a counting host. Verify corrected input succeeds after rejection, terminal failure prevents further DSP entry, repeated calls do not flood requests and teardown reclaims the processor off audio before a fresh activation succeeds.
4. Verify deterministic error paths separately for heap activity and logging. Keep the audited Clack pin. Run affected runtime and adapter tests and workspace checks; follow the packaged conformance workflow for adapter changes. Record evidence separately from live-host support.

Keep host policy out of the runtime. Do not change DSP history semantics to make retry appear safe.
