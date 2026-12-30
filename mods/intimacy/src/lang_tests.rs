//! Every text the player can see has a Russian and a Spanish version.

use bbc_mods::i18n::{Lang, lookup, lookup_whole};
use std::collections::BTreeSet;

fn check(texts: impl IntoIterator<Item = String>) {
    let mut missing = BTreeSet::new();
    let mut n = 0;
    for t in texts {
        n += 1;
        for l in [Lang::Ru, Lang::Es] {
            let (text, left) = lookup_whole(l, &t);
            missing.extend(left.into_iter().map(|p| format!("{} piece: {p} <- {t}", l.code())));
            match text {
                None => {
                    missing.insert(format!("{}: {t}", l.code()));
                }
                // A piece left in English shows as Latin words in a Russian line; names of places stay Latin.
                Some(s) if s.contains('{') || s.contains('}') => {
                    missing.insert(format!("{} hole: {t} -> {s}", l.code()));
                }
                Some(_) => {}
            }
        }
    }
    assert!(n > 0);
    assert!(missing.is_empty(), "{} missing:\n{}", missing.len(), missing.into_iter().collect::<Vec<_>>().join("\n"));
}

#[test]
fn pester_profiles() {
    let mut v = Vec::new();
    for p in crate::pester::PESTER_PROFILES.iter().chain(crate::pester::PESTER_MALE_PROFILES.iter()) {
        v.extend([p.display_name, p.pickup_area_name].map(str::to_owned));
        v.extend(
            [
                p.display_name_cstr,
                p.card_name_cstr,
                p.occupation_cstr,
                p.bio_cstr,
                p.matched_cstr,
                p.chat_opening_cstr,
                p.chat_resp_cstr,
                p.chat_reply_crib_cstr,
                p.chat_reply_spot_cstr,
            ]
            .map(|c| c.to_str().unwrap().to_owned()),
        );
        v.push(format!("{} is standing outside {}. Don't keep her waiting.", p.display_name, p.pickup_area_name));
    }
    check(v);
}

#[test]
fn fappages_ads() {
    use crate::fappages::{FAPPAGES_ADS, FAPPAGES_LUCIA_CLIENT_ADS, FAPPAGES_MALE_ADS};
    let mut v = Vec::new();
    for a in FAPPAGES_ADS.iter().chain(FAPPAGES_MALE_ADS.iter()).chain(FAPPAGES_LUCIA_CLIENT_ADS.iter()) {
        v.push(a.display_name.to_owned());
        v.push(a.pickup_area_name.to_owned());
        v.push(a.display_name.to_uppercase());
        v.extend(
            [
                a.display_name_cstr,
                a.headline_cstr,
                a.chat_opening_cstr,
                a.chat_resp_cstr,
                a.chat_reply_crib_cstr,
                a.chat_reply_club_cstr,
            ]
            .map(|c| c.to_str().unwrap().to_owned())
            .into_iter()
            .filter(|s| !s.is_empty()),
        );
        // Whole only when each part is: the lookup itself keeps an unknown part as it is.
        v.extend(a.subtitle_cstr.to_str().unwrap().split("  |  ").map(str::to_owned));
        v.extend(a.body_cstr.to_str().unwrap().split("~n~~n~").map(str::to_owned));
    }
    check(v);
}

#[test]
fn story_contacts_and_flirting() {
    let mut v = Vec::new();
    for c in &crate::phone::STORY_MALE_CONTACTS {
        v.push(c.display_name.to_owned());
        v.extend(
            [
                c.display_name_cstr,
                c.preview_cstr,
                c.chat_opening_cstr,
                c.chat_resp_cstr,
                c.chat_lucia_msg_cstr,
                c.chat_reply_crib_cstr,
                c.chat_reply_spot_cstr,
            ]
            .map(|s| s.to_str().unwrap().to_owned()),
        );
    }
    v.extend(crate::flirt::all_texts());
    v.extend(crate::strangers::all_names().iter().map(|s| (*s).to_owned()));
    check(v);
}

/// Everybody who can be called, met or paid, with the place to pick them up at.
fn everybody() -> Vec<(&'static str, &'static str, bool)> {
    use crate::{fappages, pester, phone};
    let mut v = vec![("Mandy", "her place in Key Lento", false), ("Lucia", "The Rusty Anchor in Key Lento", false)];
    v.extend(pester::PESTER_PROFILES.iter().map(|p| (p.display_name, p.pickup_area_name, false)));
    v.extend(pester::PESTER_MALE_PROFILES.iter().map(|p| (p.display_name, p.pickup_area_name, true)));
    v.extend(fappages::FAPPAGES_ADS.iter().map(|a| (a.display_name, a.pickup_area_name, false)));
    v.extend(fappages::FAPPAGES_MALE_ADS.iter().map(|a| (a.display_name, a.pickup_area_name, true)));
    v.extend(fappages::FAPPAGES_LUCIA_CLIENT_ADS.iter().skip(1).map(|a| (a.display_name, a.pickup_area_name, true)));
    v.extend(phone::STORY_MALE_CONTACTS.iter().map(|c| (c.display_name, c.pickup_area_name, true)));
    v.extend(crate::strangers::all_names().iter().map(|n| (*n, "the spot where you met", false)));
    v
}

