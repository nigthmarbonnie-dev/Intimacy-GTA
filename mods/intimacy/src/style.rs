//! What the mod says in the colours of Vice City: the tip at the top of the screen and the line of a talk at the
//! bottom stand on violet and pink glass. The game's own texts keep their looks.
//!
//! The game works out the colour of every piece of its interface in one function. Ours answers for the pieces that
//! show a text of the mod. What is said in a talk stands on a copy of a whole tip.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use crate::rva::{is_valid_ptr, rd};

// ============================================================================
// The game's interface
// ============================================================================

/// Colour of a widget: `(widget, *mut [r, g, b, a])`.
const RVA_WIDGET_COLOR: usize = 0x0059_1A70;
const ENTRY_WIDGET_COLOR: &[u8] = &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x38, 0x48, 0x89, 0xD6, 0x48, 0x89, 0xCF];
static ORIG_WIDGET_COLOR: AtomicUsize = AtomicUsize::new(0);

/// Have everything about a widget worked out again, and what is around it moved.
const RVA_CHANGED: usize = 0x0066_9E30;
const ENTRY_CHANGED: &[u8] = &[0x56, 0x48, 0x83, 0xEC, 0x20, 0x81, 0x89, 0x4C, 0x01, 0x00, 0x00, 0x7F, 0xFF, 0xFF, 0xFF];
/// A widget and what stands in it can be seen from now on.
const RVA_APPEARED: usize = 0x0066_A2E0;
const ENTRY_APPEARED: &[u8] = &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0xBA, 0x01, 0x00, 0x00, 0x00, 0x48, 0x89, 0xCE, 0xC6, 0x81, 0x55, 0x01, 0x00, 0x00, 0x01];
const RVA_MOVED: usize = 0x00CD_CEB0;
const ENTRY_MOVED: &[u8] = &[0x56, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xCE, 0x48, 0x8B, 0x49, 0x70, 0xBA, 0x00, 0x0A, 0x00, 0x00];

/// Roots of the two parts of the interface, kept in the game image.
const RVA_LINE_ROOT: usize = 0x074E_5400;
const RVA_TIP_ROOT: usize = 0x074E_40B0;
const TIP_VIEW: u32 = 0x99DE_B9C4;
const LINE_VIEW: u32 = 0x099D_99B5;

/// Free room around a widget: left, top, right, bottom.
const W_MARGIN: usize = 0x30;
const W_PARENT: usize = 0x70;
/// What a widget does by itself: a list, with its length (two bytes) at +8.
const W_BEHAVIOURS: usize = 0x78;
const W_VIEW: usize = 0x80;
const W_PLACE: usize = 0x120;
const W_ID: usize = 0x134;
/// At most this high; -1 = as high as it likes.
const W_MAX_HEIGHT: usize = 0x44;
/// Exactly this wide and high, when both modes below are 0; 1 = as large as what stands in it.
const W_EXACT: usize = 0x48;
const W_EXACT_MODE: usize = 0x58;
/// Across, then down: 0 = at the start, 1 = in the middle, 2 = at the end, 3 = as large as its place.
const W_ALIGN: usize = 0x60;
/// The class of a text.
const RVA_TEXT_CLASS: usize = 0x061A_2C90;
/// Whether it is meant to be seen, whether it is: one byte each.
const W_SEEN: usize = 0x154;
const W_TEXT: usize = 0x190;
/// The label it shows when it has no text of its own.
const W_LABEL: usize = 0x198;
/// The same text in capitals.
const W_TEXT_CAPS: usize = 0x1B0;

