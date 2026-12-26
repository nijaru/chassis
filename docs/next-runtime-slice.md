# Current task — load the native VST3 effect

[Milestone](roadmap.md) · [Package acceptance](research/vst3-deployment.md) · [Shared core gates](design/sdk-baseline.md#core-stability-gates)

Build the first isolated macOS arm64 VST3 bundle around the existing trim/bypass component. Use a separately compiled C++ host with the pinned interface headers. Discover the component and controller through the exported factory, activate through the real vtables, render a stereo block against the direct reference and fully unload. Verify rejected creation and retry, instance independence, reference ownership and failure containment. Do not export the serialized test fixture or expose an unfinished adapter as SDK API.

Follow with timed automation and fresh-instance recall through that same package. Keep the unchanged M4 consumer check passing. Record any shared runtime defect as a host-independent regression before changing the core. No DAW, installation or distribution is needed.
