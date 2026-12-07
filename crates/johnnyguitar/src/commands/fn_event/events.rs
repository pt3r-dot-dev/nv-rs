//! JohnnyGuitar's event framework (`JG/events/EventFramework.cpp`) and the events of its
//! `JohnnyEvents.cpp` that the built commands register to: OnDying, OnCrosshair,
//! OnActorValueChange (the player's), OnKeyboardControllerSelectionChange, OnSleepWaitEvent and
//! the three render updates.
//!
//! An event keeps its callbacks and a queue of the ones registered since the last frame: a
//! registration goes to the queue (none for the same script with the same filter words), a
//! removal marks the callbacks it matches, and at the main loop ([`update`]) the queue joins the
//! callbacks and the marked ones leave. A callback's script keeps its lambda variables while it is
//! registered (xNVSE's `SaveLambdaVariables`). The game's seams call the scripts as user
//! functions (xNVSE's `CallFunctionAlt`), with no calling reference, the event's arguments, and
//! only where the callback's filter takes them. A new game or a load ([`reset`]) drops OnDying's
//! and OnCrosshair's callbacks (not their queues).
//!
//! The NVSE messages JohnnyGuitar sends other plugins at each event (`SendNVSEMessage`) are left
//! out: no built-in listens to them. The NPC actor-value event is not built: its list stays empty,
//! so an NPC's change calls nothing.

use engine_core::extend::{Owner, SiteFn, SiteSlot};
use engine_core::prelude::*;
use engine_core::x87::fistp_chop;
use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard};

/// The events built, in the order `Events::Init` creates them (the order [`update`] goes
/// through them).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Dying,
    Crosshair,
    ActorValueChange,
    SelectionChange,
    SleepWait,
    RenderPre,
    RenderGameMode,
    RenderMenu,
}

/// The kind of filter an event makes (`JGCreateEvent`'s creator).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// `GenericCreateFilter`: `FilterForm`.
    Form,
    /// `FilterFormInt::Create`.
    FormInt,
    /// `FilterInt::Create`.
    Int,
}

impl Event {
    const ALL: [Event; 8] = [
        Event::Dying,
        Event::Crosshair,
        Event::ActorValueChange,
        Event::SelectionChange,
        Event::SleepWait,
        Event::RenderPre,
        Event::RenderGameMode,
        Event::RenderMenu,
    ];

    // Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/events/JohnnyEvents.cpp:
    // Events::Init (`JGCreateEvent`'s filter counts and creators).
    /// Its filter count (`ucMaxFilterCount`) and filter kind.
    fn filters(self) -> (usize, Kind) {
        match self {
            Event::Dying => (1, Kind::Form),
            Event::Crosshair => (2, Kind::FormInt),
            Event::ActorValueChange => (2, Kind::FormInt),
            Event::SelectionChange => (1, Kind::Int),
            Event::SleepWait => (1, Kind::Int),
            Event::RenderPre | Event::RenderGameMode | Event::RenderMenu => (0, Kind::Form),
        }
    }
}

