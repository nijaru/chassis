# Current task — locate folded harmonics

[Milestone](roadmap.md#active-milestone--locate-folded-harmonics) · [Harmonic distortion](design/measurement.md#harmonic-distortion) · [Two-tone products](design/measurement.md#two-tone-products)

The [THD checks](../crates/chassis-dsp/tests/harmonics.rs) intentionally reject harmonics at or above Nyquist. To investigate a candidate alias, a caller must calculate its observed bin and check whether another order would also land there.

1. Provide a checked way to locate a single drive tone’s harmonic in a real capture, including repeated folding, and identify collisions through a caller-selected highest order. Keep THD admission unchanged. Reuse the bin and folding conventions used for IM3.
2. Define order, carrier and length validity, DC, Nyquist, odd lengths, integer overflow and the limits of attribution. Avoid work proportional to arbitrarily large order numbers for a single query.
3. Compare with independent small enumerations and known nonlinear captures. Check extreme orders, ambiguous placements, heap use and focused release and workspace gates. Record evidence separately from any claim about general alias rejection.
