//! Jason's light blue eyes for whoever a character swap has put in Lucia's place.
//!
//! Eyes are a piece of their own in this game, worn like clothes. Jason's do not sit right in a woman's face, and
//! the colour other people's have is lost when their look is put together from single pieces, as it is for a
//! protagonist. So she keeps her own piece, and only the picture of the iris that goes with it is exchanged for
//! Jason's. That holds for every change of clothes until the game is closed. Lucia as herself is left alone.

use crate::rva::{for_each_live_ped, is_lucia_ped};
use crate::undress::{Piece, SLOT_HEADS, is_lucias_head, item_texture_locked, set_item_texture_locked, worn_texture};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

const SLOT_EYES: u32 = 0xEA24_B45E;
const JASONS_EYES: u32 = 0x9035_5D25;
const LOOK_EVERY_MS: u64 = 700;
/// Her clothes have to have stayed the same for so long before she is dressed anew: a request carries all she
/// wears at that moment, and would undo what the game puts on her meanwhile, above all while a save loads.
const SETTLED_MS: u64 = 8_000;
/// Being dressed anew takes a moment to show. Then it is time to try again, but not for ever.
const TRY_AGAIN_MS: u64 = 4_000;
const TRIES: u8 = 4;

static ENABLED: AtomicBool = AtomicBool::new(false);
static DUE: AtomicBool = AtomicBool::new(false);
static LAST_LOOK_MS: AtomicU64 = AtomicU64::new(0);
static TRIED: Mutex<Vec<Tried>> = Mutex::new(Vec::new());
/// What she wore at the last looks, and since when.
static WORN: Mutex<Vec<Worn>> = Mutex::new(Vec::new());
/// Eye pieces that have another iris now, with the one they had.
static CHANGED: Mutex<Vec<(u32, u64)>> = Mutex::new(Vec::new());

#[derive(Clone, Copy)]
struct Tried {
    ped: usize,
    /// The iris she is to get: another one starts the count afresh.
    texture: u64,
    times: u8,
    at_ms: u64,
}

#[derive(Clone, Debug)]
struct Worn {
    ped: usize,
    pieces: Vec<Piece>,
    since_ms: u64,
}

/// Whether `ped` has worn the same for a while.
fn is_settled(seen: &mut Vec<Worn>, ped: usize, pieces: &[Piece], now: u64) -> bool {
    match seen.iter_mut().find(|w| w.ped == ped) {
        Some(w) if w.pieces == pieces => return now.saturating_sub(w.since_ms) >= SETTLED_MS,
        Some(w) => {
            w.pieces = pieces.to_vec();
            w.since_ms = now;
        }
        None => {
            if seen.len() >= 8 {
                seen.remove(0);
            }
            seen.push(Worn { ped, pieces: pieces.to_vec(), since_ms: now });
        }
    }
    false
}

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

/// Every frame.
pub fn tick_frame(now: u64, paused: bool) {
    let wanted = enabled() || crate::undress::is_swap_there() || CHANGED.try_lock().is_ok_and(|c| !c.is_empty());
    if !wanted || paused || now.saturating_sub(LAST_LOOK_MS.load(Ordering::Relaxed)) < LOOK_EVERY_MS {
        return;
    }
    LAST_LOOK_MS.store(now, Ordering::Relaxed);
    DUE.store(true, Ordering::Release);
}

pub fn has_script_work() -> bool {
    DUE.load(Ordering::Acquire)
}

/// The eyes of somebody else in Lucia's place.
fn stand_ins_eyes(worn: &[Piece]) -> Option<Piece> {
    let head = worn.iter().find(|p| p.slot == SLOT_HEADS)?;
    if is_lucias_head(head.item) {
        return None;
    }
    worn.iter().find(|p| p.slot == SLOT_EYES).copied().filter(|p| p.item != JASONS_EYES)
}

/// Whether to have her dressed anew now.
fn is_time(tried: &mut Vec<Tried>, ped: usize, texture: u64, now: u64) -> bool {
    if let Some(t) = tried.iter_mut().find(|t| t.ped == ped) {
        if t.texture != texture || now.saturating_sub(t.at_ms) > 10 * TRY_AGAIN_MS {
            *t = Tried { ped, texture, times: 0, at_ms: 0 };
        }
        if t.times >= TRIES || (t.times > 0 && now.saturating_sub(t.at_ms) < TRY_AGAIN_MS) {
            return false;
        }
        t.times += 1;
        t.at_ms = now;
        return true;
    }
    if tried.len() >= 16 {
        tried.remove(0);
    }
    tried.push(Tried { ped, texture, times: 1, at_ms: now });
    true
}

