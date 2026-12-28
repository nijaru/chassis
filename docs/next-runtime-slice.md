# Current task — capture compressor history during export

[Milestone](roadmap.md#active-milestone--capture-during-export) · [Replay contract](design/composition.md#compressor-before-automated-echoes) · [Work counts](design/validation.md#compressor-before-automated-echoes)

The compressor example currently reconstructs one checkpoint in a separate pass through 65,517 input frames. Capture it while the same audio is already being processed for a full export.

1. Request one absolute input boundary. Save the compressor state immediately before that frame, including when it falls inside a processing block. Keep the existing gain, delay, drain and output schedules intact.
2. Publish the candidate with the successful export only. Cover cancellation and input, write or flush failure after capture. A failed attempt must not replace a previously valid checkpoint.
3. Compare audio, readings, reader counts and subsequent seek results with the existing independent prefix pass. Check exact block boundaries, zero calls and the input end. Account for detector work and storage; retain the heap probe.
4. Keep capture optional and caller-owned. Do not add a checkpoint cache, public runtime API or new dependency. Record whether the extra pass can be removed from the ordinary example path.
