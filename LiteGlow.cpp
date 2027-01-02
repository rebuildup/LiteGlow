/*******************************************************************/
/*                                                                 */
/*                      ADOBE CONFIDENTIAL                         */
/*                   _ _ _ _ _ _ _ _ _ _ _ _ _                     */
/*                                                                 */
/* Copyright 2007-2023 Adobe Inc.                                  */
/* All Rights Reserved.                                            */
/*                                                                 */
/* NOTICE:  All information contained herein is, and remains the   */
/* property of Adobe Inc. and its suppliers, if                    */
/* any.  The intellectual and technical concepts contained         */
/* herein are proprietary to Adobe Inc. and its                    */
/* suppliers and may be covered by U.S. and Foreign Patents,       */
/* patents in process, and are protected by trade secret or        */
/* copyright law.  Dissemination of this information or            */
/* reproduction of this material is strictly forbidden unless      */
/* prior written permission is obtained from Adobe Inc.            */
/* Incorporated.                                                   */
/*                                                                 */
/*******************************************************************/

/*	LiteGlow.cpp

	High-performance glow effect plugin for Adobe After Effects.
	Supports CPU (8/16/32-bit) and GPU (DirectX 12) rendering paths.
	Uses multi-pass box blur for Gaussian approximation with quality-based
	downsampling for performance optimization.

	Revision History

	Version		Change													Engineer	Date
	=======		======													========	======
	1.0.0		Initial release												361do		2025-01-XX

*/

#include "LiteGlow.h"
#include "AEGP_SuiteHandler.h"
#include "AEFX_SuiteHelper.h"
#include "AE_EffectPixelFormat.h"
#include "AE_EffectGPUSuites.h"

#include <math.h>
#include <cstdlib>
#include <algorithm>
#include <atomic>

#include "LiteGlowRenderFFI.h"  // Rust render core C ABI (Issue #4)

// DirectX support for Windows
#if defined(_WIN32)
    #define HAS_HLSL 1
    #include "DirectXUtils.h"
#else
    #define HAS_HLSL 0
#endif

// =============================================================================
// Naming Convention
// =============================================================================
// - PascalCase for functions and types
// - camelCase for local variables
// - UPPER_SNAKE_CASE for constants and macros
// - Prefix notation: m for member, g for global, p for pointer (hungarian-adjacent)
// - Suffix notation: 8/16/F for bit-depth specific variants (e.g., BlurH8, BlurV16, BlurHF)

// =============================================================================
// Named Constants for Magic Numbers
// =============================================================================
constexpr float BRIGHT_PASS_KNEE_DEFAULT = 0.1f;         // Soft knee range for threshold transition
constexpr float BRIGHT_PASS_INTENSITY_DEFAULT = 1.5f;    // Intensity multiplier for bright pass
constexpr float SCREEN_BLEND_STRENGTH_MULTIPLIER = 2.0f; // Strength multiplier for screen blend (compensates for downsampling)

constexpr int THREAD_GROUP_SIZE_X = 16;
constexpr int THREAD_GROUP_SIZE_Y = 16;
constexpr int MAX_ADJUSTED_BLUR_RADIUS = 32;
constexpr A_long BYTES_PER_PIXEL_BGRA128 = 16;
constexpr float COLOR_PARAM_MAX = 65535.0f;

// =============================================================================
// LiteGlow - High-Performance Glow Effect
// Multi-Frame Rendering + 32-bit Float Support
// =============================================================================

static PF_Err
About(PF_InData* in_data, PF_OutData* out_data, PF_ParamDef* params[], PF_LayerDef* output)
{
    (void)params;  // Unused
    (void)output;  // Unused
    AEGP_SuiteHandler suites(in_data->pica_basicP);
    suites.ANSICallbacksSuite1()->sprintf(
        out_data->return_msg,
        "%s v%d.%d\r%s",
        STR(StrID_Name),
        MAJOR_VERSION,
        MINOR_VERSION,
        STR(StrID_Description));
    return PF_Err_NONE;
}

static PF_Err
GlobalSetup(PF_InData* in_data, PF_OutData* out_data, PF_ParamDef* params[], PF_LayerDef* output)
{
    out_data->my_version = LITEGLOW_VERSION_VALUE;

    out_data->out_flags =
        PF_OutFlag_PIX_INDEPENDENT |
        PF_OutFlag_DEEP_COLOR_AWARE;

    // SmartRender + Multi-Frame Rendering + 32-bit float + GPU
    out_data->out_flags2 =
        PF_OutFlag2_SUPPORTS_SMART_RENDER |
        PF_OutFlag2_SUPPORTS_THREADED_RENDERING |
        PF_OutFlag2_FLOAT_COLOR_AWARE |
        PF_OutFlag2_SUPPORTS_GPU_RENDER_F32;
    
#if HAS_HLSL
    out_data->out_flags2 |= PF_OutFlag2_SUPPORTS_DIRECTX_RENDERING;
#endif

    return PF_Err_NONE;
}

