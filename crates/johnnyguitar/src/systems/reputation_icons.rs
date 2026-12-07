//! JohnnyGuitar's reputation icons (`JG/internal/JG/ExtraReputationIcons.cpp`):
//! `SetCustomReputationChangeIcon` gives a reputation (a faction's standing) an icon path per tier
//! (in pain, sad, neutral, very happy), kept lower-cased by form id. The game asks JohnnyGuitar
//! first (its call detours) for the icon of the reputation's level box (the tier its fame and
//! infamy levels give) and of its change messages (the tier the message's icon setting gives); a
//! tier without a path leaves the game's icon. Kept for the run, never saved or cleared.
//!
//! JohnnyGuitar keeps the paths as `NiFixedString`s, one shared copy per text; here each text has
//! one copy in the game's heap, kept for the run (a path handed to a queued message stays valid).

use engine_core::extend::{Owner, SiteSlot};
use engine_core::prelude::*;
use std::collections::HashMap;
use std::sync::Mutex;

/// `GetReputationIconHook`: the level box's icon (`TESReputation::GetIcon`, `006167D0`) on both of
/// its paths (`006155F0`).
pub const ICON_SITES: [SiteSlot; 2] = [
    SiteSlot::new(Owner::JohnnyGuitar, 0x0061_56a2),
    SiteSlot::new(Owner::JohnnyGuitar, 0x0061_56fb),
];
/// `GetReputationMessageIconHook`: the change messages' icon setting (`Setting::GetString`,
/// `00403DF0`) in `AddReputationExact` (`00615730`), `AddReputation` (`00615C90`),
/// `RemoveReputationExact` (`00615A00`) and `RemoveReputation` (`00615FA0`); JohnnyGuitar reads the
/// reputation from their frames (`[ebp-0x110]`, `[ebp-0x128]`), the seams give it.
pub const MESSAGE_SITES: [SiteSlot; 8] = [
    SiteSlot::new(Owner::JohnnyGuitar, 0x0061_5855),
    SiteSlot::new(Owner::JohnnyGuitar, 0x0061_594c),
    SiteSlot::new(Owner::JohnnyGuitar, 0x0061_5b19),
    SiteSlot::new(Owner::JohnnyGuitar, 0x0061_5c04),
    SiteSlot::new(Owner::JohnnyGuitar, 0x0061_5e06),
    SiteSlot::new(Owner::JohnnyGuitar, 0x0061_5f0b),
    SiteSlot::new(Owner::JohnnyGuitar, 0x0061_610a),
    SiteSlot::new(Owner::JohnnyGuitar, 0x0061_6203),
];

/// `TESReputation::GetReputationLevel` (`00616950`, `thiscall`: 0 infamy, 1 fame).
const REPUTATION_LEVEL: u32 = 0x0061_6950;

/// The tiers (`ExtraReputationIcons::Tier`).
pub const IN_PAIN: usize = 0;
pub const SAD: usize = 1;
pub const NEUTRAL: usize = 2;
pub const VERY_HAPPY: usize = 3;

/// `ucReactionMap`: the tier by infamy level, then fame level.
const REACTION: [[usize; 4]; 4] = [
    [NEUTRAL, NEUTRAL, VERY_HAPPY, VERY_HAPPY],
    [IN_PAIN, NEUTRAL, VERY_HAPPY, VERY_HAPPY],
    [SAD, SAD, IN_PAIN, SAD],
    [SAD, SAD, IN_PAIN, IN_PAIN],
];

/// The message icon settings that give a tier: `sRepNegativeGainIcon` and `sRepPositiveLossIcon`
/// sad, `sRepNegativeLossIcon` and `sRepPositiveGainIcon` very happy; any other in pain.
const SAD_SETTINGS: [u32; 2] = [0x011c_bad0, 0x011c_bc34];
const VERY_HAPPY_SETTINGS: [u32; 2] = [0x011c_ba00, 0x011c_bd5c];

