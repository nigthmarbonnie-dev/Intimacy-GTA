//! "Support the Author": one row at the very bottom of the mod's settings that opens the
//! Intimacy channel in the browser. Nothing is paid, locked or shown unless the player picks it.

use std::sync::atomic::{AtomicU64, Ordering};

/// Where the row leads. The pinned post there says how to help, so the payment service can
/// change without a new build.
pub const URL: &str = "https://t.me/Intimacy_GTA";

const FAILED_TITLE: &str = "Support the Author";
const FAILED_BODY: &str = "Could not open the browser. The channel: t.me/Intimacy_GTA";

/// A held Right must not open a new tab on every repeat.
const COOLDOWN_MS: u64 = 5_000;

/// When the channel was opened last; 0 = not yet.
static OPENED_MS: AtomicU64 = AtomicU64::new(0);

/// True when nothing was opened in the last few seconds.
fn may_open(last: u64, now: u64) -> bool {
    last == 0 || now.saturating_sub(last) >= COOLDOWN_MS
}

/// The row's value: 1 while the channel is being opened.
pub fn value() -> usize {
    usize::from(!may_open(OPENED_MS.load(Ordering::Acquire), crate::now_ms()))
}

/// The row was stepped to `index`; only 1 opens anything.
pub fn set_value(index: usize) {
    if index != 1 {
        return;
    }
    let now = crate::now_ms().max(1);
    if !may_open(OPENED_MS.load(Ordering::Acquire), now) {
        return;
    }
    OPENED_MS.store(now, Ordering::Release);
    tracing::info!("intimacy/support: opening {URL}");
    // Off the game's thread: the shell can take seconds to start a browser.
    let started = std::thread::Builder::new().name("intimacy-support".into()).spawn(|| {
        if !open_url(URL) {
            tracing::warn!("intimacy/support: the browser did not open");
            crate::undress::request_toast(FAILED_TITLE, FAILED_BODY, 8.0);
        }
    });
    if started.is_err() {
        crate::undress::request_toast(FAILED_TITLE, FAILED_BODY, 8.0);
    }
}

#[cfg(not(test))]
fn open_url(url: &str) -> bool {
    use windows_sys::Win32::System::Com::{
        COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
    };
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (verb, target) = (wide("open"), wide(url));
    // SAFETY: both strings are NUL-terminated and outlive the call; the other pointers are null.
    unsafe {
        let com = CoInitializeEx(std::ptr::null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32);
        let result = ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
        if com >= 0 {
            CoUninitialize();
        }
        result as isize > 32
    }
}

/// Tests never start a browser.
#[cfg(test)]
fn open_url(_url: &str) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_right_opens_the_channel_once() {
        assert!(may_open(0, 1));
        assert!(!may_open(1_000, 1_000));
        assert!(!may_open(1_000, 1_000 + COOLDOWN_MS - 1));
        assert!(may_open(1_000, 1_000 + COOLDOWN_MS));
    }

    #[test]
    fn the_row_leads_to_the_channel_only() {
        assert_eq!(URL, "https://t.me/Intimacy_GTA");
        assert!(FAILED_BODY.ends_with(URL.trim_start_matches("https://")));
    }
}