/// `TESForm`: its type (+4), flags (+8, `0x4000` temporary) and id (+0xC); a reference's base
/// (+0x20).
const FORM_TYPE: u32 = 4;
const FORM_FLAGS: u32 = 8;
const FORM_ID: u32 = 0xc;
const REF_BASE: u32 = 0x20;
const TEMPORARY: u32 = 0x4000;
/// The form types JG's filters look at: `TESObjectSTAT`, `BGSPlaceableWater`, the reference types
/// (`TESObjectREFR` to `FlameProjectile`, and `ContinuousBeamProjectile`), `BGSListForm`.
const STAT: u8 = 0x20;
const PLACEABLE_WATER: u8 = 0x23;
const REFERENCE_FIRST: u8 = 0x3a;
const REFERENCE_LAST: u8 = 0x40;
const CONTINUOUS_BEAM: u8 = 0x69;
const LIST_FORM: u8 = 0x55;
/// A form list's `BSSimpleList` (+0x18): a node's item (+0) and next (+4).
const LIST_HEAD: u32 = 0x18;
/// `FilterFormInt`'s refused form: `XMarker` (0x3B).
const XMARKER_ID: u32 = 0x3b;
/// `BGSPlaceableWater::GetWaterType` (vtable +0x140).
const WATER_TYPE_SLOT: u32 = 0x140;
/// `TESObjectREFR::IsLeveledCreature` (`0056AF40`, `thiscall`) and the reference's extra data of a
/// type (`00527080`, `thiscall`: the reference, the type): `ExtraLeveledCreature` (0x2E), its
/// original base (+0xC) and template (+0x10).
const IS_LEVELED_CREATURE: u32 = 0x0056_af40;
const REF_EXTRA_DATA: u32 = 0x0052_7080;
const EXTRA_LEVELED_CREATURE: u32 = 0x2e;
const LEVELED_ORIGINAL_BASE: u32 = 0xc;
const LEVELED_TEMPLATE: u32 = 0x10;

/// A callback's filter (`FilterBase`): the words it was made with (what `IsFilterEqual` compares)
/// and one set per filter index.
#[derive(Debug)]
struct Filter {
    kind: Kind,
    words: Vec<u32>,
    sets: Vec<HashSet<u32>>,
}

impl Filter {
    // Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/events/EventFramework.cpp:
    // FilterForm::SetUpFiltering, FilterInt::SetUpFiltering, FilterFormInt::SetUpFiltering.
    fn new(e: &Engine, kind: Kind, words: &[u32]) -> Filter {
        let mut f = Filter {
            kind,
            words: words.to_vec(),
            sets: vec![HashSet::new(); words.len()],
        };
        match kind {
            Kind::Form => {
                for (i, &form) in words.iter().enumerate() {
                    if form != 0 {
                        f.insert_form(e, i, form);
                    }
                }
            }
            Kind::Int => {
                for (i, &v) in words.iter().enumerate() {
                    if v as i32 != -1 {
                        f.sets[i].insert(v);
                    }
                }
            }
            Kind::FormInt => {
                if words[1] as i32 != -1 {
                    f.sets[1].insert(words[1]);
                }
                if words[0] != 0 {
                    f.insert_form(e, 0, words[0]);
                }
            }
        }
        f
    }

    // Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/events/EventFramework.cpp:
    // FilterForm::IsAcceptedParameter, FilterFormInt::IsAcceptedParameter.
    fn accepted(&self, e: &Engine, form: u32) -> bool {
        match self.kind {
            Kind::Form => e.mem.u8(form + FORM_TYPE) != STAT,
            Kind::FormInt => e.mem.u32(form + FORM_ID) != XMARKER_ID,
            Kind::Int => true,
        }
    }

    // Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/events/EventFramework.cpp:
    // FilterForm::InsertForm, InsertReference, InsertFormList.
    /// A reference's base form, a list's forms (lists within it too), or the form itself.
    fn insert_form(&mut self, e: &Engine, i: usize, form: u32) {
        let kind = e.mem.u8(form + FORM_TYPE);
        if is_reference_type(kind) {
            let base = e.mem.u32(form + REF_BASE);
            if base != 0 && self.accepted(e, base) {
                self.sets[i].insert(e.mem.u32(base + FORM_ID));
            }
        } else if kind == LIST_FORM {
            let mut node = form + LIST_HEAD;
            while node != 0 && !(e.mem.u32(node) == 0 && e.mem.u32(node + 4) == 0) {
                let item = e.mem.u32(node);
                node = e.mem.u32(node + 4);
                if item != 0 {
                    self.insert_form(e, i, item);
                }
            }
        } else if self.accepted(e, form) {
            self.sets[i].insert(e.mem.u32(form + FORM_ID));
        }
    }

