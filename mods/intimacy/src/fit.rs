//! localfix7: evens out two bodies while a couple clip plays on them.
//!
//! The game's couple clips are made for Lucia and Jason. On a woman of Lucia's own height the arms
//! close above her head and the faces miss each other. For the length of the moment both skeletons are
//! scaled around the floor under them, a little down for one and a little up for the other, so that they
//! have the proportions the clip was made for. Nothing is saved: the scale eases in, eases out and is
//! written back to exactly 1.
//!
//! The scale goes into the object matrix every bone without a parent hangs from (slot -1 of
//! `crSkeleton`'s object matrices, identity by default), so the engine's own pass carries it to every
//! bone, clothes and hair included.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::math::{Quat, Vec3};
use crate::rva::{bone_index_from_tag, is_valid_ptr, rd};

/// `{ rotation, translation, scale }` of the root slot when nothing is scaled.
const IDENTITY: [f32; 12] = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.0];
/// Larger changes than this would show as a change of size.
const MAX_STEP: f32 = 0.14;
/// How much of the clip's looking up (Lucia) and bending down (the date) is taken back. It was made for
/// a couple with a larger difference in height.
const LEVEL: f32 = 0.45;
const MAX_TILT_RAD: f32 = 0.24;
/// A frame or two for the engine to compose the bodies at their own size again.
const SETTLED_AFTER_MS: u64 = 60;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Fit {
    /// Height of the ped's origin over the floor.
    height: f32,
    head_idx: i32,
    mouth_idx: i32,
    /// Elevation of the line from head bone to mouth while she just stands there.
    rest: Option<f32>,
    from: f32,
    to: f32,
    start_ms: u64,
    ease_ms: u64,
    /// Forget the skeleton once `to` is reached.
    release: bool,
}

impl Fit {
    fn eased(&self, now_ms: u64) -> f32 {
        if self.ease_ms == 0 {
            return 1.0;
        }
        let t = (now_ms.saturating_sub(self.start_ms) as f32 / self.ease_ms as f32).min(1.0);
        t * t * (3.0 - 2.0 * t)
    }

    fn scale_at(&self, now_ms: u64) -> f32 {
        self.from + (self.to - self.from) * self.eased(now_ms)
    }

    /// 0 = heads as the clip has them, 1 = fully evened out.
    fn weight_at(&self, now_ms: u64) -> f32 {
        if self.release { 1.0 - self.eased(now_ms) } else { self.eased(now_ms) }
    }

    /// Goes by time alone, so a body that is gone for good holds nothing up.
    fn is_settling(&self, now_ms: u64) -> bool {
        self.release && now_ms < self.start_ms + self.ease_ms + SETTLED_AFTER_MS
    }

    fn is_over(&self, now_ms: u64) -> bool {
        self.release && now_ms.saturating_sub(self.start_ms) >= self.ease_ms
    }
}

/// Elevation of `v` over the horizon, `None` when it points almost straight up or down.
fn elevation(v: Vec3) -> Option<f32> {
    let flat = (v.x * v.x + v.y * v.y).sqrt();
    (flat > 0.02 && v.z.is_finite()).then(|| v.z.atan2(flat)).filter(|e| e.abs() < 1.3)
}

/// Turn that takes `LEVEL` of the pitch away from a head whose mouth lies at `mouth` from the head bone.
fn tilt(mouth: Vec3, rest: f32, weight: f32) -> Option<Quat> {
    let up = (rest - elevation(mouth)?) * LEVEL * weight;
    let fwd = Vec3::new(mouth.x, mouth.y, 0.0).normalize();
    (up.abs() > 1e-4).then(|| Quat::from_axis_angle(Vec3::new(fwd.y, -fwd.x, 0.0), up.clamp(-MAX_TILT_RAD, MAX_TILT_RAD)))
}

/// Root slot that scales a body by `scale` around the floor `height` below its origin.
fn root_slot(scale: f32, height: f32) -> [f32; 12] {
    let mut r = IDENTITY;
    // Feet stay where they are.
    r[6] = height * (scale - 1.0);
    r[8..11].fill(scale);
    r
}

/// How much higher than Lucia's the head of the clips' other half is when both stand. Measured in the game:
/// with it the mouths meet within about 2 cm of height in both kisses.
const PARTNER_HEAD: f32 = 1.14;

/// Scales for Lucia and the date from how high their heads are over the floor. Split between the two so
/// neither visibly changes size.
pub fn split(lucia_head: f32, date_head: f32) -> [f32; 2] {
    if !(1.2..=2.0).contains(&lucia_head) || !(1.2..=2.0).contains(&date_head) {
        return [1.0, 1.0];
    }
    let k = (PARTNER_HEAD * lucia_head / date_head).clamp(1.0 / (1.0 + MAX_STEP), 1.0 + MAX_STEP).sqrt();
    [1.0 / k, k]
}

