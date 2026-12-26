# Current task — VST3 precision and partition agreement

[Milestone](roadmap.md) · [First module results](design/validation.md#vst3-offline-module) · [Package acceptance](research/vst3-deployment.md)

Extend the isolated offline VST3 module and its independent C++ host to f32 as well as f64. Reuse the [shared trim reference](../examples/clap-conformance/dsp/qualification/trim.rs) and both block partitions. Exercise disjoint and exact in-place audio, rejected mismatched precision, normalized ramps across block boundaries and fresh-instance CHSS recall. Compare each precision with its direct reference, not with an assumed final cast from f64.

Keep the module offline and separate from the SDK. Do not duplicate the projection algorithm or add host-specific policy to the runtime. Check the M4 consumer and both compiler lint runs. After precision agreement, assess parameter-only flush, stepped bypass and production ownership before realtime or DAW work.
