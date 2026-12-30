//! The companion as a partner in trouble.
//!
//! Ordinary people in the game run, cower or phone the police as soon as something happens, and the ped who
//! walks with the player is one of them. Here they stay instead: whatever scares them is dropped, they carry
//! a pistol, survive five bullets to the head or thirty to the body and recover, fight whoever fights the player (from the car too), and
//! keep the people in a shop in check during a robbery. They never pick anything up: they are only ever told
//! to follow, aim or fight.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use crate::math::Vec3;
use crate::rva::{
    base, clear_ped_tasks_real_locked, entity_bone_world_pos, entity_handle, entity_is_visible, entity_to_ref16_locked,
    entity_world_pos, for_each_live_object, for_each_live_ped, get_interior_at_coords, is_object_live, object_to_ref16_locked,
    set_object_visible_locked, is_ped_dead_or_dying, is_ped_live, is_ped_reacting, local_player_ped, ped_current_vehicle,
    ped_relationship_group_hash, ped_task_ids, rd, set_ped_blocking_non_temp_events_locked,
    set_ped_config_flag_locked,
};

// ============================================================================
// The game's script functions
// ============================================================================

/// One script function, reached through the wrapper the game's own scripts use: it takes the script lock (which
/// nests), unpacks 8-byte argument slots and calls the real thing.
struct Native {
    name: &'static str,
    rva: usize,
    hash: u64,
}

const fn native(name: &'static str, rva: usize, hash: u64) -> Native {
    Native { name, rva, hash }
}

const SET_COMBAT_ATTRIBUTE: Native = native("SET_PED_COMBAT_ATTRIBUTES", 0x03CD_7A40, 0xF86A_1FE6_6088_6B8C);
const SET_FLEE_ATTRIBUTES: Native = native("SET_PED_FLEE_ATTRIBUTES", 0x04BD_8D60, 0x8371_2836_8F5D_2EEC);
const SET_COMBAT_ABILITY: Native = native("SET_PED_COMBAT_ABILITY", 0x03CD_79C0, 0xC94D_0257_389D_D3F2);
const SET_ACCURACY: Native = native("SET_PED_ACCURACY", 0x04BD_78E0, 0xE2B6_2149_8510_47A3);
const GIVE_WEAPON_SET: Native = native("GIVE_WEAPON_COLLECTION_TO_PED", 0x04A8_7EA0, 0x338D_A2FB_7665_FB50);
const GET_BEST_WEAPON: Native = native("GET_BEST_PED_WEAPON", 0x04A8_21A0, 0x7477_751D_7B7C_1671);
const GET_HELD_WEAPON: Native = native("GET_PED_CURRENT_HELD_WEAPON", 0x04A8_5C40, 0xA8FE_D254_7BDA_3A0F);
const GET_UNARMED: Native = native("GET_DEFAULT_UNARMED_WEAPON_HASH", 0x04A8_2C80, 0x12D1_91DE_F700_EF66);
const SET_WEAPON: Native = native("SET_CURRENT_PED_WEAPON", 0x04A8_ECA0, 0xAB68_83F3_5209_6D4D);
const SET_INFINITE_AMMO: Native = native("SET_PED_INFINITE_AMMO", 0x04A9_0B70, 0x293D_E5FC_F74F_740B);
const GET_HEALTH: Native = native("GET_ENTITY_HEALTH", 0x03C0_9F50, 0x158C_3F08_7DC9_7878);
const GET_MAX_HEALTH: Native = native("GET_ENTITY_MAX_HEALTH", 0x03C0_A3E0, 0x92E8_F3C3_EA28_A89F);
const SET_MAX_HEALTH: Native = native("SET_PED_MAX_HEALTH", 0x04BD_9830, 0xB0CB_E62C_0A09_C873);
const SET_HEALTH: Native = native("SET_ENTITY_HEALTH", 0x03C1_3BE0, 0x7420_54EA_53D8_9812);
const SET_HEAD_DAMAGE: Native = native("SET_PED_HEADSHOT_DAMAGE_MULTIPLIER", 0x04BD_90D0, 0xDC47_45A9_D456_E737);
const TASK_COMBAT: Native = native("TASK_COMBAT_PED", 0x044C_4990, 0xF845_3B7B_0E99_1B7B);
const TASK_AIM_WALK: Native = native("TASK_GO_TO_COORD_WHILE_AIMING_AT_COORD", 0x044C_5F80, 0xC7A4_753F_EECE_A54C);
const SET_DAMAGED_BY_GROUP: Native = native("SET_ENTITY_CAN_BE_DAMAGED_BY_RELATIONSHIP_GROUP", 0x03C1_32B0, 0x79B6_1FEA_F10E_504E);
const GET_MELEE_TARGET: Native = native("GET_MELEE_TARGET_FOR_PED", 0x04BC_B5B0, 0xED68_02C6_E75C_1611);
const DISABLE_CONTROL: Native = native("DISABLE_CONTROL_ACTION", 0x04BC_94F0, 0xF863_0943_0166_4992);
const IS_IN_COMBAT: Native = native("IS_PED_IN_COMBAT", 0x03CD_46A0, 0x9959_D871_B7A6_0E03);
const GET_CONFIG_FLAG: Native = native("GET_PED_CONFIG_FLAG", 0x04BC_C150, 0x376D_4AEC_811A_CEE7);
const IS_ATTACHED_TO: Native = native("IS_ENTITY_ATTACHED_TO_ENTITY", 0x03C0_DC20, 0x6B68_FAC1_EAB5_C3AD);
const GET_WANTED_LEVEL: Native = native("GET_PLAYER_WANTED_LEVEL", 0x03E8_85A0, 0xF674_0262_543A_CD06);
const HIDE_PROMPT: Native = native("MODIFY_PLAYER_UI_PROMPT_FOR_PED", 0x0450_4010, 0x0658_B9CA_5C24_C812);

const NATIVES: &[&Native] = &[
    &SET_COMBAT_ATTRIBUTE, &SET_FLEE_ATTRIBUTES, &SET_COMBAT_ABILITY, &SET_ACCURACY, &GIVE_WEAPON_SET, &GET_BEST_WEAPON,
    &GET_HELD_WEAPON, &GET_UNARMED, &SET_WEAPON, &SET_INFINITE_AMMO, &GET_HEALTH, &GET_MAX_HEALTH, &SET_MAX_HEALTH,
    &SET_HEALTH, &SET_HEAD_DAMAGE, &TASK_COMBAT, &TASK_AIM_WALK, &SET_DAMAGED_BY_GROUP,
    &GET_MELEE_TARGET, &DISABLE_CONTROL, &IS_IN_COMBAT, &GET_WANTED_LEVEL, &HIDE_PROMPT,
    &GET_CONFIG_FLAG, &IS_ATTACHED_TO,
];

/// The game's own Greet and Antagonize. While one of them shows for the ped the player looks at, the game puts
/// every prompt that belongs to nobody away, and with that the partner's buttons.
const GAME_PROMPTS: [u32; 2] = [0x3770_D4D9, 0x8EB3_E4BD];

unsafe fn hide_game_prompts_locked(ped: usize, hide: bool) {
    for kind in GAME_PROMPTS {
        let _ = unsafe { call(&HIDE_PROMPT, &[Arg::Int(0), Arg::Ped(ped), Arg::Hash(kind), Arg::Int(0), Arg::Flag(hide)]) };
    }
}

/// Bytes of a wrapper that are searched for its hash.
const WRAPPER_LEN: usize = 0x140;

