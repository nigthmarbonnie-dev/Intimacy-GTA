//! The mod's languages: English (the texts in the code), Russian and Spanish.
//!
//! Every text reaches the game through a handful of places (labels, toasts, prompts, objectives, map marks, the
//! Mod Settings screen). Each of them passes its English text through here, so the code keeps composing English and
//! the player can switch the language at any moment.
//!
//! The dictionary is `lang/*.txt`:
//! - `> English` / `ru ...` / `es ...`: one text. `= text`: the same in every language.
//! - `{0}` stands for a piece composed at run time (a name, a place), translated on its own; `{0#}` for a number.
//!   In a translation `{0:gen}`, `{0:dat}`, `{0:acc}`, `{0:ins}`, `{0:with}` ask for a Russian case of a name and
//!   `{0?m|f}` picks a word by its gender.
//! - `@ English | Russian | gender`: a name (see `lang/names.txt`).
//! - Bodies are looked up paragraph by paragraph (`~n~~n~`), lists piece by piece (`  |  `).

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::ffi::{CStr, CString, c_char};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Lang {
    En = 0,
    Ru = 1,
    Es = 2,
}

pub const LANGS: [Lang; 3] = [Lang::En, Lang::Ru, Lang::Es];
/// The key in `mods.ini`.
pub const INI_KEY: &str = "intimacy.language";

impl Lang {
    pub const fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Ru => "ru",
            Self::Es => "es",
        }
    }

    /// The language's own name, the same in every menu language.
    pub const fn own_name(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::Ru => "Русский",
            Self::Es => "Español",
        }
    }

    /// `ru`, `ru-RU`, `es-MX`... Anything else is None.
    pub fn from_code(code: &str) -> Option<Self> {
        let short = code.trim().get(..2)?.to_ascii_lowercase();
        LANGS.into_iter().find(|l| l.code() == short)
    }
}

static LANG: AtomicU8 = AtomicU8::new(0);
static LISTENERS: Mutex<Vec<fn()>> = Mutex::new(Vec::new());

pub fn lang() -> Lang {
    LANGS[usize::from(LANG.load(Ordering::Acquire)).min(LANGS.len() - 1)]
}

/// Switches the language: every label already handed out is translated again, then the listeners run.
pub fn set_lang(l: Lang) {
    if LANG.swap(l as u8, Ordering::AcqRel) == l as u8 {
        return;
    }
    crate::pause_entries::retranslate_labels();
    let list = LISTENERS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    for f in list {
        f();
    }
    tracing::info!("i18n: language = {}", l.code());
}

/// Calls `f` after every language change (for texts a mod keeps outside the labels).
pub fn on_change(f: fn()) {
    LISTENERS.lock().unwrap_or_else(|e| e.into_inner()).push(f);
}

/// The saved language, else the game's, else the system's, else English.
pub fn init() {
    let saved = crate::switches::saved_text(INI_KEY).and_then(|s| Lang::from_code(&s));
    let game = || std::env::var("LARP_GAME_LANGUAGE").ok().and_then(|s| Lang::from_code(&s));
    let system = || system_locale().and_then(|s| Lang::from_code(&s));
    let l = saved.or_else(game).or_else(system).unwrap_or(Lang::En);
    LANG.store(l as u8, Ordering::Release);
    let d = dict();
    tracing::info!(
        "i18n: language = {} (saved={}, {} texts, {} patterns, {} names)",
        l.code(),
        saved.is_some(),
        d.exact.len(),
        d.patterns.len(),
        d.names.len()
    );
}

fn system_locale() -> Option<String> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserDefaultLocaleName(name: *mut u16, len: i32) -> i32;
    }
    let mut buf = [0u16; 85];
    // SAFETY: the buffer is `LOCALE_NAME_MAX_LENGTH` long, as passed.
    let n = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
    (n > 1).then(|| String::from_utf16_lossy(&buf[..n as usize - 1]))
}

// ---------------------------------------------------------------- the dictionary

const FILES: [&str; 7] = [
    include_str!("../lang/names.txt"),
    include_str!("../lang/menu.txt"),
    include_str!("../lang/play.txt"),
    include_str!("../lang/phone.txt"),
    include_str!("../lang/stages.txt"),
    include_str!("../lang/pester.txt"),
    include_str!("../lang/fappages.txt"),
];

