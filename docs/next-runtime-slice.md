# Current task — test independent FIR accumulators

[Milestone](roadmap.md#active-milestone--test-independent-fir-accumulators) · [Cost baseline](design/validation.md#direct-fir-processing-cost) · [Filter contract](design/fir.md#order-and-history)

The 129-tap split measured about 115 ns per frame at 128-frame blocks on the baseline machine. Direct filtering and splitting share the same tap loop. Each output depends on its own previous partial sum, not the previous output.

1. Compare a bounded prototype computing adjacent outputs together with the current kernel. Keep the same compensated operation order per output, preserve original inputs during in-place writes and account for history advancement. Avoid new dependencies and public API changes.
2. Require bitwise agreement with sequential sample processing for both paths across wrapped and primed history, short and odd blocks, asymmetric direct filters, cancellation and drain. Check prepared heap behavior separately.
3. Interleave repeated baseline and candidate measurements across the existing FIR matrix. Keep a production change only for a repeatable benefit beyond variation without material regressions or extra caller storage. Record negative results too. Run the affected workspace checks and retain CI correctness checks without timing thresholds.