static ON: AtomicBool = AtomicBool::new(false);
static SKELS: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];
static FITS: Mutex<[Option<Fit>; 2]> = Mutex::new([None; 2]);

/// Eases body `i` (skeleton `skel`) to `scale`.
pub fn begin(i: usize, skel: usize, height: f32, scale: f32, now_ms: u64, ease_ms: u64) {
    if !is_valid_ptr(skel) || !unsafe { root_is_plain(skel) } {
        return;
    }
    let head_idx = bone_index_from_tag(skel, crate::math::joaat32("SKEL_Head")).unwrap_or(-1);
    let mouth_idx = bone_index_from_tag(skel, crate::skeleton::FB_TONGUE03_TAG).unwrap_or(-1);
    let at = |bone| unsafe { crate::skeleton::read_bone_obj_translation(skel, bone) };
    let rest = at(head_idx).zip(at(mouth_idx)).and_then(|(h, m)| elevation(m.sub(h)));
    let Ok(mut fits) = FITS.lock() else { return };
    let from = fits[i].filter(|_| SKELS[i].load(Ordering::Relaxed) == skel).map_or(1.0, |f| f.scale_at(now_ms));
    fits[i] = Some(Fit { height, head_idx, mouth_idx, rest, from, to: scale, start_ms: now_ms, ease_ms, release: false });
    SKELS[i].store(skel, Ordering::Release);
    ON.store(true, Ordering::Release);
}

/// Eases both bodies back to their own size.
pub fn end(now_ms: u64, ease_ms: u64) {
    let Ok(mut fits) = FITS.lock() else { return };
    for f in fits.iter_mut().flatten().filter(|f| !f.release) {
        *f = Fit { from: f.scale_at(now_ms), to: 1.0, start_ms: now_ms, ease_ms, release: true, ..*f };
    }
}

/// Whether bodies are still easing back to their own size: measured now, they would be wrong.
pub fn is_settling(now_ms: u64) -> bool {
    FITS.lock().is_ok_and(|fits| fits.iter().flatten().any(|f| f.is_settling(now_ms)))
}

unsafe fn root_ptr(skel: usize) -> Option<usize> {
    let pose_buf = unsafe { rd::<usize>(skel) }?;
    let slots = unsafe { rd::<i32>(skel + 0x1D8) }?;
    (is_valid_ptr(pose_buf) && (1..=4096).contains(&slots)).then(|| pose_buf + slots as usize * 0x30)
}

/// Only a root slot that holds no rotation or offset of the game's own is touched.
unsafe fn root_is_plain(skel: usize) -> bool {
    let Some(ptr) = (unsafe { root_ptr(skel) }) else { return false };
    let Some(r) = (unsafe { rd::<[f32; 12]>(ptr) }) else { return false };
    let plain = is_plain(&r);
    if !plain {
        tracing::warn!("intimacy/fit: root slot of {skel:#x} is in use ({r:?}), sizes stay as they are");
    }
    plain
}

/// Identity, or a scale this module left there.
fn is_plain(r: &[f32; 12]) -> bool {
    let near = |a: f32, b: f32, tol: f32| (a - b).abs() <= tol;
    r[..3].iter().all(|v| near(*v, 0.0, 1e-4))
        && near(r[3].abs(), 1.0, 1e-4)
        && r[4..6].iter().all(|v| near(*v, 0.0, 1e-4))
        && near(r[6], 0.0, 1.15 * MAX_STEP)
        && r[8..11].iter().all(|v| near(*v, 1.0, MAX_STEP))
}

/// Called by the skeleton detours right before the engine composes `skel`'s bones.
#[inline]
pub unsafe fn before_update(skel: usize) {
    if !ON.load(Ordering::Acquire) {
        return;
    }
    if let Some(i) = (0..2).find(|&i| SKELS[i].load(Ordering::Acquire) == skel) {
        unsafe { write_root(i, skel) };
    }
}

