//! Tests of `fn_gameplay`'s commands, called through their records.

use super::*;
use crate::systems::test_forms::*;
use crate::test_support::{call, line, num, RESULT};

/// The opcode is its slot's command.
#[test]
fn the_opcode_is_its_slot() {
    let slot = crate::table::slot(SET_EXTRA_ACCURACY_PENALTY_MULT).unwrap();
    assert_eq!(slot.name, "SetExtraAccuracyPenaltyMult");
}

/// SetExtraAccuracyPenaltyMult on a form: its multiplier, one of 0 made twice `f32::EPSILON`; the
/// result 0.
#[test]
fn a_form_takes_its_multiplier() {
    let (mut e, _) = engine(true);
    let other = class(&mut e, false, false);
    let faction = form(&mut e, other, 0x08, 0x0010_0001);
    let style = form(&mut e, other, 0x4a, 0x0010_0002);
    refs(&mut e, &[faction, style]);
    let (_, result) = call(&mut e, SET_EXTRA_ACCURACY_PENALTY_MULT, &[num(0.5), r(1)]);
    assert_eq!(result, 0.0);
    assert_eq!(npc_accuracy::get(&mut e, faction), 0.5);
    call(&mut e, SET_EXTRA_ACCURACY_PENALTY_MULT, &[num(0.0), r(2)]);
    assert_eq!(npc_accuracy::get(&mut e, style), f32::EPSILON * 2.0);
}

/// SetExtraAccuracyPenaltyMult without a form: the calling reference's; the result 0 over what
/// was there.
#[test]
fn without_a_form_the_calling_actor_takes_it() {
    let (mut e, _) = engine(true);
    let vtable = class(&mut e, true, true);
    let actor = form(&mut e, vtable, 0x3b, 0x0010_0003);
    let mut words = line(&mut e, SET_EXTRA_ACCURACY_PENALTY_MULT, &[num(2.0)]);
    words[2] = actor;
    e.mem.set_f64(RESULT, 9.0);
    let record = nvse::table::record_of(&e, SET_EXTRA_ACCURACY_PENALTY_MULT);
    let execute = e.mem.u32(record + 0x18);
    e.call(execute, &words);
    assert_eq!(npc_accuracy::get(&mut e, actor), 2.0);
    assert_eq!(e.mem.f64(RESULT), 0.0);
}
