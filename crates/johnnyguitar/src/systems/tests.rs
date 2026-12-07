//! Tests of the systems at their seams, as the translated functions ask them.

use super::test_forms::*;
use super::*;
use dialogue_override::Override;
use std::cell::RefCell;
use std::rc::Rc;

/// Every seam of the systems.
fn every_site() -> Vec<u32> {
    let mut all = vec![
        marker_icons::SITE.addr(),
        npc_accuracy::SITE.addr(),
        dialogue_override::SITE.addr(),
    ];
    all.extend(reputation_icons::ICON_SITES.map(|s| s.addr()));
    all.extend(reputation_icons::MESSAGE_SITES.map(|s| s.addr()));
    all
}

/// Not installed (the row off): no seam has a handler, so every one runs the exe's path.
#[test]
fn not_installed_no_seam_answers() {
    let (mut e, _) = engine(false);
    for at in every_site() {
        assert!(e.site_owners(at).is_empty(), "{at:08x}");
        assert_eq!(e.site(at, &[0, 0, 0, 0, 0, 0]), None, "{at:08x}");
    }
    // A message to a JohnnyGuitar without its maps does nothing.
    on_message(&mut e, msg::NEW_GAME);
}

/// Installed: each seam is JohnnyGuitar's.
#[test]
fn installed_every_seam_is_johnnyguitars() {
    let (e, _) = engine(true);
    for at in every_site() {
        assert_eq!(
            e.site_owners(at),
            vec![engine_core::extend::Owner::JohnnyGuitar],
            "{at:08x}"
        );
    }
}

/// The world map's icon: a marker with its own path answers it (a copy in the game's heap, the one
/// it replaces freed); any other the game's entry for its kind (the kind's low 16 bits).
#[test]
fn a_marker_icon_is_its_own_or_the_games() {
    let (mut e, freed) = engine(true);
    let refr = class(&mut e, true, false);
    let marker = form(&mut e, refr, 0x3a, 0x0010_0001);
    let other = form(&mut e, refr, 0x3a, 0x0010_0002);
    e.mem.set_u32(0x011a_0404 + 4 * 3, 0x0107_5100);
    assert_eq!(e.site(0x0079_d330, &[marker, 3]), Some(0x0107_5100));
    marker_icons::set(&mut e, marker, b"interface\\icons\\a.dds");
    let first = e.site(0x0079_d330, &[marker, 3]).unwrap();
    assert_eq!(text(&e, first), b"interface\\icons\\a.dds");
    assert_eq!(
        e.site(0x0079_d330, &[other, 0x0001_0003]),
        Some(0x0107_5100)
    );
    marker_icons::set(&mut e, marker, b"b.dds");
    let second = e.site(0x0079_d330, &[marker, 3]).unwrap();
    assert_eq!(text(&e, second), b"b.dds");
    assert_ne!(first, second);
    assert_eq!(freed.borrow().as_slice(), &[first]);
}

/// The reputation icons: the level box's (no setting) by the tier its infamy and fame levels give,
/// a message's by its setting's tier; a tier without a path, an unknown reputation or a level past
/// the table leaves the game's (no answer). Paths are kept lower-cased, one copy per text; an
/// empty path takes a tier's out.
#[test]
fn a_reputation_icon_is_chosen_by_tier() {
    let (mut e, _) = engine(true);
    let reputation = form(&mut e, 0x0104_ba24, 0x68, 0x0010_0010);
    let unknown = form(&mut e, 0x0104_ba24, 0x68, 0x0010_0011);
    let levels = e.mem.alloc(8);
    e.register_double(0x0061_6950, move |e, a| {
        u32::from(e.mem.u8(levels + a[1])).into_ret()
    });
    reputation_icons::set(&mut e, reputation, reputation_icons::IN_PAIN, b"Pain.DDS");
    reputation_icons::set(&mut e, reputation, reputation_icons::SAD, b"sad.dds");
    reputation_icons::set(
        &mut e,
        reputation,
        reputation_icons::VERY_HAPPY,
        b"pain.dds",
    );
    let pain = reputation_icons::get(&mut e, reputation, reputation_icons::IN_PAIN).unwrap();
    assert_eq!(text(&e, pain), b"pain.dds");
    assert_eq!(
        reputation_icons::get(&mut e, reputation, reputation_icons::VERY_HAPPY),
        Some(pain)
    );
    let sad = reputation_icons::get(&mut e, reputation, reputation_icons::SAD).unwrap();
    // Infamy 2, fame 0: sad; infamy 1, fame 0: in pain; infamy 0, fame 0: neutral (no path).
    for (infamy, fame, answer) in [(2u8, 0u8, Some(sad)), (1, 0, Some(pain)), (0, 0, None)] {
        e.mem.set_u8(levels, infamy);
        e.mem.set_u8(levels + 1, fame);
        assert_eq!(
            e.site(0x0061_56a2, &[reputation]),
            answer,
            "{infamy} {fame}"
        );
        assert_eq!(e.site(0x0061_56fb, &[reputation]), answer);
    }
    e.mem.set_u8(levels, 4);
    assert_eq!(e.site(0x0061_56a2, &[reputation]), None);
    assert_eq!(e.site(0x0061_56a2, &[unknown]), None);
    // The messages: sRepNegativeGainIcon and sRepPositiveLossIcon sad, sRepNegativeLossIcon and
    // sRepPositiveGainIcon very happy, any other in pain.
    for (site, setting, answer) in [
        (0x0061_594c, 0x011c_bad0, sad),
        (0x0061_5b19, 0x011c_bc34, sad),
        (0x0061_5c04, 0x011c_ba00, pain),
        (0x0061_5855, 0x011c_bd5c, pain),
        (0x0061_5e06, 0x011c_0000, pain),
    ] {
        assert_eq!(
            e.site(site, &[reputation, setting]),
            Some(answer),
            "{site:08x}"
        );
    }
    assert_eq!(e.site(0x0061_5855, &[0, 0x011c_bd5c]), None);
    assert_eq!(e.site(0x0061_5855, &[unknown, 0x011c_bd5c]), None);
    reputation_icons::set(&mut e, reputation, reputation_icons::SAD, b"");
    assert_eq!(e.site(0x0061_594c, &[reputation, 0x011c_bad0]), None);
}

