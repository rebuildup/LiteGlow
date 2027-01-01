//! Kernel math, replicating the legacy per-depth pixel functions from
//! `LiteGlow.cpp@baseline` (see `ref/liteglow_kernel_extracted.inc`) exactly:
//! same operation order, same float precision, same casts.
//!
//! The `c_*` helpers below reproduce C/C++ semantics that differ from Rust's:
//! - `c_min_f`/`c_max_f` replicate the `MIN`/`MAX` macros (comparison-based,
//!   NaN-propagating like the macros, unlike `f32::min`).
//! - `cast_u8`/`cast_u16` replicate the x86-64 codegen of
//!   `(A_u_char)/(A_u_short)` float casts (`cvttss2si` then truncate to the
//!   low byte(s)). For values above the type range the legacy binary wraps
//!   (UB in C++, stable on x86-64); Rust's `as u8` would saturate, so the
//!   int-truncation pattern is used instead to stay bit-compatible.

/// C `MIN(a,b)` macro semantics (NaN propagates via the false branch).
#[inline]
pub(crate) fn c_min_f(a: f32, b: f32) -> f32 {
    if a < b {
        a
    } else {
        b
    }
}

/// C `MAX(a,b)` macro semantics (NaN propagates via the false branch).
#[inline]
pub(crate) fn c_max_f(a: f32, b: f32) -> f32 {
    if a > b {
        a
    } else {
        b
    }
}

/// C `(A_u_char)float` as compiled on x86-64: cvttss2si, then low 8 bits.
#[inline]
pub(crate) fn cast_u8(v: f32) -> u8 {
    (v as i32) as u8
}

/// C `(A_u_short)float` as compiled on x86-64: cvttss2si, then low 16 bits.
#[inline]
pub(crate) fn cast_u16(v: f32) -> u16 {
    (v as i32) as u16
}

#[inline]
pub(crate) fn c_min_i(a: i32, b: i32) -> i32 {
    if a < b {
        a
    } else {
        b
    }
}

#[inline]
pub(crate) fn c_max_i(a: i32, b: i32) -> i32 {
    if a > b {
        a
    } else {
        b
    }
}

/// `SoftKnee` (verbatim math).
#[inline]
pub(crate) fn soft_knee(x: f32, threshold: f32, knee: f32) -> f32 {
    let knee_start = threshold - knee;
    let knee_end = threshold + knee;
    if x <= knee_start {
        return 0.0;
    }
    if x >= knee_end {
        return x - threshold;
    }
    let knee_range = knee_end - knee_start;
    if knee_range <= 0.0001 {
        return 0.0;
    }
    let t = (x - knee_start) / knee_range;
    t * t * (3.0 - 2.0 * t) * (x - threshold)
}

/// `ScreenBlend` (verbatim math).
#[inline]
pub(crate) fn screen_blend(a: f32, b: f32) -> f32 {
    1.0 - (1.0 - a) * (1.0 - b)
}

/// `Luma8`: Rec.709 luma in 0..1 from u8 channels.
#[inline]
pub(crate) fn luma8(r: u8, g: u8, b: u8) -> f32 {
    (0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32) / 255.0
}

/// `Luma16`: Rec.709 luma in 0..1 from u16 (0..32768) channels.
#[inline]
pub(crate) fn luma16(r: u16, g: u16, b: u16) -> f32 {
    (0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32) / 32768.0
}

/// `LumaF`: Rec.709 luma, float domain (no scaling).
#[inline]
pub(crate) fn luma_f(r: f32, g: f32, b: f32) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Channel byte offsets within one pixel: 0..3 = A, R, G, B (AE-native
/// PF_Pixel field order; logical 4ch premultiplied, no swizzle).
pub(crate) const CH_A: usize = 0;
pub(crate) const CH_R: usize = 1;
pub(crate) const CH_G: usize = 2;
pub(crate) const CH_B: usize = 3;

#[inline]
fn get_u16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}

#[inline]
fn set_u16(b: &mut [u8], off: usize, v: u16) {
    b[off..off + 2].copy_from_slice(&v.to_le_bytes());
}

#[inline]
fn get_f32(b: &[u8], off: usize) -> f32 {
    f32::from_le_bytes(b[off..off + 4].try_into().unwrap())
}

