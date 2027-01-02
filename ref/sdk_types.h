// sdk_types.h — minimal After Effects SDK type/suite stubs for the reference
// harness (ref/). Issue #4.
//
// Purpose: let the verbatim kernel extract (liteglow_kernel_extracted.inc,
// taken from LiteGlow.cpp@baseline via ref/extract_kernel.sh) compile and run
// outside of After Effects. Every AE symbol the extract touches is stubbed
// here. The full list of substitutions (what a real AE host would provide vs
// what this stub provides) is recorded in ref/README.md.

#ifndef AE_STUB_H
#define AE_STUB_H

#include <cstdint>
#include <cstring>
#include <cstdlib>
#include <cstdio>

// ---------------------------------------------------------------------------
// Base scalar types (AE SDK: AE_General.h). A_long is 32-bit here, matching
// the Windows build (`long` on MSVC x64); on macOS LP64 `long` is 64-bit, but
// all values that flow through A_long in this kernel are small frame
// coordinates, so the observable behavior is identical.
// ---------------------------------------------------------------------------
typedef int32_t A_long;
typedef int32_t A_int32;
typedef uint32_t A_u_long;
typedef uint8_t A_u_char;
typedef uint16_t A_u_short;
typedef float A_FpShort;
typedef double A_FpLong;
typedef unsigned char A_Boolean;

#define TRUE 1
#define FALSE 0

#ifndef MIN
#define MIN(a, b) ((a) < (b) ? (a) : (b))
#endif
#ifndef MAX
#define MAX(a, b) ((a) > (b) ? (a) : (b))
#endif

// ---------------------------------------------------------------------------
// PF_Err (AE_Effect.h values):
//   PF_Err_NONE = 0, PF_Err_OUT_OF_MEMORY = 4,
//   PF_Err_INTERNAL_STRUCT_DAMAGED = PF_FIRST_ERR = 512,
//   PF_Err_INVALID_INDEX = 513, PF_Err_UNRECOGNIZED_PARAM_TYPE = 514
// ---------------------------------------------------------------------------
enum {
    PF_Err_NONE = 0,
    PF_Err_OUT_OF_MEMORY = 4,
    PF_Err_INTERNAL_STRUCT_DAMAGED = 512,
    PF_Err_INVALID_INDEX = 513,
    PF_Err_UNRECOGNIZED_PARAM_TYPE = 514
};
typedef A_long PF_Err;

enum { PF_Field_FRAME = 0, PF_Field_UPPER = 1, PF_Field_LOWER = 2 };
typedef A_long PF_Field;

typedef struct PF_RationalScale {
    A_long num;
    A_long den;
} PF_RationalScale;

typedef struct PF_Point { A_long x; A_long y; } PF_Point;
typedef struct PF_Origin { A_long x; A_long y; } PF_Origin;
typedef struct PF_Rect { A_long left; A_long top; A_long right; A_long bottom; } PF_Rect;

#define PF_MAX_CHAN8 255
#define PF_MAX_CHAN16 32768

// ---------------------------------------------------------------------------
// Pixels (AE_Effect.h field order: alpha, red, green, blue — in-memory
// byte order A,R,G,B, i.e. little-endian u32 "BGRA").
// ---------------------------------------------------------------------------
typedef struct PF_Pixel8 {
    A_u_char alpha, red, green, blue;
} PF_Pixel8;
typedef struct PF_Pixel16 {
    A_u_short alpha, red, green, blue;
} PF_Pixel16;
typedef struct PF_PixelFloat {
    float alpha, red, green, blue;
} PF_PixelFloat;

enum {
    PF_PixelFormat_ARGB32 = 0x62726761, /* 'argb' */
    PF_PixelFormat_ARGB64 = 0x36316561, /* 'ae16' */
    PF_PixelFormat_ARGB128 = 0x32336561, /* 'ae32' */
    PF_PixelFormat_INVALID = 0x64666162 /* 'badf' */
};
typedef A_long PF_PixelFormat;

