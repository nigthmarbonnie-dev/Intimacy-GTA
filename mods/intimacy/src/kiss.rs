//! localfix6: tender moments between Lucia and the woman she is out with
//! (`bootycall::is_hangout_companion`): a kiss, a hug, a dance.
//!
//! Plays the game's own standing, fully clothed couple clips on both of them. The two clips are
//! authored around one scene origin, so both are dispatched on the same origin and the engine puts
//! each of them where the clip starts. Nothing else is touched: no outfits, no camera, no save data.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use crate::math::{Vec3, joaat32};
use crate::rva::{
    ANIM_FLAG_EXTRACT_INITIAL_OFFSET, ANIM_FLAG_HOLD_LAST_FRAME, ANIM_FLAG_LOOPING, ANIM_FLAG_OVERRIDE_PHYSICS, ANIM_FLAG_USE_KINEMATIC_PHYSICS,
    DEFAULT_NAVMESH_FINAL_HEADING, TASK_ID_SCRIPTED_ANIM, entity_bone_world_pos, entity_skeleton, clip_initial_mover_locked, does_anim_dict_exist_locked,
    gameplay_cam_frame, probe_floor_stand_pos,
    entity_handle, entity_world_pos, entity_yaw, get_anim_clip_locked, has_anim_dict_loaded_locked, has_current_script_handler_locked, is_lucia_ped,
    is_on_mission, is_ped_dead_or_dying, is_ped_live, is_script_task_active_locked, local_player_ped,
    ped_current_vehicle, request_anim_dict_locked, stop_anim_task_locked, task_follow_nav_mesh_to_coord_locked,
    task_scripted_anim_at_origin_locked, task_turn_ped_to_face_entity_locked,
};