#[inline]
fn set_f32(b: &mut [u8], off: usize, v: f32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

/// Legacy `BrightPassInfo` shared state.
pub(crate) struct BrightCtx<'a> {
    pub input: &'a crate::abi::ValidatedPair,
    pub threshold: f32,
    pub knee: f32,
    pub intensity: f32,
    pub factor: i32,
}

/// Bright pass over the (tight, zero-initialized) intermediate world
/// `bright`, dims (ds_w, ds_h).
///
/// SAFETY: `input` must be a validated buffer pair; `bright` must have
/// `ds_w * ds_h * pixel_size(depth)` bytes.
pub(crate) unsafe fn bright_pass(bright: &mut [u8], ds_w: i32, ds_h: i32, cx: &BrightCtx) {
    let depth = cx.input.depth();
    let px = crate::abi::pixel_size(depth).unwrap();
    let in_w = cx.input.input.width;
    let in_h = cx.input.input.height;
    let in_rb = cx.input.input.row_bytes;
    let in_ptr = cx.input.input.ptr;

    for y in 0..ds_h {
        for x in 0..ds_w {
            let off = (y * ds_w + x) as usize * px;
            // Legacy source selection: with factor > 1 the downsampled input
            // world; otherwise the destination world's own pre-write pixel
            // (cleared, i.e. zero). This is what makes quality Medium
            // (ds == 1) produce a black glow (pre-existing behavior; High
            // never reaches the core — rejected host-side).
            let (use_input, sx, sy) = if cx.factor > 1 {
                (
                    true,
                    c_min_i(in_w - 1, x * cx.factor),
                    c_min_i(in_h - 1, y * cx.factor),
                )
            } else {
                (false, 0, 0)
            };
            match depth {
                8 => {
                    // SAFETY: (sx, sy) clamped to validated input bounds;
                    // bright is sized ds_w*ds_h*px.
                    let (a, r, g, b) = unsafe {
                        if use_input {
                            let p = in_ptr.add(sy as usize * in_rb + sx as usize * px);
                            (*p.add(CH_A), *p.add(CH_R), *p.add(CH_G), *p.add(CH_B))
                        } else {
                            (
                                bright[off + CH_A],
                                bright[off + CH_R],
                                bright[off + CH_G],
                                bright[off + CH_B],
                            )
                        }
                    };
                    let l = luma8(r, g, b);
                    let contribution = soft_knee(l, cx.threshold, cx.knee);
                    if contribution > 0.0 {
                        let scale = cx.intensity
                            * (contribution / c_max_f(0.001, l - cx.threshold + contribution));
                        bright[off + CH_R] = cast_u8(c_min_f(255.0, r as f32 * scale));
                        bright[off + CH_G] = cast_u8(c_min_f(255.0, g as f32 * scale));
                        bright[off + CH_B] = cast_u8(c_min_f(255.0, b as f32 * scale));
                    } else {
                        bright[off + CH_R] = 0;
                        bright[off + CH_G] = 0;
                        bright[off + CH_B] = 0;
                    }
                    bright[off + CH_A] = a;
                }
                16 => {
                    let (a, r, g, b) = unsafe {
                        if use_input {
                            let p =
                                (in_ptr.add(sy as usize * in_rb + sx as usize * px)) as *const u16;
                            (*p.add(CH_A), *p.add(CH_R), *p.add(CH_G), *p.add(CH_B))
                        } else {
                            (
                                get_u16(bright, off + CH_A * 2),
                                get_u16(bright, off + CH_R * 2),
                                get_u16(bright, off + CH_G * 2),
                                get_u16(bright, off + CH_B * 2),
                            )
                        }
                    };
                    let l = luma16(r, g, b);
                    let contribution = soft_knee(l, cx.threshold, cx.knee);
                    if contribution > 0.0 {
                        let scale = cx.intensity
                            * (contribution / c_max_f(0.001, l - cx.threshold + contribution));
                        set_u16(
                            bright,
                            off + CH_R * 2,
                            cast_u16(c_min_f(32768.0, r as f32 * scale)),
                        );
                        set_u16(
                            bright,
                            off + CH_G * 2,
                            cast_u16(c_min_f(32768.0, g as f32 * scale)),
                        );
                        set_u16(
                            bright,
                            off + CH_B * 2,
                            cast_u16(c_min_f(32768.0, b as f32 * scale)),
                        );
                    } else {
                        set_u16(bright, off + CH_R * 2, 0);
                        set_u16(bright, off + CH_G * 2, 0);
                        set_u16(bright, off + CH_B * 2, 0);
                    }
                    set_u16(bright, off + CH_A * 2, a);
                }
                _ => {
                    let (a, r, g, b) = unsafe {
                        if use_input {
                            let p =
                                (in_ptr.add(sy as usize * in_rb + sx as usize * px)) as *const f32;
                            (*p.add(CH_A), *p.add(CH_R), *p.add(CH_G), *p.add(CH_B))
                        } else {
                            (
                                get_f32(bright, off + CH_A * 4),
                                get_f32(bright, off + CH_R * 4),
                                get_f32(bright, off + CH_G * 4),
                                get_f32(bright, off + CH_B * 4),
                            )
                        }
                    };
                    let l = luma_f(r, g, b);
                    let contribution = soft_knee(l, cx.threshold, cx.knee);
                    if contribution > 0.0 {
                        let scale = cx.intensity
                            * (contribution / c_max_f(0.001, l - cx.threshold + contribution));
                        set_f32(bright, off + CH_R * 4, r * scale);
                        set_f32(bright, off + CH_G * 4, g * scale);
                        set_f32(bright, off + CH_B * 4, b * scale);
                    } else {
                        set_f32(bright, off + CH_R * 4, 0.0);
                        set_f32(bright, off + CH_G * 4, 0.0);
                        set_f32(bright, off + CH_B * 4, 0.0);
                    }
                    set_f32(bright, off + CH_A * 4, a);
                }
            }
        }
    }
}

