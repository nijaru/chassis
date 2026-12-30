# Current task — search correlation over a bounded integer lag

[Milestone](roadmap.md#active-milestone--search-correlation-over-a-bounded-integer-lag) · [Zero-lag correlation](design/measurement.md#zero-lag-correlation) · [Probe alignment](design/measurement.md#probe-alignment)

A caller comparing two rendered paths often knows the lag is small but not its exact value. Realigning by hand discards the evidence that the alignment is right. A full probe search answers a different question and gives up on silent windows.

1. For a caller-supplied inclusive lag range, compute zero-lag correlation over each lag's overlap using the existing meter semantics. Define positive lag precisely, require a minimum overlap, and reject non-finite samples without partial results. Use constant storage and linear work per lag; keep window choice with the caller.
2. Return the strongest lag with its correlation and the best magnitude at any other lag, mirroring the probe runner-up. Check identical, inverted, orthogonal, partially correlated, short-overlap and extreme-scale inputs. Verify that a zero correlation at the best lag is still reported, unlike the probe search.
3. Run focused release and workspace checks. Document why this differs from probe alignment and what a small runner-up gap does and does not imply about timing.
