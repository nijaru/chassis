# Current task — automate the stereo gain walkthrough check

[Milestone](roadmap.md#active-milestone--walkthrough-regression-coverage) · [Walkthrough](../examples/stereo-gain/README.md) · [Qualification](design/validation.md#walkthrough-output-boundary)

The committed walkthrough builds separately from the workspace plug-ins and the external conformance fixture. Standard validation missed a numerical failure that bounded fuzzing found. Turn the manual external check into a repeatable headless regression gate.

1. Build the committed walkthrough files in a disposable consumer outside the workspace, pinning both SDK dependencies to the same local Git revision. Run direct render and recall without an adapter dependency, then package the unchanged CLAP export. Reuse existing packaging and external consumer checks where practical.
2. In the pinned validator workflow, replay the four recorded seeds, run standard validation and bounded fuzzing against that package. Preserve existing workspace and external consumer checks. Keep platform-specific packaging explicit and avoid installing the plug-in.
3. Verify successful cleanup and error propagation, validate any workflow changes, and record exactly which local targets ran. Do not claim unobserved CI, DAW or device results.
