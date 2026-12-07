//! JohnnyGuitar's extra NPC accuracy multipliers (`JG/internal/JG/NPCAccuracy.cpp`):
//! `SetExtraAccuracyPenaltyMult` gives an actor, an actor base (NPC or creature), a combat style or
//! a faction a multiplier, kept by form id per kind. When an NPC fires, the actor's gun spread
//! (`Actor`'s stat 2, the call at `0x524019` in `FireWeapon`) is multiplied, unless it is 0, by its
//! actor's, its base's (the leveled creature's template for one), its combat style's and each of its
//! factions' (of the base's list with a rank of 0 or more, and its faction changes') multipliers,
//! 1 for none. The actors' multipliers are cleared at a new game and before a load; nothing is
//! saved.
//!
//! JIP LN NVSE's own gun wobble (its `FireWeaponWobbleHook` jump at `0x524014`, always in while JIP
//! answers "installed") passes over that call, as in the original game: then the multipliers are
//! kept but nothing reads them.

use engine_core::extend::{Owner, SiteSlot};
use engine_core::prelude::*;
use std::collections::HashMap;
use std::sync::Mutex;

/// `NPCAccuracy::Install`'s `ReplaceCall(0x524019, ..)`: `FireWeapon`'s call of the actor's stat 2.
pub const SITE: SiteSlot = SiteSlot::new(Owner::JohnnyGuitar, 0x0052_4019);

/// The kinds (`AccuracyMultipliers::MultType`).
pub const ACTOR: usize = 0;
pub const ACTOR_BASE: usize = 1;
pub const COMBAT_STYLE: usize = 2;
pub const FACTION: usize = 3;

/// `TESForm::IsActor` (vtable +0x100) and the form types JohnnyGuitar sorts the others by
/// (`TESNPC`, `TESCreature`, `TESCombatStyle`, `TESFaction`; `TESForm +4`).
const IS_ACTOR: u32 = 0x100;
const TES_NPC: u8 = 0x2a;
const TES_CREATURE: u8 = 0x2b;
const TES_COMBAT_STYLE: u8 = 0x4a;
const TES_FACTION: u8 = 0x08;

/// `TESObjectREFR::IsLeveledCreature` (`0056AF40`), `ExtraDataList::GetLevCreaTemplate`
/// (`00421720`), `Actor::GetCombatStyle` (`008A7F80`) and `BaseExtraList::GetByType` (`00410220`),
/// all `thiscall`; a reference's base (+0x20) and extra list (+0x44); an actor base's factions
/// (`TESActorBaseData::kFactions`, +0x5C: `FactionRank`s, the faction +0, the rank byte +4);
/// `ExtraFactionChanges` (type 0x5E) and its list pointer (+0xC).
const IS_LEVELED_CREATURE: u32 = 0x0056_af40;
const LEV_CREA_TEMPLATE: u32 = 0x0042_1720;
const GET_COMBAT_STYLE: u32 = 0x008a_7f80;
const EXTRA_GET_BY_TYPE: u32 = 0x0041_0220;
const REFR_BASE: u32 = 0x20;
const REFR_EXTRA: u32 = 0x44;
const BASE_FACTIONS: u32 = 0x5c;
const EXTRA_FACTION_CHANGES: u32 = 0x5e;
const FACTION_CHANGES_LIST: u32 = 0xc;

/// `pMultipliers`: none until the first multiplier is set; then a map per kind.
#[derive(Default)]
pub struct Accuracy(Mutex<Option<[HashMap<u32, f32>; 4]>>);

fn maps(e: &mut Engine) -> std::sync::MutexGuard<'_, Option<[HashMap<u32, f32>; 4]>> {
    e.ext_free::<Accuracy>()
        .0
        .lock()
        .unwrap_or_else(|p| p.into_inner())
}

/// The maps and the seam's handler.
pub fn install(e: &mut Engine) {
    e.ext_free::<Accuracy>();
    e.on_site(SITE, site);
}

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/internal/JG/NPCAccuracy.cpp: Reset.
/// The actors' multipliers cleared (the other kinds kept). Nothing without JohnnyGuitar's maps.
pub fn reset(e: &mut Engine) {
    let Some(accuracy) = e.ext_get::<Accuracy>() else {
        return;
    };
    let mut maps = accuracy.0.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(maps) = maps.as_mut() {
        maps[ACTOR].clear();
    }
}