/// A wrapper loads its own hash on its error path, so a game build where the function is somewhere else shows.
fn holds_hash(code: &[u8], hash: u64) -> bool {
    hash != 0 && code.windows(8).any(|w| w == hash.to_le_bytes())
}

/// Whether every function is where it should be. Checked once; without them the partner only follows.
fn available() -> bool {
    static STATE: AtomicU8 = AtomicU8::new(0);
    match STATE.load(Ordering::Relaxed) {
        1 => return true,
        2 => return false,
        _ => {}
    }
    let b = base();
    if b == 0 {
        return false;
    }
    let missing = NATIVES.iter().find(|n| {
        let code: Vec<u8> = (0..WRAPPER_LEN).map_while(|i| unsafe { rd::<u8>(b + n.rva + i) }).collect();
        !holds_hash(&code, n.hash)
    });
    match missing {
        None => tracing::info!("intimacy/guard: partner behaviour ready ({} game functions)", NATIVES.len()),
        Some(n) => tracing::warn!("intimacy/guard: {} is not where it should be, the partner only follows", n.name),
    }
    STATE.store(if missing.is_none() { 1 } else { 2 }, Ordering::Relaxed);
    missing.is_none()
}

#[derive(Clone, Copy)]
enum Arg {
    Ped(usize),
    Object(usize),
    Nobody,
    Int(i32),
    Hash(u32),
    Float(f32),
    At(Vec3),
    Flag(bool),
}

const MAX_SLOTS: usize = 24;

/// Writes the arguments the way the wrappers read them; `None` for a ped that is gone.
unsafe fn pack(args: &[Arg]) -> Option<[u64; MAX_SLOTS]> {
    let mut slots = [0u64; MAX_SLOTS];
    let mut n = 0;
    for a in args {
        let (v, len): ([u64; 2], usize) = match *a {
            Arg::Ped(p) => (unsafe { entity_to_ref16_locked(p) }?.0, 2),
            Arg::Object(o) => (unsafe { object_to_ref16_locked(o) }?.0, 2),
            Arg::Nobody => ([0, 0], 2),
            Arg::Int(i) => ([i as u32 as u64, 0], 1),
            Arg::Hash(h) => ([h as u64, 0], 1),
            Arg::Float(f) => ([f.to_bits() as u64, 0], 1),
            Arg::At(p) => ([p.x.to_bits() as u64 | (p.y.to_bits() as u64) << 32, p.z.to_bits() as u64], 2),
            Arg::Flag(on) => ([on as u64, 0], 1),
        };
        slots.get_mut(n..n + len)?.copy_from_slice(&v[..len]);
        n += len;
    }
    Some(slots)
}

/// Calls `f`. Script thread only, with the script lock held.
unsafe fn call(f: &Native, args: &[Arg]) -> Option<u64> {
    unsafe { call_raw(f, args) }.map(|r| r[0])
}

unsafe fn call_raw(f: &Native, args: &[Arg]) -> Option<[u64; 4]> {
    #[repr(C)]
    struct Ctx {
        args: *mut u64,
        ret: *mut u64,
        count: i32,
        pad: [u32; 13],
    }
    if !available() {
        return None;
    }
    let mut slots = unsafe { pack(args) }?;
    let mut ret = [0u64; 4];
    let mut ctx = Ctx { args: slots.as_mut_ptr(), ret: ret.as_mut_ptr(), count: MAX_SLOTS as i32, pad: [0; 13] };
    let wrapper: unsafe extern "win64" fn(*mut Ctx) = unsafe { std::mem::transmute(base() + f.rva) };
    unsafe { wrapper(&mut ctx) };
    Some(ret)
}

/// A function that answers with an entity reference.
unsafe fn call_ref(f: &Native, args: &[Arg]) -> Option<[u64; 2]> {
    unsafe { call_raw(f, args) }.map(|r| [r[0], r[1]]).filter(|r| *r != [0, 0])
}

unsafe fn call_i32(f: &Native, args: &[Arg]) -> i32 {
    unsafe { call(f, args) }.unwrap_or(0) as i32
}

/// Weapon in the ped's hands, `None` with bare hands.
unsafe fn held_weapon(ped: usize) -> Option<u32> {
    let w = unsafe { call(&GET_HELD_WEAPON, &[Arg::Ped(ped)]) }? as u32;
    let bare = unsafe { call(&GET_UNARMED, &[Arg::Ped(ped)]) }.unwrap_or(0) as u32;
    (w != 0 && w != bare).then_some(w)
}

// ============================================================================
// Trouble: when the partner's prompts have to stay out of the way
// ============================================================================

/// What the player is up to, as far as the partner cares.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Trouble {
    pub wanted: bool,
    /// The player has a weapon in hand.
    pub armed: bool,
    /// Inside a building that is neither home nor a club: a shop, a pawnshop, a jeweller, a bank.
    pub shop: bool,
}

impl Trouble {
    /// No private moments now: the buttons belong to the robbery.
    pub fn blocks_prompts(self) -> bool {
        self.wanted || self.armed || self.shop
    }

    pub fn is_robbery(self) -> bool {
        self.shop && (self.armed || self.wanted)
    }
}

fn is_shop_interior(pos: Vec3) -> bool {
    get_interior_at_coords(pos) > 0
        && !crate::mandy_sink::is_in_mandy_house(pos)
        && !crate::bootycall::is_in_any_safehouse_live(pos)
        && crate::flirt::detect_club_context(pos).is_none()
}

/// Script thread only.
pub unsafe fn trouble_locked(player: usize) -> Trouble {
    let shop = entity_world_pos(player).is_some_and(is_shop_interior);
    if !available() {
        return Trouble { shop, ..Trouble::default() };
    }
    unsafe {
        Trouble {
            wanted: call_i32(&GET_WANTED_LEVEL, &[Arg::Ped(player)]) > 0,
            armed: held_weapon(player).is_some(),
            shop,
        }
    }
}

// ============================================================================
// The partner
// ============================================================================

/// Pistol, spare magazines and nothing else: the set the city police carry.
const PARTNER_WEAPON_SET: u32 = 0xADBC_0C67;
/// The game's usual reason for handing out a set.
const GIVE_REASON_DEFAULT: u32 = 0x0665_32DD;
/// Every partner has the same health, whoever they are, and a bullet takes the same from it whatever it is fired
/// from: five to the head or thirty to the body are survived, the next one is not.
const PARTNER_HEALTH: i32 = 460;
const HEAD_SHOT: f32 = 78.0;
const BODY_SHOT: f32 = 15.0;const ACCURACY_PCT: i32 = 55;
/// What a bullet to the head adds to an ordinary hit.
const HEAD_DAMAGE: f32 = 0.0;
/// One lucky shot must not end it. No critical hits, and (209, read by the game at `0x16E7390`) a bullet of
/// somebody else to the head does not kill at once, whatever the health.
const TOUGH_FLAGS: [u32; 2] = [2, 209];

/// `(attribute, on)`: may use cars and shoot out of them but not leave the player's, always fights back, also
/// against guns and without one, never runs.
const COMBAT_ATTRIBUTES: &[(i32, bool)] = &[
    (0, true), (1, true), (2, true), (3, false), (5, true), (6, false), (13, true), (17, false), (21, true),
    (46, true), (54, true), (58, true),
];
/// Every reason to flee the game knows.
const ALL_FLEE_REASONS: i32 = 0x7FF;

