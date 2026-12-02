use std::cell::Cell;
use std::rc::Rc;

use super::{Back, RESIZE_CHECK, Resize, Room, Take, Waitable, Waited};

fn ms(n: u64) -> std::time::Duration { std::time::Duration::from_millis(n) }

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
    assert_eq!(room.take(Some(&object), || {}), Take::Draw);
    let drawn = room.presented();

    assert_eq!(room.take(Some(&object), || {}), Take::Later, "the compositor hasn't taken the frame");
    object.timed_out.set(true);
    for _ in 0..10 {
        assert_eq!(room.came_back(), Back::Again, "a busy GPU gets no more work from this surface");
        assert_eq!(room.take(Some(&object), || {}), Take::Later);
    }

    drawn.finish();
    assert_eq!(room.came_back(), Back::GaveUp, "a finished frame the swap chain never signals for doesn't hold the window");
    assert_eq!(room.take(Some(&object), || {}), Take::Draw);
}

#[test]
fn the_compositor_taking_the_frame_lets_the_next_draw_and_says_so() {
    let object = Object::default();
    let mut room = Room::default();
    room.presented().finish();
    assert_eq!(room.take(Some(&object), || {}), Take::Later);
    object.signal();
    assert_eq!(room.came_back(), Back::Taken);
    assert_eq!(room.came_back(), Back::Stale, "one answer per wait");

    let drawn = room.presented();
    object.signal();
    assert_eq!(room.take(Some(&object), || drawn.finish()), Take::Taken, "the GPU's answer, asked for when the signal comes");

    room.presented().finish();
    assert!(!room.poll_taken(Some(&object), || {}), "not yet taken");
    object.signal();
    assert!(room.poll_taken(Some(&object), || {}), "asked without a frame to draw");
    assert!(!room.poll_taken(Some(&object), || {}), "nothing owed after it");
}

#[test]
fn counts_owed_to_no_frame_never_pass_for_the_compositor_taking_the_next() {
    let object = Object::default();
    object.signal();
    object.signal();
    let mut room = Room::default();
    assert_eq!(room.take(Some(&object), || {}), Take::Draw);
    let _drawn = room.presented();
    assert!(!room.poll_taken(Some(&object), || {}), "the new swap chain's counts were drained before its first frame");
}

#[test]
fn a_swap_chain_made_again_or_without_an_object_owes_nothing() {
    let object = Object::default();
    let mut room = Room::default();
    let _drawn = room.presented();
    assert_eq!(room.take(Some(&object), || {}), Take::Later);
    room.reconfigured(true);
    assert!(room.waiting(), "an in-place resize keeps the wait");
    room.reconfigured(false);
    assert_eq!(room.take(Some(&object), || {}), Take::Draw);

    let _drawn = room.presented();
    assert_eq!(room.take(None::<&Object>, || {}), Take::Draw);
    assert!(!room.waiting());
}

#[test]
fn a_late_signal_for_a_frame_drawn_after_a_wait_gave_up_is_not_the_next_frames() {
    let object = Object::default();
    let mut room = Room::default();
    room.presented().finish();
    assert_eq!(room.take(Some(&object), || {}), Take::Later);
    object.timed_out.set(true);
    assert_eq!(room.came_back(), Back::GaveUp, "finished, but the compositor hasn't signalled yet");
    assert_eq!(room.take(Some(&object), || {}), Take::Draw);
    let drawn = room.presented();

    object.signal();
    assert!(!room.poll_taken(Some(&object), || {}), "the GPU hasn't finished this frame: the signal is the last one's");
    assert_eq!(room.take(Some(&object), || {}), Take::Later, "still owed");
    object.timed_out.set(false);
    object.signal();
    assert_eq!(room.came_back(), Back::Again, "a signal while it is unfinished is never its own");

    drawn.finish();
    object.signal();
    assert_eq!(room.take(Some(&object), || {}), Take::Taken);
}

fn late_then_finished(object: &Object) -> Room<Wait> {
    let mut room = Room::default();
    room.presented().finish();
    assert_eq!(room.take(Some(object), || {}), Take::Later);
    object.timed_out.set(true);
    assert_eq!(room.came_back(), Back::GaveUp);
    assert_eq!(room.take(Some(object), || {}), Take::Draw, "nothing came yet to drain");
    room.presented().finish();
    object.timed_out.set(false);
    room
}

#[test]
fn a_late_signal_after_the_next_frame_finished_is_still_the_late_frames() {
    let object = Object::default();
    let mut room = late_then_finished(&object);
    object.signal();
    assert!(!room.poll_taken(Some(&object), || {}), "the late frame's signal");
    object.signal();
    assert!(room.poll_taken(Some(&object), || {}), "the next is the frame's own");

    let mut room = late_then_finished(&object);
    object.signal();
    assert_eq!(room.take(Some(&object), || {}), Take::Later, "the late frame's signal");
    assert_eq!(room.came_back(), Back::Taken, "the wait's signal is the frame's own");

    let mut room = late_then_finished(&object);
    assert_eq!(room.take(Some(&object), || {}), Take::Later);
    assert_eq!(room.came_back(), Back::Again, "the late frame's signal, taken by the wait");
    assert_eq!(room.take(Some(&object), || {}), Take::Later);
    assert_eq!(room.came_back(), Back::Taken);
}

#[test]
fn a_resize_while_the_device_has_work_queued_waits_for_that_work_without_blocking() {
    let mut room = Room::<Wait>::default();
    let now = crate::time::now();
    let Resize::Marks(queued) = room.resize(now, false) else { panic!("a busy device is waited for") };
    assert!(room.resize_owed(), "nothing draws into the swap chain at its old size");
    assert_eq!(room.resize_deadline(), Some(now + RESIZE_CHECK), "asked again on a timer, covered or not");

    let later = now + ms(5);
    assert!(matches!(room.resize(later, false), Resize::Waits), "a resize meanwhile waits for the same work");
    assert_eq!(room.resize_deadline(), Some(later + RESIZE_CHECK));
    assert!(!room.resize_ready(later + RESIZE_CHECK));
    assert_eq!(room.resize_deadline(), Some(later + 2 * RESIZE_CHECK));

    queued.finish();
    assert!(room.resize_ready(later + 2 * RESIZE_CHECK), "the work queued at the resize is done: configure now");
    assert!(!room.resize_owed());
    assert_eq!(room.resize_deadline(), None);
}

#[test]
fn a_resize_on_an_idle_device_configures_at_once() {
    let mut room = Room::<Wait>::default();
    let now = crate::time::now();
    assert!(matches!(room.resize(now, true), Resize::Now));
    assert!(!room.resize_owed());

    let _queued = room.resize(now, false);
    assert!(matches!(room.resize(now, true), Resize::Now), "an owed size goes once the device is idle");
    assert!(!room.resize_owed());
}

#[test]
fn a_swap_chain_configured_or_made_again_owes_no_size() {
    let mut room = Room::<Wait>::default();
    let now = crate::time::now();
    let _queued = room.resize(now, false);
    room.reconfigured(true);
    assert!(!room.resize_owed(), "configured to the window's size meanwhile");

    let _queued = room.resize(now, false);
    room.reset();
    assert!(!room.resize_owed(), "a new swap chain is made at the window's size");
}
