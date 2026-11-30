use std::cell::Cell;
use std::rc::Rc;

use super::{Back, Room, Take, Waitable, Waited};

#[derive(Default)]
struct Object {
    count: Cell<u32>,
    timed_out: Rc<Cell<bool>>,
}

impl Object {
    fn signal(&self) { self.count.set(self.count.get() + 1); }
}

struct Wait(Rc<Cell<bool>>);

impl Waited for Wait {
    fn timed_out(&self) -> bool { self.0.get() }
}

impl Waitable for Object {
    type Wait = Wait;

    fn poll(&self) -> bool {
        let count = self.count.get();
        if count > 0 { self.count.set(count - 1); }
        count > 0
    }

    fn wait(&self) -> Option<Wait> { Some(Wait(self.timed_out.clone())) }
}

#[test]
fn a_frame_waits_while_the_gpu_is_still_drawing_the_one_before_however_often_the_wait_gives_up() {
    let object = Object::default();
    let mut room = Room::default();
    assert_eq!(room.take(Some(&object)), Take::Draw);
    let drawn = room.presented();

    assert_eq!(room.take(Some(&object)), Take::Later, "the compositor hasn't taken the frame");
    object.timed_out.set(true);
    for _ in 0..10 {
        assert_eq!(room.came_back(), Back::Again, "a busy GPU gets no more work from this surface");
        assert_eq!(room.take(Some(&object)), Take::Later);
    }

    drawn.finish();
    assert_eq!(room.came_back(), Back::GaveUp, "a finished frame the swap chain never signals for doesn't hold the window");
    assert_eq!(room.take(Some(&object)), Take::Draw);
}

#[test]
fn the_compositor_taking_the_frame_lets_the_next_draw_and_says_so() {
    let object = Object::default();
    let mut room = Room::default();
    let _drawn = room.presented();
    assert_eq!(room.take(Some(&object)), Take::Later);
    object.signal();
    assert_eq!(room.came_back(), Back::Taken);
    assert_eq!(room.came_back(), Back::Stale, "one answer per wait");

    let _drawn = room.presented();
    object.signal();
    assert_eq!(room.take(Some(&object)), Take::Taken);

    let _drawn = room.presented();
    assert!(!room.poll_taken(Some(&object)), "not yet taken");
    object.signal();
    assert!(room.poll_taken(Some(&object)), "asked without a frame to draw");
    assert!(!room.poll_taken(Some(&object)), "nothing owed after it");
}

#[test]
fn counts_owed_to_no_frame_never_pass_for_the_compositor_taking_the_next() {
    let object = Object::default();
    object.signal();
    object.signal();
    let mut room = Room::default();
    assert_eq!(room.take(Some(&object)), Take::Draw);
    let _drawn = room.presented();
    assert!(!room.poll_taken(Some(&object)), "the new swap chain's counts were drained before its first frame");
}

#[test]
fn a_swap_chain_made_again_or_without_an_object_owes_nothing() {
    let object = Object::default();
    let mut room = Room::default();
    let _drawn = room.presented();
    assert_eq!(room.take(Some(&object)), Take::Later);
    room.reconfigured(true);
    assert!(room.waiting(), "an in-place resize keeps the wait");
    room.reconfigured(false);
    assert_eq!(room.take(Some(&object)), Take::Draw);

    let _drawn = room.presented();
    assert_eq!(room.take(None::<&Object>), Take::Draw);
    assert!(!room.waiting());
}
