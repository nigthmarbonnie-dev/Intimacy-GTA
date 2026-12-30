//! Native in-game Club & Street Flirting ("Rizz") System for Jason and Lucia.
//! Lucia's dates keep their social prompts as well as the standard companion scene actions.
//!
//! 100% native in-game integration (Keyboard+Mouse & Controller):
//! - Detects nearby live adult female `CPed`s (`is_ped_female_human`) in Vice City clubs
//!   (`CInteriorProxy` archetype keys for Jack of Hearts, Delights Cabaret, NINE1NINE, The Vault,
//!   Doigt d'Or / VYB, Malibu Club, SS07 Strip Club, Shore Club & bars) and outdoors on the streets.
//! - Displays the game's native bottom-right `CUiPrompt` (`"Flirt"` / `"Flirt (Club)"`) via `prompt.rs`.
//! - Opens the game's native `FeedsRoot.ModalDialogFeed` 3-choice approach dialog (`native_ui.rs`):
//!   - **Smooth Line** (higher acceptance odds)
//!   - **Bold Invite Home** (riskier, harsher rejection if declined)
//!   - **Walk Away**
//! - Plays verified native in-game `anim.rpf` gestures (`gameplay@gestures@amb@jason@standing`,
//!   `gameplay@gestures@amb@female@common@standing`, `ambient@scenarios@stand@flirty@female_a@...`,
//!   `gameplay@gestures@amb@female@neutral@shouter@reacts@dismissive`) and verified `audio.rpf`
//!   `Schema 18` ambient speech (`GREET_FRIENDLY`, `GET_LOST`, `GENERIC_CURSE_HIGH`, `GENERIC_SHOCKED`).
//! - **On Acceptance**: hands the live woman's `CPed*` directly to `bootycall::request_adopt_live_companion`
//!   with despawn protection + auto-detected skin-tone `FemaleNudeProfile` (613-head lookup table),
//!   so she leaves the club / street with Jason, boards his car natively, GPS-routes to his nearest
//!   safehouse, and works with all Intimacy crib/furniture/car/wall intimacy scenes!
//! - **On Rejection**: she isn't sold yet, so a short chat opens (`Chat`): each round she says something
//!   and Jason picks one of two replies. Reading her right raises her interest, reading her wrong lowers
//!   it; full interest is a yes, none left is a final no.
//! - **On a final no (or when Jason leaves the chat)**: dismissive gesture + rejection speech line, her
//!   `entity_handle` goes on a 3-minute cooldown so she cannot be spammed, and she walks off.

use std::ffi::CStr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};

use crate::audio::{CTX_GENERIC_CURSE_HIGH, CTX_GENERIC_SHOCKED, CTX_GET_LOST, CTX_GREET_FRIENDLY};
use crate::math::{Vec3, joaat32};
use crate::native_ui::FlirtApproach;
use crate::rva::{
    DEFAULT_NAVMESH_FINAL_HEADING, clear_ped_tasks_real_locked, does_anim_dict_exist_locked, entity_handle,
    entity_world_pos, for_each_live_ped, get_anim_clip_locked, get_interior_at_coords,
    has_anim_dict_loaded_locked, interior_proxy_info, is_cellphone_active, is_jason_ped, is_lucia_ped, is_mandy_ped,
    is_on_mission, is_ped_dead_or_dying, is_ped_female_human, is_ped_live, is_ped_reacting, local_player_ped,
    ped_current_vehicle, ped_task_ids, request_anim_dict_locked, set_ped_blocking_non_temp_events_locked, task_scripted_anim_locked, task_turn_ped_to_face_entity_locked,
    task_wander_standard_locked,
};

// ============================================================================
// Verified the Xbox title Club & Bar `CInteriorProxy` Archetype Keys (`levels.rpf` / `common.rpf`)
// ============================================================================

const CLUB_INTERIORS: &[(u64, &str)] = &[
    (0xA759_5277_6FFE_DEE3, "Jack of Hearts"),   // Jack of Hearts live CInteriorProxy arch_key
    (0xCE36_ABD4_777C_722A, "Jack of Hearts"),   // NM19_CLB_1_BESPOKE metadata hash
    (0xCB58_FA30_4711_DF48, "Delights Cabaret"), // TW10_04_STP_1_GFA_BESPOKE
    (0xB72C_8E35_42D5_07EE, "NINE1NINE"),        // DN03B_CLB_1_GFA_BESPOKE
    (0x9121_A41E_2241_A178, "The Vault"),        // DN02B_CLB_1_GFA_BESPOKE
    (0xD808_06E8_9B85_D648, "Doigt d'Or"),       // SB01_CLB_1_GFA_BESPOKE (VYB)
    (0xED8C_B42A_1496_9AC2, "Doigt d'Or"),       // SB01_CLB_1_GFB_BESPOKE (VYB)
    (0x24F6_09C7_F42C_B049, "Malibu Club"),      // INT_CLB_1_GFA_BESPOKE
    (0x5A92_3C16_08FC_EFB5, "Vice Strip Club"),  // SS07_STP_1_GFA_BESPOKE
    (0xD201_E42A_94E5_651A, "The Rusty Anchor"), // KY27B_BAR_1_GFA_BESPOKE
    (0x6B62_551D_63C5_D931, "Thirty Wolf"),      // LO_LKL04_BAR_1_GFA_BESPOKE
    (0x55ED_5E7D_9440_DA6C, "Jacob's Tavern"),   // NB_NRB01_BAR_1_GFA_BESPOKE
];

/// Verified Shore Club exterior/interior proximity fallback (`common.rpf@132000`).
const SHORE_CLUB_CENTER: Vec3 = Vec3::new(-386.07, 1044.62, 3.30);
const SHORE_CLUB_RADIUS_M: f32 = 32.0;

/// Verified `anim.rpf` gesture dicts & clips (all checked `ok=true` via `sixng_core::anim`).
const DICT_JASON_GESTURES: &str = "gameplay@gestures@amb@jason@standing";
const JASON_SMOOTH_CLIPS: &[&str] = &[
    "j_pos_greet_fronthigh_r_001",
    "j_pos_openarms_sidemid_lr_001",
    "j_pos_punct_frontmid_r_003",
];
const JASON_BOLD_CLIPS: &[&str] = &[
    "j_pos_openarms_sidemid_lr_001",
    "j_pos_nod_002",
    "j_pos_wave_frontmid_r_001",
];

const DICT_FEMALE_GESTURES: &str = "gameplay@gestures@amb@female@common@standing";
/// Lucia's openers, from the same verified dict as the women's reactions.
const LUCIA_SMOOTH_CLIPS: &[&str] = &["f_pos_greet_frontmid_r_001", "f_pos_laugh_frontmid_r_002"];
const LUCIA_BOLD_CLIPS: &[&str] = &["f_pos_laugh_004", "f_pos_greet_frontmid_r_001"];
const DICT_FEMALE_DISMISS: &str = "gameplay@gestures@amb@female@neutral@shouter@reacts@dismissive";
const DICT_FEMALE_FLIRT_IDLE: &str = "ambient@scenarios@stand@flirty@female_a@average@idles@idle_lo";

const FEMALE_ACCEPT_CLIPS: &[(&str, &str)] = &[
    (DICT_FEMALE_GESTURES, "f_pos_laugh_004"),
    (DICT_FEMALE_GESTURES, "f_pos_greet_frontmid_r_001"),
    (DICT_FEMALE_FLIRT_IDLE, "idle_b"),
    (DICT_FEMALE_GESTURES, "f_pos_laugh_frontmid_r_002"),
];
const FEMALE_SOFT_REJECT_CLIPS: &[(&str, &str)] = &[
    (DICT_FEMALE_DISMISS, "dismiss_02"),
    (DICT_FEMALE_GESTURES, "f_neg_shrug_frontmid_lr_001"),
    (DICT_FEMALE_DISMISS, "dismiss_03"),
    (DICT_FEMALE_GESTURES, "f_mock_wave_fronthigh_lr_001"),
];
const FEMALE_HARD_REJECT_CLIPS: &[(&str, &str)] = &[
    (DICT_FEMALE_GESTURES, "f_frust_midfing_fronthigh_r_001"),
    (DICT_FEMALE_DISMISS, "dismiss_02"),
    (DICT_FEMALE_GESTURES, "f_mock_wave_fronthigh_lr_001"),
];