/// Byte offset of the pixel at along-position `p` / across-position `q`.
/// `VERT == false` (horizontal pass): `p` is x and `q` is y; taps vary `p`.
/// `VERT == true` (vertical pass): `p` is y and `q` is x; taps vary `p`.
#[inline]
fn px_off<const VERT: bool>(w: i32, p: i32, q: i32, px: usize) -> usize {
    if VERT {
        ((p * w + q) as usize) * px
    } else {
        ((q * w + p) as usize) * px
    }
}

/// Geometry bundle for the specialized blur passes (plain data; keeps the
/// pass helpers under the clippy argument limit).
struct BlurDims {
    w: i32,
    h: i32,
    r: i32,
    px: usize,
}

// Unchecked per-pixel channel accessors for the bulk-validated blur path
// (Issue #6). SAFETY contract shared by all of them: the caller (`blur_pass`)
// has validated `src.len() >= w*h*px` and `dst.len() >= w*h*px` in bulk, and
// every offset handed here is a pixel offset within `[0, w*h*px)` produced by
// `px_off` with in-range coordinates, so each channel access stays inside the
// buffer. Channel order is A, R, G, B (AE-native; see `CH_*`).

/// Read one 8bpp pixel as `[i32; 4]` (A, R, G, B).
#[inline]
unsafe fn read_px8(b: &[u8], off: usize) -> [i32; 4] {
    // SAFETY: see the bulk-validation contract above; off + 4 <= b.len().
    [
        *b.get_unchecked(off + CH_A) as i32,
        *b.get_unchecked(off + CH_R) as i32,
        *b.get_unchecked(off + CH_G) as i32,
        *b.get_unchecked(off + CH_B) as i32,
    ]
}

/// Write one 8bpp pixel from channel sums (legacy rounded average,
/// `(sum + count/2) / count`, i32->u8 truncating cast preserved).
#[inline]
unsafe fn write_px8(b: &mut [u8], off: usize, sums: [i32; 4], count: i32, half: i32) {
    // SAFETY: see the bulk-validation contract above.
    *b.get_unchecked_mut(off + CH_A) = ((sums[0] + half) / count) as u8;
    *b.get_unchecked_mut(off + CH_R) = ((sums[1] + half) / count) as u8;
    *b.get_unchecked_mut(off + CH_G) = ((sums[2] + half) / count) as u8;
    *b.get_unchecked_mut(off + CH_B) = ((sums[3] + half) / count) as u8;
}

/// Unchecked little-endian u16 channel read.
#[inline]
unsafe fn get_u16_u(b: &[u8], off: usize) -> u16 {
    // SAFETY: off + 2 <= b.len() per the bulk-validation contract above.
    u16::from_le_bytes([*b.get_unchecked(off), *b.get_unchecked(off + 1)])
}