static PF_Err
ParamsSetup(PF_InData* in_data, PF_OutData* out_data, PF_ParamDef* params[], PF_LayerDef* output)
{
    PF_Err err = PF_Err_NONE;
    PF_ParamDef def;

    AEFX_CLR_STRUCT(def);
    PF_ADD_FLOAT_SLIDERX(STR(StrID_Strength_Param_Name),
        STRENGTH_MIN, STRENGTH_MAX,
        STRENGTH_MIN, STRENGTH_MAX,
        STRENGTH_DFLT,
        PF_Precision_INTEGER,
        0, 0,
        STRENGTH_DISK_ID);

    AEFX_CLR_STRUCT(def);
    PF_ADD_FLOAT_SLIDERX(STR(StrID_Radius_Param_Name),
        RADIUS_MIN, RADIUS_MAX,
        RADIUS_MIN, RADIUS_MAX,
        RADIUS_DFLT,
        PF_Precision_INTEGER,
        0, 0,
        RADIUS_DISK_ID);

    AEFX_CLR_STRUCT(def);
    PF_ADD_FLOAT_SLIDERX(STR(StrID_Threshold_Param_Name),
        THRESHOLD_MIN, THRESHOLD_MAX,
        THRESHOLD_MIN, THRESHOLD_MAX,
        THRESHOLD_DFLT,
        PF_Precision_INTEGER,
        0, 0,
        THRESHOLD_DISK_ID);

    AEFX_CLR_STRUCT(def);
    PF_ADD_POPUP(STR(StrID_Quality_Param_Name),
        QUALITY_NUM_CHOICES,
        QUALITY_DFLT,
        STR(StrID_Quality_Param_Choices),
        QUALITY_DISK_ID);

    // Bloom Intensity: Controls the intensity multiplier for bright pass (0.0 - 4.0)
    AEFX_CLR_STRUCT(def);
    PF_ADD_FLOAT_SLIDERX(STR(StrID_Bloom_Intensity_Param_Name),
        BLOOM_INTENSITY_MIN, BLOOM_INTENSITY_MAX,
        BLOOM_INTENSITY_MIN, BLOOM_INTENSITY_MAX,
        BLOOM_INTENSITY_DFLT,
        PF_Precision_INTEGER,
        0, 0,
        BLOOM_INTENSITY_DISK_ID);

    // Threshold Softness (Knee): Controls softness of threshold transition (0.0 - 1.0)
    AEFX_CLR_STRUCT(def);
    PF_ADD_FLOAT_SLIDERX(STR(StrID_Knee_Param_Name),
        KNEE_MIN, KNEE_MAX,
        KNEE_MIN, KNEE_MAX,
        KNEE_DFLT,
        PF_Precision_INTEGER,
        0, 0,
        KNEE_DISK_ID);

    // Blend Mode: Screen, Add, Normal
    AEFX_CLR_STRUCT(def);
    PF_ADD_POPUP(STR(StrID_Blend_Mode_Param_Name),
        BLEND_MODE_NUM_CHOICES,
        BLEND_MODE_DFLT,
        STR(StrID_Blend_Mode_Param_Choices),
        BLEND_MODE_DISK_ID);

    // Tint Color: Color for the glow
    AEFX_CLR_STRUCT(def);
    PF_ADD_COLOR(STR(StrID_Tint_Color_Param_Name),
        255, 255, 255,  // Default to white (no tint)
        TINT_COLOR_DISK_ID);

    out_data->num_params = LITEGLOW_NUM_PARAMS;
    return err;
}

// =============================================================================
// CPU Render — Rust render core bridge (Issue #4)
// =============================================================================
// The CPU pipeline (bright pass with soft knee -> 4-pass box blur -> screen
// blend with tint) now lives in the Rust render core (crates/render-core,
// called through the C ABI declared in LiteGlowRenderFFI.h). The old kernel
// code was removed from this file; the verbatim legacy implementation is
// preserved as the reference harness under ref/ (golden-pinned in
// verify/golden/), so there is exactly one production implementation.
//
// This thin host layer owns everything AE-specific: SDK calls, resource
// lifetimes, parameter checkout and unit conversion (tint color 0..65535 ->
// 0..1), pixel format discovery, and world geometry. The AE world buffers
// are passed through unchanged (zero copy, no swizzling; byte order is the
// AE PF_Pixel field order, see LiteGlowRenderFFI.h). Parameter values handed
// to the core are the raw ones the legacy kernel consumed.
//
// The core reports what it actually did via AcTrace (path recording);
// the AE command path is recorded in g_lastRenderPath for tests and for the
// ae-a8n procedure (see verify/ae-a8n/). The GPU (DirectX) path is
// unchanged and is NOT counted as a CPU run (see docs/glow_quality.md).

static std::atomic<int> g_lastRenderPath(0);
// 0 = not rendered yet, 1 = PF_Cmd_RENDER (classic), 2 = smart CPU, 3 = smart GPU.

// Test/verification hook: returns the last render path taken by this plugin
// instance. Not used by After Effects.
extern "C" DllExport int LiteGlow_GetLastRenderPath(void)
{
    return g_lastRenderPath.load(std::memory_order_relaxed);
}

// ---------------------------------------------------------------------------
// Settings and radius helpers below are VERBATIM from the legacy CPU
// implementation (LiteGlow.cpp@a0a4d89): the GPU path shares them and the
// parameter validation contract is unchanged.
// ---------------------------------------------------------------------------

// =============================================================================
// Helper Functions for Field Rendering and Pixel Aspect Ratio
// =============================================================================

// Calculate pixel aspect ratio as float from PF_RationalScale
inline float GetPixelAspectRatioFloat(const PF_RationalScale& par) {
    if (par.den == 0) return 1.0f;  // Safety: avoid division by zero
    return (float)par.num / (float)par.den;
}

// Adjust blur radius for field rendering and pixel aspect ratio
// For field rendering, vertical radius is halved since only half the lines are processed
// For non-square pixels, radius is adjusted to maintain circular appearance
inline void AdjustBlurRadiusForPARAndField(
    int base_radius,
    const PF_RationalScale& par,
    PF_Field field,
    int& out_radius_h,
    int& out_radius_v)
{
    float par_float = GetPixelAspectRatioFloat(par);

    // Base adjustment for pixel aspect ratio
    // Wider pixels (par < 1.0, e.g., NTSC 0.9) need larger H radius
    // Narrower pixels (par > 1.0, e.g., PAL 1.09) need smaller H radius
    // To maintain visual circularity, adjust proportionally
    if (par_float > 0.1f && par_float < 10.0f) {  // Sanity check
        // In AE's coordinate system:
        // - par = num/den represents horizontal_size / vertical_size
        // - For square pixels: par = 1/1 = 1.0
        // - For NTSC D1: par = 10/11 ≈ 0.909 (wider pixels, need more H samples)
        // - For PAL D1: par = 59/54 ≈ 1.09 (narrower pixels, need fewer H samples)

        // We adjust H radius inversely to PAR to maintain circular blur
        out_radius_h = (int)(base_radius / par_float + 0.5f);
        out_radius_v = base_radius;
    } else {
        out_radius_h = base_radius;
        out_radius_v = base_radius;
    }

    // For field rendering, reduce vertical radius since we're only processing
    // half the scanlines. This prevents over-blurring in vertical direction.
    if (field == PF_Field_UPPER || field == PF_Field_LOWER) {
        out_radius_v = MAX(1, out_radius_v / 2);
    }
}

// =============================================================================
// Main Render Function
// =============================================================================

typedef struct {
    float strength;
    float radius;
    float threshold;
    int quality;
    float bloomIntensity;  // User parameter (0-400) divided by 100 for actual multiplier
    float knee;            // User parameter (0-100) divided by 100 for actual knee value
    int blendMode;         // 1=Screen, 2=Add, 3=Normal
    float tintR;           // Tint color red (0-1)
    float tintG;           // Tint color green (0-1)
    float tintB;           // Tint color blue (0-1)
    PF_RationalScale pixel_aspect_ratio;  // Pixel aspect ratio for non-square pixel support
    PF_Field field;        // Field rendering info (FRAME/UPPER/LOWER)
} LiteGlowSettings;

