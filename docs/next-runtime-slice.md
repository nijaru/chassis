# Current task — a second VST3 component

[Milestone](roadmap.md) · [Validator results](design/validation.md#steinberg-vst3-validator) · [Deployment decision](research/vst3-deployment.md)

The fixed trim/bypass module passes the pinned validator. Test whether another author can reuse its implementation. Start with the [stereo gain walkthrough](../examples/stereo-gain/README.md) unchanged as DSP. Keep the experiment isolated from SDK dependencies and use one adapter implementation for both effects.

Trace component-specific assumptions in factory identity, topology, parameter mapping, state and active publication before extracting an interface. The trim/bypass packed word is not a general control protocol. Preserve exact plain values, timed automation, bounded processing, concurrency and off-audio teardown. Do not add fake sidechain or bypass controls to gain.

Load a temporary gain bundle in the independent host. Compare both precisions and saved state to direct gain renders and run the pinned validator on both packages. Keep M4 compatibility checks passing. No installation, DAW or live device is required. Production binding and distribution review remain separate gates.
