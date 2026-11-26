use std::sync::{Arc, Mutex, OnceLock};

/// Why a notification that `post` took didn't show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The app's notifications are off (`Permission::Denied`), or the person turned them down
    /// when the post asked.
    Denied,
    /// The system refused it, with its description of why.
    System(String),
}

/// A notification `post` took that the system didn't show, from `on_post_error`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostError {
    /// The id it was posted under (`Notification::new`).
    pub id: String,
    pub failure: Failure,
}

impl std::fmt::Display for PostError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.failure {
            Failure::Denied => write!(f, "{} was not posted: notifications are off for this app", self.id),
            Failure::System(why) => write!(f, "{} was not posted: {why}", self.id),
        }
    }
}

impl std::error::Error for PostError {}

/// Shared rather than owned, so a report takes the handler out from under the lock before
/// running it: the handler is free to call `on_post_error` itself.
type ErrorHandler = Arc<dyn Fn(PostError) + Send + Sync>;

pub(crate) fn error_handler() -> &'static Mutex<Option<ErrorHandler>> {
    static HANDLER: OnceLock<Mutex<Option<ErrorHandler>>> = OnceLock::new();
    HANDLER.get_or_init(|| Mutex::new(None))
}

#[cfg_attr(not(any(target_os = "linux", target_os = "macos", target_os = "ios", target_os = "windows")), allow(dead_code))]
pub(crate) fn report(id: &str, failure: Failure) {
    let handler = error_handler().lock().unwrap_or_else(|e| e.into_inner()).clone();
    let Some(f) = handler else { return };
    super::caught("a post error handler", (), || f(PostError { id: id.to_owned(), failure }));
}
