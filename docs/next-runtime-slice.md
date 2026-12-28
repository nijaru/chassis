# Current task — restore held gain on finite-history seeks

[Milestone](roadmap.md#active-milestone--control-history-on-seek) · [Finite echo preroll](design/composition.md#finite-echo-preroll) · [Block delivery](design/composition.md#block-delivery)

A fixed echo forgets earlier audio, but an input gain change can remain in force indefinitely. Exercise that difference using the aligned example's existing pre-delay gain controls.

1. Provide independent ordered gain steps for the two placed sources on the common input clock. Restore the last accepted value strictly before the chosen replay origin. Apply steps at the origin and later at their normal source offsets. Preserve equal-time ordering and respect the configured per-block event budget.
2. Compare seeked audio, meters and work counts against replay from zero. Include a step before preroll, one exactly at the origin, one inside the history window and a tail-only selection. Show a counterexample where starting at the default gain gives the wrong echo despite sufficient audio history.
3. Preserve sequential readers, full-project export, failure checks and fixed processing storage. Use existing runtime controls and driver timing. Keep ramps, modulation, general processor snapshots and new SDK APIs outside this step.
4. Record the evidence and decide whether any repeated admission or projection logic warrants a shared helper.
