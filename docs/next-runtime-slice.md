# Current task — VST3 edits with and without audio

[Milestone](roadmap.md) · [Precision results](design/validation.md#dual-precision-vst3-package) · [Host contracts](research/vst3-deployment.md#remaining-host-contracts)

Extend the loaded offline effect to handle parameter-only flush and stepped bypass alongside continuous trim. Check the pinned SDK's legal call shapes and lifecycle first. Keep the controller's presentation separate from processor state. Apply a valid flush without advancing audio, touching absent buffers or fabricating a frame. Preserve normalized trim anchors and Boolean step timing across blocks, including while bypassed.

Use the standalone C++ host to verify both queue orders, same-offset edits, rejection without partial publication, subsequent audio in both precisions and fresh-instance CHSS recall. Compare with the direct processor. Reproduce any shared runtime gap without a host before modifying core behavior. Keep active restore and realtime ownership as distinct gates; do not enable realtime mode on the offline mutex-backed module.