/// Unchecked little-endian u16 channel write.
#[inline]
unsafe fn set_u16_u(b: &mut [u8], off: usize, v: u16) {
    // SAFETY: off + 2 <= b.len() per the bulk-validation contract above.
    b.get_unchecked_mut(off..off + 2)
        .copy_from_slice(&v.to_le_bytes());
}

/// Read one 16bpp pixel as `[i32; 4]` (A, R, G, B).
#[inline]
unsafe fn read_px16(b: &[u8], off: usize) -> [i32; 4] {
    // SAFETY: see the bulk-validation contract above; off + 8 <= b.len().
    [
        get_u16_u(b, off + CH_A * 2) as i32,
        get_u16_u(b, off + CH_R * 2) as i32,
        get_u16_u(b, off + CH_G * 2) as i32,
        get_u16_u(b, off + CH_B * 2) as i32,
    ]
}

/// Write one 16bpp pixel from channel sums (legacy rounded average,
/// i32->u16 truncating cast preserved).
#[inline]
unsafe fn write_px16(b: &mut [u8], off: usize, sums: [i32; 4], count: i32, half: i32) {
    // SAFETY: see the bulk-validation contract above.
    set_u16_u(b, off + CH_A * 2, ((sums[0] + half) / count) as u16);
    set_u16_u(b, off + CH_R * 2, ((sums[1] + half) / count) as u16);
    set_u16_u(b, off + CH_G * 2, ((sums[2] + half) / count) as u16);
    set_u16_u(b, off + CH_B * 2, ((sums[3] + half) / count) as u16);
}

/// Unchecked little-endian f32 channel read.
#[inline]
unsafe fn get_f32_u(b: &[u8], off: usize) -> f32 {
    // SAFETY: off + 4 <= b.len() per the bulk-validation contract above.
    f32::from_le_bytes([
        *b.get_unchecked(off),
        *b.get_unchecked(off + 1),
        *b.get_unchecked(off + 2),
        *b.get_unchecked(off + 3),
    ])
}

/// Unchecked little-endian f32 channel write.
#[inline]
unsafe fn set_f32_u(b: &mut [u8], off: usize, v: f32) {
    // SAFETY: off + 4 <= b.len() per the bulk-validation contract above.
    b.get_unchecked_mut(off..off + 4)
        .copy_from_slice(&v.to_le_bytes());
}

/// Read one 32bpp pixel as `[f32; 4]` (A, R, G, B).
#[inline]
unsafe fn read_f32x4(b: &[u8], off: usize) -> [f32; 4] {
    // SAFETY: see the bulk-validation contract above; off + 16 <= b.len().
    [
        get_f32_u(b, off),
        get_f32_u(b, off + 4),
        get_f32_u(b, off + 8),
        get_f32_u(b, off + 12),
    ]
}

/// Write one 32bpp pixel from channel accumulators, dividing each by the
/// tap count (verbatim: one division per channel, no reciprocal multiply).
#[inline]
unsafe fn write_f32x4(b: &mut [u8], off: usize, acc: [f32; 4], cf: f32) {
    // SAFETY: see the bulk-validation contract above.
    for (k, a) in acc.iter().enumerate() {
        set_f32_u(b, off + k * 4, a / cf);
    }
}

