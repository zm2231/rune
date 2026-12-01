//! The macOS pasteboard's rich forms. Every form is written after one `clearContents`, so the
//! change count moves once; RTF from apps that offer nothing richer (TextEdit, Notes, Pages)
//! is converted to HTML. Runs on the clipboard worker: AppKit's RTF reader and HTML writer
//! don't need the main thread (its HTML *reader* does, and isn't used). A TIFF, HEIC, JPEG or
//! GIF image (TIFF is what most Mac apps copy) is decoded by ImageIO and converted to PNG there
//! too, and a copied PNG to TIFF.

#![allow(unsafe_code)]

use std::path::PathBuf;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::AnyThread;
use objc2_app_kit::{
    NSAttributedStringAppKitDocumentFormats, NSAttributedStringDocumentFormats, NSBitmapImageFileType, NSBitmapImageRep,
    NSCharacterEncodingDocumentAttribute, NSDocumentTypeDocumentAttribute, NSHTMLTextDocumentType, NSPasteboard, NSPasteboardItem,
    NSPasteboardTypeFileURL, NSPasteboardTypeHTML, NSPasteboardTypePNG, NSPasteboardTypeRTF, NSPasteboardTypeString, NSPasteboardTypeTIFF,
};
use objc2_core_foundation::{CFBoolean, CFData, CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_foundation::{
    NSArray, NSAttributedString, NSData, NSDictionary, NSNumber, NSRange, NSString, NSURL, NSUTF8StringEncoding,
};
use objc2_image_io::{
    CGImageSource, kCGImagePropertyOrientation, kCGImagePropertyPixelHeight, kCGImagePropertyPixelWidth,
    kCGImageSourceCreateThumbnailFromImageAlways, kCGImageSourceCreateThumbnailWithTransform, kCGImageSourceThumbnailMaxPixelSize,
};
use zeroize::Zeroizing;
use super::html::{MAX_RICH_BYTES, declare_utf8};
use super::offer::{
    ClipboardOffer, MAX_FORMAT_BYTES, MIME_HTML, MIME_PNG, MIME_RTF, MIME_TEXT_PLAIN,
    MIME_TEXT_UTF8, MIME_URI_LIST, normalize_offered_types, parse_uri_list_paths,
    uri_list_from_paths,
};
use super::{ClipboardContent, ClipboardImage, MAX_IMAGE_BYTES, ReadForms};

/// Refuse to hand AppKit's RTF parser multi-megabyte blobs (e.g. embedded images).
const MAX_RTF_CONVERT_BYTES: usize = 1024 * 1024;

/// Replaces the pasteboard's contents with every form `content` carries. The first pasteboard
/// item holds the text (unless it's empty and another form isn't), HTML, RTF and the image as
/// PNG and TIFF (for apps that take only TIFF); each file is an item of its own with its file
/// URL, as Finder writes a copy of several files, so a file manager pastes them all.
pub(super) fn write(pb: &NSPasteboard, content: &ClipboardContent) -> Result<(), String> {
    // SAFETY: `pb` is a live `NSPasteboard`, every Foundation/AppKit argument and static
    // pasteboard type constant is valid, and `autoreleasepool` bounds autoreleased temporaries.
    autoreleasepool(|_| unsafe {
        let refused = |form: &str| format!("the pasteboard refused the {form}");
        let items: Vec<Retained<NSPasteboardItem>> = (0..content.files().len().max(1)).map(|_| NSPasteboardItem::new()).collect();
        let first = &items[0];
        let text = content.text();
        if (!text.is_empty() || !content.is_rich()) && !first.setString_forType(&NSString::from_str(text), NSPasteboardTypeString) {
            return Err(refused("text"));
        }
        if let Some(html) = content.html() && !first.setString_forType(&NSString::from_str(&declare_utf8(html)), NSPasteboardTypeHTML) {
            return Err(refused("HTML"));
        }
        if let Some(rtf) = content.rtf() && !first.setData_forType(&NSData::with_bytes(rtf.as_bytes()), NSPasteboardTypeRTF) {
            return Err(refused("RTF"));
        }
        if let Some(image) = content.image() {
            let tiff = png_to_tiff(image.png()).ok_or_else(|| "the image didn't convert to TIFF".to_string())?;
            if !first.setData_forType(&NSData::with_bytes(image.png()), NSPasteboardTypePNG) || !first.setData_forType(&tiff, NSPasteboardTypeTIFF) {
                return Err(refused("image"));
            }
        }
        for (item, path) in items.iter().zip(content.files()) {
            let url = path.to_str().and_then(|p| NSURL::fileURLWithPath(&NSString::from_str(p)).absoluteString());
            if !url.is_some_and(|url| item.setString_forType(&url, NSPasteboardTypeFileURL)) { return Err(refused("file")); }
        }
        for (mime, bytes) in content.custom_types() {
            let pb_type = NSString::from_str(mime);
            if !first.setData_forType(&NSData::with_bytes(bytes), &pb_type) {
                return Err(refused(mime));
            }
        }
        pb.clearContents();
        let objects: Vec<_> = items.into_iter().map(ProtocolObject::from_retained).collect();
        let objects = NSArray::from_retained_slice(&objects);
        if !pb.writeObjects(&objects) { return Err(refused("content")); }
        Ok(())
    })
}

/// Replaces the pasteboard's contents with every MIME form in `offer` in one `clearContents`
/// transaction. Standard MIME types map onto AppKit's UTI pasteboard types; custom MIME names
/// are stored verbatim as custom `NSPasteboardType` identifiers.
pub(super) fn write_offer(pb: &NSPasteboard, offer: &ClipboardOffer) -> Result<(), String> {
    // SAFETY: `pb` is a live `NSPasteboard`, every Foundation/AppKit argument and static
    // pasteboard type constant is valid, and `autoreleasepool` bounds autoreleased temporaries.
    autoreleasepool(|_| unsafe {
        let refused = |form: &str| format!("the pasteboard refused {form}");
        let file_paths = offer
            .resolve(MIME_URI_LIST)
            .map(|b| parse_uri_list_paths(&b))
            .unwrap_or_default();
        let items: Vec<Retained<NSPasteboardItem>> = (0..file_paths.len().max(1)).map(|_| NSPasteboardItem::new()).collect();
        let first = &items[0];
        let mut wrote_text = false;
        let mut wrote_any = false;
        for mime in offer.formats() {
            let Some(bytes) = offer.resolve(mime) else { continue };
            if mime.eq_ignore_ascii_case(MIME_TEXT_UTF8) || mime.eq_ignore_ascii_case(MIME_TEXT_PLAIN) {
                if !wrote_text && let Ok(text) = std::str::from_utf8(&bytes) {
                    if !first.setString_forType(&NSString::from_str(text), NSPasteboardTypeString) {
                        return Err(refused("text"));
                    }
                    wrote_text = true;
                    wrote_any = true;
                }
            } else if mime.eq_ignore_ascii_case(MIME_HTML) {
                if let Ok(html) = std::str::from_utf8(&bytes) {
                    if !first.setString_forType(&NSString::from_str(&declare_utf8(html)), NSPasteboardTypeHTML) {
                        return Err(refused("HTML"));
                    }
                    wrote_any = true;
                }
            } else if mime.eq_ignore_ascii_case(MIME_RTF) || mime.eq_ignore_ascii_case("application/rtf") {
                if !first.setData_forType(&NSData::with_bytes(&bytes), NSPasteboardTypeRTF) {
                    return Err(refused("RTF"));
                }
                wrote_any = true;
            } else if mime.eq_ignore_ascii_case(MIME_PNG) {
                if !first.setData_forType(&NSData::with_bytes(&bytes), NSPasteboardTypePNG) {
                    return Err(refused("PNG"));
                }
                if let Some(tiff) = png_to_tiff(&bytes) {
                    let _ = first.setData_forType(&tiff, NSPasteboardTypeTIFF);
                }
                wrote_any = true;
            } else if mime.eq_ignore_ascii_case(MIME_URI_LIST) {
                for (item, path) in items.iter().zip(&file_paths) {
                    let url = path.to_str().and_then(|p| NSURL::fileURLWithPath(&NSString::from_str(p)).absoluteString());
                    if url.is_some_and(|url| item.setString_forType(&url, NSPasteboardTypeFileURL)) {
                        wrote_any = true;
                    }
                }
                let pb_type = NSString::from_str(MIME_URI_LIST);
                let _ = first.setData_forType(&NSData::with_bytes(&bytes), &pb_type);
            } else {
                let pb_type = NSString::from_str(mime);
                if !first.setData_forType(&NSData::with_bytes(&bytes), &pb_type) {
                    return Err(refused(mime));
                }
                wrote_any = true;
            }
        }
        if !wrote_any {
            return Err("clipboard offer contained no writable formats".into());
        }
        pb.clearContents();
        let objects: Vec<_> = items.into_iter().map(ProtocolObject::from_retained).collect();
        let objects = NSArray::from_retained_slice(&objects);
        if !pb.writeObjects(&objects) { return Err(refused("content")); }
        Ok(())
    })
}

/// Lists all pasteboard types currently offered on `pb`, mapping standard AppKit UTIs to
/// canonical MIME names and passing custom type identifiers through unchanged.
pub(super) fn available_formats(pb: &NSPasteboard) -> Vec<String> {
    autoreleasepool(|_| {
        let Some(types) = pb.types() else { return Vec::new() };
        let mut raw = Vec::new();
        for ty in types.iter() {
            let s = ty.to_string();
            let mapped = match s.as_str() {
                "public.utf8-plain-text" => MIME_TEXT_UTF8.to_owned(),
                "public.html" => MIME_HTML.to_owned(),
                "public.rtf" => MIME_RTF.to_owned(),
                "public.png" | "public.tiff" => MIME_PNG.to_owned(),
                "public.file-url" => MIME_URI_LIST.to_owned(),
                _ => s,
            };
            raw.push(mapped);
        }
        normalize_offered_types(raw)
    })
}

/// Reads raw bytes for `mime` from `pb`, supporting both standard mapped UTIs and custom
/// pasteboard type identifiers.
pub(super) fn read_format(pb: &NSPasteboard, mime: &str) -> Option<Vec<u8>> {
    // SAFETY: `pb` is a live `NSPasteboard`, type constants are immutable AppKit statics, and
    // `autoreleasepool` bounds autoreleased temporaries.
    autoreleasepool(|_| unsafe {
        let pb_type = NSString::from_str(mime);
        if let Some(data) = pb.dataForType(&pb_type).filter(|d| d.len() <= MAX_FORMAT_BYTES) {
            return Some(data.to_vec());
        }
        if mime.eq_ignore_ascii_case(MIME_TEXT_UTF8) || mime.eq_ignore_ascii_case(MIME_TEXT_PLAIN) {
            return pb.stringForType(NSPasteboardTypeString).map(|s| s.to_string().into_bytes());
        }
        if mime.eq_ignore_ascii_case(MIME_HTML) {
            return pb.stringForType(NSPasteboardTypeHTML).map(|s| s.to_string().into_bytes());
        }
        if mime.eq_ignore_ascii_case(MIME_RTF) || mime.eq_ignore_ascii_case("application/rtf") {
            return pb.dataForType(NSPasteboardTypeRTF).filter(|d| d.len() <= MAX_FORMAT_BYTES).map(|d| d.to_vec());
        }
        if mime.eq_ignore_ascii_case(MIME_PNG) {
            return read_image(pb).map(|img| img.png().to_vec());
        }
        if mime.eq_ignore_ascii_case(MIME_URI_LIST) {
            let paths = read_files(pb);
            if !paths.is_empty() {
                return Some(uri_list_from_paths(&paths));
            }
        }
        None
    })
}

/// Plain text, HTML and RTF, with HTML made from the RTF when the pasteboard has no HTML, and
/// with `all`, the pasteboard's PNG (or its TIFF as PNG) and its file URLs too.
pub(super) fn read(pb: &NSPasteboard, all: bool) -> Option<ClipboardContent> {
    // SAFETY: `pb` is a live `NSPasteboard`, the pasteboard type constants are immutable
    // AppKit statics, and `autoreleasepool` bounds autoreleased temporaries.
    autoreleasepool(|_| unsafe {
        let text = pb.stringForType(NSPasteboardTypeString).map(|s| Zeroizing::new(s.to_string()));
        let html = pb.stringForType(NSPasteboardTypeHTML).map(|s| s.to_string()).filter(|h| !h.is_empty() && h.len() <= MAX_RICH_BYTES);
        let rtf = pb.dataForType(NSPasteboardTypeRTF)
            .filter(|d| !d.is_empty() && d.len() <= MAX_RICH_BYTES)
            .map(|d| Zeroizing::new(d.to_vec()));
        let image = if all { read_image(pb) } else { None };
        let files = if all { read_files(pb) } else { Vec::new() };
        let html = html.or_else(|| rtf.as_deref().and_then(|rtf| rtf_to_html(rtf)));
        let has_forms = text.is_some() || html.is_some() || rtf.is_some() || image.is_some() || !files.is_empty();
        ClipboardContent::from_read_forms(ReadForms {
            text,
            html,
            rtf: rtf.map(|rtf| String::from_utf8_lossy(&rtf).into_owned()),
            image,
            files,
            offered_types: if all && has_forms { available_formats(pb) } else { Vec::new() },
            ..ReadForms::default()
        })
    })
}

/// The path of each pasteboard item's file URL, in order.
fn read_files(pb: &NSPasteboard) -> Vec<PathBuf> {
    let Some(items) = pb.pasteboardItems() else { return Vec::new() };
    // SAFETY: each `item` is a live `NSPasteboardItem` from `items` and `NSPasteboardTypeFileURL` is an immutable AppKit static.
    items.iter().filter_map(|item| unsafe { item.stringForType(NSPasteboardTypeFileURL) }.and_then(|url| crate::platform::macos::drop::file_path(&url))).collect()
}

/// TIFF for PNG bytes, through `NSBitmapImageRep`.
fn png_to_tiff(png: &[u8]) -> Option<Retained<NSData>> {
    NSBitmapImageRep::imageRepWithData(&NSData::with_bytes(png))?.TIFFRepresentation()
}

const MAX_ENCODED_BYTES: usize = 8 * MAX_IMAGE_BYTES;

const DECODED_TYPES: [&str; 4] = ["public.tiff", "public.heic", "public.jpeg", "com.compuserve.gif"];

fn read_image(pb: &NSPasteboard) -> Option<ClipboardImage> {
    let fits = |d: &Retained<NSData>| !d.is_empty() && d.len() <= MAX_IMAGE_BYTES;
    // SAFETY: `pb` is a live `NSPasteboard`, `NSPasteboardTypePNG` is an immutable AppKit static,
    // and each `NSData` stays retained while its bytes are borrowed.
    unsafe {
        if let Some(png) = pb.dataForType(NSPasteboardTypePNG).filter(fits).and_then(|d| ClipboardImage::from_png(d.as_bytes_unchecked())) {
            return Some(png);
        }
        DECODED_TYPES.iter().find_map(|kind| image_to_png(pb.dataForType(&NSString::from_str(kind))?.as_bytes_unchecked()))
    }
}

pub(crate) fn image_to_png(bytes: &[u8]) -> Option<ClipboardImage> {
    if bytes.is_empty() || bytes.len() > MAX_ENCODED_BYTES {
        return None;
    }
    // SAFETY: `CFData::from_bytes` owns a copy of `bytes`, every dictionary is keyed by `CFString`
    // with `CFType` values as ImageIO's option and property dictionaries are, the pixel size was
    // validated before ImageIO decodes, and `autoreleasepool` bounds autoreleased AppKit temporaries.
    autoreleasepool(|_| unsafe {
        let source = CGImageSource::with_data(&CFData::from_bytes(bytes), None)?;
        if source.count() == 0 {
            return None;
        }
        let index = source.primary_image_index();
        let properties: CFRetained<CFDictionary<CFString, CFType>> = CFRetained::cast_unchecked(source.properties_at_index(index, None)?);
        let number = |key: &CFString| properties.get(key)?.downcast::<CFNumber>().ok()?.as_i64();
        let size = |key: &CFString| number(key).and_then(|n| u32::try_from(n).ok());
        let (w, h) = (size(kCGImagePropertyPixelWidth)?, size(kCGImagePropertyPixelHeight)?);
        if !super::valid_image_size(w, h) {
            return None;
        }
        let image = if number(kCGImagePropertyOrientation).is_some_and(|o| o > 1) {
            let yes: &CFType = CFBoolean::new(true).as_ref();
            let side = CFNumber::new_i64(i64::from(w.max(h)));
            let options = CFDictionary::<CFString, CFType>::from_slices(
                &[kCGImageSourceCreateThumbnailFromImageAlways, kCGImageSourceCreateThumbnailWithTransform, kCGImageSourceThumbnailMaxPixelSize],
                &[yes, yes, side.as_ref()],
            );
            source.thumbnail_at_index(index, Some(options.as_opaque()))?
        } else {
            source.image_at_index(index, None)?
        };
        let rep = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &image);
        let png = rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())?;
        if png.len() > MAX_IMAGE_BYTES { return None; }
        ClipboardImage::from_png(png.as_bytes_unchecked())
    })
}

