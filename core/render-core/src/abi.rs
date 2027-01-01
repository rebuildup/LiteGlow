//! C ABI types and buffer validation (SUPERVISION.md 5.2).
//!
//! Channels: logically 4 premultiplied channels (alpha, red, green, blue).
//! The physical memory order is AE-native and passed through unchanged —
//! byte offsets 0..3 are alpha/red/green/blue (`PF_Pixel8/16/Float` field
//! order). No swizzling at the boundary; outputs are bit-compatible with the
//! legacy kernel (see docs/spec/render-core-contract.md).
//!
//! The C-side mirror of every type here is `LiteGlowRenderFFI.h` (pinned by
//! static_asserts there and by tests/contract.rs here).

/// Depth codes (must match host layer mapping).
pub const AC_DEPTH_8: u8 = 8;
pub const AC_DEPTH_16: u8 = 16;
pub const AC_DEPTH_32: u8 = 32;

/// PF_Field raw values (AE SDK: FRAME=0, UPPER=1, LOWER=2).
pub const AC_FIELD_FRAME: i32 = 0;
pub const AC_FIELD_UPPER: i32 = 1;
pub const AC_FIELD_LOWER: i32 = 2;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct AcGeometry {
    pub width: u32,
    pub height: u32,
    /// Bytes per row. Must be >= width * pixel size. Any padding is preserved
    /// (kernels never read or write it).
    pub row_bytes: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct AcBuffer {
    pub ptr: *mut u8,
    pub geom: AcGeometry,
    /// 8: u8x4, 16: u16x4 (AE 0..32768 scale), 32: f32x4 — 4 premultiplied
    /// channels in AE-native physical order (see module docs).
    pub depth: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AcStatus {
    Ok = 0,
    NullArgument = 1,
    InvalidGeometry = 2,
    BufferTooSmall = 3,
    UnsupportedDepth = 4,
    Misaligned = 5,
    Aliased = 6,
    Overflow = 7,
    Panic = 8,
    Internal = 9,
}

/// Optional per-call record of what the core actually did (Issue #4: selected
/// path recording). Null unless the caller asks for it. Written only on
/// [`AcStatus::Ok`].
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct AcTrace {
    /// Struct version; currently 1.
    pub version: u32,
    /// 1 when the copy-through early-out path was taken.
    pub early_out: i32,
    /// `params.quality` as passed in (popup value, 1..3).
    pub quality_raw: i32,
    /// After the legacy clamp (0..2; 3 is rejected host-side before the call).
    pub quality_clamped: i32,
    /// Legacy downsample factor: popup 1 (Low) -> 2, popup 2 (Medium) -> 1;
    /// popup 3 (High) never reaches the core (rejected host-side).
    pub downsample: i32,
    pub ds_width: i32,
    pub ds_height: i32,
    /// Base radius after downsample + legacy clamp (<= 24).
    pub ds_radius: i32,
    /// After PAR/field adjustment + clamp (<= 32).
    pub radius_h: i32,
    pub radius_v: i32,
    /// The CPU pipeline always performs 4 passes (H, V, H, V).
    pub blur_passes: i32,
    /// Total intermediate world bytes (3 x ds_width x ds_height x px).
    pub intermediate_bytes: u64,
    /// Bytes copied on the early-out path (0 otherwise).
    pub copy_bytes: u64,
}

impl AcTrace {
    pub const VERSION: u32 = 1;
}

/// Product-specific parameters. All values are the raw ones the legacy kernel
/// consumed (`LiteGlowSettings` in `LiteGlow.cpp@baseline`): host-side unit
/// conversion (tint color 0..65535 -> 0..1) stays in the C++ host layer, while
/// the normalizations the old kernel performed itself (strength / 2000,
/// threshold / 255, knee / 100, bloom / 100) happen inside [`crate::render`].
///
/// Parameter ranges are validated host-side by the unchanged
/// `ValidateSettings()` before every call (contract:
/// `docs/spec/render-core-contract.md`); values outside the documented ranges
/// are outside the contract — this core still behaves safely (clamps) but its
/// output for them is unspecified.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct AcParams {
    /// 0..2000 (STRENGTH_MIN..MAX).
    pub strength: f32,
    /// 1..50 (RADIUS_MIN..MAX).
    pub radius: f32,
    /// 0..255 (THRESHOLD_MIN..MAX).
    pub threshold: f32,
    /// Quality popup value: 1=Low, 2=Medium, 3=High (rejected host-side).
    pub quality: i32,
    /// 0..400 (=> x1.00..4.00 bright-pass intensity).
    pub bloom_intensity: f32,
    /// 0..100 (=> 0..1 soft-knee width).
    pub knee: f32,
    /// 1=Screen 2=Add 3=Normal. Legacy CPU path ignores this and always
    /// screens (pre-existing behavior, preserved; see the contract doc).
    pub blend_mode: i32,
    /// Tint color, 0..1 per channel.
    pub tint_r: f32,
    pub tint_g: f32,
    pub tint_b: f32,
    /// Pixel aspect ratio of the input world (PF_RationalScale).
    pub par_num: i32,
    pub par_den: i32,
    /// PF_Field raw value (0=FRAME, 1=UPPER, 2=LOWER).
    pub field: i32,
    /// Optional trace out-param; null = no recording.
    pub trace: *mut AcTrace,
}

/// Per-pixel byte size for a supported depth.
#[inline]
pub fn pixel_size(depth: u8) -> Result<usize, AcStatus> {
    match depth {
        AC_DEPTH_8 => Ok(4),
        AC_DEPTH_16 => Ok(8),
        AC_DEPTH_32 => Ok(16),
        _ => Err(AcStatus::UnsupportedDepth),
    }
}

/// Validated view of one buffer. Constructed only from checked metadata;
/// `ptr` is not dereferenced until the kernel stages run.
pub(crate) struct BufferSliceInfo {
    pub ptr: *mut u8,
    pub width: i32,
    pub height: i32,
    pub row_bytes: usize,
    pub depth: u8,
}

/// Validate one buffer's metadata (never dereferences `ptr`).
///
/// SAFETY (contract): the caller guarantees `buf.ptr` is valid for the
/// claimed length for the duration of the render, or must not reach the
/// kernel stage. This function only checks metadata.
pub(crate) fn validate_buffer(buf: &AcBuffer) -> Result<BufferSliceInfo, AcStatus> {
    if buf.ptr.is_null() {
        return Err(AcStatus::NullArgument);
    }
    let px = pixel_size(buf.depth)?;
    if buf.geom.width == 0 || buf.geom.height == 0 {
        return Err(AcStatus::InvalidGeometry);
    }
    // Overflow-checked row size and total size.
    let min_row = (buf.geom.width as usize)
        .checked_mul(px)
        .ok_or(AcStatus::Overflow)?;
    if buf.geom.row_bytes < min_row {
        return Err(AcStatus::BufferTooSmall);
    }
    let total = (buf.geom.row_bytes as u64)
        .checked_mul(buf.geom.height as u64)
        .ok_or(AcStatus::Overflow)?;
    if total > usize::MAX as u64 {
        return Err(AcStatus::Overflow);
    }
    // Alignment: base pointer and row stride must respect the depth's
    // element alignment (AE worlds satisfy this; typed access in the kernel
    // relies on it).
    let need_align = match buf.depth {
        AC_DEPTH_8 => 1,
        AC_DEPTH_16 => 2,
        _ => 4,
    };
    if !(buf.ptr as usize).is_multiple_of(need_align) {
        return Err(AcStatus::Misaligned);
    }
    if !buf.geom.row_bytes.is_multiple_of(need_align) {
        return Err(AcStatus::Misaligned);
    }
    let _ = px; // used above for the min-row check
    Ok(BufferSliceInfo {
        ptr: buf.ptr,
        width: buf.geom.width as i32,
        height: buf.geom.height as i32,
        row_bytes: buf.geom.row_bytes,
        depth: buf.depth,
    })
}

/// Reject input/output buffers that overlap (the pipeline is not in-place).
pub(crate) fn check_no_alias(
    inb: &BufferSliceInfo,
    outb: &BufferSliceInfo,
) -> Result<(), AcStatus> {
    let in_start = inb.ptr as usize;
    let in_end = in_start + inb.row_bytes * inb.height as usize;
    let out_start = outb.ptr as usize;
    let out_end = out_start + outb.row_bytes * outb.height as usize;
    if in_start < out_end && out_start < in_end {
        return Err(AcStatus::Aliased);
    }
    Ok(())
}

/// Validate the buffer pair (depth equality + per-buffer checks + aliasing).
pub fn validate_buffers(input: &AcBuffer, output: &AcBuffer) -> Result<ValidatedPair, AcStatus> {
    if input.depth != output.depth {
        return Err(AcStatus::UnsupportedDepth);
    }
    let in_info = validate_buffer(input)?;
    let out_info = validate_buffer(output)?;
    check_no_alias(&in_info, &out_info)?;
    Ok(ValidatedPair {
        input: in_info,
        output: out_info,
    })
}

/// Both buffers, validated. Kernel stages may dereference these pointers.
pub struct ValidatedPair {
    pub(crate) input: BufferSliceInfo,
    pub(crate) output: BufferSliceInfo,
}

impl ValidatedPair {
    pub fn input_dimensions(&self) -> (i32, i32) {
        (self.input.width, self.input.height)
    }
    pub fn output_dimensions(&self) -> (i32, i32) {
        (self.output.width, self.output.height)
    }
    pub fn depth(&self) -> u8 {
        self.input.depth
    }
}
