// harness.cpp — reference harness main (Issue #4).
//
// Builds fixed inputs (all LiteGlow-specific conditions + depths 8/16/32 +
// stride padding + non-zero origin + transparency + counter-examples), runs
// the VERBATIM old kernel (liteglow_kernel_extracted.inc) via ProcessWorlds,
// checks repeat determinism (float path jitter == 0), and dumps raw
// input/expected pairs + manifest.json into verify/golden/.
//
// Raw-dump policy: full rows (row_bytes * height) are hashed and compared;
// no PNG-based judgment for deep formats.

#include "sdk_types.h"
#include "liteglow_kernel_extracted.inc"
#include "sha256.h"

#include <vector>
#include <string>
#include <cstdio>
#include <filesystem>
#include <cmath>

namespace {

enum ContentId {
    CONTENT_MIXED = 0,
    CONTENT_DARK = 1,
    CONTENT_RAMP = 2,
    CONTENT_POINT = 3,
    CONTENT_SEMI = 4,
    CONTENT_HDR = 5,
    CONTENT_ASYM = 6,
    // Wide bright area (counter-example for the legacy cast wrap): with
    // strength=2000 the screen blend exceeds 1.0 and the legacy
    // (A_u_char)/(A_u_short) casts wrap (UB, stable on x86-64).
    CONTENT_WRAP = 7,
};

struct CaseSpec {
    const char *name;
    int width, height;
    int in_pad, out_pad;      // extra bytes per row (stride padding)
    int origin_x, origin_y;   // world origin (informational; kernel ignores it)
    int content;
    // LiteGlowSettings-equivalent (raw values, as the host would pass them)
    float strength, radius, threshold;
    int quality;
    float bloom_intensity, knee;
    int blend_mode;
    float tint_r, tint_g, tint_b;
    int par_num, par_den;
    int field;
};

// ---------------------------------------------------------------------------
// World helpers (harness-owned; rowbytes may include padding).
// ---------------------------------------------------------------------------
int PixelSizeFor(PF_PixelFormat f) { return ae_stub_pixel_size(f); }

struct WorldBuf {
    PF_EffectWorld w{};
    std::vector<uint8_t> storage;
};

void MakeWorld(WorldBuf &wb, int width, int height, int pad, PF_PixelFormat fmt,
               int origin_x, int origin_y) {
    const int px = PixelSizeFor(fmt);
    const size_t rb = (size_t)width * px + (size_t)pad;
    wb.storage.assign(rb * (size_t)height, 0);
    wb.w.width = width;
    wb.w.height = height;
    wb.w.rowbytes = (A_long)rb;
    wb.w.data = wb.storage.data();
    wb.w.origin = PF_Origin{origin_x, origin_y};
    wb.w.pix_fmt = fmt;
}

// ---------------------------------------------------------------------------
// Content generators. Values are authored in 0..255 "8-bit domain" (plus
// unbounded/hdr for CONTENT_HDR) and converted per depth:
//   depth 8: u8 0..255, depth 16: u16 0..32768, depth 32: f32 (1.0 == white).
// Colors are premultiplied (AE world contract).
// ---------------------------------------------------------------------------
struct Rgba { double a, r, g, b; };

Rgba ContentPixel(int content, int x, int y, int w, int h, int idx) {
    switch (content) {
    case CONTENT_DARK: {
        // Well below the 80/255 threshold; alpha sweep across the frame.
        double v = 10.0 + 50.0 * ((x + y) % 7) / 6.0;
        double a = 255.0 * y / (double)(h - 1);
        return Rgba{a, v * a / 255.0, v * a / 255.0, v * a / 255.0};
    }
    case CONTENT_RAMP: {
        // Horizontal luminance ramp 0..255 crossing the threshold.
        double l = 255.0 * x / (double)(w - 1);
        return Rgba{255.0, l, l, l};
    }
    case CONTENT_POINT: {
        bool center = (x == w / 2 && y == h / 2);
        return center ? Rgba{255.0, 255.0, 255.0, 255.0} : Rgba{255.0, 3.0, 4.0, 5.0};
    }
    case CONTENT_SEMI: {
        // Alpha bands with premultiplied, channel-asymmetric colors.
        static const double bands[5] = {0.0, 64.0, 128.0, 192.0, 255.0};
        double a = bands[(x * 5 / w) % 5];
        double r = 220.0, g = 160.0, b = 90.0;
        return Rgba{a, r * a / 255.0, g * a / 255.0, b * a / 255.0};
    }
    case CONTENT_HDR: {
        // HDR values above 1.0 plus dedicated NaN / +Inf pixels (32bpp only;
        // 8/16 clamp). idx 7 (odd x) reaches the output only through the
        // blend stage; idx 10 (even x) is sampled by the ds=2 bright pass and
        // its Inf->NaN artifact spreads through the blur. Dark rows for
        // contrast.
        double base = 0.2 + 1.4 * x / (double)(w - 1);
        if (idx == 7) return Rgba{1.0, NAN, NAN, NAN};
        if (idx == 10) return Rgba{1.0, INFINITY, INFINITY, 0.25};
        double r = base, g = base * 0.75, b = base * 0.5;
        if (y == h - 1) { r = 255.0 * 4.0; g = 255.0 * 4.0; b = 255.0 * 4.0; }
        if (y == 0) { r = 3.0; g = 5.0; b = 1.0; }
        return Rgba{255.0, r, g, b};
    }
    case CONTENT_WRAP: {
        // Almost the whole frame above the threshold so the blurred glow
        // saturates; a mid band (128) probes the screen==1.0 boundary, and
        // sparse pure-black pixels extend the d8 wrap coverage to dark
        // inputs (screen(0, ~1.8) * 255 wraps far below 255). The 16bpp cast
        // wrap is UNREACHABLE by construction in this pipeline (glow <= 1.0
        // after the MIN clamp, strength term <= 2.0, so screen <= 2.0 and
        // equality needs ir==0 with glow==1.0, which the blur of a dark
        // pixel cannot produce) — documented in tests/golden.rs and the
        // spec; the 8bpp wrap and the 32bpp hard clamp are what this case
        // pins.
        if (y == h / 2 && x % 7 < 3) return Rgba{255.0, 128.0, 128.0, 128.0};
        if (x % 11 == 5 && y != h / 2) return Rgba{255.0, 0.0, 0.0, 0.0};
        double v = 232.0 + 20.0 * x / (double)(w - 1);
        return Rgba{255.0, v, v * 0.98, v * 0.96};
    }
    case CONTENT_ASYM: {
        // Pure-channel patches at varying intensity — luma coefficients and
        // channel mapping must be exact or the diff shows here.
        int cell = (x * 4 / w) + 4 * (y * 2 / h);
        double level = 30.0 + 220.0 * (x % 5) / 4.0;
        switch (cell % 4) {
        case 0: return Rgba{255.0, level, 0.0, 0.0};
        case 1: return Rgba{255.0, 0.0, level, 0.0};
        case 2: return Rgba{255.0, 0.0, 0.0, level};
        default: return Rgba{255.0, level, level, level};
        }
    }
    case CONTENT_MIXED:
    default: {
        // Gradient background, bright blobs, bright frame edges, dim corner.
        double base = 40.0 + 60.0 * y / (double)(h - 1);
        double r = base, g = base * 0.8, b = base * 0.6;
        if (x == 0 || y == 0 || x == w - 1 || y == h - 1) { r = g = b = 255.0; }
        double cx = x - w * 0.3, cy = y - h * 0.3;
        if (cx * cx + cy * cy < 9.0) { r = 250.0; g = 240.0; b = 90.0; }
        cx = x - w * 0.7; cy = y - h * 0.6;
        if (cx * cx + cy * cy < 16.0) { r = 120.0; g = 200.0; b = 255.0; }
        if (x == w - 1 && y == h - 1) { r = 2.0; g = 1.0; b = 0.0; }
        double a = 255.0;
        if ((y % 3) == 0) a = 128.0; // transparency bands (premultiplied below)
        return Rgba{a, r * a / 255.0, g * a / 255.0, b * a / 255.0};
    }
    }
}

// Map an authored 0..255-domain channel value to the per-depth storage domain.
// NaN and +-Inf clamp to the channel maximum (8/16) or pass through (32).
double ToDomain8(double v) {
    if (std::isnan(v) || v > 255.0) return 255.0;
    if (v < 0.0) return 0.0;
    return v;
}

void FillWorld(WorldBuf &wb, int content, int depth) {
    const int w = (int)wb.w.width, h = (int)wb.w.height;
    for (int y = 0; y < h; ++y) {
        for (int x = 0; x < w; ++x) {
            const int idx = y * w + x;
            Rgba c = ContentPixel(content, x, y, w, h, idx);
            uint8_t *p = wb.storage.data() + (size_t)y * wb.w.rowbytes;
            if (depth == 8) {
                p[(size_t)x * 4 + 0] = (uint8_t)lrint(ToDomain8(c.a));
                p[(size_t)x * 4 + 1] = (uint8_t)lrint(ToDomain8(c.r));
                p[(size_t)x * 4 + 2] = (uint8_t)lrint(ToDomain8(c.g));
                p[(size_t)x * 4 + 3] = (uint8_t)lrint(ToDomain8(c.b));
            } else if (depth == 16) {
                uint16_t *q = (uint16_t *)(p + (size_t)x * 8);
                q[0] = (uint16_t)lrint(ToDomain8(c.a) / 255.0 * 32768.0);
                q[1] = (uint16_t)lrint(ToDomain8(c.r) / 255.0 * 32768.0);
                q[2] = (uint16_t)lrint(ToDomain8(c.g) / 255.0 * 32768.0);
                q[3] = (uint16_t)lrint(ToDomain8(c.b) / 255.0 * 32768.0);
            } else {
                float *q = (float *)(p + (size_t)x * 16);
                q[0] = (float)(c.a / 255.0);
                q[1] = (float)(c.r / 255.0);
                q[2] = (float)(c.g / 255.0);
                q[3] = (float)(c.b / 255.0);
            }
        }
        // Deterministic garbage in the row padding (catches kernels that read
        // past width; the old kernel must not, so expected output keeps its
        // zero-initialized padding).
        const int px = PixelSizeFor(wb.w.pix_fmt);
        for (size_t k = (size_t)w * px; k < (size_t)wb.w.rowbytes; ++k) {
            wb.storage[(size_t)y * wb.w.rowbytes + k] = (uint8_t)(0xA0 ^ (y * 7 + k));
        }
    }
}

// ---------------------------------------------------------------------------
// Case table (Issue #4 specific conditions: dark, around threshold, isolated
// bright point, semi transparency, HDR, large radius, non-square pixels, plus
// supervision-mandated depths/stride/origin/counter-examples).
// ---------------------------------------------------------------------------
const int kFieldFrame = 0, kFieldUpper = 1;

std::vector<CaseSpec> BuildCases() {
    std::vector<CaseSpec> v;
    auto base = [&](const char *name, int content) {
        CaseSpec c{};
        c.name = name; c.width = 48; c.height = 32;
        c.in_pad = 0; c.out_pad = 0;
        c.origin_x = 0; c.origin_y = 0;
        c.content = content;
        c.strength = 800; c.radius = 10; c.threshold = 80;
        c.quality = 1; // popup Low: the only CPU quality with a working glow (legacy quirk, documented)
        c.bloom_intensity = 150; c.knee = 10;
        c.blend_mode = 1; // screen
        c.tint_r = c.tint_g = c.tint_b = 1.0f;
        c.par_num = 1; c.par_den = 1;
        c.field = kFieldFrame;
        return c;
    };
    v.push_back(base("control_mixed", CONTENT_MIXED));
    v.push_back(base("dark", CONTENT_DARK));
    v.push_back(base("threshold_edge", CONTENT_RAMP));
    { auto c = base("knee_zero", CONTENT_RAMP); c.knee = 0; v.push_back(c); }
    v.push_back(base("isolated_point", CONTENT_POINT));
    v.push_back(base("semi_transparent", CONTENT_SEMI));
    v.push_back(base("hdr", CONTENT_HDR));
    v.push_back(base("channel_asym", CONTENT_ASYM));
    { auto c = base("large_radius", CONTENT_MIXED); c.radius = 50; v.push_back(c); }
    { auto c = base("nonsquare_par", CONTENT_MIXED); c.par_num = 10; c.par_den = 11; v.push_back(c); }
    { auto c = base("field_upper", CONTENT_MIXED); c.field = kFieldUpper; v.push_back(c); }
    { auto c = base("max_strength", CONTENT_MIXED); c.strength = 2000; v.push_back(c); }
    { auto c = base("blend_add", CONTENT_MIXED); c.blend_mode = 2; v.push_back(c); }
    { auto c = base("tint_red", CONTENT_MIXED); c.tint_r = 1.0f; c.tint_g = 0; c.tint_b = 0; v.push_back(c); }
    { auto c = base("radius_fractional", CONTENT_MIXED); c.radius = 10.7f; v.push_back(c); }
    { auto c = base("stride_padding", CONTENT_MIXED); c.in_pad = 8; c.out_pad = 16; v.push_back(c); }
    { auto c = base("origin_offset", CONTENT_MIXED); c.origin_x = 3; c.origin_y = -2; v.push_back(c); }
    { auto c = base("early_passthrough", CONTENT_MIXED); c.strength = 0; v.push_back(c); }
    { auto c = base("tiny_frame", CONTENT_MIXED); c.width = 5; c.height = 3; v.push_back(c); }
    { auto c = base("default_quality_medium", CONTENT_MIXED); c.quality = 2; v.push_back(c); }
    // M6 (review): wide bright area + max strength forces the legacy cast
    // wrap. bloom_intensity=400 as well so the wrap occurs at BOTH 8bpp
    // (screen*255 > 255) and 16bpp (screen*32768 > 65535); with the default
    // 150 the 16bpp cast stays under the u16 wrap threshold.
    // Pinned by tests/golden.rs wrap_cast_pins_legacy_cast_wrap.
    { auto c = base("wrap_cast", CONTENT_WRAP); c.strength = 2000; c.bloom_intensity = 400; v.push_back(c); }
    // m6 (review): popup value 0 passes ValidateSettings and selects the
    // otherwise unreachable kQualityToDownsample[0] = 4x downsample.
    { auto c = base("quality_zero_ds4", CONTENT_MIXED); c.quality = 0; v.push_back(c); }
    // NOTE: popup High (quality == 3) is intentionally NOT a golden case: the
    // legacy host-side ValidateSettings() rejects it outright
    // (quality >= QUALITY_NUM_CHOICES => PF_Err_UNRECOGNIZED_PARAM_TYPE 514),
    // so the old implementation renders NOTHING for High quality. This is a
    // pre-existing defect, preserved (not fixed) per Issue #4; recorded in
    // docs/render-core-contract.md and pinned by the host-side contract.
    return v;
}

PF_PixelFormat FormatForDepth(int depth) {
    switch (depth) {
    case 8: return PF_PixelFormat_ARGB32;
    case 16: return PF_PixelFormat_ARGB64;
    default: return PF_PixelFormat_ARGB128;
    }
}

int NonfinitePixels(const WorldBuf &wb, int depth) {
    if (depth != 32) return 0;
    const int w = (int)wb.w.width, h = (int)wb.w.height;
    int n = 0;
    for (int y = 0; y < h; ++y) {
        const float *row = (const float *)(wb.storage.data() + (size_t)y * wb.w.rowbytes);
        for (int x = 0; x < w; ++x) {
            const float *q = row + (size_t)x * 4;
            for (int k = 0; k < 4; ++k)
                if (!std::isfinite(q[k])) { ++n; break; }
        }
    }
    return n;
}

void WriteAllBytes(const std::string &path, const uint8_t *p, size_t n) {
    FILE *f = fopen(path.c_str(), "wb");
    if (!f) { fprintf(stderr, "cannot open %s\n", path.c_str()); exit(2); }
    fwrite(p, 1, n, f);
    fclose(f);
}

} // namespace

