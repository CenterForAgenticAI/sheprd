#![allow(unsafe_code)]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use super::*;
use objc2::{rc::Retained, runtime::AnyObject};
use objc2_foundation::{NSDictionary, NSNumber, ns_string};
use std::ffi::c_void;

#[link(name = "IOSurface", kind = "framework")]
unsafe extern "C" {
    fn IOSurfaceCreate(properties: *const c_void) -> *mut c_void;
}

/// Creates a 2x2 BGRA8 `IOSurface` whose pixels have alpha = 0 (as a guest
/// framebuffer often leaves it):
/// - top-left (x=0, y=0): pure red
/// - top-right (x=1, y=0): pure green
/// - bottom-left (x=0, y=1): pure blue
/// - bottom-right (x=1, y=1): white
fn make_bgra_surface() -> Retained<AnyObject> {
    let width = NSNumber::new_i32(2);
    let height = NSNumber::new_i32(2);
    let bpe = NSNumber::new_i32(4);
    let format = NSNumber::new_u32(u32::from_be_bytes(*b"BGRA"));
    let keys = [
        ns_string!("IOSurfaceWidth"),
        ns_string!("IOSurfaceHeight"),
        ns_string!("IOSurfaceBytesPerElement"),
        ns_string!("IOSurfacePixelFormat"),
    ];
    let values: [&AnyObject; 4] = [&width, &height, &bpe, &format];
    let dict = NSDictionary::from_slices(&keys, &values);
    let raw = unsafe { IOSurfaceCreate((&*dict as *const NSDictionary<_, _>).cast()) };
    assert!(!raw.is_null(), "IOSurfaceCreate returned null");
    let surface: Retained<AnyObject> = unsafe { Retained::from_raw(raw.cast()) }.unwrap();

    let surface_ptr = (&*surface as *const AnyObject).cast::<IoSurface>();
    let status = unsafe { IOSurfaceLock(surface_ptr, 0, std::ptr::null_mut()) };
    assert_eq!(status, 0);
    let base = unsafe { IOSurfaceGetBaseAddress(surface_ptr).cast_mut() };
    let stride = unsafe { IOSurfaceGetBytesPerRow(surface_ptr) };
    assert!(!base.is_null() && stride >= 8);

    // IOSurface memory is top-down BGRA (B, G, R, A). Leave alpha = 0!
    unsafe {
        // Row 0 (top): red at x=0, green at x=1.
        let row0 = std::slice::from_raw_parts_mut(base, 8);
        row0[0..4].copy_from_slice(&[0, 0, 255, 0]);
        row0[4..8].copy_from_slice(&[0, 255, 0, 0]);
        // Row 1 (bottom): blue at x=0, white at x=1.
        let row1 = std::slice::from_raw_parts_mut(base.add(stride), 8);
        row1[0..4].copy_from_slice(&[255, 0, 0, 0]);
        row1[4..8].copy_from_slice(&[255, 255, 255, 0]);
        IOSurfaceUnlock(surface_ptr, 0, std::ptr::null_mut());
    }
    surface
}

#[test]
fn captures_bgra_iosurface_right_side_up_and_opaque_when_alpha_is_zero() {
    let surface = make_bgra_surface();
    let frame = SurfaceFrame::from_surface(&surface).expect("valid IOSurface");
    assert_eq!(frame.size(), (2, 2));
    let captured = frame.into_rgb().expect("rendered RGB");
    assert_eq!(captured.width, 2);
    assert_eq!(captured.height, 2);
    assert_eq!(captured.rgb.len(), 2 * 2 * 3);

    let pixel = |x: usize, y: usize| -> [u8; 3] {
        let i = (y * 2 + x) * 3;
        [captured.rgb[i], captured.rgb[i + 1], captured.rgb[i + 2]]
    };
    let close = |actual: [u8; 3], expected: [u8; 3]| {
        actual
            .iter()
            .zip(expected.iter())
            .all(|(a, e)| a.abs_diff(*e) <= 2)
    };
    assert!(
        close(pixel(0, 0), [255, 0, 0]),
        "top-left expected red, got {:?}",
        pixel(0, 0)
    );
    assert!(
        close(pixel(1, 0), [0, 255, 0]),
        "top-right expected green, got {:?}",
        pixel(1, 0)
    );
    assert!(
        close(pixel(0, 1), [0, 0, 255]),
        "bottom-left expected blue, got {:?}",
        pixel(0, 1)
    );
    assert!(
        close(pixel(1, 1), [255, 255, 255]),
        "bottom-right expected white, got {:?}",
        pixel(1, 1)
    );
}

#[test]
fn core_image_fallback_preserves_top_down_orientation_when_alpha_is_zero() {
    let surface = make_bgra_surface();
    let frame = SurfaceFrame::from_surface(&surface).expect("valid IOSurface");
    let captured = frame.render_via_core_image().expect("CIContext render");
    let pixel = |x: usize, y: usize| -> [u8; 3] {
        let i = (y * 2 + x) * 3;
        [captured.rgb[i], captured.rgb[i + 1], captured.rgb[i + 2]]
    };
    let close = |actual: [u8; 3], expected: [u8; 3]| {
        actual
            .iter()
            .zip(expected.iter())
            .all(|(a, e)| a.abs_diff(*e) <= 2)
    };
    assert!(
        close(pixel(0, 0), [255, 0, 0]),
        "top-left expected red, got {:?}",
        pixel(0, 0)
    );
    assert!(
        close(pixel(1, 0), [0, 255, 0]),
        "top-right expected green, got {:?}",
        pixel(1, 0)
    );
    assert!(
        close(pixel(0, 1), [0, 0, 255]),
        "bottom-left expected blue, got {:?}",
        pixel(0, 1)
    );
    assert!(
        close(pixel(1, 1), [255, 255, 255]),
        "bottom-right expected white, got {:?}",
        pixel(1, 1)
    );
}

#[test]
fn captures_32argb_ostype_iosurface_with_zero_alpha() {
    let width = NSNumber::new_i32(1);
    let height = NSNumber::new_i32(1);
    let bpe = NSNumber::new_i32(4);
    let format = NSNumber::new_u32(FMT_32_ARGB);
    let keys = [
        ns_string!("IOSurfaceWidth"),
        ns_string!("IOSurfaceHeight"),
        ns_string!("IOSurfaceBytesPerElement"),
        ns_string!("IOSurfacePixelFormat"),
    ];
    let values: [&AnyObject; 4] = [&width, &height, &bpe, &format];
    let dict = NSDictionary::from_slices(&keys, &values);
    let raw = unsafe { IOSurfaceCreate((&*dict as *const NSDictionary<_, _>).cast()) };
    assert!(!raw.is_null());
    let surface: Retained<AnyObject> = unsafe { Retained::from_raw(raw.cast()) }.unwrap();
    let ptr = (&*surface as *const AnyObject).cast::<IoSurface>();
    unsafe {
        assert_eq!(IOSurfaceLock(ptr, 0, std::ptr::null_mut()), 0);
        let base = IOSurfaceGetBaseAddress(ptr).cast_mut();
        // ARGB bytes: A=0, R=12, G=34, B=56.
        std::slice::from_raw_parts_mut(base, 4).copy_from_slice(&[0, 12, 34, 56]);
        IOSurfaceUnlock(ptr, 0, std::ptr::null_mut());
    }
    let frame = SurfaceFrame::from_surface(&surface).expect("valid 32ARGB surface");
    let captured = frame.read_packed_32bit().expect("32ARGB fast path");
    assert_eq!(captured.rgb, vec![12, 34, 56]);
}
