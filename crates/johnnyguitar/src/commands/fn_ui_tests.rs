//! Tests of `fn_ui`'s commands, called through their records.

use super::*;
use crate::systems::test_forms::*;
use crate::test_support::{call, int, s};

/// The opcodes are their slots' commands.
#[test]
fn the_opcodes_are_their_slots() {
    let name = |op| crate::table::slot(op).unwrap().name;
    assert_eq!(name(SET_CUSTOM_MAP_MARKER_ICON), "SetCustomMapMarkerIcon");
    assert_eq!(
        name(SET_CUSTOM_REPUTATION_CHANGE_ICON),
        "SetCustomReputationChangeIcon"
    );
}

/// A reference whose base is the map marker static, with `ExtraMapMarker` (its presence bit) or
/// without.
fn reference(e: &mut Engine, id: u32, has_marker_data: bool) -> u32 {
    let vtable = class(e, true, false);
    let reference = form(e, vtable, 0x3a, id);
    e.mem.set_u32(reference + REFR_BASE, e.mem.u32(MAP_MARKER));
    if has_marker_data {
        e.mem.set_u8(reference + EXTRA_PRESENCE + 5, 0x10);
    }
    reference
}

/// An engine with the map marker static and the first marker kind's default icon.
fn marker_engine() -> Engine {
    let (mut e, _) = engine(true);
    let other = class(&mut e, false, false);
    let marker_static = form(&mut e, other, 0x20, 0x0000_0010);
    e.mem.set_u32(MAP_MARKER, marker_static);
    e.mem.set_u32(0x011a_0404, 0x0107_5100);
    e
}

/// SetCustomMapMarkerIcon on a map marker: its icon is the path; the result is left alone.
#[test]
fn a_map_marker_takes_its_icon() {
    let mut e = marker_engine();
    let marker = reference(&mut e, 0x0010_0001, true);
    refs(&mut e, &[marker]);
    let (ok, result) = call(
        &mut e,
        SET_CUSTOM_MAP_MARKER_ICON,
        &[r(1), s(b"interface\\icons\\x.dds")],
    );
    assert_eq!((ok, result), (1, 0.0));
    let icon = marker_icons::icon(&mut e, marker, 0);
    assert_eq!(text(&e, icon), b"interface\\icons\\x.dds");
}

/// SetCustomMapMarkerIcon on a form list: each map marker in it (past a null item) takes the
/// path; a reference without marker data, in the list or named, keeps the game's icon.
#[test]
fn a_form_lists_map_markers_take_the_icon() {
    let mut e = marker_engine();
    let first = reference(&mut e, 0x0010_0001, true);
    let plain = reference(&mut e, 0x0010_0002, false);
    let last = reference(&mut e, 0x0010_0003, true);
    let items = list(&mut e, &[first, 0, plain, last]);
    let markers = form(&mut e, LIST_VTABLE, 0x55, 0x0010_0004);
    e.mem.set_u32(markers + LIST_ITEMS, e.mem.u32(items));
    e.mem
        .set_u32(markers + LIST_ITEMS + 4, e.mem.u32(items + 4));
    refs(&mut e, &[markers, plain]);
    call(&mut e, SET_CUSTOM_MAP_MARKER_ICON, &[r(1), s(b"a.dds")]);
    for marker in [first, last] {
        let icon = marker_icons::icon(&mut e, marker, 0);
        assert_eq!(text(&e, icon), b"a.dds");
    }
    assert_eq!(marker_icons::icon(&mut e, plain, 0), 0x0107_5100);
    call(&mut e, SET_CUSTOM_MAP_MARKER_ICON, &[r(2), s(b"b.dds")]);
    assert_eq!(marker_icons::icon(&mut e, plain, 0), 0x0107_5100);
}

/// SetCustomReputationChangeIcon: tiers 1 to 4 set (lower-cased) and answer 1, an empty path
/// takes a tier out; another tier or another form answers 0 and sets nothing.
#[test]
fn a_reputation_takes_its_tiers_icon() {
    let (mut e, _) = engine(true);
    let reputation = form(&mut e, REPUTATION_VTABLE, 0x68, 0x0010_0010);
    let other = class(&mut e, false, false);
    let faction = form(&mut e, other, 0x08, 0x0010_0011);
    refs(&mut e, &[reputation, faction]);
    let op = SET_CUSTOM_REPUTATION_CHANGE_ICON;
    let (_, result) = call(&mut e, op, &[r(1), int(4), s(b"Rep\\Happy.DDS")]);
    assert_eq!(result, 1.0);
    let path = reputation_icons::get(&mut e, reputation, reputation_icons::VERY_HAPPY).unwrap();
    assert_eq!(text(&e, path), b"rep\\happy.dds");
    let (_, result) = call(&mut e, op, &[r(1), int(1), s(b"pain.dds")]);
    assert_eq!(result, 1.0);
    assert!(reputation_icons::get(&mut e, reputation, reputation_icons::IN_PAIN).is_some());
    for tier in [0, 5] {
        let (_, result) = call(&mut e, op, &[r(1), int(tier), s(b"x.dds")]);
        assert_eq!(result, 0.0, "{tier}");
    }
    let (_, result) = call(&mut e, op, &[r(2), int(2), s(b"x.dds")]);
    assert_eq!(result, 0.0);
    assert_eq!(
        reputation_icons::get(&mut e, faction, reputation_icons::SAD),
        None
    );
    let (_, result) = call(&mut e, op, &[r(1), int(4), s(b"")]);
    assert_eq!(result, 1.0);
    assert_eq!(
        reputation_icons::get(&mut e, reputation, reputation_icons::VERY_HAPPY),
        None
    );
}