/// One tip: the strip with the text, the name below it.
const TIP_ITEM: u32 = 0x7998_518A;
const TIP_STRIP: u32 = 0xE201_999F;
const TIP_TEXT: u32 = 0x9C1D_5C2E;
const TIP_NAME: u32 = 0x7D85_E033;
/// What stands behind a text: the blurred view, and a dark coat on it.
const GLASS: u32 = 0x3461_60C8;
const GLASS_VIEW: u32 = 0xBC32_6DFD;
const GLASS_COAT: u32 = 0x8D55_274F;
const GLASS_EDGE: u32 = 0x75C4_D8BD;
/// The line at the bottom, and an empty place above it.
const LINE_LIST: u32 = 0xD002_DFDF;
const LINE_UNDER: u32 = 0xD6FE_EAB3;
const LINE_TEXT: u32 = 0x9C4A_6C29;

fn id(w: usize) -> u32 {
    unsafe { rd::<u32>(w + W_ID) }.unwrap_or(0)
}

fn up(w: usize) -> usize {
    unsafe { rd::<usize>(w + W_PARENT) }.filter(|&p| is_valid_ptr(p)).unwrap_or(0)
}

/// What stands in a widget. The game says whether it is one that can hold others.
fn kids(w: usize) -> Vec<usize> {
    if !is_valid_ptr(w) {
        return Vec::new();
    }
    unsafe { bbc_mods::pause_entries::widget_children(BASE.load(Ordering::Acquire), w) }
}

/// The first widget below `w` that `is` says yes to.
fn find(w: usize, depth: u32, is: &dyn Fn(usize) -> bool) -> Option<usize> {
    if is(w) {
        return Some(w);
    }
    if depth == 0 {
        return None;
    }
    kids(w).into_iter().find_map(|k| find(k, depth - 1, is))
}

// ============================================================================
// Which texts are the mod's
// ============================================================================

const LONGEST: usize = 1024;
/// Texts shown lately, as hashes: the interface is drawn on another thread and must never wait.
static OURS: [AtomicU64; 16] = [const { AtomicU64::new(0) }; 16];
static NEXT: AtomicUsize = AtomicUsize::new(0);

fn hash(bytes: impl Iterator<Item = u8>) -> u64 {
    bytes.take(LONGEST).fold(0xCBF2_9CE4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01B3))
}

/// Remembers a text the mod is about to show.
pub fn own(text: &str) {
    let h = hash(text.bytes());
    if !OURS.iter().any(|o| o.load(Ordering::Relaxed) == h) {
        OURS[NEXT.fetch_add(1, Ordering::Relaxed) % OURS.len()].store(h, Ordering::Release);
    }
}

fn is_ours(text_widget: usize) -> bool {
    let Some(p) = (unsafe { rd::<usize>(text_widget + W_TEXT) }).filter(|&p| is_valid_ptr(p)) else { return false };
    let bytes = (0..LONGEST).map_while(|i| unsafe { rd::<u8>(p + i) }.filter(|&b| b != 0));
    let h = hash(bytes);
    OURS.iter().any(|o| o.load(Ordering::Acquire) == h)
}

// ============================================================================
// Colours
// ============================================================================

/// Red, green, blue and how much of it covers what is behind.
type Rgba = [u8; 4];
const NAME: Rgba = [0xFF, 0x7A, 0xBE, 0xFF];
/// Shines through the blurred view.
const VIOLET_PINK: Rgba = [0xE0, 0x62, 0xD2, 0xFF];
/// Keeps white letters readable on it.
const COAT: Rgba = [0xFF, 0x9C, 0xFF, 0x70];
const NOTHING: Rgba = [0, 0, 0, 0];

