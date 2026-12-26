# Current task — VST3 active state replacement

[Milestone](roadmap.md) · [Concurrent save results](design/validation.md#concurrent-vst3-save) · [Host contracts](research/vst3-deployment.md#remaining-host-contracts)

The offline module can save while processing. It still rejects active loads. The [single-word snapshot](../tools/vst3-probe/README.md) relies on one active writer and immutable unexposed state. Do not let an older block overwrite a newer accepted load.

Define the ordering of complete state replacement, save, flush and timed automation. Start with the fixed effect. Pause an audio block, load a different valid preset, then finish the older block. Verify immediate save, the next block's implicit trim anchor, bypass, unexposed mode, repeated loads and fresh recall. Rejected or partial reads must leave the prior generation usable. Cover stop and deactivation before the next block. Compare the CLAP publication rules before choosing a mechanism; keep format types out of the runtime.

Keep realtime mode disabled. Callback ownership, bounded work, panic recovery, teardown and off-audio final-owner destruction still need separate evidence. Preserve the offline host and unchanged M4 consumer checks.