    /// The set at `i`, when it holds anything (`GetFilter` and `empty`).
    fn set(&self, i: usize) -> Option<&HashSet<u32>> {
        self.sets.get(i).filter(|s| !s.is_empty())
    }

    // Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/events/EventFramework.cpp:
    // FilterBase::IsInFilter (`FilterInt::IsIntInFilter`, `FilterFormInt::IsIntInFilter` at 1).
    fn has_int(&self, i: usize, v: u32) -> bool {
        self.sets.get(i).is_some_and(|s| s.contains(&v))
    }

    // Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/events/EventFramework.cpp:
    // FilterForm::IsNonRefFormInFilter.
    fn has_non_ref_form(&self, e: &Engine, i: usize, form: u32) -> bool {
        if form == 0 {
            return false;
        }
        self.set(i)
            .is_some_and(|s| s.contains(&e.mem.u32(form + FORM_ID)))
    }

    // Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/events/EventFramework.cpp:
    // FilterForm::IsRefInFilter, DoFilterRef.
    /// The reference, its base (not a temporary one), a placeable water's water type, a leveled
    /// creature's template and original base.
    fn has_ref(&self, e: &mut Engine, i: usize, reference: u32) -> bool {
        if reference == 0 {
            return false;
        }
        let Some(set) = self.set(i) else {
            return false;
        };
        if set.contains(&e.mem.u32(reference + FORM_ID)) {
            return true;
        }
        let base = e.mem.u32(reference + REF_BASE);
        if base == 0 || e.mem.u32(base + FORM_FLAGS) & TEMPORARY != 0 {
            return false;
        }
        if set.contains(&e.mem.u32(base + FORM_ID)) {
            return true;
        }
        if e.mem.u8(base + FORM_TYPE) == PLACEABLE_WATER {
            let water = e.vcall(base, WATER_TYPE_SLOT, &[]).u32();
            if water != 0 && set.contains(&e.mem.u32(water + FORM_ID)) {
                return true;
            }
        }
        if e.call(IS_LEVELED_CREATURE, &[reference]).bool() {
            let extra = e
                .call(REF_EXTRA_DATA, &[reference, EXTRA_LEVELED_CREATURE])
                .u32();
            if extra == 0 {
                return false;
            }
            for at in [LEVELED_TEMPLATE, LEVELED_ORIGINAL_BASE] {
                let form = e.mem.u32(extra + at);
                if form != 0 && set.contains(&e.mem.u32(form + FORM_ID)) {
                    return true;
                }
            }
        }
        false
    }
}

/// `TESObjectREFR::IsReferenceFormType`.
fn is_reference_type(kind: u8) -> bool {
    (REFERENCE_FIRST..=REFERENCE_LAST).contains(&kind) || kind == CONTINUOUS_BEAM
}

/// A registered callback (`EventBase`): its script, user flags, removal mark and filter (none
/// for an event without filters).
#[derive(Clone, Debug)]
struct Callback {
    script: u32,
    user_flags: u16,
    deleted: bool,
    filter: Option<Arc<Filter>>,
}

/// One event's callbacks (`kCallbacks`) and queue (`kEventAddQueue`).
#[derive(Default)]
struct List {
    callbacks: Vec<Callback>,
    queue: Vec<Callback>,
}

/// Every event's lists: the game's, one for every thread's engine (JG's globals, its queue lock).
#[derive(Default)]
struct Events(Arc<Mutex<[List; 8]>>);

fn lists(e: &Engine) -> Option<Arc<Mutex<[List; 8]>>> {
    e.ext_get::<Events>().map(|s| s.0.clone())
}

fn lock(lists: &Mutex<[List; 8]>) -> MutexGuard<'_, [List; 8]> {
    lists.lock().unwrap_or_else(|p| p.into_inner())
}