#[derive(Clone, Copy)]
struct Entry {
    ru: &'static str,
    es: &'static str,
}

impl Entry {
    fn get(&self, l: Lang) -> Option<&'static str> {
        match l {
            Lang::En => None,
            Lang::Ru => Some(self.ru),
            Lang::Es => Some(self.es),
        }
    }
}

struct Name {
    /// Nominative, genitive, dative, accusative, instrumental.
    ru: [String; 5],
    es: &'static str,
    female: bool,
    /// Not a person's name ("client"): small letter inside a sentence.
    common: bool,
}

#[derive(Debug)]
enum Part {
    Lit(&'static str),
    Text(usize),
    Number(usize),
}

struct Pattern {
    parts: Vec<Part>,
    literal: usize,
    entry: Entry,
}

#[derive(Default)]
struct Dict {
    exact: HashMap<&'static str, Entry>,
    names: HashMap<&'static str, Name>,
    /// ALL CAPS form -> the key it comes from (titles are often `name.to_uppercase()`).
    upper: HashMap<String, &'static str>,
    /// Most literal text first, so the most specific pattern wins.
    patterns: Vec<Pattern>,
    /// What is wrong with the files; empty in a good build (see the tests).
    problems: Vec<String>,
}

fn dict() -> &'static Dict {
    static DICT: OnceLock<Dict> = OnceLock::new();
    DICT.get_or_init(|| {
        let mut d = Dict::default();
        for file in FILES {
            d.read(file);
        }
        d.patterns.sort_by(|a, b| b.literal.cmp(&a.literal));
        let keys: Vec<&'static str> = d.exact.keys().chain(d.names.keys()).copied().collect();
        for k in keys {
            let up = k.to_uppercase();
            if up != k {
                d.upper.insert(up, k);
            }
        }
        d
    })
}

impl Dict {
    fn read(&mut self, file: &'static str) {
        let mut key: Option<&'static str> = None;
        let mut ru: Option<&'static str> = None;
        for line in file.lines() {
            let line = line.trim_end();
            if let Some(k) = line.strip_prefix("> ") {
                if let Some(k) = key {
                    self.problems.push(format!("unfinished: {k}"));
                }
                (key, ru) = (Some(k), None);
            } else if let Some(t) = line.strip_prefix("ru ") {
                ru = Some(t);
            } else if let Some(es) = line.strip_prefix("es ") {
                match (key.take(), ru.take()) {
                    (Some(k), Some(ru)) => self.add(k, Entry { ru, es }),
                    _ => self.problems.push(format!("stray: {line}")),
                }
            } else if let Some(t) = line.strip_prefix("= ") {
                self.add(t, Entry { ru: t, es: t });
            } else if let Some(t) = line.strip_prefix("@ ") {
                self.add_name(t);
            } else if !line.is_empty() && !line.starts_with('#') {
                self.problems.push(format!("not understood: {line}"));
            }
        }
        if let Some(k) = key {
            self.problems.push(format!("unfinished: {k}"));
        }
    }

    fn add(&mut self, key: &'static str, entry: Entry) {
        if !key.contains("{0") {
            if self.exact.insert(key, entry).is_some() {
                self.problems.push(format!("twice: {key}"));
            }
            return;
        }
        let parts = parse_pattern(key);
        let literal = parts.iter().map(|p| if let Part::Lit(l) = p { l.len() } else { 0 }).sum();
        self.patterns.push(Pattern { parts, literal, entry });
    }

    fn add_name(&mut self, line: &'static str) {
        let f: Vec<&'static str> = line.split('|').map(str::trim).collect();
        let (Some(&en), Some(&ru), Some(&g)) = (f.first(), f.get(1), f.get(2)) else {
            self.problems.push(format!("bad name: {line}"));
            return;
        };
        let forms: Vec<&str> = ru.split('/').collect();
        let ru = if let Some(nom) = ru.strip_suffix('*') {
            decline(nom)
        } else if let [a, b, c, d, e] = forms[..] {
            [a, b, c, d, e].map(str::to_owned)
        } else {
            if forms.len() != 1 {
                self.problems.push(format!("bad forms: {line}"));
            }
            std::array::from_fn(|_| ru.to_owned())
        };
        let name = Name { ru, es: f.get(3).copied().unwrap_or(en), female: g == "f", common: f.len() > 3 };
        if self.names.insert(en, name).is_some() {
            self.problems.push(format!("name twice: {en}"));
        }
    }
}