// STUB EXTRA: real PF_EffectWorld does not expose pix_fmt as a plain field;
// hosts track it and PF_GetPixelFormat retrieves it. The stub stores it here.
typedef struct PF_EffectWorld {
    A_long width;
    A_long height;
    A_long rowbytes;
    void *data;
    PF_Origin origin;
    PF_PixelFormat pix_fmt; /* stub extra */
} PF_EffectWorld;

typedef struct PF_LayerDef PF_LayerDef;
struct PF_LayerDef { PF_EffectWorld world; };

// ---------------------------------------------------------------------------
// Param macros from LiteGlow.h (verbatim values). ref/Makefile target
// `check-headers` asserts these match LiteGlow.h@baseline.
// ---------------------------------------------------------------------------
#define STRENGTH_MIN 0
#define STRENGTH_MAX 2000
#define RADIUS_MIN 1
#define RADIUS_MAX 50
#define THRESHOLD_MIN 0
#define THRESHOLD_MAX 255
#define QUALITY_LOW 1
#define QUALITY_MEDIUM 2
#define QUALITY_HIGH 3
#define QUALITY_NUM_CHOICES 3
#define BLEND_MODE_SCREEN 1
#define BLEND_MODE_ADD 2
#define BLEND_MODE_NORMAL 3
#define BLEND_MODE_NUM_CHOICES 3
#define BLOOM_INTENSITY_MIN 0
#define BLOOM_INTENSITY_MAX 400
#define KNEE_MIN 0
#define KNEE_MAX 100

// ---------------------------------------------------------------------------
// Suite machinery. Real AE: suites are acquired via SPBasicSuite::AcquireSuite
// and wrapped by AEGP_SuiteHandler / AEFX_SuiteScoper. Stub: static instances.
// SUBSTITUTION: AEFX_SuiteScoper<T> ignores (in_data, name, version, out_data)
// and always yields the static T::Stub().
// ---------------------------------------------------------------------------
typedef struct SPBasicSuite {
    void *unused;
    // SUBSTITUTION: real SPBasicSuite::ReleaseSuite releases an acquired suite.
    void ReleaseSuite(const char *name, int32_t version) { (void)name; (void)version; }
} SPBasicSuite;

typedef struct PF_InData {
    SPBasicSuite *pica_basicP;
    void *effect_ref;
    PF_Field field;
} PF_InData;

typedef struct PF_OutData {
    int unused;
} PF_OutData;

// iterate (AE Iteration Suites):
//   iterate(in_data, progress_base, progress_final, src, area, refcon, fn, dst)
// in/out pixel pointers come from src/dst; with area == NULL every
// overlapping pixel is visited, order unspecified (stub: row-major).
// progress_base/progress_final only drive the host progress bar (ignored).
#define AE_STUB_ITERATE(PixelT, FnT)                                          \
    static PF_Err ae_stub_iterate_##PixelT(PF_InData *in_data,                 \
                                          A_long progress_base,                \
                                          A_long progress_final,               \
                                          PF_EffectWorld *src,                 \
                                          const PF_Rect *area,                 \
                                          void *refcon,                        \
                                          FnT pix_fn,                          \
                                          PF_EffectWorld *dst) {               \
        (void)in_data; (void)progress_base; (void)progress_final; (void)area;  \
        if (!src || !dst || !pix_fn) return PF_Err_INTERNAL_STRUCT_DAMAGED;   \
        const A_long w = MIN(src->width, dst->width);                          \
        const A_long h = MIN(src->height, dst->height);                         \
        for (A_long y = 0; y < h; ++y) {                                      \
            PixelT *inRow = (PixelT *)((char *)src->data + y * src->rowbytes); \
            PixelT *outRow = (PixelT *)((char *)dst->data + y * dst->rowbytes); \
            for (A_long x = 0; x < w; ++x) {                                   \
                PF_Err e = pix_fn(refcon, x, y, &inRow[x], &outRow[x]);        \
                if (e) return e;                                              \
            }                                                                  \
        }                                                                      \
        return PF_Err_NONE;                                                    \
    }