/// The mod's colour for a widget; `None` leaves the game's.
fn colour(w: usize) -> Option<Rgba> {
    let part = id(w);
    match unsafe { rd::<u32>(w + W_VIEW) }? {
        TIP_VIEW => {
            let (strip, paint) = match part {
                TIP_NAME => (kids(up(w)).into_iter().find(|&k| id(k) == TIP_STRIP)?, NAME),
                GLASS_VIEW if id(up(w)) == GLASS => (up(up(w)), VIOLET_PINK),
                GLASS_COAT if id(up(w)) == GLASS => (up(up(w)), COAT),
                _ => return None,
            };
            if strip == 0 || id(strip) != TIP_STRIP || id(up(strip)) != TIP_ITEM {
                return None;
            }
            is_ours(kids(strip).into_iter().find(|&k| id(k) == TIP_TEXT)?).then_some(paint)
        }
        LINE_VIEW => {
            let shown = SHOWN.load(Ordering::Acquire);
            match part {
                GLASS_VIEW => Some(if shown { VIOLET_PINK } else { NOTHING }),
                GLASS_COAT => Some(if shown { COAT } else { NOTHING }),
                GLASS_EDGE | TIP_TEXT => (!shown).then_some(NOTHING),
                TIP_NAME => Some(if shown { NAME } else { NOTHING }),
                _ => None,
            }
        }
        _ => None,
    }
}

unsafe extern "win64" fn hook_widget_color(w: usize, out: *mut u8) -> usize {
    let orig: unsafe extern "win64" fn(usize, *mut u8) -> usize =
        unsafe { std::mem::transmute(ORIG_WIDGET_COLOR.load(Ordering::Acquire)) };
    let r = unsafe { orig(w, out) };
    if READY.load(Ordering::Relaxed)
        && is_valid_ptr(w)
        && !out.is_null()
        && let Some(paint) = colour(w)
    {
        // How far the widget has faded in stays the game's business.
        let shown = unsafe { *out.add(3) };
        let alpha = (u32::from(paint[3]) * u32::from(shown) / 255) as u8;
        unsafe { std::ptr::copy_nonoverlapping([paint[0], paint[1], paint[2], alpha].as_ptr(), out, 4) };
    }
    r
}

static READY: AtomicBool = AtomicBool::new(false);
static BASE: AtomicUsize = AtomicUsize::new(0);

/// Without it everything looks the way the game shows it.
pub fn install(base: usize) {
    BASE.store(base, Ordering::Release);
    let ours = [(RVA_CHANGED, ENTRY_CHANGED), (RVA_MOVED, ENTRY_MOVED), (RVA_APPEARED, ENTRY_APPEARED)];
    if !ours.iter().all(|(rva, entry)| crate::rva::check_bytes(base + rva, entry)) {
        tracing::warn!("intimacy/style: no own colours: another game version");
        return;
    }
    let hook = hook_widget_color as *const () as usize;
    if let Err(e) = bbc_mods::host::detour(base + RVA_WIDGET_COLOR, ENTRY_WIDGET_COLOR, hook, &ORIG_WIDGET_COLOR) {
        tracing::warn!("intimacy/style: no own colours: {e}");
        return;
    }
    READY.store(true, Ordering::Release);
    tracing::info!("intimacy/style: colours ready");
}

// ============================================================================
// A tip in place of the line
// ============================================================================

/// Keeps the tip off the game's subtitles, which stand right above it.
const GAP: f32 = 24.0;
/// What the mod says now and who says it, for the copy of a tip that stands in the line's place.
const LABELS: [u32; 2] = [0xBEBE_5340, 0xBEBE_5341];
static SAID: Mutex<[String; 2]> = Mutex::new([String::new(), String::new()]);
/// The tip is on the screen.
static SHOWN: AtomicBool = AtomicBool::new(false);
/// The copy did not work once: no more tries.
static GAVE_UP: AtomicBool = AtomicBool::new(false);

/// The pieces of a tip the mod uses: the strip, its text and the name below it.
#[derive(Clone, Copy)]
struct Tip {
    whole: usize,
    strip: usize,
    texts: [usize; 2],
}

impl Tip {
    fn of(whole: usize) -> Option<Tip> {
        let parts = kids(whole);
        let name = parts.iter().copied().find(|&k| id(k) == TIP_NAME)?;
        let (strip, text) = parts.iter().filter(|&&k| id(k) == TIP_STRIP).find_map(|&k| {
            let s = kids(k);
            (s.len() == 3 && id(s[0]) == GLASS && id(s[1]) == GLASS_EDGE && id(s[2]) == TIP_TEXT).then(|| (k, s[2]))
        })?;
        Some(Tip { whole, strip, texts: [text, name] })
    }