// FIX 5: Added common ValidateSettings function
static PF_Err ValidateSettings(const LiteGlowSettings* settings) {
    if (!settings) return PF_Err_INTERNAL_STRUCT_DAMAGED;
    if (settings->radius < 0.0f || settings->radius > RADIUS_MAX) {
        return PF_Err_UNRECOGNIZED_PARAM_TYPE;
    }
    if (settings->strength < 0.0f || settings->strength > STRENGTH_MAX) {
        return PF_Err_UNRECOGNIZED_PARAM_TYPE;
    }
    if (settings->threshold < THRESHOLD_MIN || settings->threshold > THRESHOLD_MAX) {
        return PF_Err_UNRECOGNIZED_PARAM_TYPE;
    }
    if (settings->quality < 0 || settings->quality >= QUALITY_NUM_CHOICES) {
        return PF_Err_UNRECOGNIZED_PARAM_TYPE;
    }
    if (settings->bloomIntensity < BLOOM_INTENSITY_MIN || settings->bloomIntensity > BLOOM_INTENSITY_MAX) {
        return PF_Err_UNRECOGNIZED_PARAM_TYPE;
    }
    if (settings->knee < KNEE_MIN || settings->knee > KNEE_MAX) {
        return PF_Err_UNRECOGNIZED_PARAM_TYPE;
    }
    if (settings->blendMode < BLEND_MODE_SCREEN || settings->blendMode > BLEND_MODE_NORMAL) {
        return PF_Err_UNRECOGNIZED_PARAM_TYPE;
    }
    return PF_Err_NONE;
}

static PF_Err
ProcessWorlds(PF_InData* in_data, PF_OutData* out_data,
              const LiteGlowSettings* settings,
              PF_EffectWorld* inputW, PF_EffectWorld* outputW)
{
    PF_Err err = PF_Err_NONE;

    // Parameter validation stays host-side (legacy ValidateSettings,
    // unchanged: e.g. quality popup 3 is rejected exactly as before).
    ERR(ValidateSettings(settings));
    if (err) return err;

    if (!in_data || !in_data->pica_basicP || !inputW || !outputW) {
        return PF_Err_INTERNAL_STRUCT_DAMAGED;
    }

    AEFX_SuiteScoper<PF_WorldSuite2> worldSuite = AEFX_SuiteScoper<PF_WorldSuite2>(
        in_data, kPFWorldSuite, kPFWorldSuiteVersion2, out_data);

    PF_PixelFormat pixfmt = PF_PixelFormat_INVALID;
    ERR(worldSuite->PF_GetPixelFormat(inputW, &pixfmt));
    if (err) return err;

    uint8_t depth = 0;
    if (pixfmt == PF_PixelFormat_ARGB32) {
        depth = 8;
    } else if (pixfmt == PF_PixelFormat_ARGB64) {
        depth = 16;
    } else if (pixfmt == PF_PixelFormat_ARGB128) {
        depth = 32;
    } else {
        // Legacy behavior for unknown pixel formats: leave the output world
        // untouched and report success (preserved, see the contract doc).
        return PF_Err_NONE;
    }

    AcTrace trace = {};
    AcParams params = {};
    params.strength = settings->strength;
    params.radius = settings->radius;
    params.threshold = settings->threshold;
    params.quality = settings->quality;
    params.bloom_intensity = settings->bloomIntensity;
    params.knee = settings->knee;
    params.blend_mode = settings->blendMode;
    // Tint color was already converted to 0..1 by the caller.
    params.tint_r = settings->tintR;
    params.tint_g = settings->tintG;
    params.tint_b = settings->tintB;
    params.par_num = settings->pixel_aspect_ratio.num;
    params.par_den = settings->pixel_aspect_ratio.den;
    params.field = (int)settings->field;
    params.trace = &trace;

    AcBuffer inBuf = {};
    inBuf.ptr = (uint8_t*)inputW->data;
    inBuf.geom.width = (uint32_t)inputW->width;
    inBuf.geom.height = (uint32_t)inputW->height;
    inBuf.geom.row_bytes = (size_t)inputW->rowbytes;
    inBuf.depth = depth;

    AcBuffer outBuf = {};
    outBuf.ptr = (uint8_t*)outputW->data;
    outBuf.geom.width = (uint32_t)outputW->width;
    outBuf.geom.height = (uint32_t)outputW->height;
    outBuf.geom.row_bytes = (size_t)outputW->rowbytes;
    outBuf.depth = depth;

    AcStatus st = liteglow_render_frame(&params, &inBuf, &outBuf, NULL);
    if (st != AcStatus_Ok) {
        // Buffer metadata comes from AE worlds, so validation failures are
        // host-internal problems; panics are contained in the Rust boundary.
        return PF_Err_INTERNAL_STRUCT_DAMAGED;
    }
    return PF_Err_NONE;
}

// =============================================================================
// GPU Data Structures
// =============================================================================

#if HAS_HLSL
struct DirectXGPUData
{
    DXContextPtr mContext = nullptr;
    ShaderObjectPtr mBrightPassShader = nullptr;
    ShaderObjectPtr mBlurHShader = nullptr;
    ShaderObjectPtr mBlurVShader = nullptr;
    ShaderObjectPtr mBlendShader = nullptr;
};
#endif

// GPU Param structures must match shader constant buffer layout
typedef struct {
    int mSrcPitch;
    int mDstPitch;
    int m16f;
    unsigned int mWidth;
    unsigned int mHeight;
    float mThreshold;
    float mStrength;
    int mFactor;
} BrightPassParams;

typedef struct {
    int mSrcPitch;
    int mDstPitch;
    int m16f;
    unsigned int mWidth;
    unsigned int mHeight;
    int mRadiusH;  // Horizontal blur radius (may differ from vertical for PAR/field rendering)
    int mRadiusV;  // Vertical blur radius
    int mPadding;  // Padding for alignment
} BlurParams;

typedef struct {
    int mSrcPitch;
    int mGlowPitch;
    int mDstPitch;
    int m16f;
    unsigned int mWidth;
    unsigned int mHeight;
    float mStrength;
    int mFactor;
    float mTintR;
    float mTintG;
    float mTintB;
    int mBlendMode;
} BlendParams;

// Compile-time size validation for GPU param structs
static_assert(sizeof(BrightPassParams) == 32, "BrightPassParams size mismatch");
static_assert(sizeof(BlurParams) == 32, "BlurParams size mismatch");
static_assert(sizeof(BlendParams) == 48, "BlendParams size mismatch");

// =============================================================================
// GPU Device Setup/Setdown
// =============================================================================