/// What a dispatch goes through: the event's callbacks as they are now (a script it calls may
/// register or remove, which waits for the next update anyway).
fn callbacks(e: &Engine, event: Event) -> Vec<Callback> {
    match lists(e) {
        Some(l) => lock(&l)[event as usize].callbacks.clone(),
        None => Vec::new(),
    }
}

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/events/EventFramework.cpp:
// EventInformation::RegisterEvent.
/// Queues `script` for `event` with the filter made from `words` (as many as the event has
/// filters) and `user_flags`, unless a callback or queued one of the same script has the same
/// filter words (any one, for an event without filters).
pub fn register(e: &mut Engine, event: Event, script: u32, words: &[u32], user_flags: u32) {
    let Some(lists) = lists(e) else {
        return;
    };
    let (count, kind) = event.filters();
    {
        let l = lock(&lists);
        let list = &l[event as usize];
        for cb in list.callbacks.iter().chain(&list.queue) {
            if cb.script != script {
                continue;
            }
            let Some(filter) = &cb.filter else {
                return;
            };
            if filter.words[..] == words[..count] {
                return;
            }
        }
    }
    nvse::lambda::save_variables(e, script);
    let filter = (count != 0).then(|| Arc::new(Filter::new(e, kind, &words[..count])));
    lock(&lists)[event as usize].queue.push(Callback {
        script,
        user_flags: user_flags as u16,
        deleted: false,
        filter,
    });
}

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/events/EventFramework.cpp:
// EventInformation::RemoveEvent.
/// Marks each callback of `script` whose filter words are `words` (every one, for an event
/// without filters); the queue is not looked at.
pub fn remove(e: &mut Engine, event: Event, script: u32, words: &[u32]) {
    let Some(lists) = lists(e) else {
        return;
    };
    let mut l = lock(&lists);
    for cb in l[event as usize].callbacks.iter_mut() {
        if cb.script != script {
            continue;
        }
        let skip = cb
            .filter
            .as_ref()
            .is_some_and(|f| f.words[..] != words[..f.words.len()]);
        if !skip {
            cb.deleted = true;
        }
    }
}

/// JohnnyGuitar's `Register`: [`register`] when `toggle`, else [`remove`].
pub fn set(e: &mut Engine, event: Event, script: u32, words: &[u32], toggle: bool, flags: u32) {
    if toggle {
        register(e, event, script, words, flags);
    } else {
        remove(e, event, script, words);
    }
}

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/events/JohnnyEvents.cpp: Update
// (`AddQueuedEvents`, `DeleteEvents`).
/// At the main loop: each event's queue joins its callbacks, then its marked callbacks leave (and
/// their scripts' lambda variables go).
pub fn update(e: &mut Engine) {
    let Some(lists) = lists(e) else {
        return;
    };
    let mut gone = Vec::new();
    {
        let mut l = lock(&lists);
        for event in Event::ALL {
            let list = &mut l[event as usize];
            let queued = std::mem::take(&mut list.queue);
            list.callbacks.extend(queued);
            list.callbacks.retain(|cb| {
                if cb.deleted {
                    gone.push(cb.script);
                }
                !cb.deleted
            });
        }
    }
    for script in gone {
        nvse::lambda::unsave_variables(e, script);
    }
}

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/events/EventFramework.cpp:
// EventInformation::FlushEventCallbacks.
/// Drops the event's callbacks (their scripts' lambda variables go); its queue stays.
pub fn flush(e: &mut Engine, event: Event) {
    let Some(lists) = lists(e) else {
        return;
    };
    let gone = std::mem::take(&mut lock(&lists)[event as usize].callbacks);
    for cb in gone {
        nvse::lambda::unsave_variables(e, cb.script);
    }
}

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/events/JohnnyEvents.cpp: Reset.
/// At a new game and before a load: OnDying's and OnCrosshair's callbacks dropped.
pub fn reset(e: &mut Engine) {
    flush(e, Event::Dying);
    flush(e, Event::Crosshair);
}

