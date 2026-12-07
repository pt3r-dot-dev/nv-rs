//! JohnnyGuitar NVSE's systems that its setters fill and the game reads at JohnnyGuitar's patches
//! (`JohnnyPatches::Init` installs them whenever JohnnyGuitar is loaded; here while it answers
//! "installed"): the map markers' icons ([`marker_icons`]), the reputations' icons
//! ([`reputation_icons`]), the NPCs' extra accuracy multipliers ([`npc_accuracy`]) and the dialogue
//! response overrides ([`dialogue_override`]). Their maps live on the engine, in lock-free slots
//! made at the install (before the threads start), so every thread's engine reads the one set; as
//! JohnnyGuitar's, none is saved, and only the actors' accuracy multipliers are cleared, at a new
//! game and before a load (`JohnnyMessageHandler.cpp`'s `GameReset`).

pub mod dialogue_override;
pub mod marker_icons;
pub mod npc_accuracy;
pub mod reputation_icons;

#[cfg(test)]
pub(crate) mod test_forms;
#[cfg(test)]
mod tests;

use engine_core::prelude::*;
use nvse::plugins::msg;

/// Each system's state and its seams' handlers (JohnnyGuitar answering "installed").
pub fn install(e: &mut Engine) {
    marker_icons::install(e);
    reputation_icons::install(e);
    npc_accuracy::install(e);
    dialogue_override::install(e);
}

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/internal/JG/JohnnyMessageHandler.cpp:
// Handler's `kMessage_NewGame` and `kMessage_PreLoadGame` (GameReset's `NPCAccuracy::Reset()`).
/// xNVSE's message `kind` to JohnnyGuitar: a new game and a load about to start clear the actors'
/// accuracy multipliers.
pub fn on_message(e: &mut Engine, kind: u32) {
    if kind == msg::NEW_GAME || kind == msg::PRE_LOAD_GAME {
        npc_accuracy::reset(e);
    }
}

/// The game's `MemoryManager` (`0x11F6238`) and its allocate and free (`00AA3E40`, `00AA4060`,
/// `thiscall`): what JohnnyGuitar's `BSMemory::malloc` and `BSMemory::free` call.
const GAME_HEAP: u32 = 0x011f_6238;
const HEAP_ALLOCATE: u32 = 0x00aa_3e40;
const HEAP_FREE: u32 = 0x00aa_4060;

/// A copy of `text` and its 0 in the game's heap (`BSMemory::malloc`).
fn heap_copy(e: &mut Engine, text: &[u8]) -> u32 {
    let size: u32 = text.len() as u32 + 1;
    let at = e.call(HEAP_ALLOCATE, &args![GAME_HEAP, size]).u32();
    e.mem.write(at, text);
    e.mem.set_u8(at + text.len() as u32, 0);
    at
}

/// A block of the game's heap freed (`BSMemory::free`).
fn heap_free(e: &mut Engine, block: u32) {
    e.call(HEAP_FREE, &args![GAME_HEAP, block]);
}

/// A form's id (`TESForm::uiFormID`, +0xC).
pub(crate) fn form_id(e: &Engine, form: u32) -> u32 {
    e.mem.u32(form + 0xc)
}

/// A form's vtable (what JohnnyGuitar's `IS_TYPE` compares).
pub(crate) fn vtable(e: &Engine, form: u32) -> u32 {
    e.mem.u32(form)
}

/// The items of a `BSSimpleList` from its first node, as JohnnyGuitar walks one: up to the node
/// `IsEmpty` answers for (no next and a null item), null items included.
pub(crate) fn list_items(e: &Engine, mut node: u32) -> Vec<u32> {
    let mut items = Vec::new();
    while node != 0 && !(e.mem.u32(node + 4) == 0 && e.mem.u32(node) == 0) {
        items.push(e.mem.u32(node));
        node = e.mem.u32(node + 4);
    }
    items
}