    fn pieces(&self) -> Vec<usize> {
        let mut all = vec![self.whole, self.strip, self.texts[1]];
        for k in kids(self.strip) {
            all.push(k);
            all.extend(kids(k));
        }
        all
    }

    /// As large as its texts, or without any room; in the middle of its place, at the top.
    unsafe fn fit(&self, shown: bool) {
        unsafe {
            std::ptr::write_volatile((self.whole + W_EXACT) as *mut [f32; 2], [0.0, 0.0]);
            std::ptr::write_volatile((self.whole + W_EXACT_MODE) as *mut [u32; 2], [u32::from(shown); 2]);
            std::ptr::write_volatile((self.whole + W_ALIGN) as *mut [u32; 2], [1, 0]);
            std::ptr::write_volatile((self.whole + W_MARGIN) as *mut [f32; 4], [0.0, if shown { GAP } else { 0.0 }, 0.0, 0.0]);
        }
    }

    unsafe fn say_locked(&self, base: usize, what: [&str; 2]) {
        for ((label, text), widget) in LABELS.into_iter().zip(what).zip(self.texts) {
            bbc_mods::pause_entries::set_shown_label(label, Some(if text.is_empty() { " " } else { text }));
            unsafe { bbc_mods::pause_entries::show_label(base, widget, label) };
        }
    }
}

/// The widget with the text of the line, from the list it stands in.
fn line_of(list: usize) -> Option<usize> {
    find(list, 4, &|w| id(w) == LINE_TEXT)
}

/// The list the line stands in, and the empty place in it.
fn line_place(base: usize) -> Option<(usize, usize)> {
    let list = find(base + RVA_LINE_ROOT, 12, &|w| id(w) == LINE_LIST)?;
    Some((list, kids(list).into_iter().find(|&k| id(k) == LINE_UNDER)?))
}

unsafe fn redraw_locked(base: usize, pieces: impl IntoIterator<Item = usize>) {
    let changed: unsafe extern "win64" fn(usize) = unsafe { std::mem::transmute(base + RVA_CHANGED) };
    let moved: unsafe extern "win64" fn(usize) = unsafe { std::mem::transmute(base + RVA_MOVED) };
    for w in pieces {
        unsafe {
            changed(w);
            moved(w);
        }
    }
}

/// Whether what the mod says gets a tip of its own. The line itself is empty then and only keeps its place.
pub fn has_tip() -> bool {
    READY.load(Ordering::Acquire) && !GAVE_UP.load(Ordering::Acquire)
}

/// Shows what `name` `said` on a tip where the empty line stands. Script thread only: the interface is not being
/// updated then.
pub unsafe fn show_line_locked(name: &str, said: &str) {
    if !has_tip() {
        return;
    }
    let base = BASE.load(Ordering::Acquire);
    let Some((list, under)) = line_place(base) else { return };
    // The line itself takes a frame or two to arrive.
    let Some(line) = line_of(list).filter(|&w| is_ours(w)) else { return };
    let there = kids(under).into_iter().find_map(Tip::of);
    let Ok(mut before) = SAID.lock() else { return };
    if there.is_some() && before[0] == said && before[1] == name && SHOWN.load(Ordering::Acquire) {
        return;
    }
    let Some(tip) = there.or_else(|| unsafe { make_tip_locked(base, under) }) else {
        tracing::warn!("intimacy/style: no tip for the line");
        GAVE_UP.store(true, Ordering::Release);
        return;
    };
    *before = [said.to_owned(), name.to_owned()];
    SHOWN.store(true, Ordering::Release);
    // The place keeps its height, so nothing around it moves.
    let top = |w: usize| unsafe { rd::<f32>(w + W_PLACE + 4) }.unwrap_or(0.0);
    let height = (top(line) - top(under)).clamp(0.0, 200.0);
    let appeared: unsafe extern "win64" fn(usize) = unsafe { std::mem::transmute(base + RVA_APPEARED) };
    unsafe {
        std::ptr::write_volatile((under + W_MAX_HEIGHT) as *mut f32, height);
        tip.fit(true);
        for w in [tip.whole, tip.strip, tip.texts[1]] {
            if rd::<[u8; 2]>(w + W_SEEN) != Some([1, 1]) {
                std::ptr::write_volatile((w + W_SEEN) as *mut u8, 1);
                appeared(w);
            }
        }
        tip.say_locked(base, [said, name]);
        redraw_locked(base, [under].into_iter().chain(tip.pieces()));
    }
}