const LOOK_AROUND_MS: u64 = 400;
const ORDER_EVERY_MS: u64 = 1_500;
const PREPARE_EVERY_MS: u64 = 5_000;
const CALM_EVERY_MS: u64 = 250;
/// Quiet time after the last hit before health comes back, then how often and how much of the maximum.
const HEAL_AFTER_MS: u64 = 5_000;
const HEAL_EVERY_MS: u64 = 500;
const HEAL_STEP_PCT: i32 = 5;
const FIGHT_RANGE_M: f32 = 55.0;
const FIGHT_RANGE_CAR_M: f32 = 90.0;
/// The partner gives up a fight rather than being left behind.
const LEASH_M: f32 = 32.0;
const COVER_RANGE_M: f32 = 14.0;
/// The next person is looked for this often.
const COVER_TURN_MS: u64 = 6_000;
/// The order to aim ends on arrival and the gun goes down with it, so the partner paces up and down next to the
/// player: this far to the side, this much forward and back, this slowly.
const COVER_SIDE_M: f32 = 1.4;
const COVER_PACE_M: f32 = 0.9;
const COVER_PACE_SPEED: f32 = 0.4;
const COVER_CATCH_UP_M: f32 = 3.0;
/// Keeps fighting this long after the last enemy was seen.
const STAND_DOWN_MS: u64 = 2_500;

/// Every way to throw a punch. They do nothing at the moment when the blow would go to the partner, as with the
/// other lead in the game; with anybody else in front of the player they work as always.
const PUNCHES: &[&str] = &[
    "INPUT_MELEE_ATTACK_LIGHT", "INPUT_MELEE_ATTACK_HEAVY", "INPUT_MELEE_ATTACK_ALTERNATE", "INPUT_MELEE_ATTACK1",
    "INPUT_MELEE_ATTACK2", "INPUT_ATTACK", "INPUT_ATTACK2",
];
const PUNCH_REACH_M: f32 = 5.0;
/// Once per frame is enough for a control to stay off.
const PUNCH_OFF_EVERY_MS: u64 = 6;

/// Task ids seen in a ped's tree (`rva::ped_task_ids`).
const TASK_COMBAT_ID: u32 = 0x18E;
const TASK_FLEE_ID: u32 = 0x0CF;
const TASK_GUN_ID: u32 = 0x012;
const TASK_AIM_WALK_ID: u32 = 0x0E7;
const SCRIPT_TASK_SLOT: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Job {
    Follow,
    /// Fighting the ped with this handle.
    Fight(u32),
    /// Keeping the people in the shop quiet.
    Cover(u32),
}

struct Partner {
    handle: u32,
    base_health: i32,
    /// What `TOUGH_FLAGS` were before.
    had_flags: [bool; 2],
    player_group: Option<u32>,
    last_health: i32,
    /// HITS at the last look.
    hits: u64,
    hurt_ms: u64,
    heal_ms: u64,
    prepared_ms: u64,
    armed: bool,
    looked_ms: u64,
    calmed_ms: u64,
    ordered_ms: u64,
    enemy_seen_ms: u64,
    /// Where the player stood at the last order to cover, and which end of the walk is next.
    cover_from: Vec3,
    cover_ahead: bool,
    cover_since_ms: u64,
    job: Job,
}

static PARTNER: Mutex<Option<Partner>> = Mutex::new(None);
static CALMED: AtomicU64 = AtomicU64::new(0);
/// The partner stands within reach, so it is worth looking whom a punch would hit.
static PUNCHES_OFF: AtomicBool = AtomicBool::new(false);
static PUNCHES_OFF_MS: AtomicU64 = AtomicU64::new(0);

pub static ORIG_SHOULD_FLEE: AtomicUsize = AtomicUsize::new(0);
/// The partner as the game's own threads see them: address and handle, 0 for nobody.
static STANDS_PED: AtomicUsize = AtomicUsize::new(0);
static STANDS_HANDLE: AtomicU32 = AtomicU32::new(0);

fn set_standing(ped: usize, handle: u32) {
    if ped == 0 {
        PUNCHES_OFF.store(false, Ordering::Release);
    }
    STANDS_HANDLE.store(handle, Ordering::Release);
    STANDS_PED.store(ped, Ordering::Release);
}

/// Detour of the game's question whether a ped in a fight should run. Everybody else decides as before.
pub extern "system" fn hook_should_flee(task: usize, ped: usize, out: *mut [u32; 4]) -> u8 {
    let orig = ORIG_SHOULD_FLEE.load(Ordering::Acquire);
    if orig == 0 {
        return 0;
    }
    let orig: extern "system" fn(usize, usize, *mut [u32; 4]) -> u8 = unsafe { std::mem::transmute(orig) };
    let flee = orig(task, ped, out);
    if flee != 0 && ped != 0 && ped == STANDS_PED.load(Ordering::Acquire) && entity_handle(ped) == Some(STANDS_HANDLE.load(Ordering::Acquire)) {
        static SAID: AtomicU64 = AtomicU64::new(0);
        if SAID.fetch_add(1, Ordering::Relaxed) % 500 == 0 {
            let why = unsafe { out.as_ref() }.map_or(0, |o| o[0]);
            tracing::info!("intimacy/guard: the partner stands their ground (reason to run {why:#x})");
        }
        return 0;
    }
    flee
}

pub static ORIG_PED_DAMAGE: AtomicUsize = AtomicUsize::new(0);
/// What the game notes down about one hit.
const HIT_PART: usize = 0x6C;
const HIT_DAMAGE: usize = 0x70;
const HIT_AMMO: usize = 0x78;
const HIT_WEAPON: usize = 0x7C;
/// Flags of a hit: a blow, and "counts as a headshot if it lands there", which only bullets carry.
const HIT_IS_BLOW: u64 = 0x002;
const HIT_MAY_BE_HEADSHOT: u64 = 0x200;
/// Kills whatever the health. Now and then the game ends a wound to the head or the neck that way.
const HIT_KILLS: u64 = 0x020;
/// A wound bleeds: the game takes 2 to 6 points twice a second, as a hit of its own with this "weapon" and this flag,
/// until nothing is left.
const WEAPON_BLEEDING: u32 = 0xA7C6_FE59;
const HIT_IS_BLEEDING: u64 = 1 << 47;
/// The part of the body a hit landed on; everything else is the body, arms and legs.
const PART_HEAD: u16 = 0;
const PART_NONE: u16 = 0xFFFF;
/// Rounds that do no harm stay harmless. The game itself makes hits in quick succession weaker, so this is low.
const LEAST_BULLET_DAMAGE: f32 = 0.1;
/// The pellets of one shell arrive in the same moment; two shots of one gun never do.
const SAME_SHOT_MS: u64 = 8;

type PedDamage = extern "system" fn(
    usize, usize, usize, usize, usize, usize, usize, usize, usize, usize, usize, usize, usize, usize,
) -> usize;

/// The last shot at the partner: whose, with what, when, and what it has cost so far.
#[derive(Clone, Copy)]
struct Shot {
    from: usize,
    weapon: u32,
    ms: u64,
    cost: f32,
}

static LAST_SHOT: Mutex<Option<Shot>> = Mutex::new(None);
/// Counts every hit on the partner: health comes back once there has been none for a while.
static HITS: AtomicU64 = AtomicU64::new(0);

fn is_bullet(ammo: u32, flags: u64, damage: f32) -> bool {
    ammo != 0 && flags & HIT_MAY_BE_HEADSHOT != 0 && flags & HIT_IS_BLOW == 0 && damage >= LEAST_BULLET_DAMAGE
}

