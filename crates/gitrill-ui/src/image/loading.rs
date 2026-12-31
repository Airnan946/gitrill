//! Probe dimensions and reserve the pair's peak RGBA cache before decoding.
use std::io::Cursor;
use std::sync::atomic::{AtomicUsize, Ordering};

use cpui::Bitmap;
use image_webp::WebPDecoder;
use zune_jpeg::{JpegDecoder, zune_core::bytestream::ZCursor};

use super::ImagePair;

const PAIR_LIMIT: usize = 128 * 1024 * 1024;
const TOTAL_LIMIT: usize = 256 * 1024 * 1024;
static RESERVED: AtomicUsize = AtomicUsize::new(0);

type Size = (u32, u32);

#[derive(Debug, PartialEq, Eq)]
pub enum ImageError {
    Invalid,
    Limit,
    Cancelled,
}

/// Covers both sources plus the displayed and in-flight composites. Decoder
/// scratch space, encoded files and CPUI's own rendering buffers are separate.
#[derive(Debug)]
pub(super) struct Reservation {
    bytes: usize,
    counter: &'static AtomicUsize,
}

fn rgba_bytes((width, height): Size) -> Result<usize, ImageError> {
    if width == 0 || height == 0 {
        return Err(ImageError::Invalid);
    }
    (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .filter(|&bytes| bytes <= PAIR_LIMIT)
        .ok_or(ImageError::Limit)
}

fn cache_bytes(old: Option<Size>, new: Option<Size>) -> Result<usize, ImageError> {
    let left = old.map(rgba_bytes).transpose()?.unwrap_or_default();
    let right = new.map(rgba_bytes).transpose()?.unwrap_or_default();
    let bytes = left + right + if old == new { 2 * left } else { 0 };
    if bytes > PAIR_LIMIT {
        return Err(ImageError::Limit);
    }
    Ok(bytes)
}

impl Reservation {
    fn acquire(bytes: usize, counter: &'static AtomicUsize) -> Result<Self, ImageError> {
        #[allow(deprecated, reason = "Rust 1.89 predates AtomicUsize::try_update")]
        counter
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |total| {
                total.checked_add(bytes).filter(|&n| n <= TOTAL_LIMIT)
            })
            .map_err(|_| ImageError::Limit)?;
        Ok(Self { bytes, counter })
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        self.counter.fetch_sub(self.bytes, Ordering::Relaxed);
    }
}

fn dimensions(data: &[u8]) -> Result<Size, ImageError> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        cpui_render::png::extent(data)
            .map(|(w, h, _)| (w, h))
            .ok_or(ImageError::Invalid)
    } else if data.starts_with(&[0xff, 0xd8, 0xff]) {
        let mut decoder = JpegDecoder::new(ZCursor::new(data));
        decoder.decode_headers().map_err(|_| ImageError::Invalid)?;
        let info = decoder.info().ok_or(ImageError::Invalid)?;
        Ok((u32::from(info.width), u32::from(info.height)))
    } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        WebPDecoder::new(Cursor::new(data))
            .map(|decoder| decoder.dimensions())
            .map_err(|_| ImageError::Invalid)
    } else {
        Err(ImageError::Invalid)
    }
}

fn decode(data: &[u8], expected: Size) -> Result<Bitmap, ImageError> {
    let bitmap = if data.starts_with(b"\x89PNG") {
        let (w, h, rgba) = cpui_render::png::decode(data, rgba_bytes(expected)? / 4)
            .map_err(|_| ImageError::Invalid)?;
        Bitmap::from_rgba(w, h, rgba).ok_or(ImageError::Invalid)?
    } else if data.starts_with(&[0xff, 0xd8]) {
        Bitmap::from_jpeg(data).map_err(|_| ImageError::Invalid)?
    } else {
        Bitmap::from_webp(data).map_err(|_| ImageError::Invalid)?
    };
    if bitmap.size() != expected {
        return Err(ImageError::Invalid);
    }
    Ok(bitmap)
}