static PF_Err
GPUDeviceSetup(PF_InData* in_dataP, PF_OutData* out_dataP, PF_GPUDeviceSetupExtra* extraP)
{
    PF_Err err = PF_Err_NONE;

    // This command is per-device/per-framework. Start with no GPU support,
    // then advertise support only for frameworks we actually implement.
    out_dataP->out_flags2 = 0;

    PF_GPUDeviceInfo device_info;
    AEFX_CLR_STRUCT(device_info);

    AEFX_SuiteScoper<PF_HandleSuite1> handle_suite = AEFX_SuiteScoper<PF_HandleSuite1>(
        in_dataP, kPFHandleSuite, kPFHandleSuiteVersion1, out_dataP);

    AEFX_SuiteScoper<PF_GPUDeviceSuite1> gpuDeviceSuite = AEFX_SuiteScoper<PF_GPUDeviceSuite1>(
        in_dataP, kPFGPUDeviceSuite, kPFGPUDeviceSuiteVersion1, out_dataP);

    gpuDeviceSuite->GetDeviceInfo(in_dataP->effect_ref, extraP->input->device_index, &device_info);

#if HAS_HLSL
    if (extraP->input->what_gpu == PF_GPU_Framework_DIRECTX)
    {
        PF_Handle gpu_dataH = handle_suite->host_new_handle(sizeof(DirectXGPUData));
        DirectXGPUData* dx_gpu_data = reinterpret_cast<DirectXGPUData*>(*gpu_dataH);
        memset(dx_gpu_data, 0, sizeof(DirectXGPUData));

        // Create objects
        dx_gpu_data->mContext = std::make_shared<DXContext>();
        dx_gpu_data->mBrightPassShader = std::make_shared<ShaderObject>();
        dx_gpu_data->mBlurHShader = std::make_shared<ShaderObject>();
        dx_gpu_data->mBlurVShader = std::make_shared<ShaderObject>();
        dx_gpu_data->mBlendShader = std::make_shared<ShaderObject>();

        // Initialize DXContext
        if (!dx_gpu_data->mContext->Initialize(
            (ID3D12Device*)device_info.devicePV,
            (ID3D12CommandQueue*)device_info.command_queuePV)) {
            dx_gpu_data->mContext.reset();
            handle_suite->host_dispose_handle(gpu_dataH);
            return PF_Err_INTERNAL_STRUCT_DAMAGED;
        }

        std::wstring csoPath, sigPath;

        // Load BrightPass shader with individual error handling
        if (!GetShaderPath(L"BrightPass", csoPath, sigPath) ||
            !dx_gpu_data->mContext->LoadShader(csoPath.c_str(), sigPath.c_str(), dx_gpu_data->mBrightPassShader)) {
            dx_gpu_data->mContext.reset();
            handle_suite->host_dispose_handle(gpu_dataH);
            return PF_Err_INTERNAL_STRUCT_DAMAGED;
        }

        // Load BlurH shader
        if (!GetShaderPath(L"BlurH", csoPath, sigPath) ||
            !dx_gpu_data->mContext->LoadShader(csoPath.c_str(), sigPath.c_str(), dx_gpu_data->mBlurHShader)) {
            dx_gpu_data->mContext.reset();
            dx_gpu_data->mBrightPassShader.reset();
            handle_suite->host_dispose_handle(gpu_dataH);
            return PF_Err_INTERNAL_STRUCT_DAMAGED;
        }

        // Load BlurV shader
        if (!GetShaderPath(L"BlurV", csoPath, sigPath) ||
            !dx_gpu_data->mContext->LoadShader(csoPath.c_str(), sigPath.c_str(), dx_gpu_data->mBlurVShader)) {
            dx_gpu_data->mContext.reset();
            dx_gpu_data->mBrightPassShader.reset();
            dx_gpu_data->mBlurHShader.reset();
            handle_suite->host_dispose_handle(gpu_dataH);
            return PF_Err_INTERNAL_STRUCT_DAMAGED;
        }

        // Load Blend shader
        if (!GetShaderPath(L"Blend", csoPath, sigPath) ||
            !dx_gpu_data->mContext->LoadShader(csoPath.c_str(), sigPath.c_str(), dx_gpu_data->mBlendShader)) {
            dx_gpu_data->mContext.reset();
            dx_gpu_data->mBrightPassShader.reset();
            dx_gpu_data->mBlurHShader.reset();
            dx_gpu_data->mBlurVShader.reset();
            handle_suite->host_dispose_handle(gpu_dataH);
            return PF_Err_INTERNAL_STRUCT_DAMAGED;
        }

        extraP->output->gpu_data = gpu_dataH;
        out_dataP->out_flags2 =
            PF_OutFlag2_SUPPORTS_GPU_RENDER_F32 |
            PF_OutFlag2_SUPPORTS_DIRECTX_RENDERING;
    }
#endif

    return err;
}

static PF_Err
GPUDeviceSetdown(PF_InData* in_dataP, PF_OutData* out_dataP, PF_GPUDeviceSetdownExtra* extraP)
{
    PF_Err err = PF_Err_NONE;

#if HAS_HLSL
    if (extraP->input->what_gpu == PF_GPU_Framework_DIRECTX)
    {
        PF_Handle gpu_dataH = (PF_Handle)extraP->input->gpu_data;
        if (gpu_dataH) {
            DirectXGPUData* dx_gpu_data = reinterpret_cast<DirectXGPUData*>(*gpu_dataH);
            if (!dx_gpu_data) {
                return PF_Err_NONE;  // Nothing to clean up
            }

            dx_gpu_data->mContext.reset();
            dx_gpu_data->mBrightPassShader.reset();
            dx_gpu_data->mBlurHShader.reset();
            dx_gpu_data->mBlurVShader.reset();
            dx_gpu_data->mBlendShader.reset();

            AEFX_SuiteScoper<PF_HandleSuite1> handle_suite = AEFX_SuiteScoper<PF_HandleSuite1>(
                in_dataP, kPFHandleSuite, kPFHandleSuiteVersion1, out_dataP);
            handle_suite->host_dispose_handle(gpu_dataH);
        }
    }
#endif

    return err;
}

// =============================================================================
// GPU Render
// =============================================================================

static size_t DivideRoundUp(const size_t inValue, const size_t inMultiple)
{
    return inValue ? (inValue + inMultiple - 1) / inMultiple : 0;
}

