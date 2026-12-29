# Current task — prime finite history for a preview

[Milestone](roadmap.md#active-milestone--prime-finite-history-for-a-preview) · [Delay](design/delay.md) · [FIR](design/fir.md)

A caller starting an N-tap FIR at a selection can feed the preceding N − 1 samples and discard the outputs. That performs quadratic work in the tap count even though only the input history is needed.

1. Replace delay-line history directly from chronological preceding inputs. Reuse this operation in the direct and complementary FIRs. Define the next input position, short and long histories, silence padding and zero delay. Bound work by the prepared history length and avoid allocation or discarded convolution.
2. Compare resumed samples, both bands and final drain against continuous renders at early and late selections, including after prior unrelated processing. Check tap order, reset, wraparound, one tap and heap behavior.
3. Run focused release and workspace checks. Document source coordinates versus output alignment and why this finite-input shortcut does not restore arbitrary recursive processors.