/// One thing the two can do together. Clip pairs are `[Lucia, date]`; `0` = partner straight ahead.
struct Moment {
    /// Prompt text in front of the companion's name.
    verb: &'static str,
    /// Tried in order: Lucia's own version first.
    dicts: &'static [&'static str],
    intro: Option<[&'static str; 2]>,
    looped: [&'static str; 2],
    outro: Option<[&'static str; 2]>,
    /// When the intro has done its part: its end when a loop follows (the last frame is held until then),
    /// else the moment the two have let go of each other.
    intro_ms: u64,
    /// `0` = over after the intro.
    loop_ms: u64,
    toast: &'static str,
}

const KISS_INTRO: [&str; 2] = ["lucia_0_intro_action", "jason_0_intro_action"];
const KISS_LOOP: [&str; 2] = ["lucia_0_loop", "jason_0_loop"];

/// The prompt goes through these in turn.
const MOMENTS: &[Moment] = &[
    Moment {
        verb: "Kiss",
        dicts: &[
            "gameplay@locomotion@female_character@interactions@lucia@relationship@with_jason@kissing@tender_kiss",
            "gameplay@locomotion@male_character@interactions@jason@relationship@with_lucia@kissing@tender_kiss",
        ],
        intro: Some(KISS_INTRO),
        looped: KISS_LOOP,
        outro: None,
        // The kiss is all in the intro; the loop is the two just standing there afterwards.
        intro_ms: 3_000,
        loop_ms: 0,
        toast: "She bites her lip and doesn't step back.",
    },
    Moment {
        verb: "Hug",
        dicts: &["gameplay@locomotion@female_character@interactions@lucia@relationship@with_jason@hold@hugging@var01"],
        intro: Some(["lucia_0_intro_action", "jason_0_intro_action"]),
        // `idle_loop` is the two standing side by side, not the hug.
        looped: ["lucia_0_action_loop", "jason_0_action_loop"],
        outro: Some(["lucia_0_outro_action", "jason_0_outro_action"]),
        intro_ms: 3_430,
        loop_ms: 6_000,
        toast: "She rests her head on your shoulder for a moment.",
    },
    Moment {
        verb: "Dance with",
        dicts: &["gameplay@locomotion@female_character@lucia@special@dance@rock@relationship@with_jason@style_a@loop"],
        intro: None,
        looped: ["lucia_0_loop_lf", "jason_0_loop_lf"],
        outro: None,
        intro_ms: 0,
        loop_ms: 12_000,
        toast: "She spins once more and falls into step with you.",
    },
    Moment {
        verb: "Kiss",
        dicts: &[
            "gameplay@locomotion@female_character@interactions@lucia@relationship@with_jason@kissing@passionate_kiss",
            "gameplay@locomotion@male_character@interactions@jason@relationship@with_lucia@kissing@passionate_kiss",
        ],
        intro: Some(KISS_INTRO),
        looped: KISS_LOOP,
        outro: None,
        intro_ms: 6_300,
        loop_ms: 0,
        toast: "She laces her fingers through yours.",
    },
];
/// How close she has to be for the prompt.
pub const KISS_PROMPT_DIST_M: f32 = 2.5;
/// The kiss shares its button with getting into a car, so it is not offered beside one.
pub const KISS_VEHICLE_CLEAR_M: f32 = 4.5;
/// Authored distance between the two that counts as a real pair.
const PAIR_MIN_M: f32 = 0.15;
const PAIR_MAX_M: f32 = 1.8;
/// Gap used when the clips carry no pair offset.
const FALLBACK_GAP_M: f32 = 0.45;
const MAX_HEIGHT_DIFF_M: f32 = 0.25;
/// She is close enough to her mark: the blend covers the rest.
const AT_MARK_M: f32 = 0.30;
const MAX_SNAP_M: f32 = 0.90;

const LOAD_TIMEOUT_MS: u64 = 12_000;
const REQUEST_AGAIN_MS: u64 = 500;
/// Enough to walk around Lucia from the far side.
const WALK_TIMEOUT_MS: u64 = 6_000;
const FACE_MS: u64 = 900;
/// She has walked as far as she will once she stays within `STILL_M` for this long.
const STILL_MS: u64 = 450;
const STILL_M: f32 = 0.06;
/// Time she gets to set off.
const SET_OFF_MS: u64 = 1_200;
/// The task needs a moment to show up as running.
const SETTLE_MS: u64 = 500;
/// The two have let go by then; the rest of the clip is them standing about.
const OUTRO_MAX_MS: u64 = 3_300;
/// Sizes are evened out while the two take their places, and back as they let go.
const FIT_IN_MS: u64 = 1_200;
const FIT_OUT_MS: u64 = 700;
const PUMP_MS: u64 = 30;
/// With no script around for this long the moment still has to notice that it is over.
const PUMP_ANYWAY_MS: u64 = 500;

/// Position and heading (radians, forward = `(-sin, cos)`).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pose {
    pos: Vec3,
    yaw: f32,
}

impl Pose {
    /// `clip` placed in the scene `self`.
    fn compose(self, clip: Pose) -> Pose {
        Pose { pos: self.pos.add(clip.pos.rotate_z(self.yaw)), yaw: wrap(self.yaw + clip.yaw) }
    }

    /// The scene in which `clip` starts exactly at `self`.
    fn scene_for(self, clip: Pose) -> Pose {
        let yaw = wrap(self.yaw - clip.yaw);
        Pose { pos: self.pos.sub(clip.pos.rotate_z(yaw)), yaw }
    }
}

fn wrap(yaw: f32) -> f32 {
    yaw.sin().atan2(yaw.cos())
}

/// Heading from `from` to `to`.
fn heading(from: Vec3, to: Vec3) -> f32 {
    (from.x - to.x).atan2(to.y - from.y)
}

/// Start poses of the two clips in one scene.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pair {
    lucia: Pose,
    date: Pose,
    /// The offsets are the clips' own, so the engine applies them.
    authored: bool,
}

impl Pair {
    fn new(lucia: Option<Pose>, date: Option<Pose>) -> Self {
        if let (Some(lucia), Some(date)) = (lucia, date) {
            if (PAIR_MIN_M..=PAIR_MAX_M).contains(&lucia.pos.dist_2d(date.pos)) {
                return Self { lucia, date, authored: true };
            }
        }
        Self {
            lucia: Pose { pos: Vec3::ZERO, yaw: 0.0 },
            date: Pose { pos: Vec3::new(0.0, FALLBACK_GAP_M, 0.0), yaw: std::f32::consts::PI },
            authored: false,
        }
    }

    /// Scene that keeps Lucia where she stands and turns her so the date's mark lies towards the date.
    fn scene_towards(&self, lucia_pos: Vec3, date_pos: Vec3) -> Pose {
        let yaw = wrap(heading(lucia_pos, date_pos) - heading(self.lucia.pos, self.date.pos));
        Pose { pos: lucia_pos.sub(self.lucia.pos.rotate_z(yaw)), yaw }
    }
}

