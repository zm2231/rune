use crate::Tx;

impl Tx {
    /// Wake the app's poll hook after an unscaled duration. This schedules a frame, not a view
    /// commit; poll returns true if state changed. No timer thread is created.
    ///
    /// Each wake fires once, and wakes stack: one asked before still fires when an earlier
    /// poll runs in between, and deadlines due by the same frame share its one poll. So a
    /// poll that asks `wake_after(d)` on every run starts a new chain of wakes each time
    /// something else makes it run, and an idle window polls more and more often (debug
    /// builds say so once a poll asks again while its last wake is pending, several runs in
    /// a row). To repeat, either ask only when arming the timer, ask [`Tx::wake_after_for`]
    /// with the timer's key, which replaces its last deadline, or ask [`Tx::wake_at`] on a
    /// fixed schedule, which a repeat of the same deadline doesn't add to:
    ///
    /// ```
    /// # struct State { next: f64 }
    /// fn poll(s: &mut State, clock: f64, tx: &mut rune::Tx) -> bool {
    ///     while s.next <= clock {
    ///         s.next += 0.25;
    ///     }
    ///     tx.wake_at(s.next);
    ///     false
    /// }
    /// ```
    ///
    /// For debounce, ask [`Tx::wake_after_for`] on each change: the timer fires once, a delay
    /// after the last one.
    ///
    /// `wake_after(Duration::ZERO)` from the poll asks for the next frame: a poll that steps
    /// its own animation from the frame clock keeps a shown window or overlay drawing at the
    /// display's rate this way, until it stops asking. That uses the display link on macOS and
    /// display vblank pacing on Windows; hidden, covered, faded out or unpaced, a wake due sooner
    /// than a frame waits about a frame (60 Hz), so a poll that keeps asking never spins the loop.
    #[cfg_attr(feature = "frame-profile", track_caller)]
    pub fn wake_after(&mut self, duration: std::time::Duration) {
        #[cfg(feature = "frame-profile")]
        crate::frame::live_log::waker(std::panic::Location::caller(), duration);
        self.wakes.push(crate::runtime::Wake::after(duration));
    }

    /// [`Tx::wake_after`] for the timer `key` names: asking again with the same key replaces
    /// its pending deadline instead of adding one, so only the latest fires. A key is a name
    /// (`"autosave"`, `format!("row-{id}")`) and belongs to the window; keyed and unkeyed
    /// wakes never replace each other. Once a keyed timer fired, asking with its key
    /// arms it again. A poll may ask on every run or only when it arms the timer: a deadline
    /// stays pending until it fires or the same key asks again.
    ///
    /// ```
    /// use std::time::Duration;
    /// # struct Draft { text: String, save_at: Option<f64> }
    /// # fn save(_: &str) {}
    /// fn edited(s: &mut Draft, text: String, tx: &mut rune::Tx) {
    ///     s.text = text;
    ///     s.save_at = Some(tx.clock() + 0.5);
    ///     tx.wake_after_for("autosave", Duration::from_millis(500));
    /// }
    ///
    /// fn poll(s: &mut Draft, clock: f64, _: &mut rune::Tx) -> bool {
    ///     if s.save_at.is_some_and(|at| clock >= at) {
    ///         s.save_at = None;
    ///         save(&s.text);
    ///     }
    ///     false
    /// }
    /// ```
    #[cfg_attr(feature = "frame-profile", track_caller)]
    pub fn wake_after_for(&mut self, key: impl Into<String>, duration: std::time::Duration) {
        #[cfg(feature = "frame-profile")]
        crate::frame::live_log::waker(std::panic::Location::caller(), duration);
        self.wakes.push(crate::runtime::Wake::after(duration).keyed(key.into()));
    }