/// The partner does not bleed out: it would make the number of bullets they survive a matter of luck.
fn is_bleeding(weapon: u32, flags: u64) -> bool {
    weapon == WEAPON_BLEEDING || flags & HIT_IS_BLEEDING != 0
}

/// What one bullet takes, whatever it is fired from.
fn bullet_cost(part: u16) -> f32 {
    if part == PART_HEAD { HEAD_SHOT } else { BODY_SHOT }
}

/// What this bullet still takes: a shell full of pellets is one shot and costs as much as its best pellet.
fn shot_cost(last: &mut Option<Shot>, from: usize, weapon: u32, part: u16, now_ms: u64) -> f32 {
    let cost = bullet_cost(part);
    if let Some(s) = last.as_mut()
        && s.from == from && s.weapon == weapon && now_ms.saturating_sub(s.ms) < SAME_SHOT_MS
    {
        let more = (cost - s.cost).max(0.0);
        s.cost += more;
        return more;
    }
    *last = Some(Shot { from, weapon, ms: now_ms, cost });
    cost
}

/// Detour of the game's bookkeeping for one hit on a ped. A bullet takes the same from the partner whatever it is
/// fired from; falls, cars, fire, blows and explosions stay as they are. The game passes nine arguments; the rest
/// is whatever lies behind them and goes along untouched.
#[allow(clippy::too_many_arguments)]
pub extern "system" fn hook_ped_damage(
    hit: usize, ped: usize, from: usize, out: usize, mut flags: usize, a6: usize, a7: usize, a8: usize, a9: usize,
    a10: usize, a11: usize, a12: usize, a13: usize, a14: usize,
) -> usize {
    let orig = ORIG_PED_DAMAGE.load(Ordering::Acquire);
    if orig == 0 {
        return 0;
    }
    // The game's own flags may lie in read-only memory.
    let own_flags: [u64; 2];
    if hit != 0 && ped != 0 && ped == STANDS_PED.load(Ordering::Acquire) && entity_handle(ped) == Some(STANDS_HANDLE.load(Ordering::Acquire)) {
        let (part, damage, ammo, weapon, bits) = unsafe {
            (
                rd::<u16>(hit + HIT_PART).unwrap_or(PART_NONE),
                rd::<f32>(hit + HIT_DAMAGE).unwrap_or(0.0),
                rd::<u32>(hit + HIT_AMMO).unwrap_or(0),
                rd::<u32>(hit + HIT_WEAPON).unwrap_or(0),
                rd::<u64>(flags).unwrap_or(0),
            )
        };
        let mut takes = damage;
        let (bleeds, bullet) = (is_bleeding(weapon, bits), is_bullet(ammo, bits, damage));
        if bleeds {
            takes = 0.0;
        } else {
            HITS.fetch_add(1, Ordering::AcqRel);
            if bullet && let Ok(mut last) = LAST_SHOT.lock() {
                takes = shot_cost(&mut last, from, weapon, part, crate::now_ms());
            }
        }
        if bleeds || bullet {
            own_flags = [bits & !HIT_KILLS, unsafe { rd::<u64>(flags + 8) }.unwrap_or(0)];
            flags = own_flags.as_ptr() as usize;
        }
        if takes != damage {
            unsafe { std::ptr::write_volatile((hit + HIT_DAMAGE) as *mut f32, takes) };
        }
        tracing::debug!("intimacy/guard: hit {damage:.1} -> {takes:.1} part={part:x} weapon={weapon:x} ammo={ammo:x} flags={bits:x}");
    }
    let orig: PedDamage = unsafe { std::mem::transmute(orig) };
    orig(hit, ped, from, out, flags, a6, a7, a8, a9, a10, a11, a12, a13, a14)
}

/// Health after one step of recovery.
fn healed(now: i32, max: i32) -> i32 {
    (now + (max * HEAL_STEP_PCT / 100).max(1)).min(max)
}
/// Whether what the ped does because of an event is a reason to step in. Fighting back is fine.
fn is_panicking(reacting: bool, event_tasks: &[u32], script_tasks: &[u32]) -> bool {
    (reacting && !event_tasks.contains(&TASK_COMBAT_ID) && event_tasks.first() != Some(&TASK_GUN_ID)) || script_tasks.contains(&TASK_FLEE_ID)
}

/// `(distance, armed)` of everybody who is after the player: guns first, then the nearest.
fn worst_enemy(enemies: &[(u32, f32, bool)]) -> Option<(u32, bool)> {
    enemies.iter().min_by(|a, b| b.2.cmp(&a.2).then(a.1.total_cmp(&b.1))).map(|e| (e.0, e.2))
}

fn ped_by_handle(player: usize, handle: u32) -> Option<usize> {
    let mut found = None;
    for_each_live_ped(player, |ped, _, _| {
        if entity_handle(ped) == Some(handle) {
            found = Some(ped);
        }
    });
    found.filter(|&p| !is_ped_dead_or_dying(p))
}

unsafe fn prepare_locked(p: &mut Partner, ped: usize, now_ms: u64) {
    let first = p.prepared_ms == 0;
    p.prepared_ms = now_ms.max(1);
    unsafe {
        let _ = set_ped_blocking_non_temp_events_locked(ped, true);
        for &(id, on) in COMBAT_ATTRIBUTES {
            let _ = call(&SET_COMBAT_ATTRIBUTE, &[Arg::Ped(ped), Arg::Int(id), Arg::Flag(on)]);
        }
        let _ = call(&SET_FLEE_ATTRIBUTES, &[Arg::Ped(ped), Arg::Int(ALL_FLEE_REASONS), Arg::Flag(false)]);
        hide_game_prompts_locked(ped, true);
        if first {
            let _ = call(&SET_COMBAT_ABILITY, &[Arg::Ped(ped), Arg::Int(2)]);
            let _ = call(&SET_ACCURACY, &[Arg::Ped(ped), Arg::Int(ACCURACY_PCT)]);
            let _ = call(&GIVE_WEAPON_SET, &[Arg::Ped(ped), Arg::Hash(PARTNER_WEAPON_SET), Arg::Hash(GIVE_REASON_DEFAULT)]);
            let _ = call(&SET_HEAD_DAMAGE, &[Arg::Ped(ped), Arg::Float(HEAD_DAMAGE)]);
            // Neither fists nor stray bullets of the player hurt them.
            if let Some(group) = p.player_group {
                let _ = call(&SET_DAMAGED_BY_GROUP, &[Arg::Ped(ped), Arg::Flag(false), Arg::Hash(group)]);
            }
            for (flag, had) in TOUGH_FLAGS.into_iter().zip(&mut p.had_flags) {
                *had = call(&GET_CONFIG_FLAG, &[Arg::Ped(ped), Arg::Int(flag as i32)]).is_some_and(|v| v as u8 != 0);
                let _ = set_ped_config_flag_locked(ped, flag, true);
            }
            let _ = call(&SET_MAX_HEALTH, &[Arg::Ped(ped), Arg::Int(PARTNER_HEALTH)]);
            set_health_locked(ped, PARTNER_HEALTH);
            p.last_health = PARTNER_HEALTH;
        }
    }
}

unsafe fn set_health_locked(ped: usize, health: i32) {
    let _ = unsafe { call(&SET_HEALTH, &[Arg::Ped(ped), Arg::Int(health), Arg::Nobody, Arg::Flag(false), Arg::Flag(false)]) };
}