static PF_Err
SmartRenderGPU(PF_InData* in_dataP, PF_OutData* out_dataP,
               PF_PixelFormat pixel_format,
               PF_EffectWorld* input_worldP, PF_EffectWorld* output_worldP,
               PF_SmartRenderExtra* extraP, const LiteGlowSettings* settings)
{
    PF_Err err = PF_Err_NONE;

#if HAS_HLSL
    if (extraP->input->what_gpu != PF_GPU_Framework_DIRECTX) {
        return PF_Err_UNRECOGNIZED_PARAM_TYPE;
    }

    if (pixel_format != PF_PixelFormat_GPU_BGRA128) {
        return PF_Err_UNRECOGNIZED_PARAM_TYPE;
    }

    AEFX_SuiteScoper<PF_GPUDeviceSuite1> gpu_suite = AEFX_SuiteScoper<PF_GPUDeviceSuite1>(
        in_dataP, kPFGPUDeviceSuite, kPFGPUDeviceSuiteVersion1, out_dataP);

    PF_GPUDeviceInfo device_info;
    ERR(gpu_suite->GetDeviceInfo(in_dataP->effect_ref, extraP->input->device_index, &device_info));

    PF_Handle gpu_dataH = (PF_Handle)extraP->input->gpu_data;
    if (!gpu_dataH) {
        return PF_Err_INTERNAL_STRUCT_DAMAGED;
    }
    DirectXGPUData* dx_gpu_data = reinterpret_cast<DirectXGPUData*>(*gpu_dataH);

    // FIX 5: Use common ValidateSettings function
    ERR(ValidateSettings(settings));
    if (err) return err;

    A_long bytes_per_pixel = BYTES_PER_PIXEL_BGRA128;

    // Calculate downsample factor
    // FIX 2: Clamp quality to valid range before array access
    int quality = settings->quality;
    if (quality < 0) quality = 0;
    if (quality >= QUALITY_NUM_CHOICES) quality = QUALITY_NUM_CHOICES - 1;
    // Quality to downsample factor mapping (lower quality = higher downsample for performance)
    static const int kQualityToDownsample[] = { 4, 2, 1 };  // Index 0=LOW, 1=MEDIUM, 2=HIGH
    int ds = kQualityToDownsample[quality];
    unsigned int dsW = MAX(1, (unsigned int)(output_worldP->width / ds));
    unsigned int dsH = MAX(1, (unsigned int)(output_worldP->height / ds));
    // Calculate ds_radius with quality bonus, clamp after to prevent overflow beyond 24
    // Blur iterations: 2 (H+V twice) for high quality, 1 for medium/low.
    const int blur_iterations = (quality == QUALITY_HIGH) ? 2 : 1;
    int ds_radius = MAX(1, (int)(settings->radius / ds));
    if (blur_iterations == 2) {
        ds_radius += 2;
    } else {
        // Compensate for fewer passes (single box blur vs. repeated box blurs).
        ds_radius = (int)(ds_radius * 1.4f + 0.5f);
    }
    ds_radius = MIN(ds_radius, 24);

    // Calculate separate horizontal and vertical blur radii based on PAR and field rendering
    int ds_radius_h, ds_radius_v;
    AdjustBlurRadiusForPARAndField(ds_radius, settings->pixel_aspect_ratio, settings->field, ds_radius_h, ds_radius_v);
    // Clamp adjusted radii to reasonable limits
    ds_radius_h = MIN(ds_radius_h, MAX_ADJUSTED_BLUR_RADIUS);
    ds_radius_v = MIN(ds_radius_v, 32);

    float strength_norm = settings->strength / 2000.0f;
    float threshold_norm = settings->threshold / 255.0f;

    // Allocate intermediate GPU buffers
    PF_EffectWorld* brightWorld = nullptr;
    PF_EffectWorld* blur1World = nullptr;
    PF_EffectWorld* blur2World = nullptr;

    // Create GPU worlds with individual null checks after each allocation
    ERR(gpu_suite->CreateGPUWorld(in_dataP->effect_ref, extraP->input->device_index,
        dsW, dsH, input_worldP->pix_aspect_ratio, in_dataP->field,
        pixel_format, false, &brightWorld));
    if (err || !brightWorld) {
        err = err ? err : PF_Err_INTERNAL_STRUCT_DAMAGED;
        goto cleanup;
    }

    ERR(gpu_suite->CreateGPUWorld(in_dataP->effect_ref, extraP->input->device_index,
        dsW, dsH, input_worldP->pix_aspect_ratio, in_dataP->field,
        pixel_format, false, &blur1World));
    if (err || !blur1World) {
        err = err ? err : PF_Err_INTERNAL_STRUCT_DAMAGED;
        goto cleanup;
    }

    ERR(gpu_suite->CreateGPUWorld(in_dataP->effect_ref, extraP->input->device_index,
        dsW, dsH, input_worldP->pix_aspect_ratio, in_dataP->field,
        pixel_format, false, &blur2World));
    if (err || !blur2World) {
        err = err ? err : PF_Err_INTERNAL_STRUCT_DAMAGED;
        goto cleanup;
    }

    {
        void* src_mem = nullptr;
        void* dst_mem = nullptr;
        void* bright_mem = nullptr;
        void* blur1_mem = nullptr;
        void* blur2_mem = nullptr;

        ERR(gpu_suite->GetGPUWorldData(in_dataP->effect_ref, input_worldP, &src_mem));
        if (err || !src_mem) { err = err ? err : PF_Err_INTERNAL_STRUCT_DAMAGED; goto cleanup; }

        ERR(gpu_suite->GetGPUWorldData(in_dataP->effect_ref, output_worldP, &dst_mem));
        if (err || !dst_mem) { err = err ? err : PF_Err_INTERNAL_STRUCT_DAMAGED; goto cleanup; }

        ERR(gpu_suite->GetGPUWorldData(in_dataP->effect_ref, brightWorld, &bright_mem));
        if (err || !bright_mem) { err = err ? err : PF_Err_INTERNAL_STRUCT_DAMAGED; goto cleanup; }

        ERR(gpu_suite->GetGPUWorldData(in_dataP->effect_ref, blur1World, &blur1_mem));
        if (err || !blur1_mem) { err = err ? err : PF_Err_INTERNAL_STRUCT_DAMAGED; goto cleanup; }

        ERR(gpu_suite->GetGPUWorldData(in_dataP->effect_ref, blur2World, &blur2_mem));
        if (err || !blur2_mem) { err = err ? err : PF_Err_INTERNAL_STRUCT_DAMAGED; goto cleanup; }

        // 1) Bright Pass
        {
            float knee_norm = settings->knee / 100.0f;
            float intensity_norm = settings->bloomIntensity / 100.0f;
            BrightPassParams params;
            params.mSrcPitch = input_worldP->rowbytes / bytes_per_pixel;
            params.mDstPitch = brightWorld->rowbytes / bytes_per_pixel;
            params.m16f = 0;
            params.mWidth = dsW;
            params.mHeight = dsH;
            params.mThreshold = threshold_norm;
            params.mStrength = intensity_norm;
            params.mFactor = ds;

            DXShaderExecution shaderExec(dx_gpu_data->mContext, dx_gpu_data->mBrightPassShader, 3);
            if (!shaderExec.SetParamBuffer(&params, sizeof(BrightPassParams)) ||
                !shaderExec.SetUnorderedAccessView((ID3D12Resource*)bright_mem, dsH * brightWorld->rowbytes) ||
                !shaderExec.SetShaderResourceView((ID3D12Resource*)src_mem, input_worldP->height * input_worldP->rowbytes) ||
                !shaderExec.Execute((UINT)DivideRoundUp(dsW, 16), (UINT)DivideRoundUp(dsH, 16))) {
                err = PF_Err_INTERNAL_STRUCT_DAMAGED;
                goto cleanup;
            }
        }

        // 2) Blur Pass 1: Horizontal
        {
            BlurParams params;
            params.mSrcPitch = brightWorld->rowbytes / bytes_per_pixel;
            params.mDstPitch = blur1World->rowbytes / bytes_per_pixel;
            params.m16f = 0;
            params.mWidth = dsW;
            params.mHeight = dsH;
            params.mRadiusH = ds_radius_h;  // Use horizontal radius
            params.mRadiusV = ds_radius_h;  // H blur uses H radius
            params.mPadding = 0;

            DXShaderExecution shaderExec(dx_gpu_data->mContext, dx_gpu_data->mBlurHShader, 3);
            if (!shaderExec.SetParamBuffer(&params, sizeof(BlurParams)) ||
                !shaderExec.SetUnorderedAccessView((ID3D12Resource*)blur1_mem, dsH * blur1World->rowbytes) ||
                !shaderExec.SetShaderResourceView((ID3D12Resource*)bright_mem, dsH * brightWorld->rowbytes) ||
                !shaderExec.Execute((UINT)DivideRoundUp(dsW, 16), (UINT)DivideRoundUp(dsH, 16))) {
                err = PF_Err_INTERNAL_STRUCT_DAMAGED;
                goto cleanup;
            }
        }

        // 3) Blur Pass 2: Vertical
        {
            BlurParams params;
            params.mSrcPitch = blur1World->rowbytes / bytes_per_pixel;
            params.mDstPitch = blur2World->rowbytes / bytes_per_pixel;
            params.m16f = 0;
            params.mWidth = dsW;
            params.mHeight = dsH;
            params.mRadiusH = ds_radius_v;  // V blur uses V radius
            params.mRadiusV = ds_radius_v;
            params.mPadding = 0;

            DXShaderExecution shaderExec(dx_gpu_data->mContext, dx_gpu_data->mBlurVShader, 3);
            if (!shaderExec.SetParamBuffer(&params, sizeof(BlurParams)) ||
                !shaderExec.SetUnorderedAccessView((ID3D12Resource*)blur2_mem, dsH * blur2World->rowbytes) ||
                !shaderExec.SetShaderResourceView((ID3D12Resource*)blur1_mem, dsH * blur1World->rowbytes) ||
                !shaderExec.Execute((UINT)DivideRoundUp(dsW, 16), (UINT)DivideRoundUp(dsH, 16))) {
                err = PF_Err_INTERNAL_STRUCT_DAMAGED;
                goto cleanup;
            }
        }

        if (blur_iterations == 2) {
            // 4) Blur Pass 3: Horizontal
            {
                BlurParams params;
                params.mSrcPitch = blur2World->rowbytes / bytes_per_pixel;
                params.mDstPitch = blur1World->rowbytes / bytes_per_pixel;
                params.m16f = 0;
                params.mWidth = dsW;
                params.mHeight = dsH;
                params.mRadiusH = ds_radius_h;  // Use horizontal radius
                params.mRadiusV = ds_radius_h;
                params.mPadding = 0;

                DXShaderExecution shaderExec(dx_gpu_data->mContext, dx_gpu_data->mBlurHShader, 3);
                if (!shaderExec.SetParamBuffer(&params, sizeof(BlurParams)) ||
                    !shaderExec.SetUnorderedAccessView((ID3D12Resource*)blur1_mem, dsH * blur1World->rowbytes) ||
                    !shaderExec.SetShaderResourceView((ID3D12Resource*)blur2_mem, dsH * blur2World->rowbytes) ||
                    !shaderExec.Execute((UINT)DivideRoundUp(dsW, 16), (UINT)DivideRoundUp(dsH, 16))) {
                    err = PF_Err_INTERNAL_STRUCT_DAMAGED;
                    goto cleanup;
                }
            }

            // 5) Blur Pass 4: Vertical
            {
                BlurParams params;
                params.mSrcPitch = blur1World->rowbytes / bytes_per_pixel;
                params.mDstPitch = blur2World->rowbytes / bytes_per_pixel;
                params.m16f = 0;
                params.mWidth = dsW;
                params.mHeight = dsH;
                params.mRadiusH = ds_radius_v;  // V blur uses V radius
                params.mRadiusV = ds_radius_v;
                params.mPadding = 0;

                DXShaderExecution shaderExec(dx_gpu_data->mContext, dx_gpu_data->mBlurVShader, 3);
                if (!shaderExec.SetParamBuffer(&params, sizeof(BlurParams)) ||
                    !shaderExec.SetUnorderedAccessView((ID3D12Resource*)blur2_mem, dsH * blur2World->rowbytes) ||
                    !shaderExec.SetShaderResourceView((ID3D12Resource*)blur1_mem, dsH * blur1World->rowbytes) ||
                    !shaderExec.Execute((UINT)DivideRoundUp(dsW, 16), (UINT)DivideRoundUp(dsH, 16))) {
                    err = PF_Err_INTERNAL_STRUCT_DAMAGED;
                    goto cleanup;
                }
            }
        }

        // 6) Screen Blend
        {
            BlendParams params;
            params.mSrcPitch = input_worldP->rowbytes / bytes_per_pixel;
            params.mGlowPitch = blur2World->rowbytes / bytes_per_pixel;
            params.mDstPitch = output_worldP->rowbytes / bytes_per_pixel;
            params.m16f = 0;
            params.mWidth = output_worldP->width;
            params.mHeight = output_worldP->height;
            params.mStrength = strength_norm * SCREEN_BLEND_STRENGTH_MULTIPLIER;
            params.mFactor = ds;
            params.mTintR = settings->tintR;
            params.mTintG = settings->tintG;
            params.mTintB = settings->tintB;
            params.mBlendMode = settings->blendMode;

            DXShaderExecution shaderExec(dx_gpu_data->mContext, dx_gpu_data->mBlendShader, 4);
            if (!shaderExec.SetParamBuffer(&params, sizeof(BlendParams)) ||
                !shaderExec.SetUnorderedAccessView((ID3D12Resource*)dst_mem, output_worldP->height * output_worldP->rowbytes) ||
                !shaderExec.SetShaderResourceView((ID3D12Resource*)src_mem, input_worldP->height * input_worldP->rowbytes) ||
                !shaderExec.SetShaderResourceView((ID3D12Resource*)blur2_mem, dsH * blur2World->rowbytes) ||
                !shaderExec.Execute((UINT)DivideRoundUp(output_worldP->width, THREAD_GROUP_SIZE_X), (UINT)DivideRoundUp(output_worldP->height, THREAD_GROUP_SIZE_Y))) {
                err = PF_Err_INTERNAL_STRUCT_DAMAGED;
                goto cleanup;
            }
        }
    }

cleanup:
    if (brightWorld) {
        gpu_suite->DisposeGPUWorld(in_dataP->effect_ref, brightWorld);
        brightWorld = nullptr;
    }
    if (blur1World) {
        gpu_suite->DisposeGPUWorld(in_dataP->effect_ref, blur1World);
        blur1World = nullptr;
    }
    if (blur2World) {
        gpu_suite->DisposeGPUWorld(in_dataP->effect_ref, blur2World);
        blur2World = nullptr;
    }

#endif // HAS_HLSL

    return err;
}