    /// Ask for `poll` to run again for work queued in state.
    ///
    /// Called during a frame (from a handler—including a [`Tx::live_only`] handler—or from
    /// `poll`), this runs one more round of that same frame's `poll` loop before the view
    /// commits (bounded by `MAX_POLL_ROUNDS` = 4). Called outside a frame (such as from
    /// [`AppHandle::update`](crate::AppHandle::update)), this schedules a poll on the next turn.
    /// Ordinary non-`live_only` handlers already trigger a same-frame follow-up `poll`
    /// automatically and do not need to call this.
    ///
    /// ```no_run
    /// use rune::{El, Tx, el};
    ///
    /// struct State { dirty_query: bool }
    ///
    /// fn row() -> El {
    ///     el().on_hover_change(|s: &mut State, inside, tx: &mut Tx| {
    ///         tx.live_only();
    ///         if inside {
    ///             s.dirty_query = true;
    ///             tx.request_poll();
    ///         }
    ///     })
    /// }
    /// ```
    #[cfg_attr(feature = "frame-profile", track_caller)]
    pub fn request_poll(&mut self) {
        #[cfg(feature = "frame-profile")]
        crate::frame::live_log::waker(std::panic::Location::caller(), std::time::Duration::ZERO);
        self.request_poll = true;
    }

    /// The window's logical clock in seconds as this handler or poll runs: the `clock` `poll`
    /// gets, and the frame's for a handler. Headless runs step it virtually, so a state
    /// machine that stamps its timers with it (`rune::machine`) runs the same in a script.
    /// 0 for a `Tx` no runtime made.
    pub fn clock(&self) -> f64 {
        self.clock
    }

    /// Wake the app's poll hook once the clock reaches `due` (seconds on [`Tx::clock`]); a
    /// deadline already past wakes the next frame. A timed state stores its deadline and asks
    /// for it here, and its poll checks `clock >= due` to fire the timer as an event. A NaN
    /// `due` wakes the next frame and a positive-infinite one never wakes. Like
    /// [`Tx::wake_after`]'s, the wake fires once, but asking again for a deadline already
    /// pending (to within a microsecond) adds nothing, so a poll may ask on every run.
    #[cfg_attr(feature = "frame-profile", track_caller)]
    pub fn wake_at(&mut self, due: f64) {
        #[cfg(feature = "frame-profile")]
        crate::frame::live_log::waker(std::panic::Location::caller(), std::time::Duration::try_from_secs_f64((due - self.clock).max(0.0)).unwrap_or(std::time::Duration::MAX));
        if due.is_nan() {
            self.wakes.push(crate::runtime::Wake::at(self.clock));
        } else if due < f64::INFINITY {
            self.wakes.push(crate::runtime::Wake::at(due));
        }
    }

    /// [`Tx::wake_at`] for the timer `key` names: asking again with the same key replaces its
    /// pending deadline, so a poll that re-arms one timer to a new time on each run leaves only
    /// the latest armed. A positive-infinite `due` cancels the key's pending deadline, and a
    /// NaN one wakes the next frame. Keys work as [`Tx::wake_after_for`]'s do, and share its
    /// keys: either form replaces a deadline the other asked for with the same key.
    ///
    /// ```
    /// # struct Clock { minute: u64 }
    /// # fn wall_seconds() -> f64 { 0.0 }
    /// fn poll(s: &mut Clock, clock: f64, tx: &mut rune::Tx) -> bool {
    ///     let wall = wall_seconds();
    ///     let minute = (wall / 60.0) as u64;
    ///     let changed = std::mem::replace(&mut s.minute, minute) != minute;
    ///     tx.wake_at_for("minute", clock + (60.0 - wall % 60.0));
    ///     changed
    /// }
    /// ```
    #[cfg_attr(feature = "frame-profile", track_caller)]
    pub fn wake_at_for(&mut self, key: impl Into<String>, due: f64) {
        #[cfg(feature = "frame-profile")]
        crate::frame::live_log::waker(std::panic::Location::caller(), std::time::Duration::try_from_secs_f64((due - self.clock).max(0.0)).unwrap_or(std::time::Duration::MAX));
        let due = if due.is_nan() { self.clock } else { due };
        self.wakes.push(crate::runtime::Wake::at(due).keyed(key.into()));
    }
}