impl ImagePair {
    /// Call on a background thread. Both headers must fit before either decode starts.
    pub fn decode(
        old: Option<&[u8]>,
        new: Option<&[u8]>,
        cancelled: impl Fn() -> bool,
    ) -> Result<Self, ImageError> {
        let check = || {
            if cancelled() {
                Err(ImageError::Cancelled)
            } else {
                Ok(())
            }
        };
        check()?;
        let left = old.map(dimensions).transpose()?;
        let right = new.map(dimensions).transpose()?;
        let reservation = Reservation::acquire(cache_bytes(left, right)?, &RESERVED)?;
        check()?;
        let old = old
            .zip(left)
            .map(|(data, size)| decode(data, size))
            .transpose()?;
        check()?;
        let new = new
            .zip(right)
            .map(|(data, size)| decode(data, size))
            .transpose()?;
        check()?;
        Ok(Self::from_reserved(old, new, reservation))
    }

    /// Adopt bitmaps decoded by an external caller under the same cache budget.
    pub fn try_new(old: Option<Bitmap>, new: Option<Bitmap>) -> Result<Self, ImageError> {
        let bytes = cache_bytes(
            old.as_ref().map(Bitmap::size),
            new.as_ref().map(Bitmap::size),
        )?;
        Ok(Self::from_reserved(
            old,
            new,
            Reservation::acquire(bytes, &RESERVED)?,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_budget_includes_displayed_and_pending_composites() {
        let large = Some((4096, 4096));
        assert_eq!(cache_bytes(large, large), Err(ImageError::Limit));
        assert_eq!(cache_bytes(large, None), Ok(64 * 1024 * 1024));
        assert_eq!(cache_bytes(large, Some((4096, 2048))), Ok(96 * 1024 * 1024));
        assert_eq!(
            cache_bytes(Some((4096, 2048)), Some((4096, 2048))),
            Ok(PAIR_LIMIT)
        );
        assert_eq!(rgba_bytes((u32::MAX, u32::MAX)), Err(ImageError::Limit));
        assert_eq!(rgba_bytes((0, 1)), Err(ImageError::Invalid));
    }

    #[test]
    fn dropping_a_reservation_releases_global_capacity() {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let first = Reservation::acquire(PAIR_LIMIT, &COUNTER).unwrap();
        let second = Reservation::acquire(PAIR_LIMIT, &COUNTER).unwrap();
        assert_eq!(
            Reservation::acquire(1, &COUNTER).unwrap_err(),
            ImageError::Limit
        );
        drop(first);
        let third = Reservation::acquire(1, &COUNTER).unwrap();
        drop((second, third));
        assert_eq!(COUNTER.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn webp_and_png_retain_the_same_pixels_after_preflight() {
        let rgba = [255, 10, 40, 255, 0, 50, 60, 100];
        let png = cpui_render::png::encode(2, 1, &rgba);
        let mut webp = Vec::new();
        image_webp::WebPEncoder::new(&mut webp)
            .encode(&rgba, 2, 1, image_webp::ColorType::Rgba8)
            .unwrap();
        let pair = ImagePair::decode(Some(&png), Some(&webp), || false).unwrap();
        assert_eq!(pair.inputs.old.as_ref().unwrap().rgba(), rgba);
        assert_eq!(pair.inputs.new.as_ref().unwrap().rgba(), rgba);
    }

    #[test]
    fn rejects_oversized_headers_before_decoding_either_side() {
        let mut png = cpui_render::png::encode(1, 1, &[10, 20, 30, 255]);
        let pair = ImagePair::decode(None, Some(&png), || false).unwrap();
        assert_eq!(pair.inputs.new.as_ref().unwrap().rgba(), &[10, 20, 30, 255]);
        png[16..20].copy_from_slice(&4096_u32.to_be_bytes());
        png[20..24].copy_from_slice(&4096_u32.to_be_bytes());
        assert_eq!(
            ImagePair::decode(Some(&png), Some(&png), || false).unwrap_err(),
            ImageError::Limit
        );
        assert_eq!(
            ImagePair::decode(Some(&png), None, || true).unwrap_err(),
            ImageError::Cancelled
        );
        for malformed in [&b"RIFF....WEBP"[..], &[0xff, 0xd8, 0xff], b"\x89PNG"] {
            assert_eq!(
                ImagePair::decode(Some(malformed), None, || false).unwrap_err(),
                ImageError::Invalid
            );
        }
    }
}