/// The kind of map a form's multiplier goes in: an actor's, else by its form type; none for
/// another form.
fn kind_of(e: &mut Engine, form: u32) -> Option<usize> {
    if e.vcall(form, IS_ACTOR, &args![]).bool() {
        return Some(ACTOR);
    }
    match e.mem.u8(form + 4) {
        TES_NPC | TES_CREATURE => Some(ACTOR_BASE),
        TES_COMBAT_STYLE => Some(COMBAT_STYLE),
        TES_FACTION => Some(FACTION),
        _ => None,
    }
}

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/internal/JG/NPCAccuracy.cpp: SetMultiplier.
/// The form's multiplier, in its kind's map (the maps made at the first; another form sets
/// nothing).
pub fn set(e: &mut Engine, form: u32, multiplier: f32) {
    let id = super::form_id(e, form);
    let kind = kind_of(e, form);
    let mut guard = maps(e);
    let maps = guard.get_or_insert_with(Default::default);
    if let Some(kind) = kind {
        maps[kind].insert(id, multiplier);
    }
}

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/internal/JG/NPCAccuracy.cpp: GetMultiplier.
/// The form's multiplier, 1 for none.
pub fn get(e: &mut Engine, form: u32) -> f32 {
    if maps(e).is_none() {
        return 1.0;
    }
    let id = super::form_id(e, form);
    let Some(kind) = kind_of(e, form) else {
        return 1.0;
    };
    multiplier(maps(e).as_ref(), kind, id)
}

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/internal/JG/NPCAccuracy.cpp:
// RemoveMultiplier.
/// The form's multiplier taken out.
pub fn remove(e: &mut Engine, form: u32) {
    if maps(e).is_none() {
        return;
    }
    let id = super::form_id(e, form);
    if let Some(kind) = kind_of(e, form) {
        if let Some(maps) = maps(e).as_mut() {
            maps[kind].remove(&id);
        }
    }
}

/// `AccuracyMultipliers::GetMultiplier`: the id's multiplier in `kind`'s map, 1 for none.
fn multiplier(maps: Option<&[HashMap<u32, f32>; 4]>, kind: usize, id: u32) -> f32 {
    maps.and_then(|m| m[kind].get(&id).copied()).unwrap_or(1.0)
}

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/internal/JG/NPCAccuracy.cpp:
// GetFactionsInList.
/// The ids of a faction list's factions with a rank of 0 or more.
fn factions_in_list(e: &Engine, list: u32) -> Vec<u32> {
    super::list_items(e, list)
        .into_iter()
        .filter(|&rank| rank != 0 && (e.mem.u8(rank + 4) as i8) >= 0)
        .map(|rank| e.mem.u32(rank))
        .filter(|&faction| faction != 0)
        .map(|faction| super::form_id(e, faction))
        .collect()
}

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/internal/JG/NPCAccuracy.cpp:
// GetFactionsForActor.
/// The actor's factions: its base's, and with faction changes those too, sorted and once each.
fn factions_of(e: &mut Engine, actor: u32, base: u32) -> Vec<u32> {
    let mut factions = if base != 0 {
        factions_in_list(e, base + BASE_FACTIONS)
    } else {
        Vec::new()
    };
    let list = actor + REFR_EXTRA;
    let changes = e
        .call(EXTRA_GET_BY_TYPE, &args![list, EXTRA_FACTION_CHANGES])
        .u32();
    let changed = if changes != 0 {
        e.mem.u32(changes + FACTION_CHANGES_LIST)
    } else {
        0
    };
    if changed != 0 {
        let more = factions_in_list(e, changed);
        factions.extend(more);
        factions.sort_unstable();
        factions.dedup();
    }
    factions
}

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/internal/JG/NPCAccuracy.cpp:
// GetAdditionalWobbleMultiplier (with TESObjectREFR::GetTemplateObjectReference).
/// The actor's multiplier: its own times its base's, its combat style's and each faction's (floats,
/// in that order); 1 before any multiplier is set.
pub fn wobble_multiplier(e: &mut Engine, actor: u32) -> f32 {
    if maps(e).is_none() {
        return 1.0;
    }
    let actor_id = super::form_id(e, actor);
    let mut base = e.mem.u32(actor + REFR_BASE);
    if e.call(IS_LEVELED_CREATURE, &args![actor]).bool() {
        let list = actor + REFR_EXTRA;
        base = e.call(LEV_CREA_TEMPLATE, &args![list]).u32();
    }
    let base_id = (base != 0).then(|| super::form_id(e, base));
    let style = e.call(GET_COMBAT_STYLE, &args![actor]).u32();
    let style_id = (style != 0).then(|| super::form_id(e, style));
    let factions = factions_of(e, actor, base);
    let guard = maps(e);
    let maps = guard.as_ref();
    let mut product = multiplier(maps, ACTOR, actor_id);
    if let Some(id) = base_id {
        product *= multiplier(maps, ACTOR_BASE, id);
    }
    if let Some(id) = style_id {
        product *= multiplier(maps, COMBAT_STYLE, id);
    }
    for id in factions {
        product *= multiplier(maps, FACTION, id);
    }
    product
}

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/internal/JG/NPCAccuracy.cpp:
// Hook::GetGunSkillHook.
/// The seam (words: the actor, the mode, the spread the call answered, `f32` bits): the spread
/// times the actor's multiplier, a spread of 0 unchanged.
fn site(e: &mut Engine, w: &[u32]) -> Option<u32> {
    let mut spread = f32::from_bits(w[2]);
    if spread != 0.0 {
        spread *= wobble_multiplier(e, w[0]);
    }
    Some(spread.to_bits())
}