/// Blur pass over tight intermediate buffers (dims w x h), radius `r`,
/// horizontal or vertical (edge-clamped box average, verbatim math).
///
/// Issue #6 / ADR-0005 optimization (byte-exact; golden-verified):
/// the per-tap bounds-checked slice access dominated the heavy loads
/// (up to -36% vs the legacy kernel in the quiet CI bench). This version:
/// - validates `src`/`dst` in bulk once and then uses localized unchecked
///   access (SAFETY comments on every helper; SUPERVISION.md 5.2),
/// - specializes per depth and direction once per pass (no per-pixel
///   `match depth`),
/// - splits border pixels (edge-clamped taps, verbatim clamped loop) from
///   interior pixels (no clamping needed; identical tap values in the
///   identical tap order),
/// - keeps the four channel accumulators together (`[f32;4]` / `[i32;4]`)
///   so the per-tap work vectorizes across channels. Channels are
///   independent accumulations, so this changes no operation order within
///   a channel — the f32 results stay bit-identical,
/// - uses a sliding-window sum for the integer depths (8/16bpp): integer
///   addition/subtraction is exact, so removing the outgoing tap and
///   adding the incoming tap yields the identical integer sum the legacy
///   per-tap loop accumulates (no rounding anywhere before the unchanged
///   `(sum + count/2) / count` division) — byte-identical results.
pub(crate) fn blur_pass(
    src: &[u8],
    dst: &mut [u8],
    w: i32,
    h: i32,
    r: i32,
    depth: u8,
    vertical: bool,
) {
    let px = crate::abi::pixel_size(depth).unwrap();
    let count = 2 * r + 1;
    // One-shot bulk bounds validation. The intermediate buffers are tight
    // (`dispatch_kernel` allocates exactly w*h*px), so a violation is an
    // internal bug; the panic is reported as AcStatus_PANIC by the FFI
    // boundary — the same observable behavior as the previous per-access
    // bounds checks.
    let plane = (w as usize)
        .checked_mul(h as usize)
        .and_then(|n| n.checked_mul(px))
        .expect("blur_pass: w*h*pixel_size overflow");
    assert!(
        src.len() >= plane && dst.len() >= plane,
        "blur_pass: intermediate buffer smaller than w*h*pixel_size"
    );
    if count <= 0 {
        // Legacy fallback: copy the input pixels (unreachable with the
        // contract radii, kept for parity).
        dst[..plane].copy_from_slice(&src[..plane]);
        return;
    }
    let half = count / 2;
    let dims = BlurDims { w, h, r, px };
    match (depth, vertical) {
        (8, false) => blur_int::<false, _, _>(
            src,
            dst,
            &dims,
            |s: &[u8], o: usize| unsafe { read_px8(s, o) },
            |d: &mut [u8], o: usize, sums: [i32; 4]| unsafe { write_px8(d, o, sums, count, half) },
        ),
        (8, true) => blur_int::<true, _, _>(
            src,
            dst,
            &dims,
            |s: &[u8], o: usize| unsafe { read_px8(s, o) },
            |d: &mut [u8], o: usize, sums: [i32; 4]| unsafe { write_px8(d, o, sums, count, half) },
        ),
        (16, false) => blur_int::<false, _, _>(
            src,
            dst,
            &dims,
            |s: &[u8], o: usize| unsafe { read_px16(s, o) },
            |d: &mut [u8], o: usize, sums: [i32; 4]| unsafe { write_px16(d, o, sums, count, half) },
        ),
        (16, true) => blur_int::<true, _, _>(
            src,
            dst,
            &dims,
            |s: &[u8], o: usize| unsafe { read_px16(s, o) },
            |d: &mut [u8], o: usize, sums: [i32; 4]| unsafe { write_px16(d, o, sums, count, half) },
        ),
        (_, false) => blur_f32::<false>(src, dst, &dims),
        (_, true) => blur_f32::<true>(src, dst, &dims),
    }
}

/// Integer box blur (depths 8/16), horizontal (`VERT == false`) or vertical.
/// Border pixels use the verbatim edge-clamped tap loop; interior pixels use
/// the exact sliding-window sum (see `blur_pass` for the byte-exactness
/// argument). `rd`/`wr` are the per-depth unchecked channel accessors.
fn blur_int<const VERT: bool, R, W>(src: &[u8], dst: &mut [u8], dims: &BlurDims, rd: R, wr: W)
where
    R: Fn(&[u8], usize) -> [i32; 4],
    W: Fn(&mut [u8], usize, [i32; 4]),
{
    let (w, h, r, px) = (dims.w, dims.h, dims.r, dims.px);
    let count = 2 * r + 1;
    let along = if VERT { h } else { w };
    let across = if VERT { w } else { h };
    let first = r; // first interior along-position (inclusive)
    let last = along - 1 - r; // last interior along-position (inclusive)
    for q in 0..across {
        // Running window sums; valid from `first` to `last`.
        let mut sums = [0i32; 4];
        for p in 0..along {
            if p >= first && p <= last {
                if p == first {
                    sums = [0i32; 4];
                    for t in 0..count {
                        let v = rd(src, px_off::<VERT>(w, first - r + t, q, px));
                        for k in 0..4 {
                            sums[k] += v[k];
                        }
                    }
                } else {
                    // Slide: drop the outgoing tap, add the incoming tap.
                    let out_v = rd(src, px_off::<VERT>(w, p - 1 - r, q, px));
                    let in_v = rd(src, px_off::<VERT>(w, p + r, q, px));
                    for k in 0..4 {
                        sums[k] += in_v[k] - out_v[k];
                    }
                }
                wr(dst, px_off::<VERT>(w, p, q, px), sums);
            } else {
                // Border: verbatim edge-clamped tap loop.
                let mut bsums = [0i32; 4];
                for i in -r..=r {
                    let tp = c_max_i(0, c_min_i(along - 1, p + i));
                    let v = rd(src, px_off::<VERT>(w, tp, q, px));
                    for k in 0..4 {
                        bsums[k] += v[k];
                    }
                }
                wr(dst, px_off::<VERT>(w, p, q, px), bsums);
            }
        }
    }
}

