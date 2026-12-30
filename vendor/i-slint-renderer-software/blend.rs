// Opti: a colour or a row of pixels laid over 0xAARRGGBB pixels, four at a time. Every pixel is the same as
// from `TargetPixel::blend` of `PremultipliedRgbaColor`.

use super::PremultipliedRgbaColor;

/// `v / 255` of a product of two bytes.
#[inline(always)]
fn div255(v: u32) -> u32 {
    (v + 1 + (v >> 8)) >> 8
}

/// One pixel: `over` — premultiplied, in the same order of bytes.
#[inline(always)]
pub fn argb(under: u32, over: u32) -> u32 {
    let alpha = over >> 24;
    let rest = 255 - alpha;
    let part = |shift: u32| div255((under >> shift & 0xff) * rest) << shift;
    let a = under >> 24;
    ((a + alpha - div255(a * alpha)) << 24)
        | (part(16) | part(8) | part(0)).wrapping_add(over & 0xff_ffff) & 0xff_ffff
}

#[cfg(any(target_arch = "x86_64", all(target_arch = "x86", target_feature = "sse2")))]
mod wide {
    #[cfg(target_arch = "x86")]
    use core::arch::x86::*;
    #[cfg(target_arch = "x86_64")]
    use core::arch::x86_64::*;

    pub const STEP: usize = 4;

    /// Two pixels with a byte in every 16 bits: `over` on `under`.
    #[inline(always)]
    fn two(under: __m128i, over: __m128i) -> __m128i {
        // SAFETY: SSE2 is there on this target.
        unsafe {
            let top = _mm_set_epi16(-1, 0, 0, 0, -1, 0, 0, 0);
            let alpha = _mm_shufflehi_epi16::<0xff>(_mm_shufflelo_epi16::<0xff>(over));
            // The colours are multiplied by what the colour above lets through, the alpha by its alpha.
            let rest = _mm_sub_epi16(_mm_set1_epi16(255), alpha);
            let by = _mm_or_si128(_mm_and_si128(top, alpha), _mm_andnot_si128(top, rest));
            let v = _mm_mullo_epi16(under, by);
            let v = _mm_add_epi16(_mm_add_epi16(v, _mm_set1_epi16(1)), _mm_srli_epi16::<8>(v));
            let part = _mm_srli_epi16::<8>(v);
            // over + part, for the alpha: over + under - part.
            let signed = _mm_sub_epi16(_mm_xor_si128(part, top), top);
            _mm_add_epi16(_mm_add_epi16(over, signed), _mm_and_si128(top, under))
        }
    }

    #[inline(always)]
    fn four(under: __m128i, over: __m128i) -> __m128i {
        // SAFETY: as above.
        unsafe {
            let zero = _mm_setzero_si128();
            _mm_packus_epi16(
                two(_mm_unpacklo_epi8(under, zero), _mm_unpacklo_epi8(over, zero)),
                two(_mm_unpackhi_epi8(under, zero), _mm_unpackhi_epi8(over, zero)),
            )
        }
    }

    #[inline(always)]
    pub fn color(under: &mut [u32; STEP], over: u32) {
        // SAFETY: as above; the array is read and written whole.
        unsafe {
            let at = under.as_mut_ptr().cast::<__m128i>();
            _mm_storeu_si128(at, four(_mm_loadu_si128(at), _mm_set1_epi32(over as i32)));
        }
    }

    /// `over` — red, green, blue, alpha.
    #[inline(always)]
    pub fn pixels(under: &mut [u32; STEP], over: &[u8; STEP * 4]) {
        // SAFETY: as above.
        unsafe {
            let at = under.as_mut_ptr().cast::<__m128i>();
            let o = _mm_loadu_si128(over.as_ptr().cast());
            let red_blue = _mm_and_si128(o, _mm_set1_epi32(0x00ff_00ff));
            let swapped = _mm_or_si128(_mm_slli_epi32::<16>(red_blue), _mm_srli_epi32::<16>(red_blue));
            let o = _mm_or_si128(swapped, _mm_andnot_si128(_mm_set1_epi32(0x00ff_00ff), o));
            _mm_storeu_si128(at, four(_mm_loadu_si128(at), o));
        }
    }
}

