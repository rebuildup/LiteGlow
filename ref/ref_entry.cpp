// ref_entry.cpp — C ABI entry over the verbatim old kernel (Issue #4).
//
// Compiled by core/ref-ffi (cc crate, -O2) for criterion benches and any
// cross-check that needs the legacy implementation through the same ABI as
// the Rust core. NOT linked into the shipping plugin.
//
// Substitution note (same as harness.cpp): worlds are built as tight AE stub
// worlds around the caller's AcBuffers; the kernel itself is the verbatim
// extract. Suite calls go through ref/ae_stub/ae_stub.h.

#include "ae_stub/ae_stub.h"
#include "liteglow_kernel_extracted.inc"
#include "../LiteGlowRenderFFI.h"

namespace {

// Wrap an AcBuffer as a stub PF_EffectWorld (tight view over the caller's
// geometry; row_bytes and depth map 1:1). Alignment of AcBuffer.ptr follows
// the FFI contract, so the reinterpret_casts below are valid.
PF_EffectWorld WorldFrom(const AcBuffer &b) {
    PF_EffectWorld w{};
    w.width = (A_long)b.geom.width;
    w.height = (A_long)b.geom.height;
    w.rowbytes = (A_long)b.geom.row_bytes;
    w.data = b.ptr;
    w.origin = PF_Origin{0, 0};
    switch (b.depth) {
    case 8: w.pix_fmt = PF_PixelFormat_ARGB32; break;
    case 16: w.pix_fmt = PF_PixelFormat_ARGB64; break;
    default: w.pix_fmt = PF_PixelFormat_ARGB128; break;
    }
    return w;
}

} // namespace

extern "C" AcStatus ref_liteglow_render_frame(const AcParams *params,
                                              const AcBuffer *input,
                                              AcBuffer *output,
                                              AcStatus *err) {
    auto set_err = [&](AcStatus s) {
        if (err) *err = s;
        return s;
    };
    if (!params || !input || !output || !input->ptr || !output->ptr)
        return set_err(AcStatus_NullArgument);
    if (input->depth != output->depth)
        return set_err(AcStatus_UnsupportedDepth);
    if (params->trace)
        return set_err(AcStatus_Internal); // trace is Rust-core-only; not supported here

    // Overflow-checked buffer sizes (mirror of the Rust-side validation).
    const int px = input->depth == 8 ? 4 : (input->depth == 16 ? 8 : 16);
    const uint64_t min_row = (uint64_t)input->geom.width * (uint64_t)px;
    if ((uint64_t)input->geom.row_bytes < min_row ||
        (uint64_t)output->geom.row_bytes < (uint64_t)output->geom.width * (uint64_t)px)
        return set_err(AcStatus_BufferTooSmall);
    if ((uint64_t)input->geom.row_bytes * input->geom.height > UINT64_MAX / 2 ||
        (uint64_t)output->geom.row_bytes * output->geom.height > UINT64_MAX / 2)
        return set_err(AcStatus_Overflow);
    if (input->ptr == output->ptr)
        return set_err(AcStatus_Aliased);

    PF_EffectWorld inW = WorldFrom(*input);
    PF_EffectWorld outW = WorldFrom(*output);

    LiteGlowSettings settings{};
    settings.strength = params->strength;
    settings.radius = params->radius;
    settings.threshold = params->threshold;
    settings.quality = params->quality;
    settings.bloomIntensity = params->bloom_intensity;
    settings.knee = params->knee;
    settings.blendMode = params->blend_mode;
    settings.tintR = params->tint_r;
    settings.tintG = params->tint_g;
    settings.tintB = params->tint_b;
    settings.pixel_aspect_ratio = PF_RationalScale{params->par_num, params->par_den};
    settings.field = (PF_Field)params->field;

    SPBasicSuite basics{};
    PF_InData inData{};
    inData.pica_basicP = &basics;
    inData.effect_ref = nullptr;
    inData.field = (PF_Field)params->field;
    PF_OutData outData{};

    const PF_Err e = ProcessWorlds(&inData, &outData, &settings, &inW, &outW);
    return set_err(e == PF_Err_NONE ? AcStatus_Ok : AcStatus_Internal);
}
