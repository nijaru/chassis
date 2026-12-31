# Current task — process stereo as mid and side

[Milestone](roadmap.md#active-milestone--process-stereo-as-mid-and-side) · [Correlation](design/measurement.md#zero-lag-correlation) · [Sample peak](design/measurement.md#sample-peak)

A stereo caller checking mono compatibility needs the actual fold-down, including its peak. A caller filtering only the difference signal also needs a way back to left and right. Both can use the same standalone transform.

1. Encode aligned left/right as half-sum and half-difference, then decode by addition and subtraction. Support individual frames and in-place planar blocks without allocation. Reject mismatched lengths before edits. Specify normalization, numerical range and rounding; keep channel selection, gain policy and routing with the caller.
2. Check identical, opposite, single-channel and unequal-level inputs. Verify mono peak and RMS against independent references, energy scaling, round trips, side mute, arbitrary partitions and heap behavior. Cover extreme finite samples where naive addition overflows before division.
3. Run focused release and workspace checks. Document the difference between a normalized mono average and a power-preserving transform, and the headroom needed after editing mid and side independently.
