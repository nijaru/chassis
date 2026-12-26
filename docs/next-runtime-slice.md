# Current task — independent VST3 format validation

[Milestone](roadmap.md) · [Processing mode checks](design/validation.md#vst3-processing-modes) · [Deployment decision](research/vst3-deployment.md)

Run a pinned Steinberg VST3 validator against the same temporary bundle loaded by the standalone host. Review the tool's source, license and build inputs first. Keep the validator outside the SDK dependency graph and do not bundle it with Chassis. Record the exact revisions, platform, invocation and unfiltered outcome.

Use the first reproducible failure to prioritize adapter work. Check the pinned interface contract and add a matching host regression before changing behavior. Preserve mode negotiation, queue timing, canonical state, callback bounds, failure containment and the M4 compatibility check. Reproduce any apparent shared defect with a direct runtime caller.

Do not install the plug-in, start a DAW or open an audio device. Validator results do not qualify timing, named hosts or a public export API.