const CLUB_ACCEPT_TOASTS: &[&str] = &[
    "She finishes her drink and takes your arm. The night just got better.",
    "\"Finally, somebody fun.\" She grabs her purse and heads for the exit with you.",
    "She waves goodbye to her friends and leaves the dance floor with you.",
];
const STREET_ACCEPT_TOASTS: &[&str] = &[
    "\"Okay, you got me.\" She's coming along: your place, or anywhere quiet.",
    "She puts her phone away and walks beside you. All yours tonight.",
    "\"Lead the way.\" She follows you, and the way home is on your map.",
];
const CLUB_REJECT_TOASTS: &[&str] = &[
    "\"Sweet of you. But I came here to dance.\"",
    "She turns to the bartender as if you weren't there.",
    "\"I've heard that one twice tonight. Good luck, though.\"",
    "She pats you on the shoulder and disappears into the crowd.",
];
const STREET_REJECT_TOASTS: &[&str] = &[
    "\"I'm late, I'm tired and I'm taken. Bye!\"",
    "She puts her headphones back in and walks on.",
    "\"Does that ever work? Honestly?\"",
    "She looks right through you and crosses the street.",
];
const LUCIA_ACCEPT_TOASTS: &[&str] = &[
    "\"I like you already.\" She's coming with you, so pick the first stop.",
    "You finish each other's jokes. She's coming along for the ride.",
    "\"Where are we going?\" She is already walking next to you.",
];
const LUCIA_REJECT_TOASTS: &[&str] = &[
    "\"Another night I'd say yes. Take care!\"",
    "She thanks you for the kind words and goes on her way.",
    "\"My sister is waiting for me, sorry!\" She hurries off.",
];
const BOLD_REJECT_TOASTS: &[&str] = &[
    "\"Wow. No. Just no.\"",
    "She steps around you without a word.",
    "\"You don't even know my name!\"",
];

const BOLD_NOT_YET_TOASTS: &[&str] = &[
    "\"Slow down, cowboy. Start with hello.\"",
    "\"That's brave. Not smart, but brave.\"",
];
const NOT_YET_TOASTS: &[&str] = &[
    "\"Not bad. Say something nobody has told me yet.\"",
    "\"Maybe. Convince me.\"",
    "\"I give you two minutes. Use them well.\"",
];
const CHAT_RIGHT_TOASTS: &[&str] = &["The corner of her mouth goes up. Good one.", "She laughs out loud and covers her mouth.", "She turns to face you. You have her attention."];
const CHAT_WRONG_TOASTS: &[&str] = &["Her smile fades. That was the wrong thing to say.", "\"Right...\" She takes half a step back.", "She looks for somebody she knows in the crowd. Careful now."];

/// One thing she says in the chat after a rejection. Her words hint at which reply fits.
struct ChatLine {
    her: &'static CStr,
    right: &'static CStr,
    wrong: &'static CStr,
}

const CHAT_LINES: &[ChatLine] = &[
    ChatLine {
        her: c"\"How many girls have heard that one today?\"",
        right: c"\"One. And she's giving me a hard time.\"",
        wrong: c"\"I stopped counting.\"",
    },
    ChatLine {
        her: c"\"My boss yelled at me for two hours. I'm not much fun tonight.\"",
        right: c"\"Then complain. I'm a good listener.\"",
        wrong: c"\"Cheer up, it's not that bad.\"",
    },
    ChatLine {
        her: c"\"And what do you do, when you're not stopping strangers?\"",
        right: c"\"Whatever pays the rent. It's never boring.\"",
        wrong: c"\"Big things. You wouldn't understand.\"",
    },
    ChatLine {
        her: c"\"Tell me a joke. A bad one is fine.\"",
        right: c"\"My love life. That's the whole joke.\"",
        wrong: c"\"I left my jokes at home.\"",
    },
    ChatLine {
        her: c"She points at your shirt. \"Did you pick that yourself?\"",
        right: c"\"In the dark. Be honest, how bad is it?\"",
        wrong: c"\"It cost more than your whole outfit.\"",
    },
    ChatLine {
        her: c"\"I have to go soon. They're holding a table for us.\"",
        right: c"\"Then just your number, and I let you eat.\"",
        wrong: c"\"Tables come and go. I don't.\"",
    },
    ChatLine {
        her: c"\"I just got out of something. It was a mess.\"",
        right: c"\"Then no plans. Just a walk and some fresh air.\"",
        wrong: c"\"I'm better than him, trust me.\"",
    },
    ChatLine {
        her: c"\"I've been here for a week. I keep getting lost.\"",
        right: c"\"What do you miss the most from home?\"",
        wrong: c"\"You need a man who knows the way.\"",
    },
    ChatLine {
        her: c"She shakes her head, but she's still here. \"Stubborn, huh?\"",
        right: c"\"Only when it's worth it. Tell me to stop and I will.\"",
        wrong: c"\"I don't take no for an answer.\"",
    },
    ChatLine {
        her: c"\"You look like somebody who reads the manual first.\"",
        right: c"\"I lost the manual years ago. Want proof?\"",
        wrong: c"\"Of course. Safety first.\"",
    },
    ChatLine {
        her: c"\"The last guy talked about his car for an hour.\"",
        right: c"\"I'll shut up, then. What did you want to talk about?\"",
        wrong: c"\"What was he driving? Mine is faster.\"",
    },
    ChatLine {
        her: c"She tilts her head. \"Your hands are shaking a little.\"",
        right: c"\"They know who I'm talking to.\"",
        wrong: c"\"Too much coffee. Nothing to do with you.\"",
    },
    ChatLine {
        her: c"\"It's too hot to think. How do people live here?\"",
        right: c"\"Slowly, and in the shade. There's a spot with ice around the corner.\"",
        wrong: c"\"Wear less, that's how.\"",
    },
    ChatLine {
        her: c"\"I'm terrible at small talk.\" She shrugs.",
        right: c"\"Then skip it. What kept you awake last night?\"",
        wrong: c"\"Nice weather today, huh?\"",
    },
    ChatLine {
        her: c"\"Somebody stole my bike this morning.\"",
        right: c"\"What did it look like? I notice things.\"",
        wrong: c"\"It's Vice City. Get over it.\"",
    },
    ChatLine {
        her: c"\"Guess what I do for a living. One try.\"",
        right: c"\"Something with people. You looked at me before I said a word.\"",
        wrong: c"\"Something easy, I bet.\"",
    },
    ChatLine {
        her: c"She holds up a melting ice cream. \"This is a race and I'm losing.\"",
        right: c"\"Hold on, I have napkins. I came prepared.\"",
        wrong: c"\"Give it here, I'll finish it.\"",
    },
    ChatLine {
        her: c"\"My dog likes everybody. He's not here to help you, though.\"",
        right: c"\"Then I'll need his name and his favourite treat.\"",
        wrong: c"\"Dogs are a lot of work. You should get a fish.\"",
    },
    ChatLine {
        her: c"\"I sing when I drive. Badly. People stare.\"",
        right: c"\"Good. I only know the second verse of everything.\"",
        wrong: c"\"Maybe leave that to the radio.\"",
    },
    ChatLine {
        her: c"\"If you could leave tomorrow, where would you go?\"",
        right: c"\"Somewhere with no signal. And you?\"",
        wrong: c"\"Nowhere. Everything I need is mine already.\"",
    },
    ChatLine {
        her: c"She looks at your hands. \"You work hard, or you fight a lot?\"",
        right: c"\"Both, but never on a day off.\"",
        wrong: c"\"You should see the other guys.\"",
    },
    ChatLine {
        her: c"\"I failed my driving test. Again.\" She sighs.",
        right: c"\"Third time's the charm. I know an empty parking lot.\"",
        wrong: c"\"I passed on the first try.\"",
    },
    ChatLine {
        her: c"\"Tell me one true thing about you.\"",
        right: c"\"I walked past you once and came back.\"",
        wrong: c"\"I'm great at everything.\"",
    },
    ChatLine {
        her: c"\"It's my birthday and nobody called.\" She says it to the street, not to you.",
        right: c"\"Happy birthday. Cake first, names later?\"",
        wrong: c"\"How old? You don't look it.\"",
    },
];

/// Interest she needs for a yes; at 0 it's a final no.
const CHAT_INTEREST_GOAL: u8 = 4;