#[cfg(not(any(target_arch = "x86_64", all(target_arch = "x86", target_feature = "sse2"))))]
mod wide {
    pub const STEP: usize = 4;

    #[inline(always)]
    pub fn color(under: &mut [u32; STEP], over: u32) {
        under.iter_mut().for_each(|u| *u = super::argb(*u, over));
    }

    #[inline(always)]
    pub fn pixels(under: &mut [u32; STEP], over: &[u8; STEP * 4]) {
        for (u, o) in under.iter_mut().zip(over.chunks_exact(4)) {
            *u = super::argb(*u, super::pack([o[0], o[1], o[2], o[3]]));
        }
    }
}

#[inline(always)]
fn pack([r, g, b, a]: [u8; 4]) -> u32 {
    u32::from_be_bytes([a, r, g, b])
}

/// The colour over every pixel.
pub fn argb_slice(under: &mut [u32], over: PremultipliedRgbaColor) {
    let over = pack([over.red, over.green, over.blue, over.alpha]);
    let (fours, rest) = under.as_chunks_mut::<{ wide::STEP }>();
    fours.iter_mut().for_each(|u| wide::color(u, over));
    rest.iter_mut().for_each(|u| *u = argb(*u, over));
}

/// A row of premultiplied RGBA pixels over as many pixels.
pub fn argb_row(under: &mut [u32], over: &[u8]) {
    let (fours, rest) = under.as_chunks_mut::<{ wide::STEP }>();
    let (over_fours, over_rest) = over.as_chunks::<{ wide::STEP * 4 }>();
    fours.iter_mut().zip(over_fours).for_each(|(u, o)| wide::pixels(u, o));
    for (u, o) in rest.iter_mut().zip(over_rest.chunks_exact(4)) {
        *u = argb(*u, pack([o[0], o[1], o[2], o[3]]));
    }
}

#[cfg(test)]
mod tests {
    use super::super::TargetPixel;
    use super::*;
    use alloc::vec::Vec;

    fn plain(under: u32, over: PremultipliedRgbaColor) -> u32 {
        let [alpha, red, green, blue] = under.to_be_bytes();
        let mut p = PremultipliedRgbaColor { red, green, blue, alpha };
        p.blend(over);
        pack([p.red, p.green, p.blue, p.alpha])
    }

    /// Every pair of a byte below and an alpha above, with other bytes around them.
    #[test]
    fn four_pixels_at_once_are_the_same_as_one_by_one() {
        for alpha in 0..=255u8 {
            let of = |v: u32| (v * u32::from(alpha) / 255) as u8;
            let over = PremultipliedRgbaColor { red: of(255), green: of(97), blue: of(3), alpha };
            let under: Vec<u32> = (0..=258u32)
                .map(|v| {
                    let v = v as u8;
                    pack([v, 255 - v, v.wrapping_mul(7), if v % 3 == 0 { v } else { 255 }])
                })
                .collect();
            let wanted: Vec<u32> = under.iter().map(|&u| plain(u, over)).collect();
            let mut got = under.clone();
            argb_slice(&mut got, over);
            assert_eq!(got, wanted, "{alpha}");
            let row: Vec<u8> = [over.red, over.green, over.blue, over.alpha].repeat(under.len());
            let mut got = under;
            argb_row(&mut got, &row);
            assert_eq!(got, wanted, "{alpha}");
        }
    }

    #[test]
    fn a_row_keeps_its_pixels_in_order() {
        let over: Vec<u8> = (0..11u8).flat_map(|i| [i * 9, i * 5, i, i * 20]).collect();
        let under: Vec<u32> = (0..11).map(|i| 0xff10_2030 + i * 0x01_0203).collect();
        let wanted: Vec<u32> = under
            .iter()
            .zip(over.chunks_exact(4))
            .map(|(&u, o)| plain(u, PremultipliedRgbaColor { red: o[0], green: o[1], blue: o[2], alpha: o[3] }))
            .collect();
        let mut got = under;
        argb_row(&mut got, &over);
        assert_eq!(got, wanted);
    }
}