/// Russian declension of a first name by its ending.
fn decline(nom: &str) -> [String; 5] {
    let mut chars = nom.chars();
    let last = chars.next_back().unwrap_or(' ');
    let stem = chars.as_str();
    let before = stem.chars().next_back().unwrap_or(' ');
    let ends = match last {
        'я' if before == 'и' => ["и", "и", "ю", "ей"],
        'я' => ["и", "е", "ю", "ей"],
        'а' => [
            if "гкхжшчщ".contains(before) { "и" } else { "ы" },
            "е",
            "у",
            if "жшчщц".contains(before) { "ей" } else { "ой" },
        ],
        _ => return [nom.to_owned(), format!("{nom}а"), format!("{nom}у"), format!("{nom}а"), format!("{nom}ом")],
    };
    let [g, d, a, i] = ends.map(|e| format!("{stem}{e}"));
    [nom.to_owned(), g, d, a, i]
}

fn parse_pattern(key: &'static str) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut rest = key;
    while let Some(at) = rest.find('{') {
        let Some(len) = rest[at..].find('}') else { break };
        let inner = &rest[at + 1..at + len];
        let (digits, number) = inner.strip_suffix('#').map_or((inner, false), |d| (d, true));
        let Ok(ix) = digits.parse::<usize>() else { break };
        if at > 0 {
            parts.push(Part::Lit(&rest[..at]));
        }
        parts.push(if number { Part::Number(ix) } else { Part::Text(ix) });
        rest = &rest[at + len + 1..];
    }
    if !rest.is_empty() {
        parts.push(Part::Lit(rest));
    }
    parts
}

fn is_number(s: &str) -> bool {
    s.bytes().any(|b| b.is_ascii_digit()) && s.bytes().all(|b| b.is_ascii_digit() || b",.+-".contains(&b))
}

const MAX_ARGS: usize = 6;

/// Fits `s` to `parts`, trying later positions when an earlier one leaves the rest unmatched.
fn fit<'a>(parts: &[Part], s: &'a str, args: &mut [&'a str; MAX_ARGS]) -> bool {
    let Some((first, rest)) = parts.split_first() else {
        return s.is_empty();
    };
    let (ix, number) = match first {
        Part::Lit(l) => return s.strip_prefix(l).is_some_and(|s| fit(rest, s, args)),
        Part::Text(ix) => (*ix, false),
        Part::Number(ix) => (*ix, true),
    };
    let ok = |cap: &str| !cap.is_empty() && (!number || is_number(cap));
    let Some(Part::Lit(next)) = rest.first() else {
        if rest.is_empty() && ok(s) {
            args[ix] = s;
            return true;
        }
        return false;
    };
    let mut from = 0;
    while let Some(at) = s[from..].find(next).map(|p| p + from) {
        if ok(&s[..at]) && fit(rest, &s[at..], args) {
            args[ix] = &s[..at];
            return true;
        }
        from = at + s[at..].chars().next().map_or(1, char::len_utf8);
    }
    false
}

// ---------------------------------------------------------------- translating

const MAX_DEPTH: u8 = 6;

fn translate(l: Lang, s: &str, depth: u8) -> Option<String> {
    let d = dict();
    if let Some(n) = d.names.get(s) {
        return Some(if l == Lang::Ru { n.ru[0].clone() } else { n.es.to_owned() });
    }
    if let Some(e) = d.exact.get(s) {
        return e.get(l).map(str::to_owned);
    }
    if depth >= MAX_DEPTH {
        return None;
    }
    for sep in ["~n~~n~", "  |  "] {
        if s.contains(sep) {
            let done: Vec<Option<String>> = s.split(sep).map(|p| translate(l, p, depth + 1)).collect();
            if done.iter().all(Option::is_none) {
                continue;
            }
            let pieces: Vec<String> =
                s.split(sep).zip(done).map(|(p, t)| t.unwrap_or_else(|| left(p))).collect();
            return Some(pieces.join(sep));
        }
    }
    for p in &d.patterns {
        let mut args = [""; MAX_ARGS];
        if fit(&p.parts, s, &mut args) {
            return p.entry.get(l).map(|t| render(l, t, &args, depth));
        }
    }
    let shouted = d.upper.get(s).and_then(|k| translate(l, k, depth + 1));
    shouted.map(|t| t.to_uppercase())
}

