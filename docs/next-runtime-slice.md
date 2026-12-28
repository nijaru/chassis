# Current task — run the offline application outside the workspace

[Milestone](roadmap.md#active-milestone--an-independent-offline-application) · [Walkthrough](design/validation.md#offline-export-walkthrough) · [Isolated consumers](design/validation.md#isolated-core-consumers)

Verify that an application can combine standalone DSP with runtime rendering without workspace-only dependencies or test support.

1. Extend `.github/scripts/check-external-core.py` with a separate temporary Cargo application. Copy the committed `aligned_inputs.rs` and only its normal support modules, preserving their relative paths. Keep the two existing single-dependency consumers.
2. Pin both packages to the same selected commit. Check the resolved package names and sources without relying on metadata order. Require the locked release run to reproduce the checkpoint-backed selection.
3. Verify from a clean shallow checkout and exercise a failing consumer. Check temporary directory cleanup on both paths. Keep this headless; no adapters, publication or new package dependencies.
4. Document the minimal files and commands for an independent caller. Record what the check proves separately from workspace tests and deployment qualification.
