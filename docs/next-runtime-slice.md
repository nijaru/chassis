# Current task — VST3 callback ownership and teardown

[Milestone](roadmap.md) · [Active load results](design/validation.md#vst3-active-replacement) · [Host contracts](research/vst3-deployment.md#remaining-host-contracts)

The offline module now handles concurrent save and active replacement without the state thread borrowing DSP. Processing and start/stop still use a mutex. Establish bounded exclusive callback access and off-audio reclamation for the fixed effect before advertising realtime mode.

Exercise the actual component boundary. Pause a host queue read and attempt reentrant or overlapping process, stop and deactivation. Verify rejection without aliasing, waiting, mutating output or disturbing the first block. Then stop, deactivate, reactivate, release and unload in order. Track where the processor is destroyed on normal and failed paths. Distinguish host obligations (live COM ownership through calls, final release off audio) from adapter guarantees.

Check callback allocation and destruction, panic containment, failed-activation recovery and work bounds separately from render equality. Keep active state and M4 compatibility checks passing. Keep VST3 ownership out of the runtime; no DAW or device is required.