/// The texts put together at run time, with every name, place and request in them. No piece may stay English.
#[test]
fn composed_texts() {
    use crate::fappages::ClientRequestKind::{FullVip, LapDance, PoleShow};
    use crate::furniture_catalog::FurnitureKind as F;
    let things = [
        F::Bed, F::Couch, F::Chair, F::Table, F::Counter, F::Wall, F::CarFront, F::CarRear, F::CarHood, F::CarTrunk, F::CarSide,
        F::TruckBed,
    ];
    let mut v = Vec::new();
    for (n, place, male) in everybody() {
        let (him, he) = if male { ("him", "He") } else { ("her", "She") };
        let own = crate::guide::in_own_words(place);
        v.extend([
            n.to_uppercase(),
            format!("{n} is standing outside {place}. Don't keep {him} waiting."),
            format!("Drive to {place}: ~COLOR_MISSION_SIDE~{n}~s~ is waiting for you."),
            format!("Dropping you a pin: I'm outside {own}. Hurry up, I look too good to stand here alone ;)"),
            format!("{n} throws in another $45! (On you: $1200)"),
            format!("{n} hands you $300 (On you: $1200)"),
            format!("{n} got held up. Give it another go in a bit."),
            format!("{n} got held up. Have a look at somebody else's page."),
            format!("{n} is here. {he} lets {him}self in."),
            format!("{n} has just parked out front. Give {him} a second."),
            format!("{n} is with you now. Show {him} around or take {him} home."),
            format!("{n} lost sight of you and gave up."),
            format!("{n} counts $300, winks and heads home. {he}'d come again."),
            if him == "him" { format!("{n} gives you a nod and heads home. You have his number.") } else { format!("{n} kisses you on the cheek and heads home. You have her number.") },
            format!("Aim at {him} to choose what to do together."),
            format!("{n} takes your hand and waits for you to decide. What will it be with {him}?"),
            format!("Spend Time With {n}"),
            format!("Send {n} Home (hold)"),
            format!("Kiss {n}"),
            format!("Hug {n}"),
            format!("Dance with {n}"),
            format!("Text {n} to Book ($300)"),
            format!("Message {n} on WhatUp!"),
            format!("Meet up with {n}?"),
            format!("Press it again to remove {n}."),
            format!("{n} was added to your phone."),
            format!("{n} was removed."),
        ]);
        v.extend(things.map(|t| format!("Use {} with {n}", t.prompt_noun())));
        if male {
            v.extend([
                format!("{n} leaves with a grin. The next one is waiting on Slut Hub."),
                format!("{n} calls it a night. The next one is waiting on Slut Hub."),
                format!("{n} has made himself comfortable on your couch. Just a dance, or the whole VIP evening?"),
                format!("{n} has cash in hand and nowhere to be. A private show for tips, or the whole VIP evening?"),
                format!("Brake lights! {n} is stopping for you."),
            ]);
            for req in [PoleShow, LapDance, FullVip].map(|k| k.short_label()).into_iter().chain(["VIP Incall"]) {
                v.extend([
                    format!("Get back to your Crosstown apartment. {n} is on the way for {req} (+$300)."),
                    format!("{n} is at your door for {req} (+$300). Showtime!"),
                    format!("{n} is already inside, here for {req} (+$300)."),
                    format!("{n} caught you downstairs. Take him up to your apartment for {req} (+$300)."),
                    format!("{n} wants a {req} at your apartment (+$300). Open Slut Hub on your phone to accept!"),
                ]);
            }
        }
    }
    v.extend(
        [
            "He leaves $80 on the seat (On you: $1200)",
            "That's a wrap! $450 tonight (tips $120, dances 2, VIP 1)",
            "The crowd throws $20! (Tonight: $60 | On you: $1200)",
            "$150 for you (On you: $1200)",
            "He says yes: $200, Naked. His car is this way!",
            "He says yes: $200, Keep Outfit. His car is this way!",
            "Car Session (Keep Outfit) - $200",
            "Car Session (Naked) - $350",
            "Standard Lap Dance - $250",
            "VIP Happy Ending - $500",
            "Offer Happy Ending (+$250)",
            "Give Private Lap Dance (Bonus Show)",
            "Give Private Lap Dance (+$300)",
            "Full VIP Session (+$250 Upsell)",
            "Full VIP Session (+$300)",
            "Private Twerk & Strip Show (+3D Tips)",
            "Private Twerk & Strip Show (+$300 + Tips)",
            "Speed: 1.2x",
            "Angle +5 deg",
            "Angle -5 deg",
        ]
        .map(str::to_owned),
    );
    v.extend(crate::strangers::all_met_lines());
    v.extend(crate::fappages::all_listing_labels());
    check(v);
}

