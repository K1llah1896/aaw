//! Containment helpers for the window procedures.
//!
//! A panic that unwinds out of an `extern "system"` function aborts the whole
//! process, which for a resident trainer means the overlay disappears without
//! a word and the running session is lost. [`guarded`] catches that unwind at
//! the boundary and hands it to a reporting closure, so the window keeps
//! answering messages.
//!
//! Catching the unwind is only half of the job: the panic may have happened
//! while the overlay state was exclusively held, which poisons the mutex. The
//! [`lock_recovering_poison`] and [`with_lock`] helpers recover the inner value
//! instead of turning every later shortcut and click into a silent no-op.

use std::any::Any;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// What a contained panic reported. Kept as plain data so it can be logged and
/// asserted on without depending on the panic payload type.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PanicInfo {
    pub location: String,
    pub message: String,
}

impl PanicInfo {
    /// The `location=… message=…` tail every panic log line uses.
    pub fn fields(&self) -> String {
        format!("location={} message={}", self.location, self.message)
    }
}

/// Location of the most recent panic, recorded by the panic hook. `catch_unwind`
/// only hands back the payload, so the location has to be remembered separately.
static LAST_LOCATION: Mutex<Option<String>> = Mutex::new(None);

/// Record where a panic happened. Called from the installed panic hook.
pub fn note_panic_location(location: Option<&std::panic::Location<'_>>) {
    if let Ok(mut slot) = LAST_LOCATION.lock() {
        *slot = location.map(|location| location.to_string());
    }
}

/// The location recorded by the last panic, or `unknown`.
pub fn last_panic_location() -> String {
    LAST_LOCATION
        .lock()
        .ok()
        .and_then(|slot| slot.clone())
        .unwrap_or_else(|| "unknown".to_string())
}

/// Describe a caught panic payload.
pub fn describe(payload: &(dyn Any + Send)) -> PanicInfo {
    let message = if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_string()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        // A panic with a non-string payload carries no message of its own.
        "non-string panic payload".to_string()
    };
    PanicInfo {
        location: last_panic_location(),
        message,
    }
}

/// Lock a mutex, recovering the value when the previous holder panicked.
///
/// A poisoned lock means "some code panicked while holding this". Every
/// mutation in this application is a short critical section over plain state,
/// and the panic path repairs the state afterwards, so refusing to continue
/// would be worse than continuing: it would mute every later command.
pub fn lock_recovering_poison<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Run `body` under the lock, recovering a poisoned lock the same way.
pub fn with_lock<T, R>(mutex: &Mutex<T>, body: impl FnOnce(&mut T) -> R) -> R {
    let mut guard = lock_recovering_poison(mutex);
    body(&mut guard)
}

/// Run `body`, catching an unwinding panic and reporting it.
///
/// `on_panic` receives the described panic, `fallback` produces the value the
/// caller would return for a message it cannot handle, and `body` is the work
/// itself. A successful body keeps its value.
pub fn guarded<R>(
    on_panic: impl FnOnce(&PanicInfo),
    fallback: impl FnOnce() -> R,
    body: impl FnOnce() -> R,
) -> R {
    match catch_unwind(AssertUnwindSafe(body)) {
        Ok(value) => value,
        Err(payload) => {
            let info = describe(payload.as_ref());
            on_panic(&info);
            fallback()
        }
    }
}

/// Whether the panic test hook is enabled. Only the exact value `1` turns it on,
/// so a stray variable with any other value leaves the hook inert.
pub fn panic_test_enabled_from(value: Option<&str>) -> bool {
    value == Some("1")
}

/// What the user is told when the foreground watch cannot be installed.
///
/// The application keeps running: the trainer still works, only the automatic
/// pause on focus loss is gone, so the message must name the manual escape
/// hatches instead of suggesting a restart that would change nothing.
pub fn foreground_watch_notice(show_hide: &str, pause: &str) -> String {
    format!(
        "aim-anywhere 无法监听前台窗口变化。\n\n切换到别的应用时，叠加层不会自动暂停，训练中的点击仍会被计分。\n\n请用 {pause} 手动暂停，或用 {show_hide} 隐藏叠加层。"
    )
}

/// Whether the panic test hook is enabled for this process.
pub fn panic_test_enabled() -> bool {
    let value = std::env::var_os("AIM_ANYWHERE_ALLOW_PANIC_TEST");
    let value = value.as_deref().and_then(|value| value.to_str());
    panic_test_enabled_from(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::thread;

    #[test]
    fn a_poisoned_lock_still_yields_its_value() {
        let mutex = Arc::new(Mutex::new(Vec::new()));
        let other = Arc::clone(&mutex);
        let holder = thread::spawn(move || {
            let mut guard = other.lock().unwrap();
            guard.push(1);
            panic!("holder panics while locked");
        });
        assert!(holder.join().is_err(), "the holder thread must unwind");
        assert!(mutex.is_poisoned(), "the mutex must be poisoned");

        // The value written before the panic is still there and mutable.
        let length = with_lock(&mutex, |items| {
            items.push(2);
            items.len()
        });
        assert_eq!(length, 2, "recovering the lock must keep the earlier push");
        assert_eq!(lock_recovering_poison(&mutex)[..], [1, 2]);
    }

    #[test]
    fn a_body_without_a_panic_keeps_its_value() {
        let value = guarded(|_info| {}, || -1, || 42);
        assert_eq!(value, 42);
    }

    #[test]
    fn a_panic_is_described_and_the_fallback_is_used() {
        let mut reported = None;
        let value = guarded(
            |info| reported = Some(info.clone()),
            || -1,
            || panic!("boom {}", 7),
        );
        assert_eq!(value, -1, "a caught panic returns the fallback");
        let info = reported.expect("the panic must be reported");
        assert_eq!(info.message, "boom 7");
        assert!(!info.location.is_empty(), "a location is always reported");
        assert!(info.fields().starts_with("location="));
    }

    #[test]
    fn the_panic_location_can_be_recorded_and_read() {
        note_panic_location(Some(std::panic::Location::caller()));
        let location = last_panic_location();
        assert!(
            location.contains("resilience.rs"),
            "expected this file in {location}"
        );
    }

    #[test]
    fn the_degraded_watch_notice_names_both_shortcuts() {
        let notice = foreground_watch_notice("Ctrl+Alt+Shift+A", "Ctrl+Alt+Shift+P");
        assert!(
            notice.contains("Ctrl+Alt+Shift+P"),
            "the pause shortcut: {notice}"
        );
        assert!(
            notice.contains("Ctrl+Alt+Shift+A"),
            "the show/hide shortcut: {notice}"
        );
        assert!(notice.contains("不会自动暂停"), "what is missing: {notice}");
    }

    #[test]
    fn only_the_exact_value_turns_the_panic_test_on() {
        assert!(panic_test_enabled_from(Some("1")));
        assert!(!panic_test_enabled_from(Some("0")));
        assert!(!panic_test_enabled_from(Some("true")));
        assert!(!panic_test_enabled_from(Some("")));
        assert!(!panic_test_enabled_from(None));
    }
}
