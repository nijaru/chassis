# Current task — VST3 processing and control ownership

[Milestone](roadmap.md) · [Offline results](design/validation.md#vst3-flush-and-bypass) · [Host contracts](research/vst3-deployment.md#remaining-host-contracts)

The isolated module now renders both precisions, handles timed trim and bypass, flushes without audio and reopens state. Its single `try_lock` still makes a control call capable of interrupting processing. Keep realtime mode disabled until the ownership and failure boundaries are qualified.

Separate exclusive active processing from UI-thread state access. Start with the fixed effect and a host save that overlaps processing: pause the stream writer, process another block without waiting, then verify the saved bytes describe one completed generation and reopen correctly. Review the existing CLAP publication design before introducing another bridge. Keep VST3 types and foreign ownership out of `chassis-runtime`.

Define active load ordering, stop/deactivation, panic containment and final-owner reclamation explicitly. Verify callback bounds, overlap, retry and teardown separately from ordinary render correctness. An overlapping save alone is not enough to enable realtime mode. Keep the external M4 consumer and offline checks passing.
