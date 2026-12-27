//! Temporary prop on an existing female rig. Only the ViceHook script fiber owns objects.
//! The game, not Intimacy, streams and animates the models. No body component is replaced.
use crate::{math::Vec3, rva};
use std::sync::{Mutex, OnceLock};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};

const PELVIS: u32 = 0x8133_de19;
// Stock props cvar_am_toy_adult_04a (short) and cvar_am_toy_adult_01a (long).
const MODELS: [u64; 2] = [0x970b63649f837845, 0xc5f5fde5fca5ceac];
const CHOICES: [Option<usize>; 3] = [Some(0), Some(1), None];
const NAMES: [&str; 3] = ["Strap-on (short)", "Strap-on (long)", "Off"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Request {
    generation: u64,
    player: usize,
    handle: u32,
    choice: usize,
    angle: i16,
}
impl Request {
    fn same_session(self, other: Self) -> bool {
        self.player != 0 && self.handle != 0 && self.player == other.player
            && self.generation == other.generation && self.handle == other.handle
    }
    fn same_mount(self, other: Self) -> bool {
        self.same_session(other) && self.choice == other.choice
    }
    fn current(self) -> bool {
        // An in-flight angle change is safe: keep this object and pick up the
        // new angle on the next script tick. Replacing the owner or model is not.
        self.same_mount(snapshot()) && self.valid()
    }
    fn valid(self) -> bool {
        self.player != 0 && self.handle != 0 && crate::is_scene_active()
            && rva::local_player_ped() == Some(self.player)
            && rva::is_ped_live(self.player)
            && rva::entity_handle(self.player) == Some(self.handle)
            && rva::is_lucia_ped(self.player)
    }
    fn step(&mut self, forward: bool) {
        let n = CHOICES.len();
        self.choice = (self.choice + if forward { 1 } else { n - 1 }) % n;
    }
    fn turn(&mut self, delta: i16) {
        self.angle = self.angle.saturating_add(delta).clamp(-40, 40);
    }
}
static TARGET: Mutex<Request> = Mutex::new(Request {
    generation: 0, player: 0, handle: 0, choice: 0, angle: 0,
});
static API: OnceLock<Option<Api>> = OnceLock::new();
fn snapshot() -> Request { TARGET.lock().map(|v| *v).unwrap_or_default() }

pub fn begin(player: usize) {
    let Some(handle) = rva::entity_handle(player) else {return};
    if let Ok(mut req) = TARGET.lock() {
        req.generation = req.generation.wrapping_add(1);
        req.player = player;
        req.handle = handle;
    }
    let mut register = None;
    let api = API.get_or_init(|| Api::load().map(|(v, reg, module)| {
        register = Some((reg, module));
        v
    }));
    if let Some((reg, module)) = register {
        unsafe {reg(module, script)};
        tracing::info!("accessory: registered with ViceHook");
    }
    if api.is_none() {
        tracing::warn!("accessory: ViceHook missing, leaving the scene without an accessory");
        crate::undress::request_toast("ACCESSORY", "ViceHook is unavailable.", 2.0);
    }
}
pub fn end() {
    if let Ok(mut req) = TARGET.lock() {
        req.player = 0;
        req.handle = 0;
    }
}
pub fn cycle(forward: bool) {
    let label = {
        let Ok(mut req) = TARGET.lock() else {return};
        if req.player == 0 {return}
        req.step(forward);
        NAMES[req.choice]
    };
    crate::scene_toast("ACCESSORY", label, 1.8);
}
pub fn tilt(delta: i16) {
    let degrees = {
        let Ok(mut req) = TARGET.lock() else {return};
        if req.player == 0 || CHOICES[req.choice].is_none() {return}
        req.turn(delta);
        req.angle
    };
    crate::scene_toast("ACCESSORY", &format!("Angle {degrees:+} deg"), 1.6);
}

#[repr(C,align(16))]
#[derive(Default, Copy, Clone, PartialEq, Eq, Debug)]
struct Entity(u64,u64);
#[repr(C)]
#[derive(Clone, Copy)]
struct Point(f32,f32,f32,f32);
type Register = unsafe extern "C" fn(usize, extern "C" fn());
struct Api {
    wait: unsafe extern "C" fn(u32),
    init: unsafe extern "C" fn(u64),
    push: unsafe extern "C" fn(u64),
    call: unsafe extern "C" fn() -> *const u64,
    exists: unsafe extern "C" fn(u64) -> i32,
    spawn: unsafe extern "C" fn(u64, Point, *mut Entity) -> i32,
}
const PLAYER: u64 = 0x6471F11FF69D8A77;
const LIVE: u64 = 0xD1F0E9882BD42914;
const BONE: u64 = 0x41A551CEC0BD72F7;
const ATTACH: u64 = 0x54F86920946442C7;
const ATTACHED: u64 = 0x6B68FAC1EAB5C3AD;
const COLLISION: u64 = 0xF6BAC47309907DF6;
const VISIBLE: u64 = 0x37B27ED0E86B4B03;
const DELETE: u64 = 0x78DD3D9C6CE6EBD9;
const DETACH: u64 = 0x4071352C9B321629;
const COORDS: u64 = 0x6C660BB25792A0F9;
const MODEL: u64 = 0x6DEF2C9A2589560C;
fn packed(v: Vec3) -> [u64; 2] {
    [v.x.to_bits() as u64 | ((v.y.to_bits() as u64) << 32), v.z.to_bits() as u64]
}
fn unpacked(v: Entity) -> Vec3 {
    Vec3::new(f32::from_bits(v.0 as u32), f32::from_bits((v.0 >> 32) as u32), f32::from_bits(v.1 as u32))
}
impl Api {
    fn load() -> Option<(Self, Register, usize)> {
        // Only bind the already loaded, optional host. Never load from a search path.
        unsafe {
            let host = GetModuleHandleW(windows_sys::w!("ViceHook.dll"));
            let owner = GetModuleHandleW(windows_sys::w!("bbc_mods.dll"));
            if host.is_null() || owner.is_null() {return None}
            macro_rules! sym {
                ($name:literal) => {
                    std::mem::transmute(GetProcAddress(host, concat!($name, "\0").as_ptr())?)
                };
            }
            Some((Self {
                wait: sym!("scriptWait"), init: sym!("nativeInit"), push: sym!("nativePush64"),
                call: sym!("nativeCall"), exists: sym!("nativeExists"), spawn: sym!("spawnObject"),
            },sym!("scriptRegister"),owner as usize))
        }
    }
    // Per ViceHook SDK, an entity or vector occupies two consecutive 64-bit cells.
    fn invoke(&self, id: u64, args: &[u64]) -> Entity {
        unsafe {
            (self.init)(id);
            for &x in args {(self.push)(x)}
            let p = (self.call)();
            if p.is_null() {return Entity::default()}
            match id {
                VISIBLE | DETACH | DELETE | COLLISION | ATTACH => Entity::default(),
                LIVE | ATTACHED | BONE => Entity(p.cast::<u32>().read_unaligned() as u64,0),
                MODEL => Entity(p.read_unaligned(),0),
                _ => p.cast::<Entity>().read_unaligned(),
            }
        }
    }
    fn tick(&self) {unsafe {(self.wait)(0)}}
    fn live(&self, e: Entity) -> bool {
        e != Entity::default() && self.invoke(LIVE, &[e.0,e.1]).0 & 0xff != 0
    }
    fn owned(&self, e: Entity, key: u64) -> bool {
        self.live(e) && self.invoke(MODEL, &[e.0,e.1]).0 == key
    }
    fn remove(&self, object: Entity, key: u64) {
        if !self.owned(object,key) {return}
        self.invoke(VISIBLE, &[object.0,object.1,0]);
        self.invoke(DETACH, &[object.0,object.1,0,0]);
        let mut copy = object;
        self.invoke(DELETE, &[(&mut copy as *mut Entity) as u64]);
        // DELETE_OBJECT is queued by this game. Wait only on our own fiber.
        for frames in 1..=15 {
            self.tick();
            if !self.live(object) {
                tracing::info!("accessory: removed after {frames} frames");
                return
            }
        }
        tracing::warn!("accessory: object hidden and detached, deletion not yet confirmed");
    }
}
// Local model bounds sampled at world load. Runtime bounding boxes can change
// during streaming. Use only the two known keys and validate the spawned model.
fn bounds(key: u64) -> Option<([f32;3], [f32;3])> {
    if key == MODELS[0] {
        Some(([-0.017578,-0.016602,-0.000977],[0.016113,0.017578,0.164551]))
    } else if key == MODELS[1] {
        Some(([-0.024902,-0.023926,-0.001953],[0.024902,0.038574,0.241211]))
    } else {
        None
    }
}
fn fit(lo: [f32;3], hi: [f32;3], degrees: i16) -> Option<(Vec3,Vec3)> {
    let d = [hi[0]-lo[0],hi[1]-lo[1],hi[2]-lo[2]];
    if d.iter().any(|s| !(0.002..=0.39).contains(s))
        || lo.iter().chain(&hi).any(|x| !(-0.45..=0.45).contains(x)) {return None}
    // These two models stand on their local Z base. Reject a changed asset instead
    // of placing a prop of the wrong type, size or axis against the character.
    if !(0.12..=0.28).contains(&d[2]) || d[0].max(d[1]) > 0.085
        || lo[2].abs()>0.025 || (lo[0]+hi[0]).abs()>0.03 || (lo[1]+hi[1]).abs()>0.03 {return None}
    let tilt = (degrees as f32).to_radians();
    let rotation = Vec3::new(-std::f32::consts::FRAC_PI_2,0.0,tilt);
    let lift = -lo[2] - 0.012;
    let pos = Vec3::new(0.074 - lift*tilt.sin(),0.094 + lift*tilt.cos(),0.0);
    Some((pos,rotation))
}
fn mount(api: &Api, req: Request) -> Option<(Entity, i32, Vec3)> {
    // Skeleton and native references may briefly be unavailable during a stage
    // change. Retry preparation only. Never issue duplicate spawn requests.
    for attempt in 0..12 {
        if attempt != 0 {api.tick()}
        if !req.current() {return None}
        let p = api.invoke(PLAYER,&[]);
        if !api.live(p) {continue}
        let bone = api.invoke(BONE,&[p.0,p.1,PELVIS as u64]).0 as i32;
        if !(1..=2048).contains(&bone) {continue}
        let Some(pos) = rva::entity_bone_world_pos(req.player,PELVIS)
            .or_else(|| crate::skeleton::actor_pelvis_world(0)) else {continue};
        if !pos.len_sq().is_finite() {continue}
        if attempt > 0 {tracing::info!("accessory: mount ready after {attempt} frames")}
        return Some((p,bone,pos))
    }
    tracing::warn!("accessory: no stable mount");
    None
}
fn place(api: &Api, req: Request, key: u64, existing: Option<Entity>) -> Option<Entity> {
    let (lo,hi) = bounds(key)?;
    let (off,rot) = fit(lo,hi,req.angle)?;
    let (player,bone,pos) = mount(api,req)?;
    tracing::info!("accessory: fitting {key:#x}, bone={bone} angle={} reused={}",req.angle,existing.is_some());
    let obj = if let Some(e) = existing {
        if !api.owned(e,key) {return None}
        api.invoke(DETACH,&[e.0,e.1,0,0]);
        e
    } else {
        // spawnObject yields to the game. Hold no game references or mutexes across it.
        let mut e = Entity::default();
        if unsafe {(api.spawn)(key,Point(pos.x,pos.y,pos.z-1.0,0.0),&mut e)} == 0 || !api.live(e) {
            return None
        }
        e
    };
    if !req.current() || player != api.invoke(PLAYER,&[]) || !api.owned(obj,key) {
        if existing.is_none() {api.remove(obj,key)}
        return None
    }
    // A wardrobe refresh can replace the skeleton while spawnObject is waiting.
    if api.invoke(BONE,&[player.0,player.1,PELVIS as u64]).0 as i32 != bone {
        if existing.is_none() {api.remove(obj,key)}
        return None
    }
    api.invoke(COLLISION,&[obj.0,obj.1,0,0,0]);
    let [x,y] = packed(off);
    let [u,v] = packed(rot);
    api.invoke(ATTACH,&[obj.0,obj.1,player.0,player.1,bone as u64,x,y,u,v,0,0,0,1,2]);
    api.invoke(VISIBLE,&[obj.0,obj.1,1]);
    for _ in 0..3 {
        api.tick();
        if !req.same_mount(snapshot()) {break}
    }
    if !req.current() || !api.owned(obj,key) || player != api.invoke(PLAYER,&[]) {
        if existing.is_none() {api.remove(obj,key)}
        return None
    }
    let attached = api.invoke(ATTACHED,&[obj.0,obj.1,player.0,player.1]).0 & 0xff != 0;
    let at = unpacked(api.invoke(COORDS,&[obj.0,obj.1,1]));
    let dist = rva::entity_bone_world_pos(req.player,PELVIS).map_or(f32::INFINITY, |p|p.dist(at));
    tracing::info!("accessory: attached={attached} distance={dist:.3}m key={key:#x}");
    if !attached || !(0.0..=0.46).contains(&dist) {
        if existing.is_none() {api.remove(obj,key)}
        return None
    }
    Some(obj)
}
extern "C" fn script() {
    let Some(Some(api)) = API.get() else {return};
    if ![PLAYER,LIVE,BONE,ATTACH,ATTACHED,COLLISION,VISIBLE,DELETE,DETACH,COORDS,MODEL]
        .iter().all(|&id| unsafe {(api.exists)(id) != 0}) {
        tracing::warn!("accessory: missing native");
        return
    }
    let mut prior = Request::default();
    let mut object: Option<(Entity,u64)> = None;
    let mut check = 0u32;
    let mut repaired = false;
    let mut pending = Pending::default();
    let mut retry = None;
    loop {
        api.tick();
        let req = snapshot();
        if !pending.ready(prior,req,crate::now_ms()) {continue}
        let is_retry = req == prior && retry.is_some();
        if is_retry {
            if crate::now_ms() < retry.unwrap_or(0) {continue}
            retry = None;
        } else if req == prior {
            let Some((e,key)) = object else {continue};
            check = check.wrapping_add(1);
            if check % 30 != 0 {continue}
            if !api.owned(e,key) {
                object = None;
            } else if !req.valid() {
                object = None;
                api.remove(e,key);
                continue
            } else {
                let p = api.invoke(PLAYER,&[]);
                if api.live(p) && api.invoke(ATTACHED,&[e.0,e.1,p.0,p.1]).0 & 0xff != 0 {
                    repaired = false;
                    continue
                }
            }
            if repaired {
                if let Some((e,k)) = object.take() {api.remove(e,k)}
                continue
            }
            repaired = true;
        } else {
            repaired = false;
            retry = None;
        }
        let mut reuse = None;
        if let Some((e,key)) = object.take() {
            if api.owned(e,key) {
                if req.same_mount(prior) {reuse = Some(e)} else {api.remove(e,key)}
            }
        }
        prior = req;
        let Some(i) = CHOICES[req.choice] else {continue};
        let key = MODELS[i];
        if !req.current() {
            if let Some(e) = reuse {api.remove(e,key)}
            if req.player != 0 && !is_retry {retry = Some(crate::now_ms()+180)}
            continue
        }
        match place(api,req,key,reuse) {
            Some(e) => object=Some((e,key)),
            None => {
                if let Some(e) = reuse {api.remove(e,key)}
                if !is_retry {
                    retry = Some(crate::now_ms()+180);
                } else if req == snapshot() {
                    tracing::warn!("accessory: model {key:#x} unavailable");
                    crate::undress::request_toast("ACCESSORY","Model unavailable. Try Num 1 or Num 3.",2.5);
                }
            }
        }
    }
}

// Ignore transient model choices while the user scrolls. Session boundaries,
// removing the accessory and adjusting its angle must never wait for this timer.
#[derive(Default)]
struct Pending(Option<(Request,u64)>);
impl Pending {
    fn ready(&mut self, prior: Request, req: Request, now: u64) -> bool {
        if prior.same_session(req) && prior.choice != req.choice && CHOICES[req.choice].is_some() {
            if let Some((candidate,deadline))=self.0 {
                if candidate.same_mount(req) {return now>=deadline}
            }
            self.0=Some((req,now.saturating_add(100)));
            return false
        }
        self.0=None;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn coalesces_quick_switches_without_delaying_exit() {
        let mut p = Pending::default();
        let a = Request{generation:1,player:4,handle:20,..Default::default()};
        let b = Request{choice:1,..a};
        let off = Request{choice:2,..a};
        assert!(p.ready(Request::default(),a,0));
        assert!(!p.ready(a,b,1));
        assert!(!p.ready(a,Request{angle:20,..b},100));
        assert!(p.ready(a,b,101));
        assert!(p.ready(b,off,102));
        assert!(!p.ready(off,a,103));
        assert!(p.ready(off,Request::default(),104));
        assert!(p.ready(off,Request{generation:2,..a},105));
        assert!(p.ready(a,Request{angle:40,..a},106));
        assert!(!p.ready(a,b,107));
        assert!(p.ready(a,off,108));
        assert!(!p.ready(off,b,109));
    }
    #[test]
    fn selection_wraps_and_can_be_removed() {
        let mut r = Request::default();
        r.step(false);
        assert_eq!(CHOICES[r.choice],None);
        for _ in 0..3 {r.step(true)}
        assert_eq!(CHOICES[r.choice],None);
        r.step(true);
        assert_eq!(r.choice,0);
        r.turn(100);
        assert_eq!(r.angle,40);
        r.turn(-100);
        assert_eq!(r.angle,-40);
    }
    #[test]
    fn bad_prop_data_is_rejected() {
        for value in [0.0,-0.01,0.8,f32::INFINITY,f32::NAN] {
            assert!(fit([0.;3],[0.03,0.03,value],0).is_none());
        }
        assert!(fit([-0.03,-0.02,-0.1],[0.03,0.02,0.1],0).is_none());
        assert!(bounds(0).is_none());
        for key in MODELS {
            let (lo,hi) = bounds(key).unwrap();
            for tilt in -40..=40 {
                let (offset,rot)=fit(lo,hi,tilt).unwrap();
                assert!(offset.len_sq() < 0.15*0.15 && rot.len_sq().is_finite());
            }
        }
    }
    #[test]
    fn reuse_only_when_adjusting_the_same_session() {
        let a = Request {player:11,handle:777,generation:4,..Default::default()};
        assert!(a.same_mount(Request{angle:30,..a}));
        assert!(!a.same_mount(Request{choice:1,..a}));
        assert!(!a.same_mount(Request{player:12,..a}));
        assert!(!a.same_mount(Request{handle:778,..a}));
        assert!(!a.same_mount(Request{generation:5,..a}));
    }
    #[test]
    fn sdk_layout_and_vector_roundtrip() {
        assert_eq!(std::mem::size_of::<Entity>(),16);
        assert_eq!(std::mem::size_of::<Point>(),16);
        let p = Vec3::new(-3004.5,4097.0,-2.1);
        let [x,y] = packed(p);
        assert_eq!(p.dist(unpacked(Entity(x,y))),0.);
    }
}
