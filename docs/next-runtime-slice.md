# Current task — first stereo plug-in

[Milestone](roadmap.md) · [External trial](design/validation.md#external-effect-authoring-trial) · [Authoring guide](design/authoring-api.md)

Give a developer one documented path from direct stereo gain to a loadable main-only CLAP effect. Reuse the [verified processing pattern](design/authoring-api.md#sample-representation). Keep the direct build independent of CLAP and keep deployment metadata out of the DSP. Preserve the single-file direct quick start. Prefer a small worked example over new SDK APIs or scaffolding tools.

Follow the instructions outside the workspace at a pinned revision. Verify automation and save/reopen directly, check the exported port layout and both precisions, then package and run the workflow's pinned validator. Distinguish in-process evidence from package validation and real-host support. Record the commands, results and remaining manual steps.
