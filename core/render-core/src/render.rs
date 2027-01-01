//! Frame orchestration: the legacy `ProcessWorlds` flow (plan computation,
//! staging through three intermediate worlds, early-out copy) plus the
//! `AcTrace` path recording.

use crate::abi::{
    AcBuffer, AcParams, AcStatus, AcTrace, ValidatedPair, AC_FIELD_LOWER, AC_FIELD_UPPER,
};
use crate::kernel::{c_max_i, c_min_i, BlendCtx, BrightCtx};

/// Legacy `SCREEN_BLEND_STRENGTH_MULTIPLIER`.
const SCREEN_BLEND_STRENGTH_MULTIPLIER: f32 = 2.0;
/// Legacy `MAX_ADJUSTED_BLUR_RADIUS`.
const MAX_ADJUSTED_BLUR_RADIUS: i32 = 32;
/// Legacy quality -> downsample table ({4, 2, 1} indexed 0..2). Popup values
/// are 1-based (1=Low, 2=Medium, 3=High); 3 is rejected host-side by
/// ValidateSettings before the call. The lookup yields: popup 1 (Low) -> ds=2,
/// popup 2 (Medium) -> ds=1 (pre-existing behavior, preserved; see
/// docs/spec/render-core-contract.md). popup 0 also passes host-side
/// validation and selects table[0] = 4 (unreachable from the popup UI; covered
/// by the quality_zero golden case and property tests).
const QUALITY_TO_DOWNSAMPLE: [i32; 3] = [4, 2, 1];
const QUALITY_NUM_CHOICES: i32 = 3;
const QUALITY_HIGH: i32 = 3;

/// What the core computed for a frame (mirrors `AcTrace`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    pub early_out: bool,
    pub quality_raw: i32,
    pub quality_clamped: i32,
    pub downsample: i32,
    pub ds_width: i32,
    pub ds_height: i32,
    pub ds_radius: i32,
    pub radius_h: i32,
    pub radius_v: i32,
    pub blur_passes: i32,
    pub intermediate_bytes: u64,
    pub copy_bytes: u64,
}

impl Plan {
    fn trace(&self) -> AcTrace {
        AcTrace {
            version: AcTrace::VERSION,
            early_out: self.early_out as i32,
            quality_raw: self.quality_raw,
            quality_clamped: self.quality_clamped,
            downsample: self.downsample,
            ds_width: self.ds_width,
            ds_height: self.ds_height,
            ds_radius: self.ds_radius,
            radius_h: self.radius_h,
            radius_v: self.radius_v,
            blur_passes: self.blur_passes,
            intermediate_bytes: self.intermediate_bytes,
            copy_bytes: self.copy_bytes,
        }
    }
}

/// Legacy `GetPixelAspectRatioFloat` + `AdjustBlurRadiusForPARAndField`
/// (verbatim math, inlined for the two output radii).
fn adjust_radius_for_par_and_field(
    base_radius: i32,
    par_num: i32,
    par_den: i32,
    field: i32,
) -> (i32, i32) {
    let par_float = if par_den == 0 {
        1.0f32
    } else {
        (par_num as f32) / (par_den as f32)
    };
    let (out_h, mut out_v);
    if par_float > 0.1 && par_float < 10.0 {
        // Wider pixels (par < 1) need more H samples; (int) truncation.
        out_h = (base_radius as f32 / par_float + 0.5) as i32;
        out_v = base_radius;
    } else {
        out_h = base_radius;
        out_v = base_radius;
    }
    if field == AC_FIELD_UPPER || field == AC_FIELD_LOWER {
        out_v = c_max_i(1, out_v / 2);
    }
    (out_h, out_v)
}

/// Compute the plan for a frame (the legacy ProcessWorlds preamble).
fn compute_plan(params: &AcParams, out_w: i32, out_h: i32, px: usize) -> Plan {
    // Legacy normalizations inside ProcessWorlds.
    let strength_norm = params.strength / 2000.0f32;
    let base_radius = params.radius as i32; // C (int) truncation

    if strength_norm <= 0.0001f32 || base_radius <= 0 {
        return Plan {
            early_out: true,
            quality_raw: params.quality,
            quality_clamped: clamp_quality(params.quality),
            downsample: 0,
            ds_width: 0,
            ds_height: 0,
            ds_radius: 0,
            radius_h: 0,
            radius_v: 0,
            blur_passes: 0,
            intermediate_bytes: 0,
            copy_bytes: 0,
        };
    }

    let quality = clamp_quality(params.quality);
    let ds = QUALITY_TO_DOWNSAMPLE[quality as usize];
    let ds_w = c_max_i(1, out_w / ds);
    let ds_h = c_max_i(1, out_h / ds);
    let mut ds_radius = c_max_i(
        1,
        base_radius / ds + if quality == QUALITY_HIGH { 2 } else { 0 },
    );
    ds_radius = c_min_i(ds_radius, 24);

    let (mut radius_h, mut radius_v) =
        adjust_radius_for_par_and_field(ds_radius, params.par_num, params.par_den, params.field);
    radius_h = c_min_i(radius_h, MAX_ADJUSTED_BLUR_RADIUS);
    radius_v = c_min_i(radius_v, 32);

    let intermediate_bytes = 3u64 * (ds_w as u64) * (ds_h as u64) * (px as u64);
    Plan {
        early_out: false,
        quality_raw: params.quality,
        quality_clamped: quality,
        downsample: ds,
        ds_width: ds_w,
        ds_height: ds_h,
        ds_radius,
        radius_h,
        radius_v,
        blur_passes: 4,
        intermediate_bytes,
        copy_bytes: 0,
    }
}