/// 32bpp box blur, horizontal (`VERT == false`) or vertical. Per-pixel tap
/// accumulation in tap order i = -r..=r with the four channel accumulators
/// together (no reassociation within a channel — bit-identical to the legacy
/// loop; see `blur_pass`).
fn blur_f32<const VERT: bool>(src: &[u8], dst: &mut [u8], dims: &BlurDims) {
    let (w, h, r, px) = (dims.w, dims.h, dims.r, dims.px);
    let count = 2 * r + 1;
    let cu = count as usize;
    let along = if VERT { h } else { w };
    let across = if VERT { w } else { h };
    let tap_stride = if VERT { w as usize * px } else { px };
    let first = r;
    let last = along - 1 - r;
    let cf = count as f32;
    for q in 0..across {
        for p in 0..along {
            let mut acc = [0f32; 4];
            if p >= first && p <= last {
                // Interior: contiguous (H) / row-strided (V) taps, no
                // clamping; identical values in the identical tap order.
                let base = px_off::<VERT>(w, p - r, q, px);
                for t in 0..cu {
                    // SAFETY: bulk-validated by blur_pass; base +
                    // (count-1)*tap_stride is the last tap, in plane.
                    let v = unsafe { read_f32x4(src, base + t * tap_stride) };
                    for k in 0..4 {
                        acc[k] += v[k];
                    }
                }
            } else {
                // Border: verbatim edge-clamped tap loop.
                for i in -r..=r {
                    let tp = c_max_i(0, c_min_i(along - 1, p + i));
                    // SAFETY: tp clamped to [0, along); bulk-validated.
                    let v = unsafe { read_f32x4(src, px_off::<VERT>(w, tp, q, px)) };
                    for k in 0..4 {
                        acc[k] += v[k];
                    }
                }
            }
            // SAFETY: pixel offset in plane; bulk-validated by blur_pass.
            unsafe { write_f32x4(dst, px_off::<VERT>(w, p, q, px), acc, cf) };
        }
    }
}

/// Legacy `BlendInfo` shared state.
pub(crate) struct BlendCtx<'a> {
    pub input: &'a crate::abi::ValidatedPair,
    pub glow: &'a [u8],
    pub ds_w: i32,
    pub ds_h: i32,
    pub factor: i32,
    pub strength: f32,
    pub tint_r: f32,
    pub tint_g: f32,
    pub tint_b: f32,
}