// =============================================================================
// Smart Render Handlers
// =============================================================================

static PF_Err
SmartPreRender(PF_InData* in_data, PF_OutData* out_data, PF_PreRenderExtra* pre)
{
    PF_Err err = PF_Err_NONE;
    PF_RenderRequest req = pre->input->output_request;
    PF_CheckoutResult in_result;

    // Signal that GPU rendering is possible
    pre->output->flags |= PF_RenderOutputFlag_GPU_RENDER_POSSIBLE;

    ERR(pre->cb->checkout_layer(
        in_data->effect_ref,
        LITEGLOW_INPUT,
        LITEGLOW_INPUT,
        &req,
        in_data->current_time,
        in_data->time_step,
        in_data->time_scale,
        &in_result));

    pre->output->result_rect = in_result.result_rect;
    pre->output->max_result_rect = in_result.max_result_rect;

    return err;
}

static PF_Err
SmartRender(PF_InData* in_data, PF_OutData* out_data, PF_SmartRenderExtra* extraP, bool isGPU)
{
    PF_Err err = PF_Err_NONE;
    PF_Err err2 = PF_Err_NONE;
    PF_EffectWorld* input_worldP = nullptr;
    PF_EffectWorld* output_worldP = nullptr;

    PF_ParamDef strength_param, radius_param, threshold_param, quality_param;
    PF_ParamDef bloom_intensity_param, knee_param, blend_mode_param, tint_color_param;
    AEFX_CLR_STRUCT(strength_param);
    AEFX_CLR_STRUCT(radius_param);
    AEFX_CLR_STRUCT(threshold_param);
    AEFX_CLR_STRUCT(quality_param);
    AEFX_CLR_STRUCT(bloom_intensity_param);
    AEFX_CLR_STRUCT(knee_param);
    AEFX_CLR_STRUCT(blend_mode_param);
    AEFX_CLR_STRUCT(tint_color_param);

    ERR(extraP->cb->checkout_layer_pixels(in_data->effect_ref, LITEGLOW_INPUT, &input_worldP));
    ERR(extraP->cb->checkout_output(in_data->effect_ref, &output_worldP));

    ERR(PF_CHECKOUT_PARAM(in_data, LITEGLOW_STRENGTH, in_data->current_time,
                          in_data->time_step, in_data->time_scale, &strength_param));
    ERR(PF_CHECKOUT_PARAM(in_data, LITEGLOW_RADIUS, in_data->current_time,
                          in_data->time_step, in_data->time_scale, &radius_param));
    ERR(PF_CHECKOUT_PARAM(in_data, LITEGLOW_THRESHOLD, in_data->current_time,
                          in_data->time_step, in_data->time_scale, &threshold_param));
    ERR(PF_CHECKOUT_PARAM(in_data, LITEGLOW_QUALITY, in_data->current_time,
                          in_data->time_step, in_data->time_scale, &quality_param));
    ERR(PF_CHECKOUT_PARAM(in_data, LITEGLOW_BLOOM_INTENSITY, in_data->current_time,
                          in_data->time_step, in_data->time_scale, &bloom_intensity_param));
    ERR(PF_CHECKOUT_PARAM(in_data, LITEGLOW_KNEE, in_data->current_time,
                          in_data->time_step, in_data->time_scale, &knee_param));
    ERR(PF_CHECKOUT_PARAM(in_data, LITEGLOW_BLEND_MODE, in_data->current_time,
                          in_data->time_step, in_data->time_scale, &blend_mode_param));
    ERR(PF_CHECKOUT_PARAM(in_data, LITEGLOW_TINT_COLOR, in_data->current_time,
                          in_data->time_step, in_data->time_scale, &tint_color_param));

    if (!err && input_worldP && output_worldP) {
        LiteGlowSettings settings;
        settings.strength = static_cast<float>(strength_param.u.fs_d.value);
        settings.radius = static_cast<float>(radius_param.u.fs_d.value);
        settings.threshold = static_cast<float>(threshold_param.u.fs_d.value);
        settings.quality = quality_param.u.pd.value;
        settings.bloomIntensity = static_cast<float>(bloom_intensity_param.u.fs_d.value);
        settings.knee = static_cast<float>(knee_param.u.fs_d.value);
        settings.blendMode = blend_mode_param.u.pd.value;
        // Convert tint color from 0-65535 to 0-1 range
        settings.tintR = tint_color_param.u.cd.value.red / 65535.0f;
        settings.tintG = tint_color_param.u.cd.value.green / 65535.0f;
        settings.tintB = tint_color_param.u.cd.value.blue / 65535.0f;
        // Get pixel aspect ratio from input world
        settings.pixel_aspect_ratio = input_worldP->pix_aspect_ratio;
        // Get field rendering info from in_data
        settings.field = in_data->field;

        if (isGPU) {
            AEFX_SuiteScoper<PF_WorldSuite2> world_suite = AEFX_SuiteScoper<PF_WorldSuite2>(
                in_data, kPFWorldSuite, kPFWorldSuiteVersion2, out_data);
            PF_PixelFormat pixel_format = PF_PixelFormat_INVALID;
            ERR(world_suite->PF_GetPixelFormat(input_worldP, &pixel_format));

#if HAS_HLSL
            // Path recording: only the actual GPU render counts as a GPU run.
            g_lastRenderPath.store(3, std::memory_order_relaxed);  // smart GPU
            err = SmartRenderGPU(in_data, out_data, pixel_format, input_worldP, output_worldP, extraP, &settings);
#else
            // No GPU framework is advertised on this platform (GPUDeviceSetup
            // clears out_flags2), so AE should not route here. If it ever does,
            // render on the CPU rather than returning success while leaving the
            // output world untouched, which would silently produce a blank frame.
            // A CPU run must never be recorded as a GPU run.
            (void)pixel_format;
            g_lastRenderPath.store(2, std::memory_order_relaxed);  // smart CPU (fallback)
            err = ProcessWorlds(in_data, out_data, &settings, input_worldP, output_worldP);
#endif
        } else {
            g_lastRenderPath.store(2, std::memory_order_relaxed);  // smart CPU
            err = ProcessWorlds(in_data, out_data, &settings, input_worldP, output_worldP);
        }
    }

    ERR2(PF_CHECKIN_PARAM(in_data, &strength_param));
    ERR2(PF_CHECKIN_PARAM(in_data, &radius_param));
    ERR2(PF_CHECKIN_PARAM(in_data, &threshold_param));
    ERR2(PF_CHECKIN_PARAM(in_data, &quality_param));
    ERR2(PF_CHECKIN_PARAM(in_data, &bloom_intensity_param));
    ERR2(PF_CHECKIN_PARAM(in_data, &knee_param));
    ERR2(PF_CHECKIN_PARAM(in_data, &blend_mode_param));
    ERR2(PF_CHECKIN_PARAM(in_data, &tint_color_param));

    return err;
}