/// JohnnyGuitar's listener, for its events: the update at the main loop, the reset at a new game
/// and before a load. Nothing while JohnnyGuitar answers "not installed" (no lists).
pub fn message(e: &mut Engine, m: &nvse::plugins::Message) {
    use nvse::plugins::msg;
    if e.ext_get::<Events>().is_none() {
        return;
    }
    match m.kind {
        msg::MAIN_GAME_LOOP => update(e),
        msg::NEW_GAME | msg::PRE_LOAD_GAME => reset(e),
        _ => {}
    }
}

// ---- the calls ----

/// Calls `script` as a user function with no calling reference and `args` (xNVSE's
/// `CallFunctionAlt`, an `InternalFunctionCaller` with the arguments as raw words).
#[cfg(not(test))]
fn call(e: &mut Engine, script: u32, args: Vec<u32>) {
    nvse::functions::call(e, nvse::functions::Caller::internal(script, 0, 0, args));
}

#[cfg(test)]
thread_local! {
    static CALLS: std::cell::RefCell<Vec<(u32, Vec<u32>)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// The tests' stand-in: the call recorded.
#[cfg(test)]
fn call(_: &mut Engine, script: u32, args: Vec<u32>) {
    CALLS.with(|c| c.borrow_mut().push((script, args)));
}

/// The calls recorded since the last look (script, arguments).
#[cfg(test)]
pub fn calls() -> Vec<(u32, Vec<u32>)> {
    CALLS.with(|c| std::mem::take(&mut *c.borrow_mut()))
}

// ---- the dispatches ----

/// The player (`PlayerCharacter::GetSingleton`, `*011DEA3C`).
pub(crate) const PLAYER: u32 = 0x011d_ea3c;
/// `TESObjectREFR::IsActor` (vtable +0x100), `Actor::lifeState` (+0x108, 1 dying) and the
/// reference's full name (`TESObjectREFR::GetFullName`, `0055D520`, `thiscall`).
const IS_ACTOR_SLOT: u32 = 0x100;
const LIFE_STATE: u32 = 0x108;
const DYING: u32 = 1;
const FULL_NAME: u32 = 0x0055_d520;

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/events/JohnnyEvents.cpp:
// Events::OnRenderGamePreUpdate, OnRenderGameModeUpdate, OnRenderRenderedMenuUpdate.
/// Every callback, with no arguments.
fn render(e: &mut Engine, event: Event) {
    for cb in callbacks(e, event) {
        call(e, cb.script, Vec::new());
    }
}

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/events/JohnnyEvents.cpp: Events::OnDying.
/// A dying actor that is the player or has a name: each callback whose filter has it, with the
/// actor.
fn dying(e: &mut Engine, actor: u32) {
    if actor == 0
        || !e.vcall(actor, IS_ACTOR_SLOT, &[]).bool()
        || e.mem.u32(actor + LIFE_STATE) != DYING
    {
        return;
    }
    if actor != e.mem.u32(PLAYER) {
        let name = e.call(FULL_NAME, &[actor]).u32();
        if name == 0 || e.mem.u8(name) == 0 {
            return;
        }
    }
    for cb in callbacks(e, Event::Dying) {
        if cb.filter.as_ref().is_some_and(|f| f.has_ref(e, 0, actor)) {
            call(e, cb.script, vec![actor]);
        }
    }
}

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/events/JohnnyEvents.cpp:
// Events::OnCrosshair.
/// The reference under the crosshair: each callback whose filter has it (index 0) and its base
/// (index 1), with the reference.
fn crosshair(e: &mut Engine, reference: u32) {
    if reference == 0 {
        return;
    }
    for cb in callbacks(e, Event::Crosshair) {
        let Some(f) = &cb.filter else { continue };
        if f.has_ref(e, 0, reference) {
            let base = e.mem.u32(reference + REF_BASE);
            if f.has_non_ref_form(e, 1, base) {
                call(e, cb.script, vec![reference]);
            }
        }
    }
}

/// `ActorValueOwner::GetActorValueF` (vtable +0xC) and `GetAsForm` (+0x24).
const GET_ACTOR_VALUE_SLOT: u32 = 0xc;
const AS_FORM_SLOT: u32 = 0x24;

/// JohnnyGuitar's `AVChangeMode` on this thread (`thread_local`): "set" while
/// `Actor::SetActorValueF`'s report runs ([`av_set_site`]), else "mod".
#[derive(Default)]
struct AvSetMode(bool);

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/events/JohnnyEvents.cpp:
// Events::OnAVChange.
/// A change of actor value `index` from `previous` by `delta` (to `delta`, in "set" mode): when
/// the owner is a form and the floored value changed, the player's callbacks whose filter has the
/// index, with the index and the previous and new values (floored unless the callback's flag 1;
/// with flag 2 the value the owner now gives, and none when that did not change). An NPC's change
/// calls nothing (its event is not built).
fn av_change(e: &mut Engine, owner: u32, index: u32, previous: f32, delta: f32) {
    let new = if e.ext::<AvSetMode>().0 {
        delta
    } else {
        previous + delta
    };
    let clamped = e.vcall(owner, GET_ACTOR_VALUE_SLOT, &[index]).f32();
    let new_floor = new.floor();
    let clamped_floor = clamped.floor();
    let previous_floor = previous.floor();
    let int = |v: f32| fistp_chop(f64::from(v));
    let form = e.vcall(owner, AS_FORM_SLOT, &[]).u32();
    if form == 0 || int(new_floor) == int(previous_floor) || form != e.mem.u32(PLAYER) {
        return;
    }
    for cb in callbacks(e, Event::ActorValueChange) {
        if !cb.filter.as_ref().is_some_and(|f| f.has_int(1, index)) {
            continue;
        }
        let no_floor = cb.user_flags & 1 != 0;
        let use_clamp = cb.user_flags & 2 != 0;
        let previous_word = if no_floor { previous } else { previous_floor }.to_bits();
        let mut new_word = new_floor.to_bits();
        if use_clamp {
            if int(clamped_floor) == int(previous_floor) {
                continue;
            }
            new_word = if no_floor { clamped } else { clamped_floor }.to_bits();
        } else if no_floor {
            new_word = new.to_bits();
        }
        call(e, cb.script, vec![index, previous_word, new_word]);
    }
}

/// `SleepWaitMenu::isRest` (+0x45).
const IS_REST: u32 = 0x45;

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/events/JohnnyEvents.cpp:
// Events::OnSleepWaitEvent.
/// The sleep/wait menu's button: each callback whose filter has 1 (wait) or 2 (sleep), or 0, with
/// that value.
fn sleep_wait(e: &mut Engine, menu: u32) {
    let value = u32::from(e.mem.u8(menu + IS_REST)) + 1;
    for cb in callbacks(e, Event::SleepWait) {
        if cb
            .filter
            .as_ref()
            .is_some_and(|f| f.has_int(0, value) || f.has_int(0, 0))
        {
            call(e, cb.script, vec![value]);
        }
    }
}

/// `Menu::GetID` (vtable +0x34).
const MENU_ID_SLOT: u32 = 0x34;

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/events/JohnnyEvents.cpp:
// Events::OnKeyboardControllerSelectionChange.
/// The keyboard or controller moved the selection: each callback whose filter has the frontmost
/// menu's id (-1 for none), or 0, with that id.
fn selection_change(e: &mut Engine, menu: u32) {
    let id = if menu != 0 {
        e.vcall(menu, MENU_ID_SLOT, &[]).u32()
    } else {
        u32::MAX
    };
    for cb in callbacks(e, Event::SelectionChange) {
        if cb
            .filter
            .as_ref()
            .is_some_and(|f| f.has_int(0, id) || f.has_int(0, 0))
        {
            call(e, cb.script, vec![id]);
        }
    }
}

// ---- the seams ----

/// The seams (`JohnnyEvents::Hooks::Init`), each with its handler.
const SITES: [(SiteSlot, SiteFn); 9] = [
    (SiteSlot::new(Owner::JohnnyGuitar, 0x0066_ee58), av_site),
    (
        SiteSlot::new(Owner::JohnnyGuitar, 0x0071_5cd5),
        selection_site,
    ),
    (
        SiteSlot::new(Owner::JohnnyGuitar, 0x0071_8059),
        selection_site,
    ),
    (
        SiteSlot::new(Owner::JohnnyGuitar, 0x0077_6010),
        crosshair_site,
    ),
    (
        SiteSlot::new(Owner::JohnnyGuitar, 0x0087_0244),
        game_mode_site,
    ),
    (
        SiteSlot::new(Owner::JohnnyGuitar, 0x0087_02a9),
        rendered_menu_site,
    ),
    (SiteSlot::new(Owner::JohnnyGuitar, 0x0088_0842), av_set_site),
    (SiteSlot::new(Owner::JohnnyGuitar, 0x0089_f49f), dying_site),
    (
        SiteSlot::new(Owner::JohnnyGuitar, 0x0094_3748),
        pre_update_site,
    ),
];

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/events/JohnnyEvents.cpp: Hooks::OnAVChange.
/// After the change report's info lookup found an info (words: the owner, the index, the previous
/// value's and the change's bits): the event. The exe goes on.
fn av_site(e: &mut Engine, w: &[u32]) -> Option<u32> {
    av_change(e, w[0], w[1], f32::from_bits(w[2]), f32::from_bits(w[3]));
    None
}

/// `ActorValueOwner`'s change report (`0066EE50`, `cdecl`: the owner, the index, the previous
/// value, the change, the source).
const AV_CHANGED: u32 = 0x0066_ee50;

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/events/JohnnyEvents.cpp:
// Hooks::OnAVChangeModeSet.
/// `Actor::SetActorValueF`'s change report (words: the report's five): made here in "set" mode.
fn av_set_site(e: &mut Engine, w: &[u32]) -> Option<u32> {
    let previous = std::mem::replace(&mut e.ext::<AvSetMode>().0, true);
    e.call(AV_CHANGED, &[w[0], w[1], w[2], w[3], w[4]]);
    e.ext::<AvSetMode>().0 = previous;
    Some(0)
}

/// `MenuManager`'s instance (`0071E290`, `cdecl`, create), its frontmost menu (`00720E60`,
/// `thiscall`), `InterfaceManager::SetCurrentFocusTarget` (`00715860`, `thiscall`: the manager, the
/// tile, the type, play sounds) and the manager's `activeTileAlt` (+0xBC).
const MENU_MANAGER: u32 = 0x0071_e290;
const FRONTMOST_MENU: u32 = 0x0072_0e60;
const SET_CURRENT_FOCUS_TARGET: u32 = 0x0071_5860;
const ACTIVE_TILE_ALT: u32 = 0xbc;

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/events/JohnnyEvents.cpp:
// Hooks::OnKeyboardControllerSelectionChangeHook::Hook.
/// A focus change (words: the call's four): the frontmost menu taken, the call made, and the event
/// when the target was not already the keyboard's.
fn selection_site(e: &mut Engine, w: &[u32]) -> Option<u32> {
    let manager = e.call(MENU_MANAGER, &args![1u32]).u32();
    let frontmost = e.call(FRONTMOST_MENU, &args![manager]).u32();
    let fire = e.mem.u32(w[0] + ACTIVE_TILE_ALT) != w[1];
    e.call(SET_CURRENT_FOCUS_TARGET, &[w[0], w[1], w[2], w[3]]);
    if fire {
        selection_change(e, frontmost);
    }
    Some(0)
}

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/events/JohnnyEvents.cpp:
// Hooks::OnCrosshair.
/// Before the crosshair reference's target type (words: the reference): the event.
fn crosshair_site(e: &mut Engine, w: &[u32]) -> Option<u32> {
    crosshair(e, w[0]);
    None
}

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/events/JohnnyEvents.cpp:
// Hooks::OnRenderGameModeUpdate.
fn game_mode_site(e: &mut Engine, _: &[u32]) -> Option<u32> {
    render(e, Event::RenderGameMode);
    None
}

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/events/JohnnyEvents.cpp:
// Hooks::OnRenderRenderedMenuUpdate.
fn rendered_menu_site(e: &mut Engine, _: &[u32]) -> Option<u32> {
    render(e, Event::RenderMenu);
    None
}

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/events/JohnnyEvents.cpp:
// Hooks::OnRenderGamePreUpdate.
fn pre_update_site(e: &mut Engine, _: &[u32]) -> Option<u32> {
    render(e, Event::RenderPre);
    None
}

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/events/JohnnyEvents.cpp: Hooks::OnDying.
/// Before `Actor::Kill`'s last sound handle destructor (words: the actor): the event.
fn dying_site(e: &mut Engine, w: &[u32]) -> Option<u32> {
    dying(e, w[0]);
    None
}

/// `SleepWaitMenu`'s click handler slot (vtable `010763AC` +0xC) and JG's routine for it.
pub const SLEEP_WAIT_CLICK_SLOT: u32 = 0x0107_63b8;
pub const SLEEP_WAIT_CLICK: u32 = crate::ROUTINES + 0x100;
/// The button that fires the event.
const SLEEP_WAIT_BUTTON: u32 = 4;

/// The handler the slot held at the install, read lock-free by every thread's engine.
#[derive(Default)]
struct SleepWaitOriginal(std::sync::atomic::AtomicU32);

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/events/JohnnyEvents.cpp:
// Hooks::OnSleepWaitEvent.
/// The click handler (`thiscall`: the menu, the tile id, the tile): the slot's own first, then the
/// event for tile 4.
fn sleep_wait_click(e: &mut Engine, w: &[u32]) -> Ret {
    let original = e
        .ext_free::<SleepWaitOriginal>()
        .0
        .load(std::sync::atomic::Ordering::Acquire);
    e.call(original, &[w[0], w[1], w[2]]);
    if w[1] == SLEEP_WAIT_BUTTON {
        sleep_wait(e, w[0]);
    }
    Ret::default()
}

// Translated from JohnnyGuitar NVSE 5.28 (c87905e), JG/events/JohnnyEvents.cpp: Init (the events
// built and their hooks).
/// While JohnnyGuitar answers "installed": the lists, the seams and their flag, the sleep/wait
/// menu's click handler, and the main loop's message.
pub fn install(e: &mut Engine) {
    // Made before the threads start: every thread's engine shares them.
    e.ext_free::<Events>();
    e.ext_free::<SleepWaitOriginal>();
    for (slot, handler) in SITES {
        e.on_site(slot, handler);
    }
    e.set_jg_events(true);
    // nv-rs's own: an engine without the exe's data (a test's) has no vtable there.
    if e.mem.is_mapped(SLEEP_WAIT_CLICK_SLOT) {
        let own = e.mem.u32(SLEEP_WAIT_CLICK_SLOT);
        e.ext_free::<SleepWaitOriginal>()
            .0
            .store(own, std::sync::atomic::Ordering::Release);
        e.register(SLEEP_WAIT_CLICK, sleep_wait_click);
        e.mem.set_u32(SLEEP_WAIT_CLICK_SLOT, SLEEP_WAIT_CLICK);
    }
    nvse::plugins::listen_per_frame(e);
}