unsafe fn heal_locked(p: &mut Partner, ped: usize, now_ms: u64) {
    let hits = HITS.load(Ordering::Acquire);
    if hits != p.hits {
        p.hits = hits;
        p.hurt_ms = now_ms;
    }
    let health = unsafe { call_i32(&GET_HEALTH, &[Arg::Ped(ped)]) };
    if health < p.last_health {
        tracing::debug!("intimacy/guard: hurt, health {} -> {health}", p.last_health);
    }
    p.last_health = health;
    if health <= 0 || health >= PARTNER_HEALTH || now_ms.saturating_sub(p.hurt_ms) < HEAL_AFTER_MS || now_ms.saturating_sub(p.heal_ms) < HEAL_EVERY_MS {
        return;
    }
    p.heal_ms = now_ms;
    let to = healed(health, PARTNER_HEALTH);
    unsafe { set_health_locked(ped, to) };
    p.last_health = to;
}
/// The pistol from the set, once the game has finished handing it over.
unsafe fn pistol_locked(ped: usize) -> Option<u32> {
    unsafe { call(&GET_BEST_WEAPON, &[Arg::Ped(ped), Arg::Flag(false), Arg::Flag(true)]) }.map(|w| w as u32).filter(|&w| w != 0)
}

unsafe fn draw_locked(p: &mut Partner, ped: usize) -> bool {
    unsafe {
        let Some(w) = pistol_locked(ped) else { return false };
        if !p.armed {
            p.armed = true;
            let _ = call(&SET_INFINITE_AMMO, &[Arg::Ped(ped), Arg::Flag(true), Arg::Hash(w)]);
        }
        if held_weapon(ped) != Some(w) {
            equip_locked(ped, w);
        }
    }
    true
}

unsafe fn equip_locked(ped: usize, weapon: u32) {
    let _ = unsafe {
        call(&SET_WEAPON, &[Arg::Ped(ped), Arg::Hash(weapon), Arg::Flag(true), Arg::Int(0), Arg::Flag(false), Arg::Flag(false), Arg::Int(0)])
    };
}

unsafe fn holster_locked(ped: usize) {
    unsafe {
        if held_weapon(ped).is_some() {
            let bare = call(&GET_UNARMED, &[Arg::Ped(ped)]).unwrap_or(0) as u32;
            if bare != 0 {
                equip_locked(ped, bare);
            }
        }
    }
}

/// Everybody who is fighting the player or the partner.
unsafe fn enemies_locked(player: usize, ped: usize, from: Vec3, range: f32) -> Vec<(u32, f32, bool)> {
    let ally = ped_relationship_group_hash(ped);
    let mut near: Vec<(usize, u32, f32)> = Vec::new();
    for_each_live_ped(player, |other, pos, _| {
        let d = pos.dist(from);
        if other != ped && d <= range && !is_ped_dead_or_dying(other) && ped_relationship_group_hash(other) != ally {
            if let Some(h) = entity_handle(other) {
                near.push((other, h, d));
            }
        }
    });
    near.retain(|&(other, _, _)| unsafe {
        call_i32(&IS_IN_COMBAT, &[Arg::Ped(other), Arg::Ped(player)]) & 1 != 0
            || call_i32(&IS_IN_COMBAT, &[Arg::Ped(other), Arg::Ped(ped)]) & 1 != 0
    });
    near.into_iter().map(|(other, h, d)| (h, d, unsafe { held_weapon(other) }.is_some())).collect()
}

/// Somebody in the shop to point the gun at: the nearest one who is not the next in line already.
fn bystander(player: usize, ped: usize, from: Vec3, last: Option<u32>) -> Option<(u32, Vec3)> {
    let floor = get_interior_at_coords(from);
    let mut all: Vec<(f32, u32, Vec3)> = Vec::new();
    for_each_live_ped(player, |other, pos, _| {
        let d = pos.dist(from);
        if other != ped && d <= COVER_RANGE_M && (pos.z - from.z).abs() < 2.5 && !is_ped_dead_or_dying(other)
            && ped_current_vehicle(other).is_none() && get_interior_at_coords(pos) == floor
        {
            if let Some(h) = entity_handle(other) {
                all.push((d, h, pos));
            }
        }
    });
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    all.iter().find(|a| Some(a.1) != last).or(all.first()).map(|a| (a.1, a.2))
}

/// Back to walking along. `holster`: the gun goes away too.
unsafe fn stand_down_locked(p: &mut Partner, ped: usize, holster: bool) {
    if p.job != Job::Follow {
        p.job = Job::Follow;
        clear_ped_tasks_real(ped);
    }
    if holster {
        unsafe { holster_locked(ped) };
    }
}

fn clear_ped_tasks_real(ped: usize) {
    let _ = unsafe { clear_ped_tasks_real_locked(ped) };
}

#[inline]
pub fn has_script_work() -> bool {
    PUNCHES_OFF.load(Ordering::Acquire) || PLACE_DUE.load(Ordering::Acquire)
}

/// Script thread only.
pub unsafe fn pump_script_thread_locked(now_ms: u64) {
    if PUNCHES_OFF.load(Ordering::Acquire) {
        unsafe { pump_punches_locked(now_ms) };
    }
    if PLACE_DUE.swap(false, Ordering::AcqRel)
        && let Some(player) = local_player_ped()
    {
        NO_PLACE.store(is_no_place_for(unsafe { trouble_locked(player) }), Ordering::Release);
    }
}

const LOOK_AT_PLACE_MS: u64 = 400;
static PLACE_DUE: AtomicBool = AtomicBool::new(false);
static PLACE_MS: AtomicU64 = AtomicU64::new(0);
static NO_PLACE: AtomicBool = AtomicBool::new(false);

/// Every frame: has the script thread look now and then where the player is and whether they are wanted.
pub fn tick_frame(now_ms: u64, busy: bool) {
    if !busy && now_ms.saturating_sub(PLACE_MS.load(Ordering::Relaxed)) >= LOOK_AT_PLACE_MS {
        PLACE_MS.store(now_ms, Ordering::Relaxed);
        PLACE_DUE.store(true, Ordering::Release);
    }
}

fn is_no_place_for(t: Trouble) -> bool {
    t.wanted || t.shop
}

/// Whether the player is in a shop or wanted: the keys that open the choice or start at once wait there, like the
/// partner's buttons.
pub fn is_no_place() -> bool {
    NO_PLACE.load(Ordering::Acquire)
}

/// How far from the wrist a thing can be and still be in the hand.
const IN_HAND_M: f32 = 0.28;

/// What was put away for the moment two people share.
static PUT_AWAY: Mutex<Vec<usize>> = Mutex::new(Vec::new());

/// What these people carry in their hands: the can, the phone or the cup their day gave them.
unsafe fn held_items_locked(peds: &[usize]) -> Vec<usize> {
    let mut hands: Vec<(usize, Vec3)> = Vec::new();
    for &ped in peds {
        for bone in ["SKEL_L_Hand", "SKEL_R_Hand"] {
            hands.extend(entity_bone_world_pos(ped, crate::math::joaat32(bone)).map(|p| (ped, p)));
        }
    }
    let mut near: Vec<(usize, usize)> = Vec::new();
    for_each_live_object(|obj, pos| {
        near.extend(hands.iter().filter(|(_, hand)| hand.dist(pos) <= IN_HAND_M).map(|(ped, _)| (*ped, obj)));
    });
    near.retain(|&(ped, obj)| {
        entity_is_visible(obj) && unsafe { call(&IS_ATTACHED_TO, &[Arg::Object(obj), Arg::Ped(ped)]) }.is_some_and(|v| v as u8 != 0)
    });
    let mut items: Vec<usize> = near.into_iter().map(|(_, obj)| obj).collect();
    items.dedup();
    items
}

