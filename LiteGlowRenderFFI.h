// LiteGlowRenderFFI.h — C ABI contract between the AE host layer (C++) and the
// Rust render core (crates/render-core / crates/render-ffi, Issue #4).
//
// This header is shared by three consumers:
//   1. the AE host layer (LiteGlow.cpp) on Windows/macOS,
//   2. the reference harness FFI entry (ref/legacy_entry.cpp),
//   3. documentation (docs/render-core-contract.md).
// The Rust side (crates/render-core/src/abi.rs) must stay layout-identical;
// sizes are pinned by static_asserts below and by tests/contract.rs.
//
// Channels: logically 4 premultiplied channels (alpha, red, green, blue).
// Physically the AE-native PF_Pixel memory order is passed through
// unchanged: byte offsets 0..3 are alpha, red, green, blue (PF_Pixel8/16/
// PF_PixelFloat field order = ARGB bytes). No swizzling happens at the
// boundary; outputs are bit-compatible with the legacy kernel.
//
// Depth codes:
// Depth 8:  4 bytes/px  u8 per channel (0..255)          == PF_PixelFormat_ARGB32
// Depth 16: 8 bytes/px  u16 per channel (0..32768)       == PF_PixelFormat_ARGB64
// Depth 32: 16 bytes/px f32 per channel (1.0 == white)    == PF_PixelFormat_ARGB128

#ifndef LITEGLOW_RENDER_FFI_H
#define LITEGLOW_RENDER_FFI_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef enum AcStatus {
    AcStatus_Ok = 0,
    AcStatus_NullArgument = 1,
    AcStatus_InvalidGeometry = 2,
    AcStatus_BufferTooSmall = 3,
    AcStatus_UnsupportedDepth = 4,
    AcStatus_Misaligned = 5,
    AcStatus_Aliased = 6,
    AcStatus_Overflow = 7,
    AcStatus_Panic = 8,
    AcStatus_Internal = 9
} AcStatus;

typedef struct AcGeometry {
    uint32_t width;
    uint32_t height;
    size_t row_bytes; /* >= width * pixel_size(depth); padding preserved */
} AcGeometry;

typedef struct AcBuffer {
    uint8_t *ptr; /* raw world data; alignment per depth (1/2/4 bytes) */
    AcGeometry geom;
    uint8_t depth; /* 8 / 16 / 32 */
} AcBuffer;

/* Optional per-call trace of what the core actually did (path recording,
 * Issue #4 specific). Pass NULL to skip. Written only on AcStatus_Ok. */
typedef struct AcTrace {
    uint32_t version;          /* == 1 */
    int32_t early_out;          /* 1 when the copy-through path was taken */
    int32_t quality_raw;        /* params->quality as passed in */
    int32_t quality_clamped;    /* after the legacy 0..2 clamp */
    int32_t downsample;         /* ds: 2 for popup 1..2, 1 for popup 3 */
    int32_t ds_width;
    int32_t ds_height;
    int32_t ds_radius;          /* base radius after downsample + clamp 24 */
    int32_t radius_h;           /* after PAR/field adjustment + clamp 32 */
    int32_t radius_v;
    int32_t blur_passes;        /* CPU pipeline always performs 4 passes */
    uint64_t intermediate_bytes; /* 3 worlds * ds_width * ds_height * px */
    uint64_t copy_bytes;        /* bytes copied on the early-out path */
} AcTrace;

/* All parameter values are the raw ones the legacy kernel consumed
 * (LiteGlowSettings). Host-side unit conversions (tint 0..65535 -> 0..1)
 * stay in the C++ host layer. Internal normalizations the old kernel did
 * itself (strength / 2000, threshold / 255, knee / 100, bloom / 100)
 * are performed inside the core, exactly as in LiteGlow.cpp@baseline. */
typedef struct AcParams {
    float strength;         /* STRENGTH_MIN..MAX  (0..2000) */
    float radius;           /* RADIUS_MIN..MAX    (1..50) */
    float threshold;        /* THRESHOLD_MIN..MAX  (0..255) */
    int32_t quality;       /* popup value 1..3 (Low|Medium|High) */
    float bloom_intensity; /* 0..400 (=> x1.00..4.00) */
    float knee;             /* 0..100 (=> 0..1) */
    int32_t blend_mode;     /* 1=Screen 2=Add 3=Normal (legacy CPU path ignores it) */
    float tint_r;           /* 0..1 */
    float tint_g;
    float tint_b;
    int32_t par_num;        /* PF_RationalScale of the input world */
    int32_t par_den;
    int32_t field;          /* PF_Field raw: 0=FRAME 1=UPPER 2=LOWER */
    AcTrace *trace;         /* nullable out-param (see above) */
} AcParams;

/* Render one frame. Returns the status; when `err` is non-NULL it receives
 * the same value. Never unwinds across the boundary; panics are caught and
 * reported as AcStatus_Panic. No global mutable state; safe to call
 * concurrently on disjoint buffers. */
AcStatus liteglow_render_frame(const AcParams *params,
                               const AcBuffer *input,
                               AcBuffer *output,
                               AcStatus *err);

/* Reference-harness entry with the exact same ABI (old C++ kernel compiled
 * from the verbatim extract). Used by criterion benches and by cross-checks;
 * not linked into the shipping plugin. */
AcStatus ref_liteglow_render_frame(const AcParams *params,
                                  const AcBuffer *input,
                                  AcBuffer *output,
                                  AcStatus *err);

#ifdef __cplusplus
} /* extern "C" */
#endif

/* Layout pins — must match crates/render-core/src/abi.rs (tests/contract.rs). */
#if defined(__cplusplus) && !defined(LITEGLOW_RENDER_FFI_NO_STATIC_ASSERT)
static_assert(sizeof(AcGeometry) == 16, "AcGeometry layout drift");
static_assert(sizeof(AcBuffer) == 32, "AcBuffer layout drift");
static_assert(sizeof(AcTrace) == 64, "AcTrace layout drift");
static_assert(sizeof(AcParams) == 64, "AcParams layout drift");
static_assert(offsetof(AcBuffer, depth) == 24, "AcBuffer.depth offset drift");
static_assert(offsetof(AcParams, trace) == 56, "AcParams.trace offset drift");
#endif

#endif /* LITEGLOW_RENDER_FFI_H */
