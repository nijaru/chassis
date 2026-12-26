# Current task — VST3 export admission

[Milestone](roadmap.md) · [Two exports](design/validation.md#two-vst3-exports) · [Deployment decision](research/vst3-deployment.md)

At `a28695b` the independent host and Steinberg validator passed both trim and unchanged stereo gain. The isolated adapter still trusts reviewed topology and state assumptions. Some binding errors surface as assertions during object construction, after the factory has advertised classes.

Make unsupported declarations fail before discovery. Check the actual schema and bindings against what the adapter can represent. Exercise wrong ports, invalid or duplicate IDs, missing or misclassified controls, unsupported ranges and extra state. Separate mechanically checkable facts from author obligations such as whether an unexposed value affects processing. Avoid validating one definition and then using a different one.

Keep the existing publication bounds and both products unchanged. Run negative Rust cases, both loaded host suites, the pinned validator and M4 checks. No SDK dependency changes, DAW or live device required.