fn clamp_quality(quality: i32) -> i32 {
    let mut q = quality;
    if q < 0 {
        q = 0;
    }
    if q >= QUALITY_NUM_CHOICES {
        q = QUALITY_NUM_CHOICES - 1;
    }
    q
}

/// Early-out copy (legacy `PF_COPY`): per-row copy of the overlapping row
/// extent over the overlapping rows; padding bytes are untouched outside that
/// extent.
///
/// SAFETY: `pair` must be validated.
unsafe fn copy_through(pair: &ValidatedPair) -> u64 {
    let h = c_min_i(pair.input.height, pair.output.height);
    // SAFETY: row extents are min(in_rb, out_rb) <= validated buffer sizes.
    unsafe {
        let in_rb = pair.input.row_bytes;
        let out_rb = pair.output.row_bytes;
        let n = in_rb.min(out_rb);
        for y in 0..h {
            let src = pair.input.ptr.add(y as usize * in_rb);
            let dst = pair.output.ptr.add(y as usize * out_rb);
            std::ptr::copy_nonoverlapping(src, dst, n);
        }
        (n as u64) * (h as u64)
    }
}

/// Render one frame (validation + kernel). Returns [`AcStatus::Ok`] on
/// success; on success and when `params.trace` is non-null it receives the
/// path trace.
///
/// This is the full pipeline minus the FFI panic boundary (which lives in
/// `render-ffi`). No global mutable state; safe to call concurrently on
/// disjoint buffers.
pub fn render_frame(params: &AcParams, input: &AcBuffer, output: &mut AcBuffer) -> AcStatus {
    let pair = match crate::abi::validate_buffers(input, output) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let px = crate::abi::pixel_size(pair.depth()).unwrap_or(16);
    let plan = compute_plan(params, pair.output.width, pair.output.height, px);

    if plan.early_out {
        // SAFETY: pair is validated.
        let copied = unsafe { copy_through(&pair) };
        write_trace(
            params,
            &Plan {
                copy_bytes: copied,
                ..plan
            },
        );
        return AcStatus::Ok;
    }

    // SAFETY: pair is validated; intermediate buffers are sized to the plan.
    let status = unsafe { dispatch_kernel(params, &pair, &plan, px) };
    if status == AcStatus::Ok {
        write_trace(params, &plan);
    }
    status
}

/// Kernel dispatch (unsafe stage). Mirrors the legacy 1) bright 2) blur x4
/// 3) blend sequence.
///
/// SAFETY: `pair` must be validated, and `bright/blur1/blur2` (allocated
/// here) match the plan dims.
unsafe fn dispatch_kernel(
    params: &AcParams,
    pair: &ValidatedPair,
    plan: &Plan,
    px: usize,
) -> AcStatus {
    let ds_w = plan.ds_width;
    let ds_h = plan.ds_height;
    let plane = (ds_w as usize) * (ds_h as usize) * px;
    let mut bright = vec![0u8; plane];
    let mut blur1 = vec![0u8; plane];
    let mut blur2 = vec![0u8; plane];

    // Legacy normalizations used by the stages.
    let threshold_norm = params.threshold / 255.0f32;
    let knee_norm = params.knee / 100.0f32;
    let intensity_norm = params.bloom_intensity / 100.0f32;
    let strength_norm = params.strength / 2000.0f32;

    // 1) Bright pass (soft knee) into the downsampled world.
    let bcx = BrightCtx {
        input: pair,
        threshold: threshold_norm,
        knee: knee_norm,
        intensity: intensity_norm,
        factor: plan.downsample,
    };
    // SAFETY: bright is sized ds_w*ds_h*px; pair validated.
    unsafe { crate::kernel::bright_pass(&mut bright, ds_w, ds_h, &bcx) };

    // 2) Four-pass box blur: H(bright->blur1), V(blur1->blur2),
    //    H(blur2->blur1), V(blur1->blur2).
    let depth = pair.depth();
    crate::kernel::blur_pass(&bright, &mut blur1, ds_w, ds_h, plan.radius_h, depth, false);
    crate::kernel::blur_pass(&blur1, &mut blur2, ds_w, ds_h, plan.radius_v, depth, true);
    crate::kernel::blur_pass(&blur2, &mut blur1, ds_w, ds_h, plan.radius_h, depth, false);
    crate::kernel::blur_pass(&blur1, &mut blur2, ds_w, ds_h, plan.radius_v, depth, true);

    // 3) Screen blend with tint into the output world.
    let gcx = BlendCtx {
        input: pair,
        glow: &blur2,
        ds_w,
        ds_h,
        factor: plan.downsample,
        strength: strength_norm * SCREEN_BLEND_STRENGTH_MULTIPLIER,
        tint_r: params.tint_r,
        tint_g: params.tint_g,
        tint_b: params.tint_b,
    };
    // SAFETY: glow is sized ds_w*ds_h*px; pair validated.
    unsafe { crate::kernel::blend_pass(&gcx) };

    AcStatus::Ok
}

/// Write the trace out-param if requested.
fn write_trace(params: &AcParams, plan: &Plan) {
    if !params.trace.is_null() {
        // SAFETY: the trace pointer is a valid out-param for the duration of
        // the call (FFI contract) or null.
        unsafe { *params.trace = plan.trace() };
    }
}

/// Compute and return the plan for a frame without rendering (test/diagnostic
/// entry for the path-recording contract).
pub fn trace_plan(params: &AcParams, out_w: i32, out_h: i32, depth: u8) -> Plan {
    let px = crate::abi::pixel_size(depth).unwrap_or(16);
    compute_plan(params, out_w, out_h, px)
}