/// Frees the hands of `peds` for something the two do together: the weapon goes back, everything else is out of
/// sight until `give_back_locked`. Script thread only.
pub unsafe fn empty_hands_locked(peds: &[usize]) {
    unsafe {
        for &ped in peds {
            holster_locked(ped);
        }
        let items = held_items_locked(peds);
        if items.is_empty() {
            return;
        }
        for &obj in &items {
            set_object_visible_locked(obj, false);
        }
        tracing::info!("intimacy/guard: put {} thing(s) away", items.len());
        if let Ok(mut away) = PUT_AWAY.lock() {
            away.extend(items);
        }
    }
}

/// Shows again what `empty_hands_locked` put away.
pub unsafe fn give_back_locked() {
    let items = PUT_AWAY.lock().map(|mut away| std::mem::take(&mut *away)).unwrap_or_default();
    for obj in items.into_iter().filter(|&obj| is_object_live(obj)) {
        unsafe { set_object_visible_locked(obj, true) };
    }
}
/// Takes the partner out of the player's fists: a blow the game would send their way does not happen. Script
/// thread only, called all the time.
unsafe fn pump_punches_locked(now_ms: u64) {
    if now_ms.saturating_sub(PUNCHES_OFF_MS.load(Ordering::Relaxed)) < PUNCH_OFF_EVERY_MS {
        return;
    }
    PUNCHES_OFF_MS.store(now_ms, Ordering::Relaxed);
    let partner = STANDS_PED.load(Ordering::Acquire);
    if partner == 0 || !unsafe { is_melee_target_locked(partner) } {
        return;
    }
    for name in PUNCHES {
        let _ = unsafe { call(&DISABLE_CONTROL, &[Arg::Int(0), Arg::Hash(crate::math::joaat32(name)), Arg::Flag(false)]) };
    }
}

/// Whether the player's next blow would go to `ped`.
unsafe fn is_melee_target_locked(ped: usize) -> bool {
    let Some(player) = local_player_ped() else { return false };
    let (Some(target), Some(me)) = (unsafe { call_ref(&GET_MELEE_TARGET, &[Arg::Ped(player)]) }, unsafe { entity_to_ref16_locked(ped) }) else {
        return false;
    };
    target == me.0
}

/// Whether the partner is close enough for a blow at all.
fn is_within_reach(dist: f32, on_foot: bool) -> bool {
    on_foot && dist <= PUNCH_REACH_M
}

/// Everything the partner does by themself while following. `busy`: a scene, a dance or a kiss owns them.
/// Script thread only, about ten times a second.
pub unsafe fn pump_locked(player: usize, ped: usize, trouble: Trouble, busy: bool, now_ms: u64) {
    let Some(handle) = entity_handle(ped) else { return };
    if !available() {
        return;
    }
    let Ok(mut slot) = PARTNER.lock() else { return };
    if slot.as_ref().is_none_or(|p| p.handle != handle) {
        let base_health = unsafe { call_i32(&GET_MAX_HEALTH, &[Arg::Ped(ped), Arg::Flag(false)]) };
        if base_health <= 0 {
            return;
        }
        tracing::info!("intimacy/guard: partner {ped:#x} (handle={handle:#x}) stands by, health {base_health} -> {PARTNER_HEALTH}");
        *slot = Some(Partner {
            handle,
            base_health,
            had_flags: [false; 2],
            player_group: ped_relationship_group_hash(player).filter(|&g| g != 0),
            last_health: base_health,
            hits: HITS.load(Ordering::Acquire),
            hurt_ms: 0,
            heal_ms: 0,
            prepared_ms: 0,
            armed: false,
            looked_ms: 0,
            calmed_ms: 0,
            ordered_ms: 0,
            enemy_seen_ms: 0,
            cover_from: Vec3::new(0.0, 0.0, 0.0),
            cover_ahead: false,
            cover_since_ms: 0,
            job: Job::Follow,
        });
    }
    let Some(p) = slot.as_mut() else { return };
    set_standing(ped, handle);
    unsafe {
        if p.prepared_ms == 0 || now_ms.saturating_sub(p.prepared_ms) >= PREPARE_EVERY_MS {
            prepare_locked(p, ped, now_ms);
        }
        heal_locked(p, ped, now_ms);
        if busy {
            PUNCHES_OFF.store(false, Ordering::Release);
            stand_down_locked(p, ped, true);
            return;
        }
        let (Some(me), Some(at)) = (entity_world_pos(player), entity_world_pos(ped)) else { return };
        let (my_car, their_car) = (ped_current_vehicle(player), ped_current_vehicle(ped));
        let together = my_car == their_car;
        let on_foot = my_car.is_none() && their_car.is_none();
        PUNCHES_OFF.store(is_within_reach(me.dist(at), on_foot), Ordering::Release);

        if now_ms.saturating_sub(p.looked_ms) >= LOOK_AROUND_MS {
            p.looked_ms = now_ms;
            let range = if my_car.is_some() { FIGHT_RANGE_CAR_M } else { FIGHT_RANGE_M };
            let enemies = enemies_locked(player, ped, me, range);
            let enemy = worst_enemy(&enemies).filter(|_| together && me.dist(at) <= LEASH_M);
            if enemy.is_some() {
                p.enemy_seen_ms = now_ms;
            }
            match enemy {
                Some((who, gun)) => fight_locked(p, player, ped, who, gun || trouble.wanted, now_ms),
                None if matches!(p.job, Job::Fight(_)) => {
                    if !together || me.dist(at) > LEASH_M || now_ms.saturating_sub(p.enemy_seen_ms) >= STAND_DOWN_MS {
                        tracing::info!("intimacy/guard: fight over");
                        stand_down_locked(p, ped, !trouble.is_robbery());
                    }
                }
                None if trouble.is_robbery() && together && my_car.is_none() => cover_locked(p, player, ped, me, now_ms),
                None => stand_down_locked(p, ped, !trouble.armed),
            }
        }

        // Whatever scares them is dropped at once; the follow task underneath takes over again.
        let reacting = is_ped_reacting(ped);
        let events: Vec<u32> = (1..=2).flat_map(|s| ped_task_ids(ped, s)).collect();
        let script = ped_task_ids(ped, SCRIPT_TASK_SLOT);
        if is_panicking(reacting, &events, &script) && now_ms.saturating_sub(p.calmed_ms) >= CALM_EVERY_MS {
            p.calmed_ms = now_ms;
            let _ = set_ped_blocking_non_temp_events_locked(ped, true);
            clear_ped_tasks_real(ped);
            p.ordered_ms = 0;
            if CALMED.fetch_add(1, Ordering::Relaxed) % 20 == 0 {
                tracing::info!("intimacy/guard: calmed the partner (event={events:x?} script={script:x?} job={:?})", p.job);
            }
        }
    }
}