/// The iris `eyes` are to be drawn with, noted with the item. `None` when there is nothing to change.
unsafe fn iris_for_locked(eyes: u32) -> Option<u64> {
    let mut changed = CHANGED.try_lock().ok()?;
    let was = changed.iter().position(|c| c.0 == eyes);
    if enabled() {
        let blue = unsafe { item_texture_locked(JASONS_EYES) }?;
        if was.is_none() {
            let own = unsafe { set_item_texture_locked(eyes, blue) }?;
            changed.push((eyes, own));
        }
        return Some(blue);
    }
    let (_, own) = changed.remove(was?);
    unsafe { set_item_texture_locked(eyes, own) }?;
    Some(own)
}

/// # Safety
/// On the script thread, with the natives lock held.
pub unsafe fn pump_locked(now: u64) {
    if !DUE.swap(false, Ordering::AcqRel) {
        return;
    }
    let mut lucias = Vec::new();
    for_each_live_ped(0, |ped, _, _| {
        if is_lucia_ped(ped) {
            lucias.push(ped);
        }
    });
    for ped in lucias {
        if crate::undress::is_outfit_in_use(ped) || crate::undress::is_outfit_locked_ped(ped) {
            continue;
        }
        let worn = crate::undress::worn_pieces(ped);
        crate::undress::note_stand_in(&worn);
        let Some(eyes) = stand_ins_eyes(&worn) else { continue };
        // SAFETY: script thread with the lock held.
        let Some(texture) = (unsafe { iris_for_locked(eyes.item) }) else { continue };
        // Whatever dresses her next brings the new picture along. Only if nothing does, it is asked for.
        let settled = WORN.try_lock().is_ok_and(|mut seen| is_settled(&mut seen, ped, &worn, now));
        let Ok(mut tried) = TRIED.try_lock() else { return };
        let is_old = worn_texture(ped, SLOT_EYES).is_some_and(|(shown, composed)| composed && shown != texture);
        if !is_old || !settled || !is_time(&mut tried, ped, texture, now) {
            continue;
        }
        // The same piece again, for the game to look up its picture anew.
        // SAFETY: a live ped, checked on this thread a moment ago.
        let r = unsafe { crate::undress::apply_contact_outfit_locked(ped, &[eyes], &[eyes]) };
        tracing::info!("intimacy/eyes: {ped:#x} gets iris {texture:#018x} for {:#010x}: {r:?}", eyes.item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(item: u32, slot: u32) -> Piece {
        Piece { item, variant: 0x44E2_1C90, slot }
    }

    #[test]
    fn only_a_stand_ins_eyes_are_changed() {
        let bailey = piece(0xDBE2_15DF, SLOT_HEADS);
        let own = piece(0xA177_6419, SLOT_EYES);
        assert_eq!(stand_ins_eyes(&[bailey, own]), Some(own));
        assert!(stand_ins_eyes(&[piece(0x144E_6EE3, SLOT_HEADS), own]).is_none(), "Lucia herself");
        assert!(stand_ins_eyes(&[own]).is_none(), "not dressed yet");
        assert!(stand_ins_eyes(&[bailey]).is_none());
        assert!(stand_ins_eyes(&[bailey, piece(JASONS_EYES, SLOT_EYES)]).is_none(), "nothing to exchange");
        assert_eq!(SLOT_EYES, crate::math::joaat32("eyes"));
    }

    #[test]
    fn clothes_have_to_settle_first() {
        let default = [piece(1, 1), piece(2, 2)];
        let bought = [piece(1, 1), piece(9, 2)];
        let mut seen = Vec::new();
        assert!(!is_settled(&mut seen, 5, &default, 1_000), "just made");
        assert!(!is_settled(&mut seen, 5, &default, 3_500));
        assert!(!is_settled(&mut seen, 5, &bought, 4_000), "the save puts her own clothes on");
        assert!(!is_settled(&mut seen, 5, &bought, 4_000 + SETTLED_MS - 1));
        assert!(is_settled(&mut seen, 5, &bought, 4_000 + SETTLED_MS));
        assert!(!is_settled(&mut seen, 5, &default, 60_000), "changed again");
        assert!(!is_settled(&mut seen, 6, &default, 60_000));
    }

    #[test]
    fn it_does_not_ask_for_ever() {
        let mut tried = Vec::new();
        assert!(is_time(&mut tried, 1, 7, 1_000));
        assert!(!is_time(&mut tried, 1, 7, 2_000), "the first request is still on its way");
        assert!(is_time(&mut tried, 1, 7, 5_000));
        assert!(is_time(&mut tried, 1, 7, 9_000));
        assert!(is_time(&mut tried, 1, 7, 13_000));
        assert!(!is_time(&mut tried, 1, 7, 17_000), "enough");
        assert!(is_time(&mut tried, 1, 8, 17_100), "her own iris back");
        assert!(is_time(&mut tried, 2, 7, 17_100), "somebody else");
    }
}