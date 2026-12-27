// Minimal dlltool stand-in: turns the .def rustc writes for raw-dylib into a GNU-style import
// library. Each library gets its own descriptor, terminator and symbol names, as GNU dlltool does,
// so several crates may import from the same DLL.
use ar_archive_writer::{write_archive_to_stream, ArchiveKind, NewArchiveMember, DEFAULT_OBJECT_READER};

struct Sec { name: &'static str, flags: u32, data: Vec<u8>, rel: Vec<(u32, usize, u16)> }
/// name, section (1-based, 0 = undefined), external
struct Sym(String, i16, bool);

const NB: u16 = 3; // IMAGE_REL_AMD64_ADDR32NB
const REL32: u16 = 4;
const D4: u32 = 0xC030_0040;
const D8: u32 = 0xC040_0040;
const D2: u32 = 0xC020_0040;
const TEXT: u32 = 0x6030_0020;

fn coff(secs: &[Sec], syms: &[Sym]) -> Vec<u8> {
    let mut at = 20 + 40 * secs.len();
    let (mut heads, mut body) = (Vec::new(), Vec::new());
    for s in secs {
        let raw = if s.data.is_empty() { 0 } else { at };
        at += s.data.len();
        body.extend_from_slice(&s.data);
        let relp = if s.rel.is_empty() { 0 } else { at };
        for &(o, y, t) in &s.rel {
            body.extend_from_slice(&o.to_le_bytes());
            body.extend_from_slice(&(y as u32).to_le_bytes());
            body.extend_from_slice(&t.to_le_bytes());
        }
        at += 10 * s.rel.len();
        let mut n = [0u8; 8];
        n[..s.name.len()].copy_from_slice(s.name.as_bytes());
        heads.extend_from_slice(&n);
        for v in [0, 0, s.data.len() as u32, raw as u32, relp as u32, 0] { heads.extend_from_slice(&v.to_le_bytes()); }
        heads.extend_from_slice(&(s.rel.len() as u16).to_le_bytes());
        heads.extend_from_slice(&0u16.to_le_bytes());
        heads.extend_from_slice(&s.flags.to_le_bytes());
    }
    let mut o = Vec::new();
    o.extend_from_slice(&0x8664u16.to_le_bytes());
    o.extend_from_slice(&(secs.len() as u16).to_le_bytes());
    for v in [0u32, at as u32, syms.len() as u32] { o.extend_from_slice(&v.to_le_bytes()); }
    o.extend_from_slice(&[0; 4]);
    o.extend(heads);
    o.extend(body);
    let mut strs = Vec::new();
    for Sym(n, sec, ext) in syms {
        if n.len() <= 8 {
            let mut b = [0u8; 8];
            b[..n.len()].copy_from_slice(n.as_bytes());
            o.extend_from_slice(&b);
        } else {
            o.extend_from_slice(&[0; 4]);
            o.extend_from_slice(&(4 + strs.len() as u32).to_le_bytes());
            strs.extend_from_slice(n.as_bytes());
            strs.push(0);
        }
        o.extend_from_slice(&0u32.to_le_bytes());
        o.extend_from_slice(&sec.to_le_bytes());
        o.extend_from_slice(&0u16.to_le_bytes());
        o.push(if *ext { 2 } else { 3 });
        o.push(0);
    }
    o.extend_from_slice(&(4 + strs.len() as u32).to_le_bytes());
    o.extend(strs);
    o
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let get = |f: &str| a.iter().position(|x| x == f).and_then(|i| a.get(i + 1)).cloned().unwrap_or_else(|| panic!("missing {f}"));
    let def = std::fs::read_to_string(get("-d")).expect("read def");
    let (dll, out) = (get("-D"), get("-l"));
    let mut h: u64 = 0xcbf29ce484222325;
    for b in out.bytes() { h = (h ^ b as u64).wrapping_mul(0x100000001b3); }
    let id = format!("{}_{h:016x}", dll.replace(|c: char| !c.is_ascii_alphanumeric(), "_"));
    let (head, iname) = (format!("__head_{id}"), format!("__iname_{id}"));

    let mut m: Vec<(String, Vec<u8>)> = Vec::new();
    m.push(("a".into(), coff(
        &[
            Sec { name: ".idata$2", flags: D4, data: vec![0; 20], rel: vec![(0, 1, NB), (12, 3, NB), (16, 2, NB)] },
            Sec { name: ".idata$4", flags: D8, data: vec![], rel: vec![] },
            Sec { name: ".idata$5", flags: D8, data: vec![], rel: vec![] },
        ],
        &[Sym(head.clone(), 1, true), Sym(".idata$4".into(), 2, false), Sym(".idata$5".into(), 3, false), Sym(iname.clone(), 0, true)],
    )));
    let mut seen = false;
    let mut count = 0;
    for line in def.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with(';') { continue; }
        if t == "EXPORTS" { seen = true; continue; }
        if !seen { continue; }
        let mut w = t.split_whitespace();
        let name = w.next().unwrap().trim_matches('"').to_string();
        assert!(!name.contains('='), "renamed export not supported: {t}");
        let (mut ord, mut noname, mut data) = (0u16, false, false);
        for x in w {
            if let Some(o) = x.strip_prefix('@') { ord = o.parse().unwrap(); }
            else if x == "NONAME" { noname = true; }
            else if x == "DATA" { data = true; }
            else { panic!("unsupported: {t}"); }
        }
        let mut hint = ord.to_le_bytes().to_vec();
        hint.extend_from_slice(name.as_bytes());
        hint.push(0);
        if hint.len() % 2 == 1 { hint.push(0); }
        let (thunk, rel) = if noname { ((1u64 << 63 | ord as u64).to_le_bytes().to_vec(), vec![]) } else { (vec![0; 8], vec![(0, 1, NB)]) };
        let mut secs = vec![
            Sec { name: ".idata$7", flags: D4, data: vec![0; 4], rel: vec![(0, 0, NB)] },
            Sec { name: ".idata$5", flags: D8, data: thunk.clone(), rel: rel.clone() },
            Sec { name: ".idata$4", flags: D8, data: thunk, rel },
            Sec { name: ".idata$6", flags: D2, data: hint, rel: vec![] },
        ];
        let mut syms = vec![Sym(head.clone(), 0, true), Sym(".idata$6".into(), 4, false), Sym(format!("__imp_{name}"), 2, true)];
        if !data {
            secs.push(Sec { name: ".text", flags: TEXT, data: vec![0xFF, 0x25, 0, 0, 0, 0, 0x90, 0x90], rel: vec![(2, 2, REL32)] });
            syms.push(Sym(name, 5, true));
        }
        m.push((format!("m{count:06}"), coff(&secs, &syms)));
        count += 1;
    }
    assert!(count > 0, "no exports parsed");
    let mut nm = dll.as_bytes().to_vec();
    nm.push(0);
    m.push(("z".into(), coff(
        &[
            Sec { name: ".idata$4", flags: D8, data: vec![0; 8], rel: vec![] },
            Sec { name: ".idata$5", flags: D8, data: vec![0; 8], rel: vec![] },
            Sec { name: ".idata$7", flags: D4, data: nm, rel: vec![] },
        ],
        &[Sym(iname, 3, true)],
    )));
    let members: Vec<NewArchiveMember> = m.into_iter().map(|(rank, buf)| NewArchiveMember {
        buf: Box::new(buf), object_reader: &DEFAULT_OBJECT_READER, member_name: format!("{id}_{rank}.o"), mtime: 0, uid: 0, gid: 0, perms: 0o644,
    }).collect();
    let mut f = std::fs::File::create(out).expect("create lib");
    write_archive_to_stream(&mut f, &members, ArchiveKind::Gnu, false, false).expect("write archive");
}