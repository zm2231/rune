use std::sync::mpsc;
use std::time::Duration;
use super::fixtures::{RTF, photos};
use super::{MAX_RTF_CONVERT_BYTES, image_to_png, rtf_to_html};

fn off_main<T: Send + 'static>(convert: impl FnOnce() -> T + Send + 'static) -> T {
    let (send, recv) = mpsc::channel();
    std::thread::spawn(move || { send.send(convert()).ok(); });
    recv.recv_timeout(Duration::from_secs(20)).expect("conversion finished")
}

/// Call from the main thread of a process running nothing else: the main thread blocks without
/// servicing its queue, so an AppKit wait on it fails at the limit, and no other work shares it.
pub fn rtf_becomes_html_off_the_main_thread() {
    let html = off_main(|| rtf_to_html(RTF.as_bytes())).expect("converted");
    let text = crate::clipboard::sanitize_html(&html);
    assert!(text.contains("Hello") && text.contains("bold") && text.contains("café"), "{text}");
    assert!(html.contains("font-weight: bold") || html.contains("<b>"), "{html}");
    assert!(rtf_to_html(b"not rtf").is_none());
    assert!(rtf_to_html(&[]).is_none());
    assert!(rtf_to_html(&vec![b'a'; MAX_RTF_CONVERT_BYTES + 1]).is_none(), "oversized RTF is refused before AppKit");
}

/// As [`rtf_becomes_html_off_the_main_thread`], for each image type the pasteboard decodes.
pub fn images_become_png_off_the_main_thread() {
    for (kind, bytes) in photos() {
        let converted = off_main(move || image_to_png(&bytes).map(|i| (i.size(), i.png().starts_with(b"\x89PNG"))));
        assert_eq!(converted, Some(((2, 3), true)), "{kind}");
    }
    assert!(image_to_png(b"not an image").is_none());
    assert!(image_to_png(&[]).is_none());
}
