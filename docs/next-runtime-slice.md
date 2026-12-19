# Current task — standalone DSP consumer check

The [active milestone](roadmap.md#active-milestone--standalone-dsp-consumer-check) is an evaluation, not a request for another composition API. Can an offline caller verify a bounded PCM edit and measure its downstream effect using only the existing sample APIs?

Read [layer ownership](architecture.md#layers-and-packages), [repair](design/repair.md), [measurement](design/measurement.md) and the [alternate render evidence](design/composition.md#alternate-renders). Trace one actual consumer before writing code. Do not repeat the existing prefix-replay demonstration.

- Check whether partitioning a stereo stream near an edit changes the measured peak, RMS or estimated true peak for the same completed signal. Compare with the corresponding full-buffer reference, including the end of the stream. Use disposable synthetic inputs and existing tests first.
- Keep edit selection, channel policy, source identity, acceptance thresholds, reporting and file publication in the application. Do not add a comparison report, project model or backend integration to the SDK.
- If the existing contracts suffice, close the evaluation without another wrapper or public example. If they fail, isolate a minimal numerical or streaming counterexample independent of the application and fix it with a regression test. Record only SDK-relevant evidence and choose further work from demonstrated consumer needs.