unsafe fn fight_locked(p: &mut Partner, player: usize, ped: usize, who: u32, shoot: bool, now_ms: u64) {
    let fighting = ped_task_ids(ped, SCRIPT_TASK_SLOT).contains(&TASK_COMBAT_ID);
    if p.job == Job::Fight(who) && (fighting || now_ms.saturating_sub(p.ordered_ms) < ORDER_EVERY_MS) {
        return;
    }
    // Finish the one at hand before turning to somebody else.
    if let Job::Fight(old) = p.job
        && old != who
        && fighting
        && now_ms.saturating_sub(p.ordered_ms) < ORDER_EVERY_MS * 3
        && ped_by_handle(player, old).is_some()
    {
        return;
    }
    let Some(enemy) = ped_by_handle(player, who) else { return };
    unsafe {
        let drawn = shoot && draw_locked(p, ped);
        if p.job != Job::Fight(who) {
            tracing::info!("intimacy/guard: fights {enemy:#x} (gun={drawn}, car={})", ped_current_vehicle(ped).is_some());
        }
        let _ = call(&TASK_COMBAT, &[Arg::Ped(ped), Arg::Ped(enemy), Arg::Hash(0), Arg::Int(0), Arg::Int(0), Arg::Int(0)]);
    }
    p.job = Job::Fight(who);
    p.ordered_ms = now_ms;
}

/// The next end of the partner's walk: beside the player, on the side they are on, seen towards the target.
fn cover_goal(player: Vec3, partner: Vec3, target: Vec3, ahead: bool) -> Vec3 {
    let flat = |v: Vec3| Vec3::new(v.x, v.y, 0.0);
    let to = flat(target.sub(player));
    let fwd = if to.len_sq() > 0.04 { to.normalize() } else { Vec3::new(1.0, 0.0, 0.0) };
    let left = Vec3::new(-fwd.y, fwd.x, 0.0);
    let side = if left.dot(flat(partner.sub(player))) >= 0.0 { COVER_SIDE_M } else { -COVER_SIDE_M };
    player.add(left.scale(side)).add(fwd.scale(if ahead { COVER_PACE_M } else { -COVER_PACE_M }))
}

/// Whether the partner needs a new order: none is running, the player has moved on, or it is the next one's turn.
fn cover_is_due(aiming: bool, moved_m: f32, since_ms: u64) -> bool {
    !aiming || moved_m > COVER_SIDE_M || since_ms >= COVER_TURN_MS
}

unsafe fn cover_locked(p: &mut Partner, player: usize, ped: usize, me: Vec3, now_ms: u64) {
    let last = if let Job::Cover(h) = p.job { Some(h) } else { None };
    let aiming = ped_task_ids(ped, SCRIPT_TASK_SLOT).contains(&TASK_AIM_WALK_ID);
    if last.is_some() && !cover_is_due(aiming, me.dist(p.cover_from), now_ms.saturating_sub(p.cover_since_ms)) {
        return;
    }
    unsafe {
        if !draw_locked(p, ped) {
            return;
        }
        let Some(at) = entity_world_pos(ped) else { return };
        // The same person until it is the next one's turn.
        let same = last.filter(|_| now_ms.saturating_sub(p.cover_since_ms) < COVER_TURN_MS)
            .and_then(|h| ped_by_handle(player, h).and_then(|o| entity_world_pos(o)).map(|pos| (h, pos)))
            .filter(|(_, pos)| pos.dist(me) <= COVER_RANGE_M);
        let fresh = same.is_none();
        let Some((who, target)) = same.or_else(|| bystander(player, ped, me, last)) else { return };
        if last.is_none() {
            tracing::info!("intimacy/guard: covers the robbery");
        }
        if fresh {
            p.cover_since_ms = now_ms;
        }
        p.cover_ahead = !p.cover_ahead;
        p.cover_from = me;
        let goal = cover_goal(me, at, target, p.cover_ahead).sub(Vec3::new(0.0, 0.0, 1.0));
        let speed = if at.dist(me) > COVER_CATCH_UP_M { 1.0 } else { COVER_PACE_SPEED };
        let _ = call(
            &TASK_AIM_WALK,
            &[
                Arg::Ped(ped), Arg::At(goal), Arg::At(target.add(Vec3::new(0.0, 0.0, 0.35))), Arg::Float(speed), Arg::Float(0.3),
                Arg::Int(0), Arg::Int(0), Arg::Hash(0), Arg::Nobody,
            ],
        );
        p.job = Job::Cover(who);
        p.ordered_ms = now_ms;
    }
}

/// A scene takes over: the gun goes away and no order of ours stays behind.
pub unsafe fn rest_locked(ped: usize) {
    if let Ok(mut slot) = PARTNER.lock()
        && let Some(p) = slot.as_mut().filter(|p| is_ped_live(ped) && entity_handle(ped) == Some(p.handle))
    {
        unsafe { stand_down_locked(p, ped, true) };
    }
}

/// The companion is an ordinary person again: weaker, unarmed and free to run.
pub unsafe fn release_locked(ped: usize) {
    let Ok(mut slot) = PARTNER.lock() else { return };
    let Some(mut p) = slot.take() else { return };
    if entity_handle(ped) == Some(p.handle) {
        set_standing(0, 0);
    }
    if !is_ped_live(ped) || entity_handle(ped) != Some(p.handle) || local_player_ped() == Some(ped) {
        if is_ped_live(ped) {
            *slot = Some(p);
        }
        return;
    }
    unsafe {
        stand_down_locked(&mut p, ped, true);
        hide_game_prompts_locked(ped, false);
        for &(id, on) in COMBAT_ATTRIBUTES {
            // Cover, cars and leaving them are what everybody may do.
            let _ = call(&SET_COMBAT_ATTRIBUTE, &[Arg::Ped(ped), Arg::Int(id), Arg::Flag(matches!(id, 0 | 1 | 3) || (on && id == 21))]);
        }
        let _ = call(&SET_HEAD_DAMAGE, &[Arg::Ped(ped), Arg::Float(1.0)]);
        if let Some(group) = p.player_group {
            let _ = call(&SET_DAMAGED_BY_GROUP, &[Arg::Ped(ped), Arg::Flag(true), Arg::Hash(group)]);
        }
        for (flag, had) in TOUGH_FLAGS.into_iter().zip(p.had_flags) {
            let _ = set_ped_config_flag_locked(ped, flag, had);
        }
        let health = call_i32(&GET_HEALTH, &[Arg::Ped(ped)]);
        let _ = call(&SET_MAX_HEALTH, &[Arg::Ped(ped), Arg::Int(p.base_health)]);
        if health > p.base_health {
            set_health_locked(ped, p.base_health);
        }
    }
    tracing::info!("intimacy/guard: partner {ped:#x} released, last health {}", p.last_health);
}

/// Whether the partner has something of their own to do right now: in cover or aiming, they stand still.
pub fn is_on_duty(ped: usize) -> bool {
    PARTNER.lock().is_ok_and(|p| p.as_ref().is_some_and(|p| p.job != Job::Follow && entity_handle(ped) == Some(p.handle)))
}