/// Blend pass: writes the overlap of the input and output worlds (legacy
/// iterate semantics); everything outside stays untouched.
///
/// SAFETY: `input` must be a validated buffer pair; `glow` must be sized
/// `ds_w * ds_h * pixel_size(depth)`.
pub(crate) unsafe fn blend_pass(cx: &BlendCtx) {
    let depth = cx.input.depth();
    let px = crate::abi::pixel_size(depth).unwrap();
    let w = c_min_i(cx.input.input.width, cx.input.output.width);
    let h = c_min_i(cx.input.input.height, cx.input.output.height);
    let in_ptr = cx.input.input.ptr;
    let in_rb = cx.input.input.row_bytes;
    let out_ptr = cx.input.output.ptr;
    let out_rb = cx.input.output.row_bytes;

    for y in 0..h {
        for x in 0..w {
            // Legacy BlendScreen8 guards factor <= 0 (per-pixel, effectively
            // max(1, factor)); 16/F have no guard but factor >= 1 in contract.
            let factor = if cx.factor <= 0 { 1 } else { cx.factor };
            let gx = c_min_i(cx.ds_w - 1, x / factor);
            let gy = c_min_i(cx.ds_h - 1, y / factor);
            let goff = (gy * cx.ds_w + gx) as usize * px;
            // SAFETY: (x, y) < overlap of the two validated geometries.
            let in_off = y as usize * in_rb + x as usize * px;
            let out_off = y as usize * out_rb + x as usize * px;
            match depth {
                8 => {
                    let ia = unsafe { *in_ptr.add(in_off + CH_A) };
                    let ir = unsafe { *in_ptr.add(in_off + CH_R) } as f32 / 255.0;
                    let ig = unsafe { *in_ptr.add(in_off + CH_G) } as f32 / 255.0;
                    let ib = unsafe { *in_ptr.add(in_off + CH_B) } as f32 / 255.0;
                    let gr = (cx.glow[goff + CH_R] as f32 / 255.0) * cx.strength * cx.tint_r;
                    let gg = (cx.glow[goff + CH_G] as f32 / 255.0) * cx.strength * cx.tint_g;
                    let gb = (cx.glow[goff + CH_B] as f32 / 255.0) * cx.strength * cx.tint_b;
                    unsafe {
                        *out_ptr.add(out_off + CH_R) = cast_u8(screen_blend(ir, gr) * 255.0);
                        *out_ptr.add(out_off + CH_G) = cast_u8(screen_blend(ig, gg) * 255.0);
                        *out_ptr.add(out_off + CH_B) = cast_u8(screen_blend(ib, gb) * 255.0);
                        *out_ptr.add(out_off + CH_A) = ia;
                    }
                }
                16 => {
                    let ip = unsafe { in_ptr.add(in_off) as *const u16 };
                    let op = unsafe { out_ptr.add(out_off) as *mut u16 };
                    let ia = unsafe { *ip.add(CH_A) };
                    let ir = unsafe { *ip.add(CH_R) } as f32 / 32768.0;
                    let ig = unsafe { *ip.add(CH_G) } as f32 / 32768.0;
                    let ib = unsafe { *ip.add(CH_B) } as f32 / 32768.0;
                    let gd = |k: usize| get_u16(cx.glow, goff + k * 2) as f32 / 32768.0;
                    let gr = gd(CH_R) * cx.strength * cx.tint_r;
                    let gg = gd(CH_G) * cx.strength * cx.tint_g;
                    let gb = gd(CH_B) * cx.strength * cx.tint_b;
                    unsafe {
                        *op.add(CH_R) = cast_u16(screen_blend(ir, gr) * 32768.0);
                        *op.add(CH_G) = cast_u16(screen_blend(ig, gg) * 32768.0);
                        *op.add(CH_B) = cast_u16(screen_blend(ib, gb) * 32768.0);
                        *op.add(CH_A) = ia;
                    }
                }
                _ => {
                    let ip = unsafe { in_ptr.add(in_off) as *const f32 };
                    let op = unsafe { out_ptr.add(out_off) as *mut f32 };
                    let ia = unsafe { *ip.add(CH_A) };
                    // User requirement preserved: clamp base to display range
                    // so HDR input cannot go negative in screen blending.
                    let in_r = c_min_f(1.0, c_max_f(0.0, unsafe { *ip.add(CH_R) }));
                    let in_g = c_min_f(1.0, c_max_f(0.0, unsafe { *ip.add(CH_G) }));
                    let in_b = c_min_f(1.0, c_max_f(0.0, unsafe { *ip.add(CH_B) }));
                    let gd = |k: usize| get_f32(cx.glow, goff + k * 4);
                    let r = screen_blend(in_r, gd(CH_R) * cx.strength * cx.tint_r);
                    let g = screen_blend(in_g, gd(CH_G) * cx.strength * cx.tint_g);
                    let b = screen_blend(in_b, gd(CH_B) * cx.strength * cx.tint_b);
                    // Hard clamp to display white.
                    let r = c_min_f(1.0, c_max_f(0.0, r));
                    let g = c_min_f(1.0, c_max_f(0.0, g));
                    let b = c_min_f(1.0, c_max_f(0.0, b));
                    unsafe {
                        *op.add(CH_R) = r;
                        *op.add(CH_G) = g;
                        *op.add(CH_B) = b;
                        *op.add(CH_A) = ia;
                    }
                }
            }
        }
    }
}