impl Pair {
    /// The scene with the date's mark on `side` of Lucia, or straight towards the date when she did not
    /// get near that mark (something is in her way), and how far she is from the mark.
    fn scene_in_reach(&self, lucia_pos: Vec3, date_pos: Vec3, side: Vec3) -> (Pose, f32) {
        let at = |to: Vec3| {
            let scene = self.scene_towards(lucia_pos, to);
            (scene, scene.compose(self.date).pos.dist_2d(date_pos))
        };
        let beside = at(lucia_pos.add(side));
        if beside.1 <= MAX_SNAP_M { beside } else { at(date_pos) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Load,
    Walk,
    Face,
    Intro,
    Loop,
    Outro,
}

#[derive(Clone, Copy, Debug)]
struct Kiss {
    player: usize,
    player_handle: u32,
    date: usize,
    date_handle: u32,
    name: &'static str,
    step: Step,
    step_ms: u64,
    moment: usize,
    dict_idx: usize,
    requested_ms: u64,
    intro: Option<Pair>,
    looped: Option<Pair>,
    outro: Option<Pair>,
    scene: Option<Pose>,
    /// Where the date's mark lies from Lucia: to the side of the camera, so neither hides the other.
    side: Vec3,
    /// Smallest distance between the mouths so far, and the difference in height at that moment.
    closest: (f32, f32),
    /// Where the date was last seen moving, and when.
    moved: (Vec3, u64),
    hands_empty: bool,
}

static STATE: Mutex<Option<Kiss>> = Mutex::new(None);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static LAST_PUMP_MS: AtomicU64 = AtomicU64::new(0);
static NEXT_MOMENT: AtomicUsize = AtomicUsize::new(0);

/// Prompt text for the next moment, e.g. `Hug Fiona`.
pub fn prompt_label(name: &str) -> String {
    format!("{} {name}", MOMENTS[NEXT_MOMENT.load(Ordering::Relaxed) % MOMENTS.len()].verb)
}

/// Whether a kiss is being set up or playing.
#[inline]
pub fn is_active() -> bool {
    ACTIVE.load(Ordering::Acquire)
}

/// Where the camera should keep looking while the two are at it: Lucia's chest and head.
pub fn focus() -> Option<Vec3> {
    if !is_active() {
        return None;
    }
    let p = entity_world_pos(local_player_ped()?)?;
    Some(Vec3::new(p.x, p.y, p.z + 0.5))
}

/// Starts a kiss with the active hangout companion `date`.
pub fn request(date: usize, name: &'static str) {
    if is_active() || !crate::bootycall::is_hangout_companion(date) {
        return;
    }
    let (Some(player), Some(date_handle)) = (local_player_ped(), entity_handle(date)) else { return };
    let Some(player_handle) = entity_handle(player) else { return };
    let now = crate::now_ms();
    if let Ok(mut st) = STATE.lock() {
        *st = Some(Kiss {
            player,
            player_handle,
            date,
            date_handle,
            name,
            step: Step::Load,
            step_ms: now,
            moment: NEXT_MOMENT.load(Ordering::Relaxed) % MOMENTS.len(),
            dict_idx: 0,
            requested_ms: 0,
            intro: None,
            looped: None,
            outro: None,
            scene: None,
            side: Vec3::ZERO,
            closest: (f32::MAX, 0.0),
            moved: (Vec3::ZERO, now),
            hands_empty: false,
        });
        ACTIVE.store(true, Ordering::Release);
        tracing::info!("intimacy/kiss: requested with '{name}' (ped={date:#x})");
    }
}

/// Why the kiss cannot go on, if it can't.
fn stop_reason(k: &Kiss) -> Option<&'static str> {
    if !crate::is_enabled() {
        return Some("mod disabled");
    }
    if local_player_ped() != Some(k.player) || !is_ped_live(k.player) || !is_lucia_ped(k.player) {
        return Some("player changed");
    }
    if entity_handle(k.date) != Some(k.date_handle) || crate::bootycall::active_companion_ped() != Some(k.date) {
        return Some("companion gone");
    }
    if is_ped_dead_or_dying(k.player) || is_ped_dead_or_dying(k.date) {
        return Some("someone died");
    }
    if ped_current_vehicle(k.player).is_some() || ped_current_vehicle(k.date).is_some() {
        return Some("in a vehicle");
    }
    if crate::is_scene_active() || is_on_mission() {
        return Some("game is busy");
    }
    None
}

/// Script-thread pump, called from `undress::hook_unlock` under `RVA_NATIVES_LOCK`.
pub unsafe fn pump_script_thread_locked(now_ms: u64) {
    let since = now_ms.saturating_sub(LAST_PUMP_MS.load(Ordering::Relaxed));
    if since < PUMP_MS {
        return;
    }
    let Ok(mut st) = STATE.try_lock() else { return };
    let Some(k) = st.as_mut() else {
        ACTIVE.store(false, Ordering::Release);
        return;
    };
    // Clips can only be asked for on behalf of a script. At a steady frame rate this would otherwise come by at
    // the same moment of every frame, and never load a thing when no script is running just then.
    if k.step == Step::Load && since < PUMP_ANYWAY_MS && !unsafe { has_current_script_handler_locked() } {
        return;
    }
    LAST_PUMP_MS.store(now_ms, Ordering::Relaxed);
    let end = match stop_reason(k) {
        Some(why) => Some(why),
        None => unsafe { advance_locked(k, now_ms) }.err(),
    };
    if let Some(why) = end {
        unsafe {
            stop_anims_locked(k);
            crate::guard::give_back_locked();
        }
        crate::fit::end(now_ms, FIT_OUT_MS);
        // Clips that are not there must not block the ones after them.
        if matches!(why, "done" | "no usable clips") {
            let next = (k.moment + 1) % MOMENTS.len();
            NEXT_MOMENT.store(next, Ordering::Relaxed);
            // Ask for its clips now: streaming them in can take several seconds.
            let dict = joaat32(MOMENTS[next].dicts[0]);
            unsafe {
                if does_anim_dict_exist_locked(dict) {
                    request_anim_dict_locked(dict);
                }
            }
        }
        let (near, dz) = if k.closest.0 < 5.0 { k.closest } else { (0.0, 0.0) };
        tracing::info!("intimacy/kiss: ended with '{}' at {:?} ({why}), closest {near:.3} m, height {dz:+.3} m", k.name, k.step);
        *st = None;
        ACTIVE.store(false, Ordering::Release);
    }
}

/// Stops whatever this kiss started. Each ped is checked again: either may be gone by now.
unsafe fn stop_anims_locked(k: &Kiss) {
    let Some([lucia_clip, date_clip]) = clips_of(k, k.step) else { return };
    let dict = joaat32(MOMENTS[k.moment].dicts[k.dict_idx]);
    unsafe {
        // Also when the player has switched to someone else: her clip would go on without an end.
        if is_ped_live(k.player) && entity_handle(k.player) == Some(k.player_handle) {
            let _ = stop_anim_task_locked(k.player, dict, joaat32(lucia_clip), -2.0);
        }
        if is_ped_live(k.date) && entity_handle(k.date) == Some(k.date_handle) {
            let _ = stop_anim_task_locked(k.date, dict, joaat32(date_clip), -2.0);
        }
    }
}

/// The clips `step` plays, if it plays any.
fn clips_of(k: &Kiss, step: Step) -> Option<[&'static str; 2]> {
    let m = &MOMENTS[k.moment];
    match step {
        Step::Intro => m.intro,
        Step::Loop => Some(m.looped),
        Step::Outro => m.outro,
        _ => None,
    }
}

/// Direction from Lucia to the date's mark `gap` away: across the camera's view, on the side the date
/// is on if there is room, else on the other, else simply towards her.
fn pick_side(lucia: Vec3, date: Vec3, cam_fwd: Option<Vec3>, gap: f32, has_room: impl Fn(Vec3) -> bool) -> Vec3 {
    let to_date = Vec3::new(date.x - lucia.x, date.y - lucia.y, 0.0).normalize();
    let Some(f) = cam_fwd.map(|f| Vec3::new(f.x, f.y, 0.0)).filter(|f| f.len_sq() > 0.05) else { return to_date };
    let f = f.normalize();
    let right = Vec3::new(f.y, -f.x, 0.0);
    let near = if right.dot(to_date) >= 0.0 { right } else { right.scale(-1.0) };
    [near, near.scale(-1.0)].into_iter().find(|s| has_room(lucia.add(s.scale(gap)))).unwrap_or(to_date)
}

unsafe fn empty_hands_locked(k: &Kiss) {
    unsafe { crate::guard::empty_hands_locked(&[k.player, k.date]) };
}

/// One step of the moment. `Err` ends it.
unsafe fn advance_locked(k: &mut Kiss, now_ms: u64) -> Result<(), &'static str> {
    let lucia_pos = entity_world_pos(k.player).ok_or("no player position")?;
    let date_pos = entity_world_pos(k.date).ok_or("no companion position")?;
    let elapsed = now_ms.saturating_sub(k.step_ms);
    track_closest(k);
    match k.step {
        Step::Load => {
            if crate::fit::is_settling(now_ms) {
                return Ok(());
            }
            if !k.hands_empty {
                k.hands_empty = true;
                unsafe { empty_hands_locked(k) };
            }
            let Some(name) = MOMENTS[k.moment].dicts.get(k.dict_idx) else { return Err("no usable clips") };
            let dict = joaat32(name);
            if !unsafe { does_anim_dict_exist_locked(dict) } {
                tracing::warn!("intimacy/kiss: anim dict '{name}' ({dict:#x}) not found");
                k.dict_idx += 1;
                return Ok(());
            }
            if !unsafe { has_anim_dict_loaded_locked(dict) } {
                if elapsed > LOAD_TIMEOUT_MS {
                    return Err("clips did not load in time");
                }
                if k.requested_ms == 0 || now_ms.saturating_sub(k.requested_ms) >= REQUEST_AGAIN_MS {
                    unsafe { request_anim_dict_locked(dict) };
                    k.requested_ms = now_ms.max(1);
                }
                return Ok(());
            }
            // `None` when either clip is not in the dictionary.
            let load = |names: [&str; 2]| {
                let [l, d] = names.map(|c| match unsafe { get_anim_clip_locked(dict, joaat32(c)) } {
                    0 => None,
                    ptr => Some(unsafe { clip_initial_mover_locked(ptr) }.map(|(pos, yaw)| Pose { pos, yaw })),
                });
                Some(Pair::new(l?, d?))
            };
            let m = &MOMENTS[k.moment];
            let Some(looped) = load(m.looped) else {
                tracing::warn!("intimacy/kiss: clips {:?} missing in '{name}'", m.looped);
                k.dict_idx += 1;
                k.requested_ms = 0;
                return Ok(());
            };
            k.intro = m.intro.and_then(load).filter(|p| p.authored);
            k.outro = m.outro.and_then(load).filter(|p| p.authored);
            k.looped = Some(looped);
            tracing::info!(
                "intimacy/kiss: clips ready in '{name}': intro={:?} loop={looped:?} outro={:?}",
                k.intro,
                k.outro
            );
            if (lucia_pos.z - date_pos.z).abs() > MAX_HEIGHT_DIFF_M {
                crate::undress::request_toast("KISS", "You'd both trip on this slope. Find level ground.", 3.0);
                return Err("ground too uneven");
            }
            let first = first_pair(k)?;
            k.side = pick_side(
                lucia_pos,
                date_pos,
                gameplay_cam_frame().map(|(_, fwd, _)| fwd),
                first.lucia.pos.dist_2d(first.date.pos),
                |p| probe_floor_stand_pos(p.x, p.y, lucia_pos.z).is_some_and(|s| (s.z - lucia_pos.z).abs() <= MAX_HEIGHT_DIFF_M),
            );
            let mark = first.scene_towards(lucia_pos, lucia_pos.add(k.side)).compose(first.date).pos;
            unsafe {
                let _ = task_turn_ped_to_face_entity_locked(k.player, k.date, (WALK_TIMEOUT_MS + FACE_MS) as i32);
                if mark.dist_2d(date_pos) > AT_MARK_M {
                    let mark = Vec3::new(mark.x, mark.y, date_pos.z);
                    let _ = task_follow_nav_mesh_to_coord_locked(
                        k.date,
                        mark,
                        1.0,
                        WALK_TIMEOUT_MS as i32,
                        0.15,
                        DEFAULT_NAVMESH_FINAL_HEADING,
                    );
                }
            }
            begin_fit(k, first, lucia_pos, date_pos, now_ms);
            go(k, Step::Walk, now_ms);
        }
        Step::Walk => {
            let pair = first_pair(k)?;
            let off = pair.scene_towards(lucia_pos, lucia_pos.add(k.side)).compose(pair.date).pos.dist_2d(date_pos);
            if date_pos.dist_2d(k.moved.0) > STILL_M {
                k.moved = (date_pos, now_ms);
            }
            let stopped = off <= MAX_SNAP_M && elapsed >= SET_OFF_MS && now_ms.saturating_sub(k.moved.1) >= STILL_MS;
            if off <= AT_MARK_M || stopped || elapsed >= WALK_TIMEOUT_MS {
                unsafe {
                    empty_hands_locked(k);
                    let _ = task_turn_ped_to_face_entity_locked(k.player, k.date, FACE_MS as i32);
                    let _ = task_turn_ped_to_face_entity_locked(k.date, k.player, FACE_MS as i32);
                }
                go(k, Step::Face, now_ms);
            }
        }
        Step::Face => {
            if elapsed < FACE_MS {
                return Ok(());
            }
            let pair = first_pair(k)?;
            let (scene, off) = pair.scene_in_reach(lucia_pos, date_pos, k.side);
            if off > MAX_SNAP_M || (lucia_pos.z - date_pos.z).abs() > MAX_HEIGHT_DIFF_M {
                crate::undress::request_toast("KISS", "Too cramped. Take a few steps away from the wall.", 3.0);
                return Err("companion could not reach her mark");
            }
            let step = if k.intro.is_some() { Step::Intro } else { Step::Loop };
            tracing::info!("intimacy/kiss: date is {off:.2} m from her mark");
            unsafe { play_locked(k, step, pair, scene, lucia_pos.z, date_pos.z) }?;
            go(k, step, now_ms);
        }
        Step::Intro => {
            if elapsed < SETTLE_MS {
                return Ok(());
            }
            if elapsed < MOMENTS[k.moment].intro_ms {
                let playing = unsafe { is_script_task_active_locked(k.player, TASK_ID_SCRIPTED_ANIM) };
                return if playing { Ok(()) } else { Err("interrupted") };
            }
            if MOMENTS[k.moment].loop_ms == 0 {
                crate::undress::request_toast(&k.name.to_uppercase(), MOMENTS[k.moment].toast, 3.0);
                return Err("done");
            }
            let pair = k.looped.ok_or("no loop")?;
            let scene = next_scene(k, pair, lucia_pos);
            unsafe { play_locked(k, Step::Loop, pair, scene, lucia_pos.z, date_pos.z) }?;
            go(k, Step::Loop, now_ms);
        }
        Step::Loop => {
            if elapsed >= MOMENTS[k.moment].loop_ms {
                crate::undress::request_toast(&k.name.to_uppercase(), MOMENTS[k.moment].toast, 3.0);
                let Some(pair) = k.outro else { return Err("done") };
                let scene = next_scene(k, pair, lucia_pos);
                unsafe { play_locked(k, Step::Outro, pair, scene, lucia_pos.z, date_pos.z) }?;
                go(k, Step::Outro, now_ms);
                return Ok(());
            }
            if elapsed >= SETTLE_MS && !unsafe { is_script_task_active_locked(k.player, TASK_ID_SCRIPTED_ANIM) } {
                return Err("interrupted");
            }
        }
        Step::Outro => {
            let playing = unsafe { is_script_task_active_locked(k.player, TASK_ID_SCRIPTED_ANIM) };
            if elapsed >= OUTRO_MAX_MS || (elapsed >= SETTLE_MS && !playing) {
                return Err("done");
            }
        }
    }
    Ok(())
}