const FLIRT_MAX_DIST_M: f32 = 3.2;
const FLIRT_MAX_DZ_M: f32 = 1.8;
const FLIRT_ABORT_DIST_M: f32 = 6.5;
const REJECT_COOLDOWN_MS: u64 = 180_000; // 3 minutes per rejected ped handle
const REACTION_ACCEPT_DURATION_MS: u64 = 1_800;
const REACTION_REJECT_DURATION_MS: u64 = 2_400;
const SCAN_INTERVAL_MS: u64 = 85;
/// How long she is told to stand and face the player, when that is renewed, and the shortest time between two orders.
const HOLD_TASK_MS: i32 = 120_000;
const HOLD_REFRESH_MS: u64 = 100_000;
const HOLD_RETRY_MS: u64 = 350;
/// Script tasks run in this slot of a ped's task tree.
const SCRIPT_TASK_SLOT: usize = 3;

// ============================================================================
// Settings & Difficulty Presets (Pause Menu)
// ============================================================================

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlirtDifficulty {
    /// ~40% average rejection in clubs, ~50% average rejection on streets.
    Normal = 0,
    /// ~20% average rejection in clubs, ~25% average rejection on streets.
    Easy = 1,
    /// ~60% average rejection in clubs, ~70% average rejection on streets.
    Hard = 2,
    /// 0% rejection everywhere (always accepts).
    AlwaysYes = 3,
}

impl FlirtDifficulty {
    pub fn from_idx(idx: usize) -> Self {
        match idx {
            1 => Self::Easy,
            2 => Self::Hard,
            3 => Self::AlwaysYes,
            _ => Self::Normal,
        }
    }

    pub const fn labels() -> &'static [&'static str] {
        &[
            "Normal (40% Club / 50% Street Reject)",
            "Easy (20% Club / 25% Street Reject)",
            "Hard (60% Club / 70% Street Reject)",
            "Always Yes (0% Rejection)",
        ]
    }
}

static FLIRT_ENABLED: AtomicBool = AtomicBool::new(true);
static FLIRT_DIFFICULTY: AtomicU8 = AtomicU8::new(FlirtDifficulty::Normal as u8);
static HAS_SCRIPT_WORK: AtomicBool = AtomicBool::new(false);
static LAST_PUMP_MS: AtomicU64 = AtomicU64::new(0);

pub fn is_enabled() -> bool {
    FLIRT_ENABLED.load(Ordering::Relaxed)
}

pub fn set_enabled(on: bool) {
    FLIRT_ENABLED.store(on, Ordering::Relaxed);
    if !on {
        request_abort("flirt toggle disabled");
    }
}

pub fn difficulty_idx() -> usize {
    FLIRT_DIFFICULTY.load(Ordering::Relaxed) as usize
}

pub fn set_difficulty_idx(idx: usize) {
    FLIRT_DIFFICULTY.store(FlirtDifficulty::from_idx(idx) as u8, Ordering::Relaxed);
}

#[inline]
pub fn has_script_work() -> bool {
    HAS_SCRIPT_WORK.load(Ordering::Acquire)
}

/// Pure helper returning the club/bar venue name if `arch_key` is a verified club/bar MLO.
pub fn club_name_for_arch_key(arch_key: u64) -> Option<&'static str> {
    if arch_key == 0 {
        return None;
    }
    CLUB_INTERIORS
        .iter()
        .find_map(|&(k, name)| (k == arch_key).then_some(name))
}

/// Live club context check: returns `Some(venue_name)` inside any verified club/bar interior
/// (or inside Shore Club proximity), or `None` on Vice City streets.
pub fn detect_club_context(pos: Vec3) -> Option<&'static str> {
    let h = get_interior_at_coords(pos);
    if h > 0 {
        if let Some((arch_key, _, _)) = interior_proxy_info(h) {
            if let Some(name) = club_name_for_arch_key(arch_key) {
                return Some(name);
            }
        }
    }
    if pos.dist_2d(SHORE_CLUB_CENTER) <= SHORE_CLUB_RADIUS_M && (pos.z - SHORE_CLUB_CENTER.z).abs() <= 10.0 {
        return Some("Shore Club");
    }
    None
}

/// Pure helper returning acceptance probability in `0..=100` for `(difficulty, is_club, approach)`.
pub fn acceptance_chance_pct(diff: FlirtDifficulty, is_club: bool, approach: FlirtApproach) -> u32 {
    if approach == FlirtApproach::WalkAway {
        return 0;
    }
    match (diff, is_club, approach) {
        (FlirtDifficulty::AlwaysYes, _, _) => 100,
        (FlirtDifficulty::Normal, true, FlirtApproach::Smooth) => 68,
        (FlirtDifficulty::Normal, true, FlirtApproach::Bold) => 52,
        (FlirtDifficulty::Normal, false, FlirtApproach::Smooth) => 56,
        (FlirtDifficulty::Normal, false, FlirtApproach::Bold) => 42,
        (FlirtDifficulty::Easy, true, FlirtApproach::Smooth) => 86,
        (FlirtDifficulty::Easy, true, FlirtApproach::Bold) => 74,
        (FlirtDifficulty::Easy, false, FlirtApproach::Smooth) => 80,
        (FlirtDifficulty::Easy, false, FlirtApproach::Bold) => 66,
        (FlirtDifficulty::Hard, true, FlirtApproach::Smooth) => 46,
        (FlirtDifficulty::Hard, true, FlirtApproach::Bold) => 32,
        (FlirtDifficulty::Hard, false, FlirtApproach::Smooth) => 36,
        (FlirtDifficulty::Hard, false, FlirtApproach::Bold) => 22,
        (_, _, FlirtApproach::WalkAway) => 0,
    }
}

/// Pure deterministic mixer producing `0..100` from live session entropy (`now_ms`, `handle`, `salt`).
#[inline]
fn roll_0_99(now_ms: u64, handle: u32, salt: u64) -> u32 {
    let mut x = now_ms
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add((handle as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9))
        .wrapping_add(salt.wrapping_mul(0x94D0_49BB_1331_11EB));
    x ^= x >> 30;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    (x % 100) as u32
}

/// Pick the first body crossed by the center ray, including non-flirtable bystanders.
/// CPed positions are at the root near the hips. Camera depth, not player yaw, determines
/// which person is in front. An invalid or missing camera never falls back to proximity.
#[derive(Clone, Copy, Debug)]
struct Aim {
    player: Vec3,
    eye: Vec3,
    dir: Vec3,
}

fn finite(v: Vec3) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

impl Aim {
    fn new(player: Vec3, eye: Vec3, dir: Vec3) -> Option<Self> {
        if !finite(player) || !finite(eye) || !(0.25..=2.25).contains(&dir.len_sq())
            || eye.dist(player) > 12.0 {
            return None;
        }
        Some(Self { player, eye, dir: dir.normalize() })
    }

    fn read(player: usize, frame: usize) -> Option<Self> {
        let (eye, dir) = crate::camera::view_ray(frame)?;
        Self::new(entity_world_pos(player)?, eye, dir)
    }

    fn in_reach(self, pos: Vec3) -> bool {
        (0.3..=FLIRT_MAX_DIST_M).contains(&pos.dist_2d(self.player))
            && (pos.z - self.player.z).abs() <= FLIRT_MAX_DZ_M
    }

    fn hit(self, pos: Vec3) -> Option<f32> {
        if !finite(pos) || pos.dist_2d(self.player) > FLIRT_MAX_DIST_M + 0.75 { return None; }
        let v = pos.sub(self.eye);
        let flat = self.dir.x * self.dir.x + self.dir.y * self.dir.y;
        if flat < 0.05 { return None; }
        let t = (self.dir.x * v.x + self.dir.y * v.y) / flat;
        if t <= 0.1 { return None; }
        let delta = self.dir.scale(t).sub(v);
        let dz = delta.z - delta.z.clamp(-0.65, 0.65);
        let miss2 = delta.x * delta.x + delta.y * delta.y + dz * dz;
        let along = 0.32 * 0.32 - miss2;
        if along < 0.0 { return None; }
        Some(t - along.sqrt())
    }

