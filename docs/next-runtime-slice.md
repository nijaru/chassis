# Current task — identify the next consumer blocker

The [standalone gain envelope](design/gain.md) is complete. Release gain tests, heap checks, both workspace test configurations, formatting, Clippy, rustdoc, cargo-deny and cargo-machete passed. Consumer checks covered sparse and dense renders, clipped previews and overlapping fades. No remaining gain work is queued.

For the [next change](roadmap.md#active-milestone--consumer-driven-fixes), trace a concrete limitation to a caller and reproduce it with public APIs and synthetic inputs. Record the failing case and acceptance check here before implementation. Keep application policy and project state in the consumer. If there is no concrete blocker, ask which workload to prioritize rather than expanding the API speculatively.
