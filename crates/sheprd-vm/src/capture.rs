//! Full-size frame capture from a guest's shared `IOSurface`.
//!
//! Reads the latest `IOSurface` sent by `sheprd-vm` at its native pixel
//! dimensions, ignoring the alpha byte because a guest's framebuffer leaves
//! alpha unset. Standard 32-bit surfaces are copied directly under a read-only
//! `IOSurfaceLock`; other pixel formats (such as 10-bit or YUV) fall back to
//! CoreImage.
#![allow(unsafe_code)]

use objc2::{
    class,
    encode::{Encoding, RefEncode},
    msg_send,
    rc::{Retained, autoreleasepool},
    runtime::AnyObject,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use std::ffi::{c_int, c_void};

/// Largest side accepted when capturing a frame, guarding against malformed
/// surfaces. Matches 16K screens comfortably.
const MAX_SIDE: u32 = 16_384;

/// `kIOSurfaceLockReadOnly`
const IO_SURFACE_LOCK_READ_ONLY: u32 = 0x0000_0001;

const FMT_BGRA: u32 = u32::from_be_bytes(*b"BGRA");
const FMT_RGBA: u32 = u32::from_be_bytes(*b"RGBA");
const FMT_ARGB: u32 = u32::from_be_bytes(*b"ARGB");
const FMT_ABGR: u32 = u32::from_be_bytes(*b"ABGR");

#[repr(C)]
struct IoSurface {
    _private: [u8; 0],
}

// SAFETY: Matches Apple's `IOSurfaceRef` (`struct __IOSurface *`) Objective-C
// type encoding for `+[CIImage imageWithIOSurface:]`.
unsafe impl RefEncode for IoSurface {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("__IOSurface", &[]));
}

#[repr(C)]
struct CgColorSpace {
    _private: [u8; 0],
}

// SAFETY: Matches Apple's `CGColorSpaceRef` (`struct CGColorSpace *`)
// Objective-C type encoding for `-[CIContext render:toBitmap:...]`.
unsafe impl RefEncode for CgColorSpace {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("CGColorSpace", &[]));
}

#[link(name = "IOSurface", kind = "framework")]
unsafe extern "C" {
    fn IOSurfaceLock(surface: *const IoSurface, options: u32, seed: *mut u32) -> i32;
    fn IOSurfaceUnlock(surface: *const IoSurface, options: u32, seed: *mut u32) -> i32;
    fn IOSurfaceGetBaseAddress(surface: *const IoSurface) -> *const u8;
    fn IOSurfaceGetBytesPerRow(surface: *const IoSurface) -> usize;
    fn IOSurfaceGetPixelFormat(surface: *const IoSurface) -> u32;
}

#[link(name = "CoreImage", kind = "framework")]
unsafe extern "C" {
    static kCIFormatRGBA8: c_int;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    static kCGColorSpaceSRGB: *const c_void;
    fn CGColorSpaceCreateWithName(name: *const c_void) -> *mut CgColorSpace;
    fn CGColorSpaceRelease(space: *mut CgColorSpace);
}

struct ColorSpace(*mut CgColorSpace);

impl ColorSpace {
    fn srgb() -> Option<Self> {
        // SAFETY: `kCGColorSpaceSRGB` is a CoreGraphics constant name, and
        // `CGColorSpaceCreateWithName` returns an owned reference or null.
        let raw = unsafe { CGColorSpaceCreateWithName(kCGColorSpaceSRGB) };
        (!raw.is_null()).then_some(Self(raw))
    }

    fn as_ptr(&self) -> *const CgColorSpace {
        self.0.cast_const()
    }
}

impl Drop for ColorSpace {
    fn drop(&mut self) {
        // SAFETY: `self.0` was created by `CGColorSpaceCreateWithName`.
        unsafe { CGColorSpaceRelease(self.0) };
    }
}

struct ReadLock {
    surface: *const IoSurface,
}

impl ReadLock {
    fn acquire(surface: *const IoSurface) -> Option<Self> {
        // SAFETY: `surface` is a live `IOSurfaceRef` for the duration of the lock.
        let status =
            unsafe { IOSurfaceLock(surface, IO_SURFACE_LOCK_READ_ONLY, std::ptr::null_mut()) };
        (status == 0).then_some(Self { surface })
    }
}

impl Drop for ReadLock {
    fn drop(&mut self) {
        // SAFETY: Matches the successful `IOSurfaceLock` in `acquire`.
        unsafe {
            IOSurfaceUnlock(
                self.surface,
                IO_SURFACE_LOCK_READ_ONLY,
                std::ptr::null_mut(),
            );
        }
    }
}

/// A retained guest `IOSurface` ready to be rendered into pixels off the UI
/// thread.
pub struct SurfaceFrame {
    surface: Retained<AnyObject>,
    width: u32,
    height: u32,
}

// SAFETY: `IOSurface` is a kernel-backed CoreFoundation object whose reference
// counting and read-only pixel reads are safe across threads.
unsafe impl Send for SurfaceFrame {}

/// Full-size top-down opaque RGB8 pixels read from a guest's `IOSurface`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapturedFrame {
    pub width: u32,
    pub height: u32,
    /// Packed `RGB8` bytes (`width * height * 3`), top row first.
    pub rgb: Vec<u8>,
}

