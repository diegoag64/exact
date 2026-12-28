#include <metal_stdlib>
using namespace metal;

struct IndirectArgs {
    uint indexCount;
    uint instanceCount;
    uint firstIndex;
    int baseVertex;
    uint firstInstance;
};

struct ClampParams {
    ulong srcOffset;
    uint dstIndex;
    uint maxIndices;
};

kernel void exact_clamp_indexed_indirect(
    device const uchar* src [[buffer(0)]],
    device IndirectArgs* dst [[buffer(1)]],
    constant ClampParams* batch [[buffer(2)]],
    uint lane [[thread_position_in_grid]]
) {
    ClampParams params = batch[lane];
    IndirectArgs a = *reinterpret_cast<device const IndirectArgs*>(src + params.srcOffset);
    ulong end = ulong(a.firstIndex) + ulong(a.indexCount);
    if (end > ulong(params.maxIndices)) {
        a.indexCount = 0u;
        a.instanceCount = 0u;
        a.firstIndex = 0u;
    }
    dst[params.dstIndex] = a;
}

// Tier 2 argument buffer. The parent encoder supplies the pipeline and
// all vertex/fragment bindings. Inactive commands are explicit no-ops.
struct CommandList { command_buffer commands [[id(0)]]; };
struct VertexArgs {
    uint vertexCount;
    uint instanceCount;
    uint firstVertex;
    uint firstInstance;
};

kernel void exact_encode_draws(
    device const uint* src [[buffer(0)]],
    device const uint* count [[buffer(1)]],
    device const uchar* indices [[buffer(2)]],
    constant CommandList& list [[buffer(3)]],
    constant uint4& limits [[buffer(4)]],
    uint i [[thread_position_in_grid]]
) {
    if (i >= limits.x) return;
    render_command cmd(list.commands, i);
    cmd.reset();
    if (i >= count[0]) return;
    auto type = primitive_type(limits.z);
    // An index width of zero selects 16-byte non-indexed records.
    if (limits.w == 0) {
        VertexArgs a = ((device const VertexArgs*)src)[i];
        if (a.vertexCount && a.instanceCount)
            cmd.draw_primitives(type, a.firstVertex, a.vertexCount,
                a.instanceCount, a.firstInstance);
        return;
    }
    IndirectArgs a = ((device const IndirectArgs*)src)[i];
    if (!a.indexCount || !a.instanceCount ||
        ulong(a.firstIndex) + a.indexCount > limits.y) return;
    if (limits.w == 2)
        cmd.draw_indexed_primitives(type, a.indexCount,
            (device const ushort*)indices + a.firstIndex,
            a.instanceCount, a.baseVertex, a.firstInstance);
    else
        cmd.draw_indexed_primitives(type, a.indexCount,
            (device const uint*)indices + a.firstIndex,
            a.instanceCount, a.baseVertex, a.firstInstance);
}

// Direct texture and sampler arguments require ordinary indirect draws.
// Mask inactive records on the GPU without reading the count on the host.
kernel void exact_mask_draws(
    device const uint* src [[buffer(0)]],
    device const uint* count [[buffer(1)]],
    device uint* dst [[buffer(3)]],
    constant uint4& limits [[buffer(4)]],
    uint i [[thread_position_in_grid]]
) {
    if (i >= limits.x) return;
    if (limits.w == 0) {
        ((device VertexArgs*)dst)[i] = i < count[0]
            ? ((device const VertexArgs*)src)[i] : VertexArgs{};
    } else {
        IndirectArgs a = i < count[0] ? ((device const IndirectArgs*)src)[i] : IndirectArgs{};
        if (ulong(a.firstIndex) + a.indexCount > limits.y) a = IndirectArgs{};
        ((device IndirectArgs*)dst)[i] = a;
    }
}