/// Gives the two the proportions the clips were made for.
fn begin_fit(k: &Kiss, pair: Pair, lucia_pos: Vec3, date_pos: Vec3, now_ms: u64) {
    if !pair.authored {
        return;
    }
    let floor = lucia_pos.z - pair.lucia.pos.z;
    let heights = [pair.lucia.pos.z, date_pos.z - floor];
    let head = |ped| entity_bone_world_pos(ped, joaat32("SKEL_Head")).map_or(0.0, |p| p.z - floor);
    let heads = [head(k.player), head(k.date)];
    let has_hat = crate::undress::worn_pieces(k.player).iter().any(|p| crate::undress::HEADWEAR_SLOTS.contains(&p.slot));
    let scales = crate::fit::split(heads[0], heads[1], has_hat);
    tracing::info!("intimacy/kiss: heads at {heads:.3?} m, origins at {heights:.3?} m -> sizes {scales:.3?}");
    for (i, ped) in [k.player, k.date].into_iter().enumerate() {
        if let Some(skel) = entity_skeleton(ped).filter(|_| (scales[i] - 1.0).abs() > 1e-3) {
            crate::fit::begin(i, skel, heights[i], scales[i], now_ms, FIT_IN_MS);
        }
    }
}

/// Keeps how close the two mouths got and how much higher the date's was then, for the log.
fn track_closest(k: &mut Kiss) {
    if !matches!(k.step, Step::Intro | Step::Loop) {
        return;
    }
    let mouth = |ped| entity_bone_world_pos(ped, crate::skeleton::FB_TONGUE03_TAG);
    if let (Some(l), Some(d)) = (mouth(k.player), mouth(k.date)) {
        let dist = l.dist(d);
        if dist < k.closest.0 {
            k.closest = (dist, d.z - l.z);
        }
    }
}

