use super::*;

#[test]
fn drag_image_has_soft_edges_and_a_translucent_body() {
    let image = rune::image::png_rgba8(drag_image().expect("drag image").png_data()).expect("drag image decodes");
    let (w, h) = image.dimensions();
    assert_eq!((w, h), (SIZE_PT as u32 * SCALE, SIZE_PT as u32 * SCALE));
    assert_eq!(image.get_pixel(0, 0)[3], 0, "outside the card is clear");
    let body = image.get_pixel(w / 2 - 50, h / 2)[3];
    assert!((60..=200).contains(&body), "the card's body is translucent, alpha {body}");
    let disc = image.get_pixel(w / 2, h / 2)[3];
    assert!(disc > body && disc < 255, "the disc over the card is translucent, alpha {disc}");
    let corner: Vec<u8> = (0..w / 2).map(|i| image.get_pixel(i, i)[3]).collect();
    let first = corner.iter().position(|&a| a > 0).expect("the diagonal crosses the card's corner");
    assert!(corner[first] < 255, "the corner edge is antialiased, alpha {}", corner[first]);
    let soft = image.pixels().filter(|p| p[3] > 0 && p[3] < 255).count();
    let opaque = image.pixels().filter(|p| p[3] == 255).count();
    assert_eq!(opaque, 0, "nothing in the drag image is fully opaque");
    assert!(soft > (w * h / 2) as usize, "most of the picture is partly transparent: {soft} pixels");
}

#[test]
fn dragging_the_tile_carries_the_translucent_image() {
    let item = drag_item();
    assert!(item.backing().is_none(), "no opaque backing flattens the image");
    assert_eq!(item.drag_image().and_then(DragImage::points), Some((SIZE_PT, SIZE_PT)));
    let mut rt = crate::build_app().headless_runtime((720.0, 480.0), rune::Env::new(true, 2.0));
    let (_, setup) = crate::stories::SCENES
        .iter()
        .find(|(id, _)| *id == "rune-drag-out--translucent-image")
        .expect("drag-out scene");
    rt.update(|s, _| setup(s));
    rt.frame(0.0);
    let (x, y) = rt.find("drag-out-source").expect("drag source");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x + 20.0, y);
    assert!(rt.events.iter().any(|e| e.starts_with("drag-out ") && e.ends_with("drag-out-source")), "{:?}", rt.events);
    rt.frame(0.0);
    assert_eq!(rt.state.pick.get("drag-out-last").map(String::as_str), Some("Cancelled"));
    assert!(!rt.state.is("drag-out-dragging"));
}
