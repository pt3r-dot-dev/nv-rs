//! `JG/functions/fn_gameplay.cpp` (JohnnyGuitar NVSE 5.28), the gameplay setters built so far: an
//! extra accuracy multiplier for an actor, an actor base, a combat style or a faction
//! (`SetExtraAccuracyPenaltyMult`, [`crate::systems::npc_accuracy`]).

use super::Handlers;
use crate::systems::npc_accuracy;
use engine_core::prelude::*;
use nvse::commands::Read;
use nvse::{handled, CommandArgs};

#[rustfmt::skip]
pub static COMMANDS: Handlers = &[
    (SET_EXTRA_ACCURACY_PENALTY_MULT, set_extra_accuracy_penalty_mult, None),
];

// The opcodes (each pinned to its slot's name by a test).
pub(crate) const SET_EXTRA_ACCURACY_PENALTY_MULT: u32 = 0x320f;

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/functions/fn_gameplay.cpp:
// Cmd_SetExtraAccuracyPenaltyMult_Execute.
/// The form's (the calling reference's without one) multiplier; one below `f32::EPSILON` in size
/// becomes twice `f32::EPSILON`. The result 0; a failed read sets nothing.
fn set_extra_accuracy_penalty_mult(e: &mut Engine, w: &[u32]) -> Ret {
    let a = CommandArgs::new(w);
    a.set_result(e, 0.0);
    let read = Read::of(e, &a);
    if read.ok {
        let mut multiplier = read.float(0, 1.0);
        let form = read.form(1);
        let target = if form != 0 { form } else { a.this_obj };
        if target != 0 {
            if multiplier.abs() < f32::EPSILON {
                multiplier = f32::EPSILON * 2.0;
            }
            npc_accuracy::set(e, target, multiplier);
        }
    }
    handled(true)
}

#[cfg(test)]
#[path = "fn_gameplay_tests.rs"]
mod tests;