    fn clear(self, pos: Vec3) -> bool {
        use crate::rva::{probe_world_ray, WORLD_PROBE_FLAGS_MAP_AND_PROPS};
        let chest = Vec3::new(0.0, 0.0, 0.36);
        let end = pos.add(chest);
        [self.eye, self.player.add(chest)].into_iter().all(|start| {
            probe_world_ray(start, end, WORLD_PROBE_FLAGS_MAP_AND_PROPS)
                .is_none_or(|hit| hit.dist(end) < 0.08)
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Focus {
    ped: usize,
    handle: u32,
    can_flirt: bool,
    club: Option<&'static str>,
}

impl Focus {
    fn still_aimed(self, aim: Aim) -> bool {
        is_ped_live(self.ped) && entity_handle(self.ped) == Some(self.handle)
            && !is_ped_dead_or_dying(self.ped) && ped_current_vehicle(self.ped).is_none()
            && entity_world_pos(self.ped).is_some_and(|p| aim.in_reach(p) && aim.hit(p).is_some())
    }

    fn label(self) -> Option<String> {
        self.can_flirt.then(|| self.club.map_or_else(|| "Flirt".to_owned(), |c| format!("Flirt ({c})")))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Social { Greet, Antagonize, Flirt }

fn select_action(pressed: (bool, bool, bool), can_flirt: bool) -> Option<Social> {
    match pressed {
        (true, false, false) if can_flirt => Some(Social::Flirt),
        (false, true, false) => Some(Social::Greet),
        (false, false, true) => Some(Social::Antagonize),
        _ => None,
    }
}

fn focused_ped(player: usize, aim: Aim, cooldowns: &mut CooldownList, now: u64) -> Option<Focus> {
    let mut front: Option<(f32, usize, Vec3)> = None;
    for_each_live_ped(player, |ped, pos, _| {
        let Some(t) = aim.hit(pos) else { return };
        if front.is_none_or(|(prev, _, _)| t < prev) {
            front = Some((t, ped, pos));
        }
    });
    let (_, ped, pos) = front?;
    if !aim.in_reach(pos) || !is_ped_live(ped) || is_ped_dead_or_dying(ped)
        || ped_current_vehicle(ped).is_some() || is_lucia_ped(ped) || is_jason_ped(ped)
        || is_mandy_ped(ped) { return None; }
    let handle = entity_handle(ped)?;
    let female = is_ped_female_human(ped);
    if !(female || crate::rva::is_ped_male_human(ped))
        || crate::bootycall::is_dismissing_ped(ped, handle) || !aim.clear(pos) {
        return None;
    }
    let can_flirt = female && !cooldowns.is_cooled_down(handle, now);
    let club = if can_flirt { detect_club_context(aim.player) } else { None };
    Some(Focus { ped, handle, can_flirt, club })
}

// ============================================================================
// Runtime State Machine
// ============================================================================

#[derive(Clone, Copy, Debug)]
struct PendingAnim {
    ped: usize,
    dict: &'static str,
    clip: &'static str,
    dict_hash: u32,
    clip_hash: u32,
    requested: bool,
    dispatched: bool,
    attempts: u8,
}

impl PendingAnim {
    fn new(ped: usize, dict: &'static str, clip: &'static str) -> Self {
        Self {
            ped,
            dict,
            clip,
            dict_hash: joaat32(dict),
            clip_hash: joaat32(clip),
            requested: false,
            dispatched: false,
            attempts: 18,
        }
    }
}

/// Jason winning her over after she said no.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Chat {
    interest: u8,
    /// Bit per `CHAT_LINES` entry already used, so she never repeats herself.
    used: u32,
    line: usize,
    /// Which button holds the fitting reply this round.
    right_is_accept: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChatResult {
    Continue,
    Won,
    Lost,
}

impl Chat {
    fn new(diff: FlirtDifficulty, opener: FlirtApproach) -> Self {
        let interest = if opener == FlirtApproach::Bold || diff == FlirtDifficulty::Hard { 1 } else { 2 };
        Self { interest, used: 0, line: 0, right_is_accept: true }
    }

    /// Picks her next line. `false` when she has nothing left to say.
    fn next_round(&mut self, roll: u32) -> bool {
        let left: Vec<usize> = (0..CHAT_LINES.len()).filter(|&i| self.used & (1 << i) == 0).collect();
        if left.is_empty() {
            return false;
        }
        self.line = left[(roll / 2) as usize % left.len()];
        self.used |= 1 << self.line;
        self.right_is_accept = roll % 2 == 0;
        true
    }

    fn answer(&mut self, approach: FlirtApproach) -> (bool, ChatResult) {
        let right = (approach == FlirtApproach::Smooth) == self.right_is_accept;
        self.interest = if right { self.interest.saturating_add(1) } else { self.interest.saturating_sub(1) };
        let result = match self.interest {
            0 => ChatResult::Lost,
            CHAT_INTEREST_GOAL.. => ChatResult::Won,
            _ => ChatResult::Continue,
        };
        (right, result)
    }

    fn title(&self) -> &'static CStr {
        match self.interest {
            0 | 1 => c"INTEREST 1 / 4",
            2 => c"INTEREST 2 / 4",
            _ => c"INTEREST 3 / 4",
        }
    }

    fn open(&self) {
        let l = &CHAT_LINES[self.line];
        let (accept, option) = if self.right_is_accept { (l.right, l.wrong) } else { (l.wrong, l.right) };
        crate::native_ui::open_flirt_chat_modal(self.title(), l.her, accept, option);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FlirtPhase {
    Idle,
    Speaking { started_ms: u64, action: Social, replied: bool },
    /// Native 3-choice `ModalDialogFeed` is open while Jason & the woman face each other.
    Choosing {
        started_ms: u64,
    },
    /// Reaction animation + native speech playing; transitions to `bootycall` adoption or walk-away.
    Reacting {
        accepted: bool,
        started_ms: u64,
    },
}

struct CooldownList {
    entries: Vec<(u32, u64)>, // (entity_handle, expires_at_ms)
}

impl CooldownList {
    const fn new() -> Self {
        Self { entries: Vec::new() }
    }

    fn is_cooled_down(&mut self, handle: u32, now_ms: u64) -> bool {
        self.entries.retain(|&(_, exp)| exp > now_ms);
        self.entries.iter().any(|&(h, _)| h == handle)
    }

    fn record(&mut self, handle: u32, now_ms: u64) {
        self.entries.retain(|&(h, exp)| h != handle && exp > now_ms);
        if self.entries.len() >= 32 {
            self.entries.remove(0);
        }
        self.entries.push((handle, now_ms.saturating_add(REJECT_COOLDOWN_MS)));
    }
}

struct FlirtState {
    phase: FlirtPhase,
    candidate: Option<Focus>,
    aim: Option<Aim>,
    refresh: bool,
    pending: Option<(Focus, Social, u64)>,
    target_ped: usize,
    target_handle: u32,
    target_club: Option<&'static str>,
    pending_approach: Option<FlirtApproach>,
    pending_abort: bool,
    last_scan_ms: Option<u64>,
    /// She was last told to stand and face the player at this time; `0` when nobody is being held.
    held_ms: u64,
    roll_counter: u64,
    jason_anim: Option<PendingAnim>,
    target_anim: Option<PendingAnim>,
    chat: Option<Chat>,
    cooldowns: CooldownList,
}

impl FlirtState {
    const fn new() -> Self {
        Self {
            phase: FlirtPhase::Idle,
            candidate: None,
            aim: None,
            refresh: false,
            pending: None,
            target_ped: 0,
            target_handle: 0,
            target_club: None,
            pending_approach: None,
            pending_abort: false,
            last_scan_ms: None,
            held_ms: 0,
            roll_counter: 0,
            jason_anim: None,
            target_anim: None,
            chat: None,
            cooldowns: CooldownList::new(),
        }
    }
}

/// A press of a prompt counts this long; a slow frame or two must not swallow it.
const PRESS_LASTS_MS: u64 = 600;

static STATE: Mutex<FlirtState> = Mutex::new(FlirtState::new());
static FOCUS_HELD: AtomicBool = AtomicBool::new(false);

impl FlirtState {
    fn set_candidate(&mut self, candidate: Option<Focus>) {
        if self.candidate != candidate {
            self.candidate = candidate;
            self.pending = None;
            self.refresh = true;
            HAS_SCRIPT_WORK.store(true, Ordering::Release);
        }
    }

    fn clear_focus(&mut self) {
        self.set_candidate(None);
        self.aim = None;
        self.last_scan_ms = None;
        self.pending = None;
    }

    fn sync_prompt(&mut self) -> bool {
        if !self.refresh { return true; }
        let label = self.candidate.and_then(Focus::label);
        if !crate::prompt::set_social_prompts(self.candidate.is_some(), label.as_deref()) {
            return false;
        }
        self.refresh = false;
        true
    }

    fn abort(&mut self) {
        self.clear_focus();
        self.pending_abort = true;
        self.pending_approach = None;
        HAS_SCRIPT_WORK.store(true, Ordering::Release);
    }
}

pub fn request_abort(reason: &str) {
    FOCUS_HELD.store(false, Ordering::Release);
    if let Ok(mut st) = STATE.lock() {
        if st.phase != FlirtPhase::Idle || st.candidate.is_some() || st.refresh || st.pending.is_some() {
            st.abort();
            tracing::info!("intimacy/flirt: abort requested ({reason})");
        }
    }
}

fn eligible_player() -> Option<usize> {
    let player = local_player_ped().filter(|&p| is_ped_live(p))?;
    ((is_jason_ped(player) || (is_lucia_ped(player) && !is_lucia_working()))
        && !is_on_mission() && !is_ped_dead_or_dying(player)
        && ped_current_vehicle(player).is_none() && !is_cellphone_active()
        && crate::bootycall::active_companion_ped().is_none()).then_some(player)
}

fn allow_focus(foreground: bool, paused: bool, scene: bool, held: bool, modal: bool) -> bool {
    foreground && !paused && !scene && held && !modal
}

/// Once an interaction starts, the user can release the trigger without closing the dialog.
pub fn tick_frame(foreground: bool, game_paused: bool, scene_active: bool, held: bool, frame: usize) {
    let now = crate::now_ms();
    let focused = allow_focus(foreground, game_paused, scene_active, held, crate::native_ui::is_modal_open());
    FOCUS_HELD.store(focused, Ordering::Release);
    if !crate::is_enabled() || !is_enabled() {
        if HAS_SCRIPT_WORK.load(Ordering::Acquire) { request_abort("mod or flirt disabled"); }
        return;
    }
    let Ok(mut st) = STATE.try_lock() else { return };
    if st.pending_abort { return; }
    if matches!(st.phase, FlirtPhase::Choosing { .. }) {
        if let Some(approach) = crate::native_ui::take_flirt_choice() {
            st.pending_approach = Some(approach);
            HAS_SCRIPT_WORK.store(true, Ordering::Release);
            tracing::info!("intimacy/flirt: player chose approach {approach:?}");
        }
    }
    if st.phase == FlirtPhase::Idle && !focused {
        st.clear_focus();
        return;
    }
    if !foreground || game_paused || scene_active { return; }
    let Some(player) = eligible_player() else {
        if st.phase == FlirtPhase::Idle { st.clear_focus(); } else { st.abort(); }
        return;
    };

    if st.phase != FlirtPhase::Idle {
        let target = st.target_ped;
        if !is_ped_live(target) || entity_handle(target) != Some(st.target_handle)
            || is_ped_dead_or_dying(target)
            || !entity_world_pos(player).zip(entity_world_pos(target))
                .is_some_and(|(p, t)| p.dist(t) <= FLIRT_ABORT_DIST_M) {
            st.abort();
        }
        return;
    }

    let Some(aim) = Aim::read(player, frame) else { st.clear_focus(); return };
    st.aim = Some(aim);
    // Losing aim invalidates the old prompt immediately, even between pool scans.
    let moved = st.candidate.is_some_and(|f| !f.still_aimed(aim));
    let due = st.last_scan_ms.is_none_or(|last| now.saturating_sub(last) >= SCAN_INTERVAL_MS);
    if moved || due {
        let next = focused_ped(player, aim, &mut st.cooldowns, now);
        st.last_scan_ms = Some(now);
        st.set_candidate(next);
    }
    let Some(focus) = st.candidate else { return };
    if st.refresh || st.pending.is_some() { return; }
    if let Some(action) = select_action(crate::prompt::poll_social(), focus.can_flirt) {
        st.pending = Some((focus, action, now));
        HAS_SCRIPT_WORK.store(true, Ordering::Release);
    }
}

/// Lucia's club shift, dances and street work use the same prompt button, so flirting waits.
pub(crate) fn is_lucia_working() -> bool {
    crate::strip_club::is_on_shift()
        || crate::strip_club::is_lap_dancing_fast()
        || crate::escort::is_active_dance_or_solicit_fast()
        || crate::prompt::has_visible_escort_prompts()
}

/// Opening gesture for the player's lead: `(dict, clips)`.
fn opener_clips(lucia: bool, approach: FlirtApproach) -> (&'static str, &'static [&'static str]) {
    match (lucia, approach) {
        (true, FlirtApproach::Bold) => (DICT_FEMALE_GESTURES, LUCIA_BOLD_CLIPS),
        (true, _) => (DICT_FEMALE_GESTURES, LUCIA_SMOOTH_CLIPS),
        (false, FlirtApproach::Bold) => (DICT_JASON_GESTURES, JASON_BOLD_CLIPS),
        (false, _) => (DICT_JASON_GESTURES, JASON_SMOOTH_CLIPS),
    }
}

fn accept_toasts(lucia: bool, is_club: bool) -> &'static [&'static str] {
    match (lucia, is_club) {
        (true, _) => LUCIA_ACCEPT_TOASTS,
        (false, true) => CLUB_ACCEPT_TOASTS,
        (false, false) => STREET_ACCEPT_TOASTS,
    }
}

unsafe fn pump_anim_req_locked(req_opt: &mut Option<PendingAnim>) {
    let Some(req) = req_opt.as_mut() else { return };
    if req.dispatched {
        return;
    }
    if !is_ped_live(req.ped) || req.attempts == 0 {
        *req_opt = None;
        return;
    }
    req.attempts -= 1;
    unsafe {
        if !does_anim_dict_exist_locked(req.dict_hash) {
            tracing::warn!("intimacy/flirt: anim dict '{}' ({:#x}) not found", req.dict, req.dict_hash);
            *req_opt = None;
            return;
        }
        if !req.requested {
            request_anim_dict_locked(req.dict_hash);
            req.requested = true;
        }
        if !has_anim_dict_loaded_locked(req.dict_hash) {
            return;
        }
        let clip_ptr = get_anim_clip_locked(req.dict_hash, req.clip_hash);
        if clip_ptr == 0 {
            tracing::warn!(
                "intimacy/flirt: anim clip '{}' ({:#x}) not found in '{}'",
                req.clip,
                req.clip_hash,
                req.dict
            );
            *req_opt = None;
            return;
        }
        // Full-clip (`-1`), non-looping (`flags1 = 0`), primary standing (`flags2 = 0`), smooth 0.25 s blend.
        let task_ptr = task_scripted_anim_locked(req.ped, req.dict_hash, req.clip_hash, -1, 0, 0, 0.25, 0.25);
        tracing::info!(
            "intimacy/flirt: dispatched native anim '{}:{}' on ped={:#x} (ok={})",
            req.dict,
            req.clip,
            req.ped,
            task_ptr.is_some()
        );
        req.dispatched = true;
    }
}

/// Whether she has to be told again to stay: something made her react, her last gesture is over, or the
/// order is about to run out. A gesture of hers that is waiting or playing is left alone.
fn hold_is_due(reacting: bool, idle: bool, gesture_waiting: bool, since_ms: u64) -> bool {
    since_ms >= HOLD_RETRY_MS && (reacting || (!gesture_waiting && (idle || since_ms >= HOLD_REFRESH_MS)))
}

/// Keeps her where she is, facing the player, for as long as the talk lasts. The game drops the order
/// when anything happens around her, and her gestures replace it, so it is checked on every pump.
unsafe fn hold_target_locked(st: &mut FlirtState, now_ms: u64) {
    let target = st.target_ped;
    let Some(player) = local_player_ped().filter(|&p| is_ped_live(p) && p != target) else { return };
    let reacting = is_ped_reacting(target);
    if st.held_ms != 0 {
        let gesture_waiting = st.target_anim.is_some_and(|a| !a.dispatched);
        let idle = ped_task_ids(target, SCRIPT_TASK_SLOT).is_empty();
        if !hold_is_due(reacting, idle, gesture_waiting, now_ms.saturating_sub(st.held_ms)) {
            return;
        }
    }
    unsafe {
        let _ = set_ped_blocking_non_temp_events_locked(target, true);
        if reacting || st.held_ms == 0 {
            clear_ped_tasks_real_locked(target);
        }
        let _ = task_turn_ped_to_face_entity_locked(target, player, HOLD_TASK_MS);
    }
    st.held_ms = now_ms.max(1);
}
fn finish_cleanup_locked(st: &mut FlirtState, clear_protection: bool) {
    // An aborted talk leaves her standing with an open-ended order, so she is sent on her way here.
    let held = std::mem::replace(&mut st.held_ms, 0) != 0;
    if held && clear_protection && is_ped_live(st.target_ped) && entity_handle(st.target_ped) == Some(st.target_handle) {
        unsafe {
            let _ = set_ped_blocking_non_temp_events_locked(st.target_ped, false);
            if !is_ped_dead_or_dying(st.target_ped) && ped_current_vehicle(st.target_ped).is_none() {
                clear_ped_tasks_real_locked(st.target_ped);
                let _ = task_wander_standard_locked(st.target_ped, DEFAULT_NAVMESH_FINAL_HEADING, 0);
            }
        }
    }
    st.clear_focus();
    if clear_protection && matches!(st.phase, FlirtPhase::Choosing { .. } | FlirtPhase::Reacting { .. }) {
        crate::undress::set_protected_companion_ped(0);
    }
    if matches!(st.phase, FlirtPhase::Choosing { .. }) {
        crate::native_ui::dismiss_kitchen_choice_modal();
    }
    // A chat that ends without a yes, however it ended, is a no for now.
    if st.chat.take().is_some() {
        let handle = st.target_handle;
        st.cooldowns.record(handle, crate::now_ms());
    }
    st.phase = FlirtPhase::Idle;
    st.target_ped = 0;
    st.target_handle = 0;
    st.target_club = None;
    st.pending_approach = None;
    st.pending_abort = false;
    st.jason_anim = None;
    st.target_anim = None;
}

/// Script-thread pump called from `undress::hook_unlock` under `RVA_NATIVES_LOCK`.
pub unsafe fn pump_script_thread_locked(now_ms: u64) {
    let Ok(mut st) = STATE.try_lock() else { return };

    // Atomically pull any native modal choice directly on the script thread too so a choice
    // dispatched between `tick_frame` calls can never be lost as an "external modal dismiss".
    if matches!(st.phase, FlirtPhase::Choosing { .. }) && st.pending_approach.is_none() {
        if let Some(approach) = crate::native_ui::take_flirt_choice() {
            st.pending_approach = Some(approach);
            tracing::info!("intimacy/flirt: player chose approach {approach:?} (script-thread)");
        }
    }

    let immediate = st.pending_abort || st.refresh || st.pending.is_some() || st.pending_approach.is_some();
    if !immediate && now_ms.saturating_sub(LAST_PUMP_MS.load(Ordering::Relaxed)) < 80 {
        return;
    }
    LAST_PUMP_MS.store(now_ms, Ordering::Relaxed);

    // 0. Abort / disable cleanup
    if st.pending_abort || !crate::is_enabled() || !is_enabled() {
        let should_clear_prot = crate::bootycall::active_companion_ped().is_none();
        finish_cleanup_locked(&mut st, should_clear_prot);
        if !st.sync_prompt() { return; }
        HAS_SCRIPT_WORK.store(false, Ordering::Release);
        return;
    }

    // A despawned NPC's address may already have been reused while the modal was open.
    if st.phase != FlirtPhase::Idle && (!is_ped_live(st.target_ped)
        || entity_handle(st.target_ped) != Some(st.target_handle)
        || is_ped_dead_or_dying(st.target_ped) || ped_current_vehicle(st.target_ped).is_some())
    {
        finish_cleanup_locked(&mut st, true);
        HAS_SCRIPT_WORK.store(false, Ordering::Release);
        return;
    }

    // Recheck the live camera, occlusion and exact handle before touching either actor.
    if let Some((focus, action, pressed_ms)) = st.pending {
        let confirmed = eligible_player().and_then(|player| {
            if !FOCUS_HELD.load(Ordering::Acquire) || crate::rva::is_game_paused()
                || crate::native_ui::is_modal_open() || now_ms.saturating_sub(pressed_ms) > PRESS_LASTS_MS
                || st.candidate != Some(focus) || st.refresh { return None; }
            let aim = Aim { player: entity_world_pos(player)?, ..st.aim? };
            let current = focused_ped(player, aim, &mut st.cooldowns, now_ms)?;
            (current == focus).then_some(player)
        });
        if !crate::prompt::set_social_prompts(false, None) { return; }
        st.clear_focus();
        st.refresh = false;
        let Some(player) = confirmed else {
            HAS_SCRIPT_WORK.store(false, Ordering::Release);
            return;
        };
        let target = focus.ped;
        st.target_ped = target;
        st.target_handle = focus.handle;
        st.target_club = focus.club;
        if action != Social::Flirt {
            // Leave the pedestrian's relationship and follow state intact.
            unsafe {
                let _ = task_turn_ped_to_face_entity_locked(player, target, 1100);
                let _ = task_turn_ped_to_face_entity_locked(target, player, 1800);
            }
            if action == Social::Greet {
                crate::audio::request_ambient_speech(player, &[CTX_GREET_FRIENDLY]);
            } else {
                crate::audio::request_ambient_speech(player, &[CTX_GET_LOST, CTX_GENERIC_CURSE_HIGH, CTX_GENERIC_SHOCKED]);
            }
            st.phase = FlirtPhase::Speaking { started_ms: now_ms, action, replied: false };
            tracing::info!("intimacy/flirt: social action {action:?}");
            return;
        }
        crate::undress::set_protected_companion_ped(target);
        unsafe {
            let _ = task_turn_ped_to_face_entity_locked(player, target, 2500);
            st.held_ms = 0;
            hold_target_locked(&mut st, now_ms);
        }
        let is_club = st.target_club.is_some();
        crate::native_ui::open_flirt_choice_modal(is_club, st.target_club, is_lucia_ped(player));
        st.phase = FlirtPhase::Choosing { started_ms: now_ms };
        tracing::info!(
            "intimacy/flirt: started interaction with ped={target:#x} (handle={:#x}, club={:?})",
            st.target_handle,
            st.target_club
        );
        return;
    }

    // 2. Process chosen approach from native `ModalDialogFeed`
    if let Some(approach) = st.pending_approach.take() {
        let player = match local_player_ped().filter(|&p| is_ped_live(p)) {
            Some(p) => p,
            None => {
                finish_cleanup_locked(&mut st, true);
                HAS_SCRIPT_WORK.store(false, Ordering::Release);
                return;
            }
        };
        let target = st.target_ped;
        if approach == FlirtApproach::WalkAway
            || !is_ped_live(target)
            || is_ped_dead_or_dying(target)
            || entity_handle(target) != Some(st.target_handle)
        {
            finish_cleanup_locked(&mut st, true);
            HAS_SCRIPT_WORK.store(false, Ordering::Release);
            return;
        }

        let is_club = st.target_club.is_some();
        let diff = FlirtDifficulty::from_idx(difficulty_idx());
        // Only the opener rolls for acceptance. Chat replies use the interest meter.
        let chat_answer = st.chat.as_mut().map(|c| c.answer(approach));
        let chance = match chat_answer {
            Some((_, ChatResult::Won)) => 100,
            Some(_) => 0,
            None => acceptance_chance_pct(diff, is_club, approach),
        };
        st.roll_counter = st.roll_counter.wrapping_add(1);
        let roll = roll_0_99(now_ms, st.target_handle, st.roll_counter);
        let accepted = roll < chance;
        let final_no = matches!(chat_answer, Some((_, ChatResult::Lost)));
        if accepted {
            st.chat = None;
        } else if st.chat.is_none() {
            st.chat = Some(Chat::new(diff, approach));
        }

        // Opener gesture + native greet speech
        let lucia = is_lucia_ped(player);
        let (j_dict, j_clips) = opener_clips(lucia, approach);
        let j_clip = j_clips[(roll as usize) % j_clips.len()];
        st.jason_anim = Some(PendingAnim::new(player, j_dict, j_clip));
        crate::audio::request_ambient_speech(player, &[CTX_GREET_FRIENDLY]);

        if accepted {
            let (f_dict, f_clip) = FEMALE_ACCEPT_CLIPS[(roll as usize) % FEMALE_ACCEPT_CLIPS.len()];
            st.target_anim = Some(PendingAnim::new(target, f_dict, f_clip));
            crate::audio::request_ambient_speech(target, &[CTX_GREET_FRIENDLY]);
            let pool = accept_toasts(lucia, is_club);
            let msg = pool[(roll as usize) % pool.len()];
            let title = st.target_club.unwrap_or("VICE CITY FLIRT");
            crate::undress::request_toast(&title.to_uppercase(), msg, 5.5);
            crate::haptics::trigger_accent_pulse(0.70);
            crate::trigger_pad_rumble_fallback(110, 120.0);
        } else if !final_no {
            let right = matches!(chat_answer, Some((true, _)));
            let clips = if right { FEMALE_ACCEPT_CLIPS } else { FEMALE_SOFT_REJECT_CLIPS };
            let (f_dict, f_clip) = clips[(roll as usize) % clips.len()];
            st.target_anim = Some(PendingAnim::new(target, f_dict, f_clip));
            if right {
                crate::audio::request_ambient_speech(target, &[CTX_GREET_FRIENDLY]);
            }
            let pool = match (chat_answer, approach) {
                (Some((true, _)), _) => CHAT_RIGHT_TOASTS,
                (Some(_), _) => CHAT_WRONG_TOASTS,
                (None, FlirtApproach::Bold) => BOLD_NOT_YET_TOASTS,
                (None, _) => NOT_YET_TOASTS,
            };
            crate::undress::request_toast("FLIRT", pool[(roll as usize) % pool.len()], 2.5);
        } else {
            // Which button she was lost on says nothing about how hard Jason came on.
            let approach = FlirtApproach::Smooth;
            let r_clips = match approach {
                FlirtApproach::Bold => FEMALE_HARD_REJECT_CLIPS,
                _ => FEMALE_SOFT_REJECT_CLIPS,
            };
            let (f_dict, f_clip) = r_clips[(roll as usize) % r_clips.len()];
            st.target_anim = Some(PendingAnim::new(target, f_dict, f_clip));
            match approach {
                FlirtApproach::Bold => {
                    crate::audio::request_ambient_speech(target, &[CTX_GENERIC_CURSE_HIGH, CTX_GET_LOST, CTX_GENERIC_SHOCKED]);
                }
                _ => {
                    crate::audio::request_ambient_speech(target, &[CTX_GET_LOST, CTX_GENERIC_CURSE_HIGH, CTX_GENERIC_SHOCKED]);
                }
            }
            let pool = if lucia {
                LUCIA_REJECT_TOASTS
            } else if approach == FlirtApproach::Bold {
                BOLD_REJECT_TOASTS
            } else if is_club {
                CLUB_REJECT_TOASTS
            } else {
                STREET_REJECT_TOASTS
            };
            let msg = pool[(roll as usize) % pool.len()];
            let title = if is_club { "REJECTED AT THE CLUB" } else { "REJECTED" };
            crate::undress::request_toast(title, msg, 4.5);
        }

        tracing::info!(
            "intimacy/flirt: roll={roll} vs chance={chance}% ({diff:?}, is_club={is_club}, approach={approach:?}) -> accepted={accepted} (ped={target:#x}, chat={:?})",
            st.chat
        );
        st.phase = FlirtPhase::Reacting { accepted, started_ms: now_ms };
        return;
    }

    // 3. She stays put from the first word to the last, whatever happens around her.
    if matches!(st.phase, FlirtPhase::Choosing { .. } | FlirtPhase::Reacting { .. }) {
        unsafe { hold_target_locked(&mut st, now_ms) };
    }

    // 4. Advance active phase
    match st.phase {
        FlirtPhase::Idle => {
            if !FOCUS_HELD.load(Ordering::Acquire) { st.clear_focus(); }
            if st.sync_prompt() {
                HAS_SCRIPT_WORK.store(false, Ordering::Release);
            }
        }
        FlirtPhase::Speaking { started_ms, action, replied } => {
            let age = now_ms.saturating_sub(started_ms);
            if replied && age < 2200 {
                unsafe { pump_anim_req_locked(&mut st.target_anim); }
            }
            if age >= 2200 {
                finish_cleanup_locked(&mut st, false);
                HAS_SCRIPT_WORK.store(false, Ordering::Release);
            } else if age >= 850 && !replied {
                if action == Social::Greet {
                    crate::audio::social_reply(st.target_ped, &[CTX_GREET_FRIENDLY], "Hey, you!");
                } else {
                    crate::audio::social_reply(
                        st.target_ped,
                        &[CTX_GENERIC_CURSE_HIGH, CTX_GET_LOST, CTX_GENERIC_SHOCKED],
                        "One more step and I scream!",
                    );
                    if is_ped_female_human(st.target_ped) {
                        let (dict, clip) = FEMALE_SOFT_REJECT_CLIPS[0];
                        st.target_anim = Some(PendingAnim::new(st.target_ped, dict, clip));
                    }
                }
                st.phase = FlirtPhase::Speaking { started_ms, action, replied: true };
            }
        }
        FlirtPhase::Choosing { started_ms } => {
            // Allow 600 ms grace for `post_modal_dialog_locked` to open before checking external dismiss.
            if now_ms.saturating_sub(started_ms) >= 600
                && !crate::native_ui::is_modal_open()
                && st.pending_approach.is_none()
            {
                finish_cleanup_locked(&mut st, true);
                HAS_SCRIPT_WORK.store(false, Ordering::Release);
            }
        }
        FlirtPhase::Reacting { accepted, started_ms } => {
            unsafe {
                pump_anim_req_locked(&mut st.jason_anim);
                pump_anim_req_locked(&mut st.target_anim);
            }
            let dur = if accepted {
                REACTION_ACCEPT_DURATION_MS
            } else if st.chat.is_some_and(|c| c.interest > 0) {
                1_200
            } else {
                REACTION_REJECT_DURATION_MS
            };
            if now_ms.saturating_sub(started_ms) >= dur {
                let target = st.target_ped;
                let handle = st.target_handle;
                let club = st.target_club;
                let alive = is_ped_live(target) && entity_handle(target) == Some(handle);
                // The last round's dialog may still be closing.
                if !accepted && st.chat.is_some() && crate::native_ui::is_modal_open() && now_ms.saturating_sub(started_ms) < dur + 2_000 {
                    return;
                }
                if !accepted && alive && !crate::native_ui::is_modal_open() {
                    st.roll_counter = st.roll_counter.wrapping_add(1);
                    let roll = roll_0_99(now_ms, handle, st.roll_counter);
                    if let Some(chat) = st.chat.as_mut().filter(|c| c.interest > 0) {
                        if chat.next_round(roll) {
                            chat.open();
                            st.jason_anim = None;
                            st.target_anim = None;
                            st.phase = FlirtPhase::Choosing { started_ms: now_ms };
                            return;
                        }
                    }
                }
                if accepted && alive {
                    let display_name = match club {
                        Some(_) => "Club Date",
                        None => "Vice City Date",
                    };
                    // Keep protection active across handoff to `bootycall::request_adopt_live_companion`!
                    finish_cleanup_locked(&mut st, false);
                    crate::bootycall::request_adopt_live_companion(target, display_name, club.is_some());
                    tracing::info!(
                        "intimacy/flirt: reaction complete -> handed ped={target:#x} to bootycall as '{display_name}'"
                    );
                } else {
                    finish_cleanup_locked(&mut st, true);
                }
                HAS_SCRIPT_WORK.store(false, Ordering::Release);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn club_arch_keys_match_verified_interiors() {
        assert_eq!(club_name_for_arch_key(0xA759_5277_6FFE_DEE3), Some("Jack of Hearts"));
        assert_eq!(club_name_for_arch_key(0xCE36_ABD4_777C_722A), Some("Jack of Hearts"));
        assert_eq!(club_name_for_arch_key(0xCB58_FA30_4711_DF48), Some("Delights Cabaret"));
        assert_eq!(club_name_for_arch_key(0xB72C_8E35_42D5_07EE), Some("NINE1NINE"));
        assert_eq!(club_name_for_arch_key(0x9121_A41E_2241_A178), Some("The Vault"));
        assert_eq!(club_name_for_arch_key(0xD808_06E8_9B85_D648), Some("Doigt d'Or"));
        assert_eq!(club_name_for_arch_key(0x5A92_3C16_08FC_EFB5), Some("Vice Strip Club"));
        assert_eq!(club_name_for_arch_key(0), None);
        assert_eq!(club_name_for_arch_key(0x1234_5678), None);
    }

    #[test]
    fn lucia_uses_her_own_gestures_and_lines() {
        for approach in [FlirtApproach::Smooth, FlirtApproach::Bold] {
            let (dict, clips) = opener_clips(true, approach);
            assert_eq!(dict, DICT_FEMALE_GESTURES);
            assert!(clips.iter().all(|c| c.starts_with("f_")), "{clips:?}");
            let (dict, clips) = opener_clips(false, approach);
            assert_eq!(dict, DICT_JASON_GESTURES);
            assert!(clips.iter().all(|c| c.starts_with("j_")), "{clips:?}");
        }
        for is_club in [true, false] {
            assert_eq!(accept_toasts(true, is_club), LUCIA_ACCEPT_TOASTS);
            assert_ne!(accept_toasts(false, is_club), LUCIA_ACCEPT_TOASTS);
        }
    }

    #[test]
    fn acceptance_curve_favors_clubs_and_smooth_approach() {
        for diff in [FlirtDifficulty::Normal, FlirtDifficulty::Easy, FlirtDifficulty::Hard] {
            let cs = acceptance_chance_pct(diff, true, FlirtApproach::Smooth);
            let cb = acceptance_chance_pct(diff, true, FlirtApproach::Bold);
            let ss = acceptance_chance_pct(diff, false, FlirtApproach::Smooth);
            let sb = acceptance_chance_pct(diff, false, FlirtApproach::Bold);
            assert!(cs > cb, "club smooth ({cs}) > club bold ({cb})");
            assert!(ss > sb, "street smooth ({ss}) > street bold ({sb})");
            assert!(cs > ss, "club ({cs}) > street ({ss})");
            assert!(cb > sb, "club bold ({cb}) > street bold ({sb})");
        }
        assert_eq!(acceptance_chance_pct(FlirtDifficulty::AlwaysYes, false, FlirtApproach::Bold), 100);
        assert_eq!(acceptance_chance_pct(FlirtDifficulty::AlwaysYes, true, FlirtApproach::WalkAway), 0);
    }

    #[test]
    fn cooldown_blocks_immediate_retry_and_expires() {
        let mut cd = CooldownList::new();
        assert!(!cd.is_cooled_down(0x1111, 1000));
        cd.record(0x1111, 1000);
        assert!(cd.is_cooled_down(0x1111, 1000 + REJECT_COOLDOWN_MS - 1));
        assert!(!cd.is_cooled_down(0x1111, 1000 + REJECT_COOLDOWN_MS + 1));
    }

    #[test]
    fn chat_is_won_by_reading_her_right() {
        use FlirtApproach::{Bold, Smooth};
        let play = |diff, opener, right: &[bool]| {
            let mut c = Chat::new(diff, opener);
            let mut last = ChatResult::Continue;
            for (i, &r) in right.iter().enumerate() {
                assert_eq!(last, ChatResult::Continue);
                assert!(c.next_round(i as u32 * 7));
                let pick = if c.right_is_accept == r { Smooth } else { Bold };
                let (was_right, res) = c.answer(pick);
                assert_eq!(was_right, r);
                last = res;
            }
            last
        };
        let n = FlirtDifficulty::Normal;
        assert_eq!(play(n, Smooth, &[true, true]), ChatResult::Won);
        assert_eq!(play(n, Smooth, &[false, false]), ChatResult::Lost);
        assert_eq!(play(n, Smooth, &[false, true, true, true]), ChatResult::Won);
        assert_eq!(play(n, Bold, &[true, true, true]), ChatResult::Won);
        assert_eq!(play(n, Bold, &[false]), ChatResult::Lost);
        assert_eq!(play(FlirtDifficulty::Hard, Smooth, &[false]), ChatResult::Lost);
    }

    #[test]
    fn she_never_repeats_herself_and_buttons_vary() {
        let mut c = Chat::new(FlirtDifficulty::Normal, FlirtApproach::Smooth);
        let mut seen = std::collections::HashSet::new();
        let mut sides = std::collections::HashSet::new();
        for i in 0..CHAT_LINES.len() as u32 {
            assert!(c.next_round(i * 13 % 100));
            assert!(seen.insert(c.line));
            sides.insert(c.right_is_accept);
        }
        assert_eq!(sides.len(), 2);
        assert!(!c.next_round(5));
    }

    #[test]
    fn she_is_held_until_the_talk_is_over() {
        // Standing and facing him: nothing to do until the order nears its end.
        assert!(!hold_is_due(false, false, false, 5_000));
        assert!(hold_is_due(false, false, false, HOLD_REFRESH_MS));
        assert!(HOLD_REFRESH_MS < HOLD_TASK_MS as u64);
        // Startled, or done with a gesture: told again right away, but not on every pump.
        assert!(hold_is_due(true, false, false, HOLD_RETRY_MS));
        assert!(hold_is_due(true, true, true, HOLD_RETRY_MS));
        assert!(hold_is_due(false, true, false, HOLD_RETRY_MS));
        assert!(!hold_is_due(true, true, false, HOLD_RETRY_MS - 1));
        // A gesture about to start must not be replaced by the order.
        assert!(!hold_is_due(false, true, true, 5_000));
    }

    #[test]
    fn focus_requires_held_input_and_gameplay() {
        assert!(allow_focus(true, false, false, true, false));
        assert!(!allow_focus(true, false, false, false, false));
        assert!(!allow_focus(false, false, false, true, false));
        assert!(!allow_focus(true, true, false, true, false));
        assert!(!allow_focus(true, false, true, true, false));
        assert!(!allow_focus(true, false, false, true, true));
    }

    fn aim() -> Aim {
        Aim::new(Vec3::ZERO, Vec3::new(0., -2., 0.5), Vec3::new(0., 1., 0.)).unwrap()
    }

    #[test]
    fn focus_needs_camera_alignment_and_range() {
        let a = aim();
        let at = |x, y, z| Vec3::new(x, y, z);
        assert!(a.hit(at(0., 2., 0.)).is_some());
        assert!(a.hit(at(0.5, 2., 0.)).is_none());
        assert!(a.hit(at(0., -2.5, 0.)).is_none());
        assert!(a.hit(at(0., 2., 2.)).is_none());
        assert!(!a.in_reach(at(0., 3.21, 0.)));
        assert!(a.in_reach(at(0., 3.2, 0.)));
        assert!(!a.in_reach(at(0., 2., 2.)));
        assert!(!a.in_reach(Vec3::ZERO));
        assert!(a.hit(at(0., 1., 0.)).unwrap() < a.hit(at(0., 2., 0.)).unwrap());
    }

    #[test]
    fn focus_invalid_camera_or_coordinates_fail_closed() {
        let a = aim();
        for v in [Vec3::ZERO, Vec3::new(f32::NAN, 0., 0.), Vec3::new(0., f32::INFINITY, 0.)] {
            assert!(Aim::new(a.player, a.eye, v).is_none());
        }
        assert!(a.hit(Vec3::new(0., 1., f32::NAN)).is_none());
        assert!(Aim::new(a.player, Vec3::new(15., 0., 0.), a.dir).is_none());
    }

    #[test]
    fn focus_social_actions_are_distinct_and_flirt_can_be_hidden() {
        use Social::*;
        for ok in [false, true] {
            assert_eq!(select_action((true,false,false), ok), ok.then_some(Flirt));
            assert_eq!(select_action((false,true,false), ok), Some(Greet));
            assert_eq!(select_action((false,false,true), ok), Some(Antagonize));
            for chord in [(true,true,false),(false,true,true),(true,false,true),(true,true,true),(false,false,false)] {
                assert_eq!(select_action(chord, ok), None);
            }
        }
    }

    #[test]
    fn focus_change_or_release_drops_pending_action_even_with_recycled_address() {
        let mut st = FlirtState::new();
        let f = Focus {ped: 1, handle: 42, club: None, can_flirt: true};
        st.set_candidate(Some(f));
        st.refresh = false;
        st.pending = Some((f, Social::Flirt, 99));
        st.set_candidate(Some(Focus { handle: 43, ..f }));
        assert!(st.refresh && st.pending.is_none());
        st.pending = Some((f, Social::Greet, 100));
        st.clear_focus();
        assert!(st.pending.is_none() && st.candidate.is_none());
        assert!(st.last_scan_ms.is_none());
        assert!(Focus { can_flirt: false, ..f }.label().is_none());
        assert_eq!(f.label().as_deref(), Some("Flirt"));
        HAS_SCRIPT_WORK.store(false, Ordering::Release);
    }
}

/// Every line the player can read here, for the language test.
#[cfg(test)]
pub(crate) fn all_texts() -> Vec<String> {
    let pools = [
        CLUB_ACCEPT_TOASTS, STREET_ACCEPT_TOASTS, CLUB_REJECT_TOASTS, STREET_REJECT_TOASTS, LUCIA_ACCEPT_TOASTS,
        LUCIA_REJECT_TOASTS, BOLD_REJECT_TOASTS, BOLD_NOT_YET_TOASTS, NOT_YET_TOASTS, CHAT_RIGHT_TOASTS, CHAT_WRONG_TOASTS,
        FlirtDifficulty::labels(),
    ];
    let mut v: Vec<String> = pools.concat().iter().map(|s| (*s).to_owned()).collect();
    v.extend(CHAT_LINES.iter().flat_map(|l| [l.her, l.right, l.wrong]).map(|c| c.to_str().unwrap().to_owned()));
    for (_, club) in CLUB_INTERIORS {
        v.extend([(*club).to_owned(), club.to_uppercase(), format!("Flirt ({club})")]);
    }
    v
}