/// A reference for the accuracy tests: an actor (`IsActor` true) of the given base, its extra list
/// at +0x44.
fn actor(e: &mut Engine, id: u32, base: u32) -> u32 {
    let vtable = class(e, true, true);
    let actor = form(e, vtable, 0x3b, id);
    e.mem.set_u32(actor + 0x20, base);
    actor
}

/// A faction rank (`FactionRank`: the faction, the rank byte).
fn rank(e: &mut Engine, faction: u32, rank: i8) -> u32 {
    let at = e.mem.alloc(8);
    e.mem.set_u32(at, faction);
    e.mem.set_u8(at + 4, rank as u8);
    at
}

/// The NPC accuracy: the gun spread times the actor's, its base's, its combat style's and each
/// faction's multiplier (the base's ranks of 0 or more and the faction changes', once each); a
/// spread of 0 stays 0; before any multiplier the spread is left as it is, with no game call.
#[test]
fn the_gun_spread_takes_the_multipliers() {
    let (mut e, _) = engine(true);
    let other = class(&mut e, false, false);
    let base = form(&mut e, other, 0x2a, 0x0020_0001);
    let style = form(&mut e, other, 0x4a, 0x0020_0002);
    let factions: Vec<u32> = (0..3)
        .map(|k| form(&mut e, other, 0x08, 0x0020_0010 + k))
        .collect();
    let shooter = actor(&mut e, 0x0020_0100, base);
    // The base's list: faction 0 (rank 0), faction 1 (rank -1: left out), a null rank, faction 2.
    let ranks = [
        rank(&mut e, factions[0], 0),
        rank(&mut e, factions[1], -1),
        0,
        rank(&mut e, factions[2], 2),
    ];
    let head = list(&mut e, &ranks);
    e.mem.set_u32(base + 0x5c, e.mem.u32(head));
    e.mem.set_u32(base + 0x60, e.mem.u32(head + 4));
    let calls = Rc::new(RefCell::new(0u32));
    let count = calls.clone();
    e.register_double(0x0056_af40, move |_, _| {
        *count.borrow_mut() += 1;
        0u32.into_ret()
    });
    e.register_double(0x008a_7f80, move |_, _| style.into_ret());
    let changes = e.mem.alloc(0x10);
    let no_changes = Rc::new(RefCell::new(true));
    let none = no_changes.clone();
    e.register_double(0x0041_0220, move |_, a| {
        assert_eq!(a[1], 0x5e);
        if *none.borrow() {
            0u32.into_ret()
        } else {
            changes.into_ret()
        }
    });
    let spread = 2.0f32.to_bits();
    assert_eq!(e.site(0x0052_4019, &[shooter, 2, spread]), Some(spread));
    assert_eq!(*calls.borrow(), 0, "no game call before a multiplier");
    npc_accuracy::set(&mut e, shooter, 0.5);
    npc_accuracy::set(&mut e, base, 3.0);
    npc_accuracy::set(&mut e, style, 0.25);
    for (k, m) in [5.0f32, 7.0, 11.0].into_iter().enumerate() {
        npc_accuracy::set(&mut e, factions[k], m);
    }
    // 2 * 0.5 * 3 * 0.25 * 5 * 11 (faction 1's rank is below 0).
    let answer = e.site(0x0052_4019, &[shooter, 2, spread]).unwrap();
    assert_eq!(f32::from_bits(answer), 2.0 * 0.5 * 3.0 * 0.25 * 5.0 * 11.0);
    assert_eq!(e.site(0x0052_4019, &[shooter, 2, 0]), Some(0));
    // Faction changes: faction 1 at rank 0 and faction 0 again, counted once.
    let more = [rank(&mut e, factions[1], 0), rank(&mut e, factions[0], 1)];
    let changed = list(&mut e, &more);
    e.mem.set_u32(changes + 0xc, changed);
    *no_changes.borrow_mut() = false;
    let answer = e.site(0x0052_4019, &[shooter, 2, spread]).unwrap();
    assert_eq!(
        f32::from_bits(answer),
        2.0 * 0.5 * 3.0 * 0.25 * 5.0 * 7.0 * 11.0
    );
    // A new game clears the actors' multipliers only.
    on_message(&mut e, msg::NEW_GAME);
    assert_eq!(npc_accuracy::get(&mut e, shooter), 1.0);
    assert_eq!(npc_accuracy::get(&mut e, base), 3.0);
    npc_accuracy::remove(&mut e, base);
    assert_eq!(npc_accuracy::get(&mut e, base), 1.0);
}