/// `pFactionIconsMap` (a reputation's form id to its four paths, 0 for none) and the paths' copies
/// by text.
#[derive(Default)]
pub struct ReputationIcons(Mutex<Icons>);

#[derive(Default)]
struct Icons {
    paths: HashMap<u32, [u32; 4]>,
    copies: HashMap<Vec<u8>, u32>,
}

fn icons(e: &mut Engine) -> std::sync::MutexGuard<'_, Icons> {
    e.ext_free::<ReputationIcons>()
        .0
        .lock()
        .unwrap_or_else(|p| p.into_inner())
}

/// The map and the seams' handlers.
pub fn install(e: &mut Engine) {
    e.ext_free::<ReputationIcons>();
    for slot in ICON_SITES {
        e.on_site(slot, icon_site);
    }
    for slot in MESSAGE_SITES {
        e.on_site(slot, message_site);
    }
}

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/internal/JG/ExtraReputationIcons.cpp: Set.
/// The reputation's path for `tier` (0 to 3): `path` lower-cased, or none for an empty one.
pub fn set(e: &mut Engine, reputation: u32, tier: usize, path: &[u8]) {
    let id = super::form_id(e, reputation);
    if path.is_empty() {
        if let Some(paths) = icons(e).paths.get_mut(&id) {
            paths[tier] = 0;
        }
        return;
    }
    let text = path.to_ascii_lowercase();
    let known = icons(e).copies.get(&text).copied();
    let copy = match known {
        Some(copy) => copy,
        None => {
            let copy = super::heap_copy(e, &text);
            icons(e).copies.insert(text, copy);
            copy
        }
    };
    icons(e).paths.entry(id).or_default()[tier] = copy;
}

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/internal/JG/ExtraReputationIcons.cpp: Get.
/// The reputation's path for `tier` (guest text), or none.
pub fn get(e: &mut Engine, reputation: u32, tier: usize) -> Option<u32> {
    let id = super::form_id(e, reputation);
    let path = icons(e).paths.get(&id)?[tier];
    (path != 0).then_some(path)
}

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/internal/JG/ExtraReputationIcons.cpp:
// GetCurrentTier.
/// The tier the reputation's infamy and fame levels give; none for a level past the table.
pub fn current_tier(e: &mut Engine, reputation: u32) -> Option<usize> {
    let infamy = usize::from(e.call(REPUTATION_LEVEL, &args![reputation, 0u32]).u8());
    let fame = usize::from(e.call(REPUTATION_LEVEL, &args![reputation, 1u32]).u8());
    REACTION.get(infamy)?.get(fame).copied()
}

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/internal/JG/ExtraReputationIcons.cpp:
// GetCustomIcon.
/// The reputation's own icon (guest text) for a message's icon `setting`, or for its current tier
/// with none; none without a path there.
pub fn custom_icon(e: &mut Engine, reputation: u32, setting: Option<u32>) -> Option<u32> {
    let id = super::form_id(e, reputation);
    let paths = icons(e).paths.get(&id).copied()?;
    let tier = match setting {
        Some(s) if SAD_SETTINGS.contains(&s) => SAD,
        Some(s) if VERY_HAPPY_SETTINGS.contains(&s) => VERY_HAPPY,
        Some(_) => IN_PAIN,
        None => current_tier(e, reputation)?,
    };
    let path = paths[tier];
    (path != 0).then_some(path)
}

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/internal/JG/ExtraReputationIcons.cpp:
// GetReputationIconHook::Hook.
/// The level box's icon (words: the reputation): its own for its tier, else the game's call runs.
fn icon_site(e: &mut Engine, w: &[u32]) -> Option<u32> {
    custom_icon(e, w[0], None)
}

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/internal/JG/ExtraReputationIcons.cpp:
// GetReputationMessageIconHook::Hook.
/// A change message's icon (words: the reputation, the icon setting): its own for the setting's
/// tier, else the game's call runs.
fn message_site(e: &mut Engine, w: &[u32]) -> Option<u32> {
    if w[0] == 0 {
        return None;
    }
    custom_icon(e, w[0], Some(w[1]))
}