int main(int argc, char **argv) {
    if (argc < 2) {
        fprintf(stderr, "usage: ref_harness <golden_dir> [--baseline-sha SHA]\n");
        return 2;
    }
    const std::string dir = argv[1];
    std::string baseline = "a0a4d89";
    for (int i = 2; i + 1 < argc; ++i) {
        if (std::string(argv[i]) == "--baseline-sha") baseline = argv[i + 1];
    }

    SPBasicSuite basics{};
    const std::vector<CaseSpec> cases = BuildCases();
    const int depths[3] = {8, 16, 32};

    const std::string manifestPath = dir + "/manifest.json";
    FILE *mf = fopen(manifestPath.c_str(), "w");
    if (!mf) { fprintf(stderr, "cannot open %s\n", manifestPath.c_str()); return 2; }
    fprintf(mf,
            "{\n"
            "  \"generated_by\": \"ref/harness.cpp via make -C ref golden (g++ -O2)\",\n"
            "  \"baseline_sha\": \"%s\",\n"
            "  \"baseline_source\": \"LiteGlow.cpp@%s (verbatim extract, ref/liteglow_kernel_extracted.inc)\",\n"
            "  \"tolerance\": {\n"
            "    \"depth8\": \"exact\",\n"
            "    \"depth16\": \"exact\",\n"
            "    \"depth32\": {\"max_abs_err\": 1e-06, \"note\": \"pre-defined after verifying ref repeat jitter == 0\"},\n"
            "    \"nan_payload\": {\"note\": \"NaN payload (sign bit) is IEEE-unspecified and compiler-dependent; equivalence requires matching non-finite-ness, not matching payload bits\"}\n"
            "  },\n"
            "  \"cases\": [\n",
            baseline.c_str(), baseline.c_str());

    int repeat_mismatches = 0;
    size_t entry = 0;
    for (const CaseSpec &cs : cases) {
        for (int di = 0; di < 3; ++di) {
            const int depth = depths[di];
            const PF_PixelFormat fmt = FormatForDepth(depth);

            WorldBuf inW, outW, outW2;
            MakeWorld(inW, cs.width, cs.height, cs.in_pad, fmt, cs.origin_x, cs.origin_y);
            FillWorld(inW, cs.content, depth);
            MakeWorld(outW, cs.width, cs.height, cs.out_pad, fmt, 0, 0);
            MakeWorld(outW2, cs.width, cs.height, cs.out_pad, fmt, 0, 0);

            LiteGlowSettings settings{};
            settings.strength = cs.strength;
            settings.radius = cs.radius;
            settings.threshold = cs.threshold;
            settings.quality = cs.quality;
            settings.bloomIntensity = cs.bloom_intensity;
            settings.knee = cs.knee;
            settings.blendMode = cs.blend_mode;
            settings.tintR = cs.tint_r; settings.tintG = cs.tint_g; settings.tintB = cs.tint_b;
            settings.pixel_aspect_ratio = PF_RationalScale{cs.par_num, cs.par_den};
            settings.field = (PF_Field)cs.field;

            PF_InData inData{};
            inData.pica_basicP = &basics;
            inData.effect_ref = nullptr;
            inData.field = (PF_Field)cs.field;
            PF_OutData outData{};

            PF_Err e1 = ProcessWorlds(&inData, &outData, &settings, &inW.w, &outW.w);
            PF_Err e2 = ProcessWorlds(&inData, &outData, &settings, &inW.w, &outW2.w);
            if (e1 != PF_Err_NONE || e2 != PF_Err_NONE) {
                fprintf(stderr, "case %s d%d: ProcessWorlds err %d/%d\n",
                        cs.name, depth, (int)e1, (int)e2);
                return 3;
            }
            const size_t nbytes = (size_t)outW.w.rowbytes * outW.w.height;
            const bool same = memcmp(outW.storage.data(), outW2.storage.data(), nbytes) == 0;
            if (!same) ++repeat_mismatches;

            char name[128];
            snprintf(name, sizeof name, "%s.d%d", cs.name, depth);
            // Golden fixtures live one directory per case
            // (verify/golden/<case>/d<depth>.{input,expected}.bin) so the
            // directory stays under the file-count limit.
            const std::string caseDir = dir + "/" + cs.name;
            std::filesystem::create_directories(caseDir);
            const std::string fileStem = std::string("d") + std::to_string(depth);
            const std::string inPath = caseDir + "/" + fileStem + ".input.bin";
            const std::string expPath = caseDir + "/" + fileStem + ".expected.bin";
            const size_t inBytes = (size_t)inW.w.rowbytes * inW.w.height;
            WriteAllBytes(inPath, inW.storage.data(), inBytes);
            WriteAllBytes(expPath, outW.storage.data(), nbytes);

            char shaIn[65], shaExp[65];
            sha256_hex(inW.storage.data(), inBytes, shaIn);
            sha256_hex(outW.storage.data(), nbytes, shaExp);

            fprintf(mf,
                    "%s    {\n"
                    "      \"case\": \"%s\", \"depth\": %d, \"width\": %d, \"height\": %d,\n"
                    "      \"in_stride\": %d, \"out_stride\": %d, \"origin\": [%d, %d],\n"
                    "      \"input_file\": \"%s/%s.input.bin\", \"expected_file\": \"%s/%s.expected.bin\",\n"
                    "      \"sha256_input\": \"%s\", \"sha256_expected\": \"%s\",\n"
                    "      \"max_abs_err\": 0.0, \"diff_pixels\": 0, \"nonfinite\": %d, \"repeat_identical\": %s,\n"
                    "      \"params\": {\"strength\": %g, \"radius\": %g, \"threshold\": %g, \"quality\": %d, "
                    "\"bloom_intensity\": %g, \"knee\": %g, \"blend_mode\": %d, \"tint\": [%g, %g, %g], "
                    "\"par\": [%d, %d], \"field\": %d, \"content\": %d}\n"
                    "    }",
                    entry ? ",\n" : "", name, depth, cs.width, cs.height,
                    (int)inW.w.rowbytes, (int)outW.w.rowbytes, cs.origin_x, cs.origin_y,
                    cs.name, fileStem.c_str(), cs.name, fileStem.c_str(), shaIn, shaExp,
                    NonfinitePixels(outW, depth), same ? "true" : "false",
                    (double)cs.strength, (double)cs.radius, (double)cs.threshold, cs.quality,
                    (double)cs.bloom_intensity, (double)cs.knee, cs.blend_mode,
                    (double)cs.tint_r, (double)cs.tint_g, (double)cs.tint_b,
                    cs.par_num, cs.par_den, cs.field, cs.content);
            ++entry;
        }
    }
    fprintf(mf, "\n  ]\n}\n");
    fclose(mf);

    printf("golden: %zu case-depth entries written to %s\n", entry, dir.c_str());
    printf("determinism: %d repeat mismatches (must be 0)\n", repeat_mismatches);
    return repeat_mismatches == 0 ? 0 : 4;
}