#[test]
fn registered_labels_and_menu() {
    crate::native_ui::register_labels();
    crate::fappages::register_labels();
    crate::pester::register_labels();
    crate::phone::register_labels();
    let mut v: Vec<String> = bbc_mods::pause_entries::label_texts().iter().map(|c| c.to_str().unwrap().to_owned()).collect();
    crate::register_switches();
    for (group, switches, choices) in bbc_mods::switches::tabs() {
        v.push(group.to_owned());
        v.extend(switches.iter().flat_map(|s| [s.label.to_owned(), s.help.to_owned()]));
        for c in &choices {
            v.extend([c.label.to_owned(), c.help.to_owned()]);
            // Key names (F5, LB+X) and the languages' own names are not words to translate.
            if ![".pad_", ".key_"].iter().any(|k| c.key.contains(k)) && c.key != bbc_mods::i18n::INI_KEY && c.key != "intimacy.pack" {
                v.extend(c.values());
            }
        }
    }
    let longest = v.iter().flat_map(|t| [Lang::Ru, Lang::Es].map(|l| lookup(l, t).map_or(0, |s| s.len()))).max().unwrap();
    assert!(longest > 100);
    check(v);
}

/// Mod Settings texts are cut at 767 bytes; a Russian letter takes two.
#[test]
fn menu_texts_fit_their_slots() {
    crate::register_switches();
    for (_, switches, choices) in bbc_mods::switches::tabs() {
        for h in switches.iter().map(|s| s.help).chain(choices.iter().map(|c| c.help)) {
            for l in [Lang::Ru, Lang::Es] {
                let n = lookup(l, h).map_or(0, |s| s.len());
                assert!(n < 760, "{n} bytes: {h}");
            }
        }
    }
}

/// `INTIMACY_PACKS=<game>\mods\intimacy\packs cargo test -- --ignored animation_packs`
#[test]
#[ignore = "needs the installed packs"]
fn animation_packs() {
    let dir = std::env::var("INTIMACY_PACKS").expect("INTIMACY_PACKS");
    let mut v = Vec::new();
    for d in std::fs::read_dir(dir).unwrap().flatten() {
        let p = crate::pack::load_pack_dir(&d.path()).unwrap();
        v.push(format!("{} ({} stages)", p.name, p.stages.len()));
        v.push(p.name.clone());
        for s in &p.stages {
            let (pack, label) = (&p.name, &s.label);
            v.push(format!("{label} [3/10]"));
            v.push(format!("{label} [3/10] (Pack 2/15)"));
            v.push(format!("{pack} (Pack 2/15) — {label} [3/10]"));
            for spot in ["", "[Bed] ", "[Couch] ", "[Chair] ", "[Table] ", "[Wall] ", "[Front Seat] ", "[Backseat] "] {
                for tag in ["", &format!("Pack 2/15: {pack} | ")] {
                    for outfit in ["", " [Keep Outfits]", " [Bikini]", " [Nude]"] {
                        v.push(format!(
                            "{spot}{tag}{label}{outfit} [1/10] | [/]: stage | \\/Ins (L1/LB+X/A): pack | L1/LB+Circle/B: exit"
                        ));
                    }
                }
            }
        }
        v.extend(p.stages.into_iter().map(|s| s.label));
    }
    check(v);
}

/// `INTIMACY_STRINGS=<file>`: prints which of its lines have no translation (for looking through the sources).
#[test]
#[ignore = "a tool"]
fn list_untranslated() {
    let file = std::fs::read_to_string(std::env::var("INTIMACY_STRINGS").expect("INTIMACY_STRINGS")).unwrap();
    for t in file.lines() {
        let text = t.split_once('\t').map_or(t, |x| x.1);
        let (ru, left) = lookup_whole(Lang::Ru, text);
        if !left.is_empty() {
            println!("PIECE\t{t}\t{}", left.join(" / "));
        }
        match ru {
            None => println!("NONE\t{t}"),
            Some(s) => println!("ok\t{t}\t{s}\t{}", lookup(Lang::Es, text).unwrap_or_default()),
        }
    }
}