/// The copy `mine` must not free the texts of the original.
unsafe fn unshare_texts(base: usize, mine: usize, theirs: usize, depth: u32) {
    unsafe {
        if rd::<usize>(mine) == Some(base + RVA_TEXT_CLASS) {
            for at in [W_TEXT, W_TEXT_CAPS] {
                if rd::<usize>(mine + at) == rd::<usize>(theirs + at) {
                    std::ptr::write_volatile((mine + at) as *mut usize, 0);
                }
            }
        } else if depth < 8 {
            for (m, t) in kids(mine).into_iter().zip(kids(theirs)) {
                unshare_texts(base, m, t, depth + 1);
            }
        }
    }
}

unsafe fn make_tip_locked(base: usize, under: usize) -> Option<Tip> {
    let from = find(base + RVA_TIP_ROOT, 16, &|w| Tip::of(w).is_some()).and_then(Tip::of)?;
    let prepare = |copy: usize| unsafe {
        let Some(tip) = Tip::of(copy) else { return };
        tip.fit(true);
        // What the tip does by itself (fading, moving) shares memory with the original: the copy goes without it.
        if let Some(list) = rd::<usize>(copy + W_BEHAVIOURS).filter(|&l| l != 0) {
            std::ptr::write_volatile((list + 8) as *mut u16, 0);
        }
        unshare_texts(base, copy, from.whole, 0);
        for (text, label) in tip.texts.into_iter().zip(LABELS) {
            std::ptr::write_volatile((text + W_LABEL) as *mut u32, label);
        }
    };
    let copy = unsafe { bbc_mods::pause_entries::copy_widget_into(base, from.whole, under, 0, prepare) };
    tracing::info!("intimacy/style: tip for the line: {}", copy.is_some());
    copy.and_then(Tip::of)
}

/// The mod's line is gone, and the tip with it. Script thread only.
pub unsafe fn hide_line_locked() {
    if !SHOWN.swap(false, Ordering::AcqRel) {
        return;
    }
    let base = BASE.load(Ordering::Acquire);
    let Some((_, under)) = line_place(base) else { return };
    let Some(tip) = kids(under).into_iter().find_map(Tip::of) else { return };
    unsafe {
        std::ptr::write_volatile((under + W_MAX_HEIGHT) as *mut f32, -1.0);
        tip.fit(false);
        tip.say_locked(base, ["", ""]);
        redraw_locked(base, [under].into_iter().chain(tip.pieces()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_known_by_its_bytes() {
        assert_ne!(hash("ДИЛАН".bytes()), hash("ДИЛАН ".bytes()));
        own("Aim at him.");
        let known = |t: &str| OURS.iter().any(|o| o.load(Ordering::Acquire) == hash(t.bytes()));
        assert!(known("Aim at him."));
        assert!(!known("Mission passed"));
        for i in 0..OURS.len() {
            own(&format!("text {i}"));
        }
        assert!(!known("Aim at him."), "only the latest texts are kept");
        assert!(known("text 0") && known("text 15"));
    }
}
