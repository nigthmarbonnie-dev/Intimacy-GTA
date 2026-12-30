//! The choices of a talk or an evening together, shown the way the game shows its own: what is said stands at
//! the bottom of the screen, the answers hang on the buttons in the corner. There is no big panel, so the two
//! people stay in view, and the player is free to walk away, which counts as a no.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use bbc_mods::pause_entries::label_text;

use crate::math::Vec3;
use crate::native_ui::KitchenChoice;
use crate::rva::{clear_native_objective_text, entity_world_pos, is_ped_live, local_player_ped, show_objective_line};

/// Stands for this kind of choice where the game's own dialogs have their feed handle.
pub const HANDLE: u32 = 0xC0DE_0001;
/// The line is renewed before the game takes it down.
const LINE_REFRESH_MS: u64 = 4_000;
/// Walking this far away is an answer too.
const WALK_AWAY_M: f32 = 6.0;
const NO_ANSWER_MS: u64 = 60_000;
/// Presses this soon after opening belong to whatever opened it.
const DEAF_MS: u64 = 350;

struct Panel {
    title: u32,
    body: u32,
    /// Accept, option, back.
    answers: [u32; 3],
    opened_ms: u64,
    line_ms: u64,
    from: Option<Vec3>,
    buttons_up: bool,
    /// Who says something, and what.
    said: [String; 2],
    /// It stands on a tip, not in the game's line.
    tip: bool,
}

static PANEL: Mutex<Option<Panel>> = Mutex::new(None);
static OPEN: AtomicBool = AtomicBool::new(false);

#[inline]
pub fn is_open() -> bool {
    OPEN.load(Ordering::Acquire)
}

/// Empty rows under what is said: an answer can reach to the middle of the screen, so the line stands above them.
const LIFT: &str = "\n\n\n\n ";
/// Keeps the place of a line that stands on a tip of its own.
const EMPTY_LINE: &str = " \n\n\n\n\n ";

/// Name in pink, then what is said.
fn line(title: &str, body: &str) -> String {
    if title.is_empty() { body.to_owned() } else { format!("~COLOR_PINK~{title}~s~  {body}") }
}

fn player_pos() -> Option<Vec3> {
    local_player_ped().filter(|&p| is_ped_live(p)).and_then(entity_world_pos)
}

/// Shows the choice. `false` when the game's buttons are not available, so that the caller can fall back to
/// the game's dialog. Script thread only.
pub unsafe fn open_locked(title: u32, body: u32, accept: u32, option: u32, back: u32, now_ms: u64) -> bool {
    if !crate::prompt::is_choice_ready() {
        return false;
    }
    let Ok(mut slot) = PANEL.lock() else { return false };
    *slot = Some(Panel {
        title,
        body,
        answers: [accept, option, back],
        opened_ms: now_ms,
        line_ms: 0,
        from: player_pos(),
        buttons_up: false,
        said: Default::default(),
        tip: false,
    });
    OPEN.store(true, Ordering::Release);
    drop(slot);
    unsafe { pump_locked(now_ms) };
    true
}

/// Takes everything off the screen. Script thread only.
pub unsafe fn close_locked() {
    OPEN.store(false, Ordering::Release);
    if let Ok(mut slot) = PANEL.lock()
        && slot.take().is_some()
    {
        clear_native_objective_text();
        unsafe { crate::style::hide_line_locked() };
    }
    let _ = crate::prompt::set_choice_prompts(None);
}

/// Whether the player has answered by leaving or by not answering at all.
fn is_left(opened_ms: u64, now_ms: u64, from: Option<Vec3>, at: Option<Vec3>) -> bool {
    now_ms.saturating_sub(opened_ms) >= NO_ANSWER_MS || from.zip(at).is_some_and(|(a, b)| a.dist(b) > WALK_AWAY_M)
}

/// Keeps the line and the buttons up. Script thread only.
pub unsafe fn pump_locked(now_ms: u64) {
    let left = {
        let Ok(mut slot) = PANEL.try_lock() else { return };
        let Some(p) = slot.as_mut() else { return };
        if p.line_ms == 0 || now_ms.saturating_sub(p.line_ms) >= LINE_REFRESH_MS {
            let shown = |hash| label_text(hash).map(|t| t.1).unwrap_or_default();
            p.said = [shown(p.title), shown(p.body)];
            p.tip = crate::style::has_tip();
            let text = if p.tip { EMPTY_LINE.to_owned() } else { line(&p.said[0], &p.said[1]) + LIFT };
            crate::style::own(&text);
            if show_objective_line(&text, 2 * LINE_REFRESH_MS as u32) {
                p.line_ms = now_ms.max(1);
            }
        }
        if p.line_ms != 0 && p.tip {
            unsafe { crate::style::show_line_locked(&p.said[0], &p.said[1]) };
            if !crate::style::has_tip() {
                // No tip after all: the line has to say it.
                p.line_ms = 0;
            }
        }
        if !p.buttons_up {
            // A busy prompt manager is asked again on the next pump.
            let texts = p.answers.map(|h| label_text(h).map(|t| t.0));
            p.buttons_up = crate::prompt::set_choice_prompts(Some(texts.each_ref().map(|t| t.as_deref())));
        }
        is_left(p.opened_ms, now_ms, p.from, player_pos())
    };
    if left {
        crate::native_ui::choose(KitchenChoice::Decline, "walked away");
    }
}

/// Which answer a press stands for. Two at once are none.
fn answer(pressed: [bool; 3]) -> Option<KitchenChoice> {
    match pressed {
        [true, false, false] => Some(KitchenChoice::Bikini),
        [false, true, false] => Some(KitchenChoice::Nude),
        [false, false, true] => Some(KitchenChoice::Decline),
        _ => None,
    }
}

/// Every frame: hands the pressed answer on.
pub fn tick_frame(now_ms: u64, paused: bool) {
    if !is_open() {
        return;
    }
    let pressed = crate::prompt::poll_choice();
    let deaf = paused
        || PANEL.try_lock().map_or(true, |p| p.as_ref().is_none_or(|p| now_ms.saturating_sub(p.opened_ms) < DEAF_MS));
    if !deaf && let Some(choice) = answer(pressed) {
        crate::native_ui::choose(choice, "button");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_stands_out_from_what_is_said() {
        assert_eq!(line("MANDY", "How do we spend the evening?"), "~COLOR_PINK~MANDY~s~  How do we spend the evening?");
        assert_eq!(line("", "Hi."), "Hi.");
    }

    #[test]
    fn one_button_is_one_answer() {
        assert_eq!(answer([true, false, false]), Some(KitchenChoice::Bikini));
        assert_eq!(answer([false, true, false]), Some(KitchenChoice::Nude));
        assert_eq!(answer([false, false, true]), Some(KitchenChoice::Decline));
        assert_eq!(answer([true, false, true]), None);
        assert_eq!(answer([false; 3]), None);
    }

    #[test]
    fn walking_off_is_a_no() {
        let at = |x: f32| Some(Vec3::new(x, 0.0, 0.0));
        assert!(!is_left(1_000, 5_000, at(0.0), at(2.0)));
        assert!(is_left(1_000, 5_000, at(0.0), at(WALK_AWAY_M + 0.1)));
        assert!(is_left(1_000, 1_000 + NO_ANSWER_MS, at(0.0), at(0.0)));
        assert!(!is_left(1_000, 5_000, None, at(50.0)), "no start to measure from");
    }
}