static PF_Err
Render(PF_InData* in_data, PF_OutData* out_data, PF_ParamDef* params[], PF_LayerDef* output)
{
    PF_EffectWorld* inputW = &params[LITEGLOW_INPUT]->u.ld;
    PF_EffectWorld* outputW = reinterpret_cast<PF_EffectWorld*>(output);
    g_lastRenderPath.store(1, std::memory_order_relaxed);  // classic CPU render
    LiteGlowSettings s;
    s.strength = static_cast<float>(params[LITEGLOW_STRENGTH]->u.fs_d.value);
    s.radius = static_cast<float>(params[LITEGLOW_RADIUS]->u.fs_d.value);
    s.threshold = static_cast<float>(params[LITEGLOW_THRESHOLD]->u.fs_d.value);
    s.quality = params[LITEGLOW_QUALITY]->u.pd.value;
    s.bloomIntensity = static_cast<float>(params[LITEGLOW_BLOOM_INTENSITY]->u.fs_d.value);
    s.knee = static_cast<float>(params[LITEGLOW_KNEE]->u.fs_d.value);
    s.blendMode = params[LITEGLOW_BLEND_MODE]->u.pd.value;
    // Convert tint color from 0-65535 to 0-1 range
    s.tintR = params[LITEGLOW_TINT_COLOR]->u.cd.value.red / 65535.0f;
    s.tintG = params[LITEGLOW_TINT_COLOR]->u.cd.value.green / 65535.0f;
    s.tintB = params[LITEGLOW_TINT_COLOR]->u.cd.value.blue / 65535.0f;
    // Get pixel aspect ratio from input world
    s.pixel_aspect_ratio = inputW->pix_aspect_ratio;
    // Get field rendering info from in_data
    s.field = in_data->field;
    return ProcessWorlds(in_data, out_data, &s, inputW, outputW);
}