/// Called by the skeleton detours right after the engine composed `skel`'s bones: the head keeps its own
/// size, so the face stays hers and strand hair, which ignores scale, still sits under a hat.
#[inline]
pub unsafe fn after_update(skel: usize) {
    if !ON.load(Ordering::Acquire) {
        return;
    }
    let Some(i) = (0..2).find(|&i| SKELS[i].load(Ordering::Acquire) == skel) else { return };
    let Ok(fits) = FITS.lock() else { return };
    let Some(fit) = fits[i] else { return };
    drop(fits);
    // The scale that is really in the slot, not the one for this instant.
    let Some(s) = (unsafe { root_ptr(skel).and_then(|p| rd::<f32>(p + 0x20)) }) else { return };
    if (s - 1.0).abs() > 1e-3 && (1.0 - MAX_STEP..=1.0 + MAX_STEP).contains(&s) {
        let weight = fit.weight_at(crate::now_ms());
        let turn = |mouth: Vec3| fit.rest.and_then(|r| tilt(mouth, r, weight));
        unsafe { crate::skeleton::settle_head(skel, fit.head_idx, fit.mouth_idx, s, turn) };
    }
}

unsafe fn write_root(i: usize, skel: usize) {
    // A busy lock skips one write: the slot still holds the last one.
    let Ok(mut fits) = FITS.try_lock() else { return };
    let Some(fit) = fits[i] else { return };
    let Some(ptr) = (unsafe { root_ptr(skel) }) else { return };
    let now = crate::now_ms();
    let over = fit.is_over(now);
    let r = if over { IDENTITY } else { root_slot(fit.scale_at(now), fit.height) };
    unsafe { std::ptr::write_unaligned(ptr as *mut [f32; 12], r) };
    if over {
        fits[i] = None;
        SKELS[i].store(0, Ordering::Release);
        ON.store(fits.iter().any(Option::is_some), Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feet_stay_on_the_floor() {
        for s in [0.95f32, 1.0, 1.05] {
            let r = root_slot(s, 0.94);
            assert!((r[6] + s * -0.94 + 0.94).abs() < 1e-6, "floor point moved at {s}");
            assert!(is_plain(&r));
        }
        assert_eq!(root_slot(1.0, 0.94), IDENTITY);
    }

    #[test]
    fn sizes_end_up_in_the_clips_proportion() {
        let [l, d] = split(1.60, 1.60);
        assert!((d / l - PARTNER_HEAD).abs() < 1e-4);
        assert!(l > 0.93 && d < 1.07, "{l} {d}");
        let [l, d] = split(1.60, 1.60 * PARTNER_HEAD);
        assert!((l - 1.0).abs() < 1e-4 && (d - 1.0).abs() < 1e-4, "already as tall");
        assert_eq!(split(0.0, 1.6), [1.0, 1.0]);
        let [l, d] = split(1.80, 1.40);
        assert!(d / l <= 1.0 + MAX_STEP + 1e-4);
    }

    #[test]
    fn eases_in_and_back_to_exactly_one() {
        let f = Fit { height: 0.94, head_idx: 0, mouth_idx: 0, rest: None, from: 1.0, to: 1.04, start_ms: 1000, ease_ms: 800, release: false };
        assert_eq!(f.scale_at(1000), 1.0);
        assert!((f.scale_at(1400) - 1.02).abs() < 1e-4);
        assert!((f.scale_at(9000) - 1.04).abs() < 1e-6 && !f.is_over(9000));
        let back = Fit { from: 1.04, to: 1.0, start_ms: 9000, release: true, ..f };
        assert!(!back.is_over(9799) && back.is_over(9800));
        assert!(back.is_settling(9000) && back.is_settling(9850) && !back.is_settling(9860));
        assert!(!f.is_settling(1100), "only on the way back");
        assert!((back.scale_at(9800) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn heads_come_back_towards_level() {
        // Head to mouth, level: forward and a little down.
        let level = Vec3::new(0.0, 0.10, 0.03);
        let rest = elevation(level).unwrap();
        for (deg, yaw) in [(30.0f32, 0.0f32), (-30.0, 1.1), (20.0, -2.0)] {
            let pitched = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), deg.to_radians()).rotate_vec(level).rotate_z(yaw);
            let before = elevation(pitched).unwrap() - rest;
            let after = elevation(tilt(pitched, rest, 1.0).unwrap().rotate_vec(pitched)).unwrap() - rest;
            assert!((before.to_degrees() - deg).abs() < 0.1);
            assert!((after - before * (1.0 - LEVEL)).abs() < 0.01, "{before} -> {after}");
            assert!(tilt(pitched, rest, 0.0).is_none());
        }
        assert!(tilt(Vec3::new(0.0, 0.001, 0.1), rest, 1.0).is_none(), "looking straight up");
    }

    #[test]
    fn a_root_slot_in_use_is_left_alone() {
        let mut turned = IDENTITY;
        turned[2] = 0.3;
        let mut moved = IDENTITY;
        moved[4] = 0.5;
        assert!(is_plain(&IDENTITY) && !is_plain(&turned) && !is_plain(&moved));
    }
}
