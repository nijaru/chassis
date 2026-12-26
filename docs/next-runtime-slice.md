# Current task — named-host CLAP qualification

[Milestone](roadmap.md) · [Headless candidate](design/validation.md#headless-clap-candidate-at-4aed1a7) · [Host matrix](design/validation.md#host-matrix)

The compressor rate regression is resolved. The four workspace packages and an external consumer passed the macOS arm64 headless checks at `4aed1a7`. Historical REAPER results do not qualify this candidate.

With explicit permission for a DAW session, review the [smoke procedure](design/validation.md#reaper-786-smoke--2026-11-30) and run the current candidate in an isolated REAPER profile. Confirm the host version, candidate revision, saved state during playback and reopened audio. Record what ran and what remains untested. Do not infer support for other hosts or systems. If the session is unavailable, leave the host gate open.