// =============================================================================
// Entry Point
// =============================================================================

extern "C" DllExport
PF_Err PluginDataEntryFunction2(
    PF_PluginDataPtr inPtr,
    PF_PluginDataCB2 inPluginDataCallBackPtr,
    SPBasicSuite* inSPBasicSuitePtr,
    const char* inHostName,
    const char* inHostVersion)
{
    PF_Err result = PF_REGISTER_EFFECT_EXT2(
        inPtr,
        inPluginDataCallBackPtr,
        "LiteGlow",
        "361do LiteGlow",
        "361do_plugins",
        AE_RESERVED_INFO,
        "EffectMain",
        "https://github.com/rebuildup/Ae_LiteGlow");
    return result;
}

PF_Err
EffectMain(
    PF_Cmd cmd,
    PF_InData* in_data,
    PF_OutData* out_data,
    PF_ParamDef* params[],
    PF_LayerDef* output,
    void* extra)
{
    PF_Err err = PF_Err_NONE;
    
    try {
        switch (cmd) {
        case PF_Cmd_ABOUT:
            err = About(in_data, out_data, params, output);
            break;
        case PF_Cmd_GLOBAL_SETUP:
            err = GlobalSetup(in_data, out_data, params, output);
            break;
        case PF_Cmd_PARAMS_SETUP:
            err = ParamsSetup(in_data, out_data, params, output);
            break;
        case PF_Cmd_GPU_DEVICE_SETUP:
            err = GPUDeviceSetup(in_data, out_data, (PF_GPUDeviceSetupExtra*)extra);
            break;
        case PF_Cmd_GPU_DEVICE_SETDOWN:
            err = GPUDeviceSetdown(in_data, out_data, (PF_GPUDeviceSetdownExtra*)extra);
            break;
        case PF_Cmd_RENDER:
            err = Render(in_data, out_data, params, output);
            break;
        case PF_Cmd_SMART_PRE_RENDER:
            err = SmartPreRender(in_data, out_data, (PF_PreRenderExtra*)extra);
            break;
        case PF_Cmd_SMART_RENDER:
            err = SmartRender(in_data, out_data, (PF_SmartRenderExtra*)extra, false);
            break;
        case PF_Cmd_SMART_RENDER_GPU:
            err = SmartRender(in_data, out_data, (PF_SmartRenderExtra*)extra, true);
            break;
        case PF_Cmd_COMPLETELY_GENERAL:
            err = PF_Err_NONE;
            break;
        default:
            break;
        }
    }
    catch (PF_Err& thrown) {
        // Re-throw AE plugin errors - error value is already captured in 'thrown'
        // No additional logging needed as AE framework handles error reporting
        err = thrown;
    }
    
    return err;
}
