# Current task — compressor deployment rates

[Milestone](roadmap.md) · [Walkthrough results](design/validation.md#first-stereo-plug-in-walkthrough) · [Detector contract](design/dynamics.md)

Reproduce the packaged compressor's rejection at 768 kHz. Check which rates the pinned validator requests and why the standalone kernel bounds its sample rate. Separate host requests, product policy and numerical limits. Do not clamp the supplied rate or change unrelated DSP limits to satisfy a validator.

Test accepted boundaries, fractional rates, rejected activation and subsequent valid activation. If a wider range is justified, verify attack/release timing and finite output at the new extremes and update the contract. Otherwise document the supported subset and retain the qualification exception. Repeat the external package and pinned validator check. Record direct, package and host evidence separately before advancing deployment work.