impl SurfaceFrame {
    /// Retains `surface` if it is a valid non-empty `IOSurface`.
    pub(crate) fn from_surface(surface: &AnyObject) -> Option<Self> {
        if !crate::xpc::is_surface(surface) {
            return None;
        }
        // SAFETY: `is_surface` verified this object is an `IOSurface`.
        let (width, height): (isize, isize) =
            unsafe { (msg_send![surface, width], msg_send![surface, height]) };
        let width = u32::try_from(width).ok()?;
        let height = u32::try_from(height).ok()?;
        if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
            return None;
        }
        Some(Self {
            surface: crate::xpc::keep(surface),
            width,
            height,
        })
    }

    /// Native pixel dimensions of the captured surface.
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Reads the `IOSurface` into top-down opaque RGB8 pixels. Safe to run on a
    /// background thread.
    pub fn into_rgb(self) -> Option<CapturedFrame> {
        if let Some(frame) = self.read_packed_32bit() {
            return Some(frame);
        }
        self.render_via_core_image()
    }

    /// Fast path for 32-bit 8bpc surfaces (`BGRA`, `RGBA`, `ARGB`, `ABGR`):
    /// reads top-down linear bytes directly and ignores the alpha channel, so a
    /// guest framebuffer that leaves alpha=0 still captures intact colors.
    fn read_packed_32bit(&self) -> Option<CapturedFrame> {
        let surface_ptr = (&*self.surface as *const AnyObject).cast::<IoSurface>();
        // SAFETY: `self.surface` is a live `IOSurface`.
        let format = unsafe { IOSurfaceGetPixelFormat(surface_ptr) };
        let channels: [usize; 3] = match format {
            FMT_BGRA => [2, 1, 0],
            FMT_RGBA => [0, 1, 2],
            FMT_ARGB => [1, 2, 3],
            FMT_ABGR => [3, 2, 1],
            _ => return None,
        };
        let width = usize::try_from(self.width).ok()?;
        let height = usize::try_from(self.height).ok()?;
        let min_row_bytes = width.checked_mul(4)?;
        let total_rgb = width.checked_mul(height)?.checked_mul(3)?;

        let _lock = ReadLock::acquire(surface_ptr)?;
        // SAFETY: Surface is read-locked; base address and bytes-per-row are
        // valid until `_lock` drops.
        let (base, bytes_per_row) = unsafe {
            (
                IOSurfaceGetBaseAddress(surface_ptr),
                IOSurfaceGetBytesPerRow(surface_ptr),
            )
        };
        if base.is_null() || bytes_per_row < min_row_bytes {
            return None;
        }
        let total_src = bytes_per_row.checked_mul(height)?;
        // SAFETY: `base` points to `bytes_per_row * height` readable bytes while
        // `_lock` is held.
        let src = unsafe { std::slice::from_raw_parts(base, total_src) };
        let mut rgb = Vec::with_capacity(total_rgb);
        for row in src.chunks_exact(bytes_per_row).take(height) {
            for pixel in row[..min_row_bytes].as_chunks::<4>().0 {
                rgb.push(pixel[channels[0]]);
                rgb.push(pixel[channels[1]]);
                rgb.push(pixel[channels[2]]);
            }
        }
        Some(CapturedFrame {
            width: self.width,
            height: self.height,
            rgb,
        })
    }

    /// Fallback for non-8bpc formats (10-bit HDR, YUV, etc.) via CoreImage.
    fn render_via_core_image(&self) -> Option<CapturedFrame> {
        let width = usize::try_from(self.width).ok()?;
        let height = usize::try_from(self.height).ok()?;
        let row_bytes = width.checked_mul(4)?;
        let total_rgba = row_bytes.checked_mul(height)?;
        let total_rgb = width.checked_mul(height)?.checked_mul(3)?;
        let color_space = ColorSpace::srgb()?;
        let mut rgba = vec![0u8; total_rgba];
        let bounds = CGRect::new(
            CGPoint::ZERO,
            CGSize::new(f64::from(self.width), f64::from(self.height)),
        );
        let ok = autoreleasepool(|_| {
            // SAFETY: `self.surface` is a live `IOSurface`; `CIImage` and
            // `CIContext` are standard CoreImage classes; `rgba` has exact size
            // `row_bytes * height` for `kCIFormatRGBA8` over `bounds`.
            unsafe {
                let surface_ptr = (&*self.surface as *const AnyObject).cast::<IoSurface>();
                let image: Option<Retained<AnyObject>> =
                    msg_send![class!(CIImage), imageWithIOSurface: surface_ptr];
                let Some(image) = image else {
                    return false;
                };
                let opaque: Retained<AnyObject> =
                    msg_send![&*image, imageBySettingAlphaOneInExtent: bounds];
                let context: Retained<AnyObject> = msg_send![class!(CIContext), context];
                let () = msg_send![
                    &*context,
                    render: &*opaque,
                    toBitmap: rgba.as_mut_ptr().cast::<c_void>(),
                    rowBytes: row_bytes as isize,
                    bounds: bounds,
                    format: kCIFormatRGBA8,
                    colorSpace: color_space.as_ptr()
                ];
                true
            }
        });
        if !ok {
            return None;
        }
        // `CIContext::render:toBitmap:` writes top-down RGBA8; pack RGB8.
        let mut rgb = Vec::with_capacity(total_rgb);
        for row in rgba.chunks_exact(row_bytes) {
            for pixel in row.as_chunks::<4>().0 {
                rgb.extend_from_slice(&pixel[..3]);
            }
        }
        Some(CapturedFrame {
            width: self.width,
            height: self.height,
            rgb,
        })
    }
}

#[cfg(test)]
mod tests;