typedef PF_Err (*AE_StUB_Iter8Fn)(void *refcon, A_long x, A_long y,
                                  PF_Pixel8 *inP, PF_Pixel8 *outP);
typedef PF_Err (*AE_Stub_Iter16Fn)(void *refcon, A_long x, A_long y,
                                   PF_Pixel16 *inP, PF_Pixel16 *outP);
typedef PF_Err (*AE_Stub_IterFFn)(void *refcon, A_long x, A_long y,
                                  PF_PixelFloat *inP, PF_PixelFloat *outP);

AE_STUB_ITERATE(PF_Pixel8, AE_StUB_Iter8Fn)
AE_STUB_ITERATE(PF_Pixel16, AE_Stub_Iter16Fn)
AE_STUB_ITERATE(PF_PixelFloat, AE_Stub_IterFFn)

typedef struct PF_Iterate8Suite2 {
    PF_Err (*iterate)(PF_InData *, A_long, A_long, PF_EffectWorld *,
                      const PF_Rect *, void *, AE_StUB_Iter8Fn, PF_EffectWorld *);
    static PF_Iterate8Suite2 &Stub() { static PF_Iterate8Suite2 s = {&ae_stub_iterate_PF_Pixel8}; return s; }
} PF_Iterate8Suite2;

typedef struct PF_Iterate16Suite2 {
    PF_Err (*iterate)(PF_InData *, A_long, A_long, PF_EffectWorld *,
                      const PF_Rect *, void *, AE_Stub_Iter16Fn, PF_EffectWorld *);
    static PF_Iterate16Suite2 &Stub() { static PF_Iterate16Suite2 s = {&ae_stub_iterate_PF_Pixel16}; return s; }
} PF_Iterate16Suite2;

typedef struct PF_IterateFloatSuite2 {
    PF_Err (*iterate)(PF_InData *, A_long, A_long, PF_EffectWorld *,
                      const PF_Rect *, void *, AE_Stub_IterFFn, PF_EffectWorld *);
    static PF_IterateFloatSuite2 &Stub() { static PF_IterateFloatSuite2 s = {&ae_stub_iterate_PF_PixelFloat}; return s; }
} PF_IterateFloatSuite2;

// SUBSTITUTION: real AEGP_SuiteHandler acquires suites via pica_basicP.
struct AEGP_SuiteHandler {
    AEGP_SuiteHandler(SPBasicSuite *) {}
    PF_Iterate8Suite2 *Iterate8Suite2() { return &PF_Iterate8Suite2::Stub(); }
    PF_Iterate16Suite2 *Iterate16Suite2() { return &PF_Iterate16Suite2::Stub(); }
    PF_IterateFloatSuite2 *IterateFloatSuite2() { return &PF_IterateFloatSuite2::Stub(); }
};

// SUBSTITUTION: real world suite functions allocate via the AE host and the
// `clear` flag (4th PF_NewWorld arg) asks the host to zero the buffer.
// Stub: calloc; rowbytes are tight (width * pixel_size) — real AE may pad.
#define kPFWorldSuite "PF World Suite"
#define kPFWorldSuiteVersion2 2

typedef struct PF_WorldSuite2 {
    PF_Err (*PF_NewWorld)(void *effect_ref, A_long width, A_long height,
                          A_Boolean clear, PF_PixelFormat format, PF_EffectWorld *world);
    PF_Err (*PF_DisposeWorld)(void *effect_ref, PF_EffectWorld *world);
    PF_Err (*PF_GetPixelFormat)(const PF_EffectWorld *world, PF_PixelFormat *format);
    static PF_WorldSuite2 &Stub();
} PF_WorldSuite2;

