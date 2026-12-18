# Current execution plan

**M4 is qualified at `90dd4b6`; Chassis is in baseline maintenance.** The supported core is [direct embedding and CLAP export](design/sdk-baseline.md) on the declared targets. Keep scope limited and the crates pre-alpha.

1. **Fix concrete defects and usability gaps.** Reduce failures to focused regressions and recheck affected paths. Update [validation](design/validation.md) with the revision, scope and exclusions when a result supports a claim.
2. **Keep the baseline green.** Run the [local checks](design/validation.md#local-checks); use [CI](../.github/workflows/ci.yml) for the platform matrix and [CLAP conformance](../.github/workflows/clap-conformance.yml) for packaged changes. Refresh named-host evidence only when making that claim.
3. **Extend foundations only for concrete needs.** `chassis-dsp` now provides independent sample-peak and RMS measurements; keep it free of runtime dependencies. Start the next DSP or composition addition from one concrete consumer workload and use the [Phase 2 exit criteria](roadmap.md#phase-2--foundations-and-composition).

No publication, version or release is authorized.