/// Forgets the partner without touching them (the world is being torn down).
pub fn forget() {
    set_standing(0, 0);
    if let Ok(mut slot) = PARTNER.lock() {
        *slot = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn functions_are_recognised_by_their_own_hash() {
        let h = 0xF845_3B7B_0E99_1B7Bu64;
        let mut code = vec![0x90u8; 64];
        assert!(!holds_hash(&code, h));
        code[40..48].copy_from_slice(&h.to_le_bytes());
        assert!(holds_hash(&code, h));
        assert!(!holds_hash(&code, 0));
        let mut seen = std::collections::HashSet::new();
        for n in NATIVES {
            assert!(n.hash != 0, "{} has no hash", n.name);
            assert!(seen.insert(n.rva), "{} listed twice", n.name);
        }
    }

    #[test]
    #[ignore = "needs INTIMACY_TEST_IMAGE"]
    fn every_function_is_in_the_image() {
        let img = std::fs::read(std::env::var("INTIMACY_TEST_IMAGE").expect("INTIMACY_TEST_IMAGE")).unwrap();
        let u32_at = |o: usize| u32::from_le_bytes(img[o..o + 4].try_into().unwrap()) as usize;
        let pe = u32_at(0x3C);
        let sections = u32_at(pe + 4) >> 16;
        let first = pe + 24 + (u32_at(pe + 20) & 0xFFFF);
        let file = |rva: usize| {
            (0..sections).map(|i| first + 40 * i).find_map(|s| {
                let (va, size, raw) = (u32_at(s + 12), u32_at(s + 16), u32_at(s + 20));
                (va..va + size).contains(&rva).then(|| rva - va + raw)
            })
        };
        for n in NATIVES {
            let at = file(n.rva).unwrap_or_else(|| panic!("{} is outside the image", n.name));
            assert!(holds_hash(&img[at..at + WRAPPER_LEN], n.hash), "{}", n.name);
        }
    }

    #[test]
    fn shops_and_the_police_stop_the_keys_too() {
        let t = |wanted, armed, shop| Trouble { wanted, armed, shop };
        assert!(is_no_place_for(t(false, false, true)) && is_no_place_for(t(true, false, false)));
        assert!(!is_no_place_for(t(false, false, false)));
        assert!(!is_no_place_for(t(false, true, false)), "a gun in the hand at home is no reason");
    }

    #[test]
    fn robberies_keep_the_prompts_away() {
        let t = |wanted, armed, shop| Trouble { wanted, armed, shop };
        assert!(!t(false, false, false).blocks_prompts());
        for x in [t(true, false, false), t(false, true, false), t(false, false, true)] {
            assert!(x.blocks_prompts(), "{x:?}");
        }
        assert!(t(false, true, true).is_robbery());
        assert!(t(true, false, true).is_robbery());
        assert!(!t(false, false, true).is_robbery(), "just shopping");
        assert!(!t(true, true, false).is_robbery(), "a chase in the street");
    }

    /// Bullets a partner takes until the end, one after the other: `true` is one to the head.
    fn alive_after(shots: impl IntoIterator<Item = bool>) -> bool {
        let (mut left, mut last) = (PARTNER_HEALTH as f32, None);
        for (i, head) in shots.into_iter().enumerate() {
            left -= shot_cost(&mut last, 1, 2, if head { PART_HEAD } else { 0x15 }, i as u64 * 60);
        }
        left > 0.0
    }

    #[test]
    fn five_to_the_head_or_thirty_to_the_body() {
        assert!(alive_after([true; 5]) && !alive_after([true; 6]));
        assert!(alive_after([false; 30]) && !alive_after([false; 31]));
        // Mixed: a bullet to the head counts for a little more than five to the body.
        assert!(alive_after([true, true, true, true].into_iter().chain([false; 9])));
        assert!(!alive_after([true, true, true, true].into_iter().chain([false; 10])));
    }

    #[test]
    fn a_shell_is_one_shot() {
        let mut last = None;
        assert_eq!(shot_cost(&mut last, 7, 9, 0x15, 1_000), BODY_SHOT);
        assert_eq!(shot_cost(&mut last, 7, 9, 0x0B, 1_000), 0.0, "the next pellet");
        assert_eq!(shot_cost(&mut last, 7, 9, PART_HEAD, 1_001), HEAD_SHOT - BODY_SHOT, "one of them hits the head");
        assert_eq!(shot_cost(&mut last, 7, 9, PART_HEAD, 1_001), 0.0);
        assert_eq!(shot_cost(&mut last, 8, 9, 0x15, 1_001), BODY_SHOT, "somebody else");
        assert_eq!(shot_cost(&mut last, 8, 9, 0x15, 1_017), BODY_SHOT, "the next frame");
    }

    #[test]
    fn only_bullets_have_a_fixed_price() {
        assert!(is_bullet(0xE266_1557, 0x00A2_0002_4400_0201, 74.6) && is_bullet(0x9686_6E15, 0x0080_0002_4400_0201, 42.3));
        assert!(!is_bullet(0, 0, 11.2), "a fall");
        assert!(!is_bullet(0, 0x102, 30.0) && !is_bullet(1, 0x203, 30.0), "a blow, also with the gun");
        assert!(!is_bullet(1, 1, 200.0), "a grenade");
        assert!(!is_bullet(1, 0x201, 0.0), "a stun gun");
    }

    #[test]
    fn health_comes_back_and_bleeding_does_not_count() {
        assert_eq!(healed(PARTNER_HEALTH, PARTNER_HEALTH), PARTNER_HEALTH);
        let (mut h, mut steps) = (1, 0);
        while h < PARTNER_HEALTH {
            h = healed(h, PARTNER_HEALTH);
            steps += 1;
        }
        assert!((15..=25).contains(&steps), "{steps}");
        // Both as the game sends them.
        assert!(is_bleeding(0xA7C6_FE59, 0x8000_0000_0000));
        assert!(!is_bleeding(0xE685_E32F, 0x00A2_0002_4400_0201) && !is_bleeding(0x4C9E_F866, 0) && !is_bleeding(0x9686_6E15, 0x000A_0002_4400_0201));
    }
    #[test]
    fn panic_is_told_from_fighting_back() {
        assert!(is_panicking(true, &[0x192, 0xCF], &[]));
        assert!(is_panicking(true, &[], &[]), "a reaction with nothing running yet");
        assert!(!is_panicking(true, &[0x192, 0x18E, 0x157], &[]));
        assert!(!is_panicking(true, &[0x12], &[]), "pointing the gun at somebody");
        assert!(!is_panicking(false, &[], &[]));
        assert!(is_panicking(false, &[], &[0x155, 0x192, 0xCF]), "an ordered fight that turned into running");
        assert!(!is_panicking(false, &[], &[0x192, 0x18E]));
    }

    #[test]
    fn covering_is_a_walk_beside_the_player() {
        let (me, target) = (Vec3::new(10.0, 10.0, 4.0), Vec3::new(20.0, 10.0, 4.5));
        for y in [11.0f32, 9.0] {
            let at = Vec3::new(10.0, y, 4.0);
            let (a, b) = (cover_goal(me, at, target, true), cover_goal(me, at, target, false));
            assert!((a.dist(b) - 2.0 * COVER_PACE_M).abs() < 1e-3);
            for g in [a, b] {
                assert!((g.y - 10.0) * (y - 10.0) > 0.0, "stays on the side they are on");
                assert!((1.2..2.2).contains(&g.dist(me)) && g.z == me.z);
            }
            assert!(a.x > b.x, "ahead is towards the target");
        }
        assert!(cover_goal(me, me, me, true).dist(me) < 2.2, "somebody right in front");
        assert!(cover_is_due(false, 0.0, 0) && cover_is_due(true, 2.0, 0) && cover_is_due(true, 0.0, COVER_TURN_MS));
        assert!(!cover_is_due(true, 0.5, 1_000));
    }

    #[test]
    fn blows_are_watched_only_within_reach() {
        assert!(is_within_reach(1.0, true));
        assert!(!is_within_reach(PUNCH_REACH_M + 0.1, true));
        assert!(!is_within_reach(1.0, false), "in a car");
    }

    #[test]
    fn guns_come_first() {
        assert_eq!(worst_enemy(&[]), None);
        assert_eq!(worst_enemy(&[(1, 4.0, false), (2, 20.0, true), (3, 12.0, true)]), Some((3, true)));
        assert_eq!(worst_enemy(&[(1, 9.0, false), (2, 4.0, false)]), Some((2, false)));
    }
}
