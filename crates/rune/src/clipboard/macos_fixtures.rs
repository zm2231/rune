use objc2_core_foundation::{CFData, CFDictionary, CFMutableData, CFNumber, CFString, CFType};
use objc2_image_io::{CGImageDestination, CGImageSource, kCGImagePropertyOrientation};
use super::png_to_tiff;

pub(super) const RTF: &str = r"{\rtf1\ansi\ansicpg1252\cocoartf2761
{\fonttbl\f0\fswiss\fcharset0 Helvetica;}
\pard\f0\fs24 Hello \b bold\b0  and \i italic\i0  caf\'e9}";

pub(super) fn png_2x3() -> Vec<u8> {
    let rgba: Vec<u8> = (0..6u8).flat_map(|i| [i * 40, 255 - i * 40, 128, 255]).collect();
    crate::drag_out::encode_png(2, 3, &rgba).unwrap()
}

pub(super) fn tiff_of(png: &[u8]) -> Vec<u8> { png_to_tiff(png).unwrap().to_vec() }

pub(super) fn encode(png: &[u8], kind: &str, orientation: Option<i64>) -> Option<Vec<u8>> {
    // SAFETY: the sources and destination are live ImageIO objects over owned `CFData`, and the
    // properties dictionary is keyed by `CFString` with `CFNumber` values, as ImageIO expects.
    unsafe {
        let image = CGImageSource::with_data(&CFData::from_bytes(png), None)?.image_at_index(0, None)?;
        let data = CFMutableData::new(None, 0)?;
        let destination = CGImageDestination::with_data(&data, &CFString::from_str(kind), 1, None)?;
        let orientation = orientation.map(CFNumber::new_i64);
        let properties = orientation.as_deref().map(|o| CFDictionary::<CFString, CFType>::from_slices(&[kCGImagePropertyOrientation], &[o.as_ref()]));
        destination.add_image(&image, properties.as_deref().map(|p| p.as_opaque()));
        destination.finalize().then(|| data.to_vec())
    }
}

pub(super) fn photos() -> Vec<(&'static str, Vec<u8>)> {
    let mut photos = vec![("public.tiff", tiff_of(&png_2x3()))];
    for kind in ["public.jpeg", "com.compuserve.gif", "public.heic"] {
        match encode(&png_2x3(), kind, None) {
            Some(bytes) => photos.push((kind, bytes)),
            None => assert_eq!(kind, "public.heic", "ImageIO encodes {kind} on every Mac"),
        }
    }
    photos
}
