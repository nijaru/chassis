# Current task — main-only stereo effect

[Milestone](roadmap.md) · [External trial](design/validation.md#external-effect-authoring-trial) · [Authoring guide](design/authoring-api.md)

Use the existing public schema and CLAP mapping APIs to expose just one stereo input and one stereo output. Check that enumeration, activation, direct processing and exported processing agree. Reuse existing host fixtures where possible. Verify automation and save/reopen without sidechain buffers. Keep the existing sidechain-capable layout and its stable IDs intact.

Record how much configuration the author needs, including any repeated layout validation or mapping. Prefer a documented example if the existing path is straightforward. Propose a narrower convenience API only for demonstrated friction. Record checks and advance this task.