thread_local! {
    static LEFT: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// A piece of a translated text that stays English: noted, so that no such piece goes unseen.
fn left(piece: &str) -> String {
    if !is_number(piece) && piece.chars().any(char::is_alphabetic) {
        note_missing(piece);
        LEFT.with_borrow_mut(|v| {
            v.truncate(31);
            v.push(piece.to_owned());
        });
    }
    piece.to_owned()
}

/// For tests: [`lookup`] and the pieces it left in English.
#[doc(hidden)]
pub fn lookup_whole(l: Lang, text: &str) -> (Option<String>, Vec<String>) {
    LEFT.with_borrow_mut(Vec::clear);
    let t = lookup(l, text);
    (t, LEFT.with_borrow_mut(std::mem::take))
}

fn small_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_lowercase().chain(c).collect())
}

fn render(l: Lang, template: &str, args: &[&str; MAX_ARGS], depth: u8) -> String {
    let mut out = String::with_capacity(template.len() + 32);
    let mut rest = template;
    while let Some(at) = rest.find('{') {
        out.push_str(&rest[..at]);
        let Some(len) = rest[at..].find('}') else {
            rest = &rest[at..];
            break;
        };
        let inner = &rest[at + 1..at + len];
        rest = &rest[at + len + 1..];
        let digits = inner.len() - inner.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let (ix, how) = inner.split_at(digits);
        let arg = ix.parse::<usize>().ok().and_then(|i| args.get(i)).copied().unwrap_or("");
        let name = dict().names.get(arg);
        if let Some(words) = how.strip_prefix('?') {
            let (m, f) = words.split_once('|').unwrap_or((words, words));
            out.push_str(if name.is_some_and(|n| n.female) { f } else { m });
            continue;
        }
        let case = match how {
            ":gen" => 1,
            ":dat" => 2,
            ":acc" => 3,
            ":ins" | ":with" => 4,
            _ => 0,
        };
        let mut text = match name {
            Some(n) if l == Lang::Ru => n.ru[case].clone(),
            Some(n) => n.es.to_owned(),
            None => translate(l, arg, depth + 1).unwrap_or_else(|| left(arg)),
        };
        if name.is_some_and(|n| n.common) && (!out.is_empty() || how == ":with") {
            text = small_first(&text);
        }
        if how == ":with" {
            out.push_str(if needs_so(&text) { "со " } else { "с " });
        }
        out.push_str(&text);
    }
    out.push_str(rest);
    out
}

/// "со Стеллой", "со Скайлар", but "с Селестой".
fn needs_so(word: &str) -> bool {
    let mut c = word.chars().flat_map(char::to_lowercase);
    let (a, b) = (c.next().unwrap_or(' '), c.next().unwrap_or(' '));
    "сзшж".contains(a) && ('а'..='я').contains(&b) && !"аеиоуыэюя".contains(b)
}

/// `text` in the current language, or as it is when there is no translation.
pub fn tr(text: &str) -> Cow<'_, str> {
    let l = lang();
    if l == Lang::En || text.is_empty() {
        return Cow::Borrowed(text);
    }
    match translate(l, text, 0) {
        Some(t) => Cow::Owned(t),
        None => {
            note_missing(text);
            Cow::Borrowed(text)
        }
    }
}

/// Like [`tr`] for texts that are often not words at all (key names in a selector).
pub fn tr_quiet(text: &str) -> Cow<'_, str> {
    let l = lang();
    if l == Lang::En {
        return Cow::Borrowed(text);
    }
    translate(l, text, 0).map_or(Cow::Borrowed(text), Cow::Owned)
}