/// A UTF-8 HTML document for RTF, through `NSAttributedString`.
pub(super) fn rtf_to_html(rtf: &[u8]) -> Option<String> {
    if rtf.is_empty() || rtf.len() > MAX_RTF_CONVERT_BYTES { return None; }
    // SAFETY: the RTF data and attribute objects are valid Foundation instances, the range
    // is `0..string.length()`, and `autoreleasepool` bounds autoreleased temporaries.
    autoreleasepool(|_| unsafe {
        let string = NSAttributedString::initWithRTF_documentAttributes(NSAttributedString::alloc(), &NSData::with_bytes(rtf), None)?;
        let html_type: &AnyObject = NSHTMLTextDocumentType;
        let utf8 = NSNumber::new_usize(NSUTF8StringEncoding);
        let utf8: &AnyObject = &utf8;
        let attributes = NSDictionary::from_slices(&[NSDocumentTypeDocumentAttribute, NSCharacterEncodingDocumentAttribute], &[html_type, utf8]);
        let data = string.dataFromRange_documentAttributes_error(NSRange::new(0, string.length()), &attributes).ok()?;
        if data.len() > MAX_RICH_BYTES { return None; }
        String::from_utf8(data.to_vec()).ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::macos::test_pasteboard;

    const RTF: &str = r"{\rtf1\ansi\ansicpg1252\cocoartf2761
{\fonttbl\f0\fswiss\fcharset0 Helvetica;}
\pard\f0\fs24 Hello \b bold\b0  and \i italic\i0  caf\'e9}";

    /// Off the main thread, as on the clipboard worker, and bounded so a main-thread wait in
    /// AppKit fails the test instead of hanging it. The main thread of a re-run that runs nothing
    /// else blocks without servicing its queue, so the limit measures the conversion alone, not a
    /// conversion starved by the thousands of tests sharing the CPU in the lib run.
    #[test]
    fn rtf_becomes_html_off_the_main_thread() { crate::testing::on_main(); }

    fn rtf_becomes_html_off_the_main_thread_on_main(_mtm: objc2::MainThreadMarker) {
        let (send, recv) = std::sync::mpsc::channel();
        std::thread::spawn(move || { send.send(rtf_to_html(RTF.as_bytes())).ok(); });
        let html = recv.recv_timeout(std::time::Duration::from_secs(20)).expect("conversion finished").expect("converted");
        let text: String = super::super::sanitize_html(&html);
        assert!(text.contains("Hello") && text.contains("bold") && text.contains("café"), "{text}");
        assert!(html.contains("font-weight: bold") || html.contains("<b>"), "{html}");
        assert!(rtf_to_html(b"not rtf").is_none());
        assert!(rtf_to_html(&[]).is_none());
        assert!(rtf_to_html(&vec![b'a'; MAX_RTF_CONVERT_BYTES + 1]).is_none(), "oversized RTF is refused before AppKit");
    }

    /// A private pasteboard, never the user's. Skipped where there is no pasteboard server (a
    /// build machine's SSH session).
    #[test]
    fn every_form_round_trips_in_one_change() {
        let Some(pb) = test_pasteboard::unique() else { return };
        let before = pb.changeCount();
        let content = ClipboardContent::new("Hi there").with_html("<b>Hi</b> there").with_rtf(RTF);
        write(&pb, &content).unwrap();
        assert_eq!(pb.changeCount(), before + 1);
        let back = read(&pb, true).unwrap();
        assert_eq!(back.text(), "Hi there");
        assert!(back.html().unwrap().ends_with("<b>Hi</b> there"));
        assert_eq!(back.rtf(), Some(RTF));

        // SAFETY: `pb` is a live retained `NSPasteboard`, the `NSData` is valid, and `NSPasteboardTypeRTF` is an immutable static.
        unsafe {
            pb.clearContents();
            pb.setData_forType(Some(&NSData::with_bytes(RTF.as_bytes())), NSPasteboardTypeRTF);
        }
        let rtf_only = read(&pb, true).unwrap();
        assert_eq!(rtf_only.text(), "Hello bold and italic café", "the pasteboard derives text from RTF");
        assert!(rtf_only.html().unwrap().contains("bold"));

        let tiff = tiff_of(&png_2x3());
        // SAFETY: `pb` is a live retained `NSPasteboard`, the `NSData` is valid, and `NSPasteboardTypeTIFF` is an immutable static.
        unsafe {
            pb.clearContents();
            pb.setData_forType(Some(&NSData::with_bytes(&tiff)), NSPasteboardTypeTIFF);
        }
        assert_eq!(read(&pb, true).unwrap().image().map(ClipboardImage::size), Some((2, 3)), "a TIFF image pastes as PNG");
        assert!(read(&pb, false).is_none(), "an image is read only when asked for");
        // SAFETY: `pb` is a live retained `NSPasteboard`, the `NSString`/`NSData` values are valid, and the type constants are immutable statics.
        unsafe {
            pb.clearContents();
            pb.setString_forType(&NSString::from_str("shot.png"), NSPasteboardTypeString);
            pb.setData_forType(Some(&NSData::with_bytes(&png_2x3())), NSPasteboardTypePNG);
        }
        let both = read(&pb, true).unwrap();
        assert_eq!((both.text(), both.image().map(|i| i.png().to_vec())), ("shot.png", Some(png_2x3())), "PNG passes through as is");
    }

    /// An image Rune copies goes on as PNG and TIFF with no empty text beside it; files go on
    /// one item each, with every other form on the first.
    #[test]
    fn images_and_files_are_written_for_other_apps() {
        let Some(pb) = test_pasteboard::unique() else { return };
        let before = pb.changeCount();
        let image = ClipboardImage::from_png(png_2x3()).unwrap();
        write(&pb, &ClipboardContent::default().with_image(image.clone())).unwrap();
        assert_eq!(pb.changeCount(), before + 1);
        // SAFETY: `pb` is a live retained `NSPasteboard` and the pasteboard type constants are immutable AppKit statics.
        unsafe {
            assert_eq!(pb.dataForType(NSPasteboardTypePNG).map(|d| d.to_vec()), Some(png_2x3()));
            assert_eq!(pb.dataForType(NSPasteboardTypeTIFF).and_then(|d| image_to_png(d.as_bytes_unchecked())).map(|i| i.size()), Some((2, 3)));
            assert!(pb.stringForType(NSPasteboardTypeString).is_none(), "an empty text isn't written beside the image");
        }
        assert_eq!(read(&pb, true).unwrap(), ClipboardContent::default().with_image(image), "the image pastes back as is");

        let files = [PathBuf::from("/fixtures/a.txt"), PathBuf::from("/fixtures/b c.png")];
        write(&pb, &ClipboardContent::new("a.txt b c.png").with_html("<b>files</b>").with_files(files.clone())).unwrap();
        let items = pb.pasteboardItems().unwrap();
        assert_eq!(items.count(), 2, "one item per file");
        // SAFETY: `items.count() == 2` was asserted above, so index 1 is in bounds, and `NSPasteboardTypeFileURL` is an immutable static.
        let url = unsafe { items.objectAtIndex(1).stringForType(NSPasteboardTypeFileURL) }.unwrap().to_string();
        assert_eq!(url, "file:///fixtures/b%20c.png");
        // SAFETY: `items.count() == 2` was asserted above, so index 1 is in bounds, and `NSPasteboardTypeString` is an immutable static.
        assert!(unsafe { items.objectAtIndex(1).stringForType(NSPasteboardTypeString) }.is_none(), "other forms ride on the first item");
        let back = read(&pb, true).unwrap();
        assert_eq!((back.text(), back.files()), ("a.txt b c.png", &files[..]));
        assert!(read(&pb, false).unwrap().files().is_empty(), "files are read only when asked for");
    }

    /// Parallel clipboard tests each get their own private named pasteboard, so concurrent writes
    /// and reads never overwrite each other's contents or change counts.
    #[test]
    fn parallel_clipboard_boards_do_not_collide() {
        if !test_pasteboard::available() { return; }
        const THREADS: usize = 8;
        const ROUNDS: usize = 20;
        for round in 0..ROUNDS {
            let start = std::sync::Arc::new(std::sync::Barrier::new(THREADS));
            std::thread::scope(|scope| {
                for slot in 0..THREADS {
                    let start = start.clone();
                    scope.spawn(move || {
                        let text = format!("clipboard-test-{round}-{slot}");
                        let content = ClipboardContent::new(text.clone());
                        start.wait();
                        let pb = test_pasteboard::unique().expect("pasteboard available");
                        let before = pb.changeCount();
                        write(&pb, &content).unwrap();
                        std::thread::sleep(std::time::Duration::from_millis(1));
                        assert_eq!(pb.changeCount(), before + 1);
                        assert_eq!(read(&pb, false).as_ref().map(ClipboardContent::text), Some(text.as_str()));
                    });
                }
            });
        }
    }

    fn png_2x3() -> Vec<u8> {
        let rgba: Vec<u8> = (0..6u8).flat_map(|i| [i * 40, 255 - i * 40, 128, 255]).collect();
        crate::drag_out::encode_png(2, 3, &rgba).unwrap()
    }

    fn tiff_of(png: &[u8]) -> Vec<u8> { png_to_tiff(png).unwrap().to_vec() }

    fn encode(png: &[u8], kind: &str, orientation: Option<i64>) -> Option<Vec<u8>> {
        use objc2_core_foundation::CFMutableData;
        use objc2_image_io::CGImageDestination;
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

    fn photos() -> Vec<(&'static str, Vec<u8>)> {
        let mut photos = vec![("public.tiff", tiff_of(&png_2x3()))];
        for kind in ["public.jpeg", "com.compuserve.gif", "public.heic"] {
            match encode(&png_2x3(), kind, None) {
                Some(bytes) => photos.push((kind, bytes)),
                None => assert_eq!(kind, "public.heic", "ImageIO encodes {kind} on every Mac"),
            }
        }
        photos
    }

    #[test]
    fn images_become_png_off_the_main_thread() { crate::testing::on_main(); }

    fn images_become_png_off_the_main_thread_on_main(_mtm: objc2::MainThreadMarker) {
        for (kind, bytes) in photos() {
            let (send, recv) = std::sync::mpsc::channel();
            std::thread::spawn(move || { send.send(image_to_png(&bytes).map(|i| (i.size(), i.png().starts_with(b"\x89PNG")))).ok(); });
            let converted = recv.recv_timeout(std::time::Duration::from_secs(20)).expect("conversion finished");
            assert_eq!(converted, Some(((2, 3), true)), "{kind}");
        }
        assert!(image_to_png(b"not an image").is_none());
        assert!(image_to_png(&[]).is_none());
    }

    fn packbits_tiff(side: u32) -> Vec<u8> {
        assert_eq!(side % 128, 0);
        let row: Vec<u8> = [0x81, 0x00].repeat(side as usize / 128);
        let strip = row.repeat(side as usize);
        let entries: [(u16, u16, u32); 9] = [
            (256, 4, side), (257, 4, side), (258, 3, 8), (259, 3, 32773), (262, 3, 1),
            (273, 4, 8 + 2 + 9 * 12 + 4), (277, 3, 1), (278, 4, side), (279, 4, strip.len() as u32),
        ];
        let mut tiff = b"II\x2a\x00\x08\x00\x00\x00".to_vec();
        tiff.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        for (tag, kind, value) in entries {
            tiff.extend_from_slice(&tag.to_le_bytes());
            tiff.extend_from_slice(&kind.to_le_bytes());
            tiff.extend_from_slice(&1u32.to_le_bytes());
            let value = if kind == 3 { u32::from(value as u16) } else { value };
            tiff.extend_from_slice(&value.to_le_bytes());
        }
        tiff.extend_from_slice(&0u32.to_le_bytes());
        tiff.extend_from_slice(&strip);
        tiff
    }

    fn header_size(bytes: &[u8]) -> Option<(i64, i64)> {
        // SAFETY: the source is over owned `CFData` and ImageIO's property dictionaries are keyed by `CFString`.
        unsafe {
            let source = CGImageSource::with_data(&CFData::from_bytes(bytes), None)?;
            let properties: CFRetained<CFDictionary<CFString, CFType>> = CFRetained::cast_unchecked(source.properties_at_index(0, None)?);
            let number = |key: &CFString| properties.get(key)?.downcast::<CFNumber>().ok()?.as_i64();
            Some((number(kCGImagePropertyPixelWidth)?, number(kCGImagePropertyPixelHeight)?))
        }
    }

    #[test]
    fn a_valid_image_over_the_pixel_limit_is_refused() {
        let small = packbits_tiff(128);
        assert_eq!(image_to_png(&small).map(|i| i.size()), Some((128, 128)));
        let over = packbits_tiff(8320);
        assert!(!crate::clipboard::valid_image_size(8320, 8320));
        assert_eq!(header_size(&over), Some((8320, 8320)));
        assert!(image_to_png(&over).is_none());
    }

    #[test]
    fn a_rotated_photo_pastes_upright() {
        let rotated = encode(&png_2x3(), "public.jpeg", Some(6)).unwrap();
        assert_eq!(image_to_png(&rotated).map(|i| i.size()), Some((3, 2)));
    }

    #[test]
    fn each_image_type_pastes_alone() {
        let Some(pb) = test_pasteboard::unique() else { return };
        for (kind, bytes) in photos() {
            pb.clearContents();
            pb.setData_forType(Some(&NSData::with_bytes(&bytes)), &NSString::from_str(kind));
            let image = read(&pb, true).and_then(|c| c.image().cloned());
            assert_eq!(image.map(|i| i.size()), Some((2, 3)), "{kind}");
        }
    }

    crate::testing::register_main_thread_tests! {
        rtf_becomes_html_off_the_main_thread => rtf_becomes_html_off_the_main_thread_on_main,
        images_become_png_off_the_main_thread => images_become_png_off_the_main_thread_on_main,
    }
}