/// A leveled creature's base for the multipliers is its template.
#[test]
fn a_leveled_creature_takes_its_templates_multiplier() {
    let (mut e, _) = engine(true);
    let other = class(&mut e, false, false);
    let base = form(&mut e, other, 0x2b, 0x0020_0001);
    let template = form(&mut e, other, 0x2b, 0x0020_0002);
    let creature = actor(&mut e, 0x0020_0100, base);
    e.register_double(0x0056_af40, |_, _| 1u32.into_ret());
    e.register_double(0x0042_1720, move |_, a| {
        assert_eq!(a[0], creature + 0x44);
        template.into_ret()
    });
    e.register_double(0x008a_7f80, |_, _| 0u32.into_ret());
    e.register_double(0x0041_0220, |_, _| 0u32.into_ret());
    npc_accuracy::set(&mut e, base, 3.0);
    npc_accuracy::set(&mut e, template, 0.5);
    let answer = e
        .site(0x0052_4019, &[creature, 2, 4.0f32.to_bits()])
        .unwrap();
    assert_eq!(f32::from_bits(answer), 2.0);
}

/// The dialogue response override: on the built response, the info's override for the record's
/// response number: an emotion below 8, a value above 0, idles that are idle forms (or none), flags
/// other than all ones (their low byte); the rest of the response stays.
#[test]
fn a_response_takes_its_override() {
    let (mut e, _) = engine(true);
    let info = form(&mut e, 0x0104_d5b4, 0x46, 0x0030_0001);
    let idle = form(&mut e, 0x0104_9d0c, 0x48, 0x0030_0002);
    let not_idle = form(&mut e, 0x0102_0000, 0x20, 0x0030_0003);
    let record = e.mem.alloc(0x30);
    e.mem.set_u8(record + 0xc, 2);
    let response = e.mem.alloc(0x2c);
    let fill = |e: &mut Engine| {
        e.mem.set_u32(response + 8, 1);
        e.mem.set_u32(response + 0xc, 50);
        e.mem.set_u32(response + 0x18, 0x1801);
        e.mem.set_u32(response + 0x1c, 0x1c01);
        e.mem.set_u8(response + 0x24, 1);
    };
    let words = [response, 0x51, 0x52, info, 0x54, record];
    fill(&mut e);
    assert_eq!(e.site(0x0083_d413, &words), None);
    assert_eq!(e.mem.u32(response + 8), 1, "no override: as built");
    dialogue_override::set(
        &mut e,
        0x0030_0001,
        2,
        Override {
            emotion: 5,
            emotion_value: 80,
            speaker_idle: idle,
            listener_idle: 0,
            flags: 0x100,
        },
    );
    assert_eq!(e.site(0x0083_d413, &words), None);
    assert_eq!(e.mem.u32(response + 8), 5);
    assert_eq!(e.mem.u32(response + 0xc), 80);
    assert_eq!(e.mem.u32(response + 0x18), idle);
    assert_eq!(e.mem.u32(response + 0x1c), 0);
    assert_eq!(e.mem.u8(response + 0x24), 0);
    dialogue_override::set(
        &mut e,
        0x0030_0001,
        2,
        Override {
            emotion: 8,
            emotion_value: -3,
            speaker_idle: not_idle,
            listener_idle: not_idle,
            flags: u32::MAX,
        },
    );
    fill(&mut e);
    e.site(0x0083_d413, &words);
    assert_eq!(
        (
            e.mem.u32(response + 8),
            e.mem.u32(response + 0xc),
            e.mem.u32(response + 0x18),
            e.mem.u32(response + 0x1c),
            e.mem.u8(response + 0x24)
        ),
        (1, 50, 0x1801, 0x1c01, 1)
    );
    // Another response number, or no record: as built.
    e.mem.set_u8(record + 0xc, 3);
    dialogue_override::set(
        &mut e,
        0x0030_0001,
        2,
        Override {
            emotion: 5,
            emotion_value: 80,
            speaker_idle: idle,
            listener_idle: idle,
            flags: 0,
        },
    );
    e.site(0x0083_d413, &words);
    assert_eq!(e.mem.u32(response + 8), 1);
    e.mem.set_u8(record + 0xc, 2);
    e.site(0x0083_d413, &[response, 0x51, 0x52, info, 0x54, 0]);
    assert_eq!(e.mem.u32(response + 8), 1);
}