static int ae_stub_pixel_size(PF_PixelFormat f) {
    switch (f) {
    case PF_PixelFormat_ARGB32: return 4;
    case PF_PixelFormat_ARGB64: return 8;
    case PF_PixelFormat_ARGB128: return 16;
    default: return 0;
    }
}

static PF_Err ae_stub_new_world(void *, A_long w, A_long h, A_Boolean clear,
                                PF_PixelFormat format, PF_EffectWorld *world) {
    int px = ae_stub_pixel_size(format);
    if (!world || w <= 0 || h <= 0 || px == 0) return PF_Err_INTERNAL_STRUCT_DAMAGED;
    size_t rb = (size_t)w * (size_t)px;
    size_t total = rb * (size_t)h;
    // Tight rows, 16-byte base alignment (matches typical AE world layouts
    // closely enough; kernels only ever touch [0, width) pixels per row).
    void *p = clear ? calloc(1, total) : malloc(total);
    if (!p) return PF_Err_OUT_OF_MEMORY;
    world->width = w;
    world->height = h;
    world->rowbytes = (A_long)rb;
    world->data = p;
    world->origin = PF_Origin{0, 0};
    world->pix_fmt = format;
    return PF_Err_NONE;
}

static PF_Err ae_stub_dispose_world(void *, PF_EffectWorld *world) {
    if (world && world->data) { free(world->data); world->data = NULL; }
    return PF_Err_NONE;
}

static PF_Err ae_stub_get_pixel_format(const PF_EffectWorld *world, PF_PixelFormat *format) {
    if (!world || !format) return PF_Err_INTERNAL_STRUCT_DAMAGED;
    *format = world->pix_fmt;
    return PF_Err_NONE;
}

inline PF_WorldSuite2 &PF_WorldSuite2::Stub() {
    static PF_WorldSuite2 s = {&ae_stub_new_world, &ae_stub_dispose_world,
                               &ae_stub_get_pixel_format};
    return s;
}

// SUBSTITUTION: real AEFX_SuiteScoper acquires the suite and releases it in
// its destructor. Stub: yields the static suite, no-op acquire/release.
template <typename SuiteT>
struct AEFX_SuiteScoper {
    SuiteT *suite;
    AEFX_SuiteScoper(PF_InData *, const char *, int, PF_OutData *) : suite(&SuiteT::Stub()) {}
    ~AEFX_SuiteScoper() {}
    SuiteT *operator->() { return suite; }
};

// SUBSTITUTION: real ERR macro (AEFX_SuiteHelper.h) assigns err only when not
// already set. All call sites immediately check `if (err) goto cleanup;`,
// so assign-always has identical control flow here.
#define ERR(expr) do { err = (expr); } while (0)
#define ERR2(expr) do { err2 += (expr); } while (0)

// SUBSTITUTION: real PF_COPY invokes the host copy callback
// (PF_Cmd_COPY), which copies world contents. Stub: per-row memcpy of the
// overlapping row extent.
static PF_Err ae_stub_copy_world(const PF_EffectWorld *src, PF_EffectWorld *dst) {
    if (!src || !dst || !src->data || !dst->data) return PF_Err_INTERNAL_STRUCT_DAMAGED;
    const A_long h = MIN(src->height, dst->height);
    const size_t rb = (size_t)MIN(src->rowbytes, dst->rowbytes);
    for (A_long y = 0; y < h; ++y) {
        memcpy((char *)dst->data + (size_t)y * (size_t)dst->rowbytes,
               (char *)src->data + (size_t)y * (size_t)src->rowbytes, rb);
    }
    return PF_Err_NONE;
}
#define PF_COPY(src, dst, extra, rect0) ae_stub_copy_world((const PF_EffectWorld *)(src), (PF_EffectWorld *)(dst))

#endif /* AE_STUB_H */