/// The next clips continue in the same scene unless they have an origin of their own.
fn next_scene(k: &Kiss, pair: Pair, lucia_pos: Vec3) -> Pose {
    let here = Pose { pos: lucia_pos, yaw: entity_yaw(k.player) }.scene_for(pair.lucia);
    match k.scene {
        Some(s) if s.pos.dist_2d(here.pos) <= 0.15 && wrap(s.yaw - here.yaw).abs() <= 0.18 => s,
        _ => here,
    }
}

/// The pair that plays first: the intro, or the loop when the intro has no pair offset.
fn first_pair(k: &Kiss) -> Result<Pair, &'static str> {
    k.intro.or(k.looped).ok_or("no pair")
}

fn go(k: &mut Kiss, step: Step, now_ms: u64) {
    k.step = step;
    k.step_ms = now_ms;
}

/// Plays `step`'s two clips in `scene`, each at the height its ped already stands at.
unsafe fn play_locked(
    k: &mut Kiss,
    step: Step,
    pair: Pair,
    scene: Pose,
    lucia_z: f32,
    date_z: f32,
) -> Result<(), &'static str> {
    let [lucia_clip, date_clip] = clips_of(k, step).ok_or("no clips for this step")?;
    let dict = joaat32(MOMENTS[k.moment].dicts[k.dict_idx]);
    let flags = ANIM_FLAG_OVERRIDE_PHYSICS
        | ANIM_FLAG_USE_KINEMATIC_PHYSICS
        | match step {
            Step::Loop => ANIM_FLAG_LOOPING,
            Step::Intro => ANIM_FLAG_HOLD_LAST_FRAME,
            _ => 0,
        }
        | if pair.authored { ANIM_FLAG_EXTRACT_INITIAL_OFFSET } else { 0 };
    let play = |ped: usize, clip: &str, start: Pose, z: f32| {
        // With authored offsets the engine adds the clip's own start; otherwise it gets the start itself.
        let mut at = if pair.authored { scene } else { scene.compose(start) };
        at.pos.z = if pair.authored { z - start.pos.z } else { z };
        unsafe { task_scripted_anim_at_origin_locked(ped, dict, joaat32(clip), -1, flags, 0, 0.35, 0.5, at.pos, at.yaw) }
            .is_some()
    };
    let lucia_ok = play(k.player, lucia_clip, pair.lucia, lucia_z);
    let date_ok = lucia_ok && play(k.date, date_clip, pair.date, date_z);
    k.scene = Some(scene);
    tracing::info!("intimacy/kiss: {step:?} scene={scene:?} authored={} lucia={lucia_ok} date={date_ok}", pair.authored);
    if date_ok {
        return Ok(());
    }
    if lucia_ok {
        unsafe {
            let _ = stop_anim_task_locked(k.player, dict, joaat32(lucia_clip), -2.0);
        }
    }
    Err("clip did not start")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec3, b: Vec3) -> bool {
        a.dist(b) < 1e-4
    }

    #[test]
    fn clip_names_hash_to_the_games_ids() {
        assert_eq!(joaat32(MOMENTS[0].dicts[1]), 0x4BCE_02BF);
        assert_eq!(joaat32(MOMENTS[3].dicts[1]), 0x1C7D_E8BB);
        assert_eq!(KISS_INTRO.map(joaat32), [0xF252_9564, 0x978D_0852]);
        assert_eq!(KISS_LOOP.map(joaat32), [0x9191_7454, 0x53EA_E626]);
    }

    #[test]
    fn date_stands_beside_lucia_as_the_camera_sees_it() {
        let (lucia, cam) = (Vec3::new(5.0, 5.0, 1.0), Some(Vec3::new(0.0, 0.9, -0.3)));
        let (left, right) = (Vec3::new(-1.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0));
        let behind_left = Vec3::new(4.5, 3.5, 1.0);
        assert!(close(pick_side(lucia, behind_left, cam, 0.8, |_| true), left));
        assert!(close(pick_side(lucia, Vec3::new(6.0, 7.0, 1.0), cam, 0.8, |_| true), right));
        assert!(close(pick_side(lucia, behind_left, cam, 0.8, |p| p.x > 5.0), right), "wall on the left");
        let straight = Vec3::new(-0.5, -1.5, 0.0).normalize();
        assert!(close(pick_side(lucia, behind_left, cam, 0.8, |_| false), straight));
        assert!(close(pick_side(lucia, behind_left, None, 0.8, |_| true), straight));
    }

    #[test]
    fn heading_matches_the_games_forward() {
        let o = Vec3::ZERO;
        for yaw in [0.0f32, 0.7, -2.1, 3.0] {
            let ahead = Vec3::new(0.0, 1.0, 0.0).rotate_z(yaw);
            assert!((wrap(heading(o, ahead) - yaw)).abs() < 1e-4, "{yaw}");
        }
    }

    #[test]
    fn scene_starts_the_clip_exactly_at_the_ped() {
        let clip = Pose { pos: Vec3::new(0.3, -0.8, 0.98), yaw: 2.4 };
        let ped = Pose { pos: Vec3::new(-386.0, 1044.5, 3.3), yaw: -1.2 };
        let back = ped.scene_for(clip).compose(clip);
        assert!(back.pos.dist(ped.pos) < 1e-3 && wrap(back.yaw - ped.yaw).abs() < 1e-4, "{back:?}");
    }

    #[test]
    fn date_is_placed_towards_where_she_already_stands() {
        let pair = Pair::new(
            Some(Pose { pos: Vec3::new(0.1, -0.4, 0.0), yaw: 0.0 }),
            Some(Pose { pos: Vec3::new(0.0, 0.5, 0.0), yaw: 3.1 }),
        );
        assert!(pair.authored);
        let (lucia, date) = (Vec3::new(10.0, 20.0, 5.0), Vec3::new(8.0, 21.0, 5.0));
        let scene = pair.scene_towards(lucia, date);
        assert!(close(scene.compose(pair.lucia).pos, lucia), "Lucia does not move");
        let mark = scene.compose(pair.date).pos;
        assert!((wrap(heading(lucia, mark) - heading(lucia, date))).abs() < 1e-4);
        assert!((mark.dist_2d(lucia) - pair.lucia.pos.dist_2d(pair.date.pos)).abs() < 1e-4);
    }

    #[test]
    fn clips_without_a_pair_offset_use_a_face_to_face_gap() {
        let same = Some(Pose { pos: Vec3::ZERO, yaw: 0.0 });
        let far = Some(Pose { pos: Vec3::new(6.0, 0.0, 0.0), yaw: 0.0 });
        for (l, d) in [(same, same), (same, far), (None, same), (same, None)] {
            let pair = Pair::new(l, d);
            assert!(!pair.authored);
            let (lucia, date) = (Vec3::new(1.0, 2.0, 0.0), Vec3::new(1.0, 4.0, 0.0));
            let scene = pair.scene_towards(lucia, date);
            let (a, b) = (scene.compose(pair.lucia), scene.compose(pair.date));
            assert!(close(a.pos, lucia));
            assert!((a.pos.dist_2d(b.pos) - FALLBACK_GAP_M).abs() < 1e-4);
            assert!(wrap(heading(a.pos, b.pos) - a.yaw).abs() < 1e-4, "Lucia faces her");
            assert!(wrap(heading(b.pos, a.pos) - b.yaw).abs() < 1e-4, "she faces Lucia");
        }
    }

    #[test]
    fn a_blocked_mark_moves_to_where_she_stands() {
        let pair = Pair::new(
            Some(Pose { pos: Vec3::new(0.0, 0.8, 0.94), yaw: std::f32::consts::PI }),
            Some(Pose { pos: Vec3::new(0.0, 0.0, 1.03), yaw: 0.0 }),
        );
        let (lucia, right) = (Vec3::new(3.0, 3.0, 0.0), Vec3::new(1.0, 0.0, 0.0));
        let mark = |date: Vec3| {
            let (scene, off) = pair.scene_in_reach(lucia, date, right);
            (scene.compose(pair.date).pos, off)
        };
        let (near, off) = mark(Vec3::new(3.9, 3.2, 0.0));
        assert!((near.x - 3.8).abs() < 1e-3 && (near.y - 3.0).abs() < 1e-3 && off < 0.3, "{near:?}");
        let (behind, off) = mark(Vec3::new(3.0, 1.9, 0.0));
        assert!((behind.x - 3.0).abs() < 1e-3 && (behind.y - 2.2).abs() < 1e-3 && (off - 0.3).abs() < 1e-3, "{behind:?}");
    }

    #[test]
    fn nothing_is_active_without_a_request() {
        assert!(!is_active());
        request(0, "Rosie");
        assert!(!is_active(), "only a hangout companion can be kissed");
    }
}