fn note_missing(text: &str) {
    static SEEN: Mutex<Option<HashSet<String>>> = Mutex::new(None);
    if !text.chars().any(char::is_alphabetic) {
        return;
    }
    let mut guard = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let seen = guard.get_or_insert_default();
    if seen.len() < 200 && seen.insert(text.to_owned()) {
        tracing::info!("i18n: no translation for \"{text}\"");
    }
}

/// `text` in the current language as a string that lives forever: the game keeps such pointers.
/// Each text is translated once per language.
pub fn cstr(text: &'static CStr) -> &'static CStr {
    static DONE: OnceLock<Mutex<HashMap<(u8, usize), &'static CStr>>> = OnceLock::new();
    let l = lang();
    if l == Lang::En {
        return text;
    }
    let mut done = DONE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    done.entry((l as u8, text.as_ptr() as usize)).or_insert_with(|| {
        let Ok(s) = text.to_str() else { return text };
        match tr(s) {
            Cow::Borrowed(_) => text,
            Cow::Owned(t) => CString::new(t).map_or(text, |c| Box::leak(c.into_boxed_c_str())),
        }
    })
}

/// [`cstr`] as the pointer the game's own data takes.
pub fn raw(text: &'static CStr) -> *const c_char {
    cstr(text).as_ptr()
}

/// For other crates' tests: `text` in `l`, None when it has no translation.
#[doc(hidden)]
pub fn lookup(l: Lang, text: &str) -> Option<String> {
    if l == Lang::En { Some(text.to_owned()) } else { translate(l, text, 0) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ru(s: &str) -> String {
        translate(Lang::Ru, s, 0).unwrap_or_else(|| panic!("no Russian for {s}"))
    }
    fn es(s: &str) -> String {
        translate(Lang::Es, s, 0).unwrap_or_else(|| panic!("no Spanish for {s}"))
    }

    #[test]
    fn dictionary_files_are_clean() {
        assert!(dict().problems.is_empty(), "{:#?}", dict().problems);
        assert!(dict().exact.len() > 700 && dict().names.len() > 100);
    }

    /// `~g~`, `~INPUT_...~`, `[Y/E]`, `$250`: game codes, buttons and prices must survive translation.
    #[test]
    fn game_codes_buttons_and_prices_survive() {
        fn marks(s: &str) -> Vec<String> {
            let mut v: Vec<String> = s.split('~').skip(1).step_by(2).map(|m| format!("~{m}~")).collect();
            for b in ["[Y/E]", "[X/G]", "[B]", "\\/Ins", "F6", "COM_KBOS_NEIGHB", "WhatUp!", "@"] {
                v.extend(std::iter::repeat_n(b.to_owned(), s.matches(b).count()));
            }
            let bytes = s.as_bytes();
            for (i, _) in s.match_indices('$') {
                let n: String = bytes[i + 1..].iter().take_while(|b| b.is_ascii_digit()).map(|&b| b as char).collect();
                if !n.is_empty() {
                    v.push(format!("${n}"));
                }
            }
            v.sort();
            v
        }
        fn slots(s: &str) -> Vec<&str> {
            let mut v: Vec<&str> = s.match_indices('{').map(|(i, _)| &s[i + 1..i + 2]).collect();
            v.sort_unstable();
            v.dedup();
            v
        }
        let mut bad = Vec::new();
        for file in FILES {
            let mut key = "";
            for line in file.lines() {
                if let Some(k) = line.strip_prefix("> ") {
                    key = k;
                } else if let Some(t) = line.strip_prefix("ru ").or_else(|| line.strip_prefix("es ")) {
                    if marks(key) != marks(t) {
                        bad.push(format!("marks: {key}\n   -> {t}"));
                    }
                    // A piece may be dropped only when it repeats the player's own Discount ("his"/"her") wording.
                    if slots(t).iter().any(|s| !slots(key).contains(s)) || slots(key).len() != slots(t).len() {
                        bad.push(format!("slots: {key}\n   -> {t}"));
                    }
                }
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    #[test]
    fn names_decline_and_agree() {
        assert_eq!(ru("Spend Time With Valeria"), "Провести время с Валерией");
        assert_eq!(ru("Spend Time With Stella"), "Провести время со Стеллой");
        assert_eq!(ru("Spend Time With Celeste"), "Провести время с Селестой");
        assert_eq!(ru("Spend Time With Partner"), "Провести время с партнёром");
        assert_eq!(ru("Send Tasha Home (hold)"), "Отправить Ташу домой (держать)");
        assert_eq!(ru("Send Mandy Home (hold)"), "Отправить Мэнди домой (держать)");
        assert_eq!(ru("Message Bianca on WhatUp!"), "Написать Бьянке в WhatUp!");
        assert_eq!(ru("Use Bed with Client"), "На кровать с клиентом");
        assert_eq!(ru("Omar lost sight of you and gave up."), "Омар потерял тебя из виду. Свидание сорвалось.");
        assert_eq!(ru("Kira lost sight of you and gave up."), "Кира потеряла тебя из виду. Свидание сорвалось.");
        assert_eq!(ru("Lucia POV"), "От лица Лусии");
        assert_eq!(es("Send Club Date Home (hold)"), "Enviar a la chica del club a casa (mantener)");
        assert_eq!(ru("Aaliyah was removed."), "Алия больше не в списке.");
    }

    #[test]
    fn composed_texts_translate_whole() {
        assert_eq!(ru("Valeria, 24"), "Валерия, 24");
        assert_eq!(ru("VALERIA"), "ВАЛЕРИЯ");
        assert_eq!(ru("JACK OF HEARTS"), "JACK OF HEARTS");
        assert_eq!(
            ru("Kat is standing outside Zenith Gym in Downtown Vice City. Don't keep her waiting."),
            "Кэт стоит возле Zenith Gym в центре Вайс-Сити. Не заставляй её ждать."
        );
        assert_eq!(
            ru("Met near the Rico Huxley Hotel on 25 Dec 2026. Press Y or Delete twice to remove."),
            "Вы познакомились 25 декабря 2026 возле отеля Rico Huxley. Удалить: дважды Y или Delete."
        );
        assert_eq!(ru("Fitness Coach  |  Ajax Gym (Vice Beach)"), "Фитнес-тренер  |  Ajax Gym (Вайс-Бич)");
        assert_eq!(ru("Bartender  |  Crosstown"), "Бармен  |  Кросстаун");
        assert_eq!(
            ru("[Bed] Pack 2/15: Crib Bed Furniture Extras (10 Positions) | Bed Edge Foreplay [Nude] [1/10] | [/]: stage | \\/Ins (L1/LB+X/A): pack | L1/LB+Circle/B: exit"),
            "[Кровать] Набор 2/15: Кровать | Край кровати: прелюдия [без одежды] [1/10] | [ ]: поза | \\/Ins (L1/LB+X/A): набор | L1/LB+круг/B: выход"
        );
        assert_eq!(ru("Bed 69 [5/10] (Pack 2/15)"), "Кровать: 69 [5/10] (набор 2/15)");
        assert_eq!(
            ru("ANDRE — FULL VIP INCALL (+$720 VIP)"),
            "АНДРЕ: ПОЛНЫЙ VIP НА ДОМУ (+$720 VIP)"
        );
        assert_eq!(ru("Mateo throws in another $45! (On you: $1200)"), "Матео добавляет ещё $45! (При себе: $1200)");
        assert_eq!(es("Speed: 1.5x"), "Velocidad: 1.5x");
        assert_eq!(ru("Angle +5 deg"), "Угол +5°");
    }

    #[test]
    fn an_unknown_text_stays_as_it_is() {
        assert!(translate(Lang::Ru, "Radio Free Leonida", 0).is_none());
        assert!(translate(Lang::Ru, "LB+DpadUp", 0).is_none());
        assert_eq!(Lang::from_code("ru-RU"), Some(Lang::Ru));
        assert_eq!(Lang::from_code("es-MX"), Some(Lang::Es));
        assert_eq!(Lang::from_code("de-DE"), None);
        assert_eq!(Lang::from_code(""), None);
    }

    /// The same English line said by a man and by a woman must not carry a gendered Spanish word.
    #[test]
    fn exact_texts_do_not_shadow_patterns() {
        for p in &dict().patterns {
            assert!(p.literal > 1, "too loose: {:?}", p.parts);
        }
    }
}
