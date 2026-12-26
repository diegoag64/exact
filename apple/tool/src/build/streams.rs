//! Link the reader of `event_streams` (LLP 1016.000 D3).
use super::core_product::Selected;
use std::path::PathBuf;

pub const SOURCE: &str = "apple/streams/EventStreams.swift";

impl Selected {
    pub(super) fn link_streams(
        &self,
        prefix: &str,
        header: &mut String,
        registry: &mut String,
        sources: &mut Vec<PathBuf>,
    ) {
        if !self.config.event_streams.is_empty() {
            register(prefix, header, registry);
            sources.push(crate::root().join(SOURCE));
        }
    }
}

pub fn register(prefix: &str, header: &mut String, registry: &mut String) {
    *header += &format!(
        "bool {prefix}take_streams(void *, void *, void (*)(void *, uint32_t, uint64_t, uint32_t, uint32_t, const uint8_t *, size_t));\n\
         bool {prefix}stream_input(void *, uint64_t, uint32_t, uint16_t, const uint8_t *, size_t, double);\n"
    );
    *registry += &format!(
        "let takeEventStreams = {prefix}take_streams\nlet sendEventStream = {prefix}stream_input\n"
    );
}
