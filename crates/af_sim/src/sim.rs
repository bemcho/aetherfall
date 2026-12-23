//! Match construction, command application and the deterministic tick.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    hash::{Hash, Hasher},
};

use crate::{
    AnchorId, AnchorPart, IslandId, IslandKind, Layer, Len, Pos3, Seat, SquadId, Tick, aether,
    body::Body,
    combat::{Cover, cover_of},
    command::{Action, Command, Refusal, apply_commands, check_action},
    data::{CapRules, GameData, TideRules},
    economy::Player,
    event::{LossCause, SimEvent},
    fall::{
        Destroyed, Destruction, damageable, hit_target, phase_destruction, phase_falls,
        place_island, remove_section, squad_section,
    },
    grid::Grid,
    hash::Fnv64,
    hp, hp_per_tick,
    map::{
        Anchor, Island, Lip, Outcrop, Pillar, Section, Socket, SocketPair, Vein, bridge_pairs,
        build,
    },
    movement::{self, Route},
    outcome::{self, Outcome},
    seconds,
    squad::{Dest, Order, Place, Squad, Target, remove_squad},
    tide,
    trace::{Ending, MatchSetup, ScriptedHit, SquadSpawn},
};

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SetupError {
    pub message: String,
}

impl fmt::Display for SetupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for SetupError {}

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) struct MatchState {
    pub(crate) tick: Tick,
    seed: u64,
    next_id: u32,
    pub(crate) islands: Vec<Island>,
    pub(crate) grids: Vec<[Grid; 2]>,
    pub(crate) squads: BTreeMap<SquadId, Squad>,
    pub(crate) routes: BTreeMap<SquadId, Route>,
    pub(crate) sections: Vec<Section>,
    pub(crate) anchors: Vec<Anchor>,
    pub(crate) pillars: Vec<Pillar>,
    pub(crate) veins: Vec<Vein>,
    pub(crate) sockets: Vec<Socket>,
    pub(crate) lips: Vec<Lip>,
    pub(crate) outcrops: Vec<Outcrop>,
    pub(crate) pairs: Vec<SocketPair>,
    pub(crate) destruction: Vec<Destruction>,
    pub(crate) players: [Player; 2],
    /// The scenario's scripted hits, read by phase 3.
    pub(crate) hits: Vec<ScriptedHit>,
    pub(crate) visible: [BTreeSet<SquadId>; 2],
    /// The tick on which time is up, in a match that has an ending.
    pub(crate) deadline: Option<Tick>,
    pub(crate) outcome: Option<Outcome>,
}

pub struct Sim {
    data: GameData,
    pub(crate) state: MatchState,
    events: Vec<SimEvent>,
}

impl Sim {
    pub fn new(data: GameData, setup: &MatchSetup) -> Result<Sim, SetupError> {
        let map = build(&data).map_err(|error| SetupError {
            message: error.to_string(),
        })?;
        let pairs = bridge_pairs(&map.islands, &map.sockets, &data.balance.bridge);
        let mut state = MatchState {
            tick: setup.scenario.start_tick,
            seed: setup.seed,
            next_id: 1,
            islands: map.islands,
            grids: map.grids,
            squads: BTreeMap::new(),
            routes: BTreeMap::new(),
            sections: map.sections,
            anchors: map.anchors,
            pillars: map.pillars,
            veins: map.veins,
            sockets: map.sockets,
            lips: map.lips,
            outcrops: map.outcrops,
            pairs,
            destruction: Vec::new(),
            players: Seat::BOTH.map(|seat| start_player(&data, seat, setup.scenario.aether)),
            hits: Vec::new(),
            visible: Default::default(),
            deadline: setup
                .scenario
                .ending
                .map(|ending| deadline(setup.scenario.start_tick, ending))
                .transpose()?,
            outcome: None,
        };
        for (index, spawn) in setup.scenario.squads.iter().enumerate() {
            spawn_squad(&mut state, &data, spawn).map_err(|why| SetupError {
                message: format!("squads[{index}]: {why}"),
            })?;
        }
        for (index, hit) in setup.scenario.hits.iter().enumerate() {
            check_hit(&state, hit).map_err(|why| SetupError {
                message: format!("hits[{index}]: {why}"),
            })?;
        }
        state.hits.clone_from(&setup.scenario.hits);
        for (index, &(anchor, seat)) in setup.scenario.holders.iter().enumerate() {
            set_holder(&mut state, anchor, seat).map_err(|why| SetupError {
                message: format!("holders[{index}]: {why}"),
            })?;
        }
        Ok(Self {
            data,
            state,
            events: Vec::new(),
        })
    }

    /// Advances one tick. Once the match has ended it only clears the events.
    pub fn step(&mut self, commands: &[Command]) {
        self.events.clear();
        if self.state.outcome.is_some() {
            return;
        }
        phase_destruction(&mut self.state, &self.data, &mut self.events);
        apply_commands(&mut self.state, &self.data, &mut self.events, commands);
        phase_hits(&mut self.state, &self.data, &mut self.events);
        phase_tide(&mut self.state, &self.data, &mut self.events);
        crate::vision::update_visible(&mut self.state, &self.data);
        crate::combat::retarget(&mut self.state, &self.data);
        movement::move_squads(&mut self.state, &self.data);
        crate::combat::fire(&mut self.state, &self.data, &mut self.events);
        phase_bodies(&mut self.state, &self.data);
        phase_falls(&mut self.state, &self.data, &mut self.events);
        outcome::phase_outcome(&mut self.state, &self.data, &mut self.events);
        self.state.tick = self.state.tick.saturating_add(1);
    }

    /// How the match ended; `None` while it runs.
    pub fn outcome(&self) -> Option<&Outcome> {
        self.state.outcome.as_ref()
    }

    /// The Aether cost of the seat's living squads.
    pub fn standing(&self, seat: Seat) -> i32 {
        outcome::standing(&self.state, &self.data, seat)
    }

    pub fn tick(&self) -> Tick {
        self.state.tick
    }

    pub fn data(&self) -> &GameData {
        &self.data
    }

    pub fn events(&self) -> &[SimEvent] {
        &self.events
    }

    pub fn state_hash(&self) -> u64 {
        let mut hasher = Fnv64::default();
        self.state.hash(&mut hasher);
        hasher.finish()
    }

    pub fn check(&self, seat: Seat, action: &Action) -> Result<(), Refusal> {
        check_action(&self.state, &self.data, seat, action)
    }

    pub fn islands(&self) -> &[Island] {
        &self.state.islands
    }

    pub fn grid(&self, island: IslandId, layer: Layer) -> &Grid {
        &self.state.grids[usize::from(island.0)][layer as usize]
    }

    pub fn sections(&self) -> &[Section] {
        &self.state.sections
    }

    pub fn anchors(&self) -> &[Anchor] {
        &self.state.anchors
    }

    pub fn pillars(&self) -> &[Pillar] {
        &self.state.pillars
    }

    pub fn veins(&self) -> &[Vein] {
        &self.state.veins
    }

    pub fn sockets(&self) -> &[Socket] {
        &self.state.sockets
    }

    pub fn lips(&self) -> &[Lip] {
        &self.state.lips
    }

    pub fn outcrops(&self) -> &[Outcrop] {
        &self.state.outcrops
    }

    /// The bridge placements the socket table allows, computed once at the start.
    pub fn bridge_pairs(&self) -> &[SocketPair] {
        &self.state.pairs
    }

    /// Whether a hit on `target` would change anything now (the seal and Keel gates, a part
    /// already at 0 HP). M3 and M5 read it.
    pub fn damageable(&self, target: &Target) -> bool {
        damageable(&self.state, &self.data, target)
    }

    /// The tide's altitude on the current tick.
    pub fn tide_surface(&self) -> Len {
        tide::surface(&self.data.balance.tide, self.tick())
    }

    pub fn player(&self, seat: Seat) -> &Player {
        &self.state.players[seat.index()]
    }

    pub fn squads(&self) -> impl Iterator<Item = &Squad> {
        self.state.squads.values()
    }

    pub fn squad(&self, id: SquadId) -> Option<&Squad> {
        self.state.squads.get(&id)
    }

    /// Whether `squad` currently has a cell movement route.
    pub fn has_movement_route(&self, squad: SquadId) -> bool {
        self.state.routes.contains_key(&squad)
    }

    pub fn cover(&self, squad: SquadId) -> Cover {
        self.squad(squad)
            .map_or(Cover::None, |s| cover_of(&self.state, &self.data, s))
    }

    pub fn world_pos(&self, squad: &Squad) -> Pos3 {
        world_pos(&self.state, &self.data, squad)
    }
    pub fn sees(&self, seat: Seat, squad: SquadId) -> bool {
        crate::vision::sees(&self.state, seat, squad)
    }
}

pub(crate) fn world_pos(state: &MatchState, data: &GameData, squad: &Squad) -> Pos3 {
    let Place::Ground { island, pos, layer } = squad.place else {
        // M5 fills Span and Transfer
        unreachable!("M1 squads stay on the ground");
    };
    let deck = &state.islands[usize::from(island.0)];
    Pos3 {
        x: deck.centre.x + pos.x,
        y: deck.centre.y + pos.y,
        alt: match layer {
            Layer::Deck => deck.deck_alt,
            Layer::Underside => {
                deck.deck_alt - crate::metres(i64::from(data.balance.fall.underside_drop_m))
            }
        },
    }
}

/// The tick on which a match that started on `start` has run its time.
fn deadline(start: Tick, ending: Ending) -> Result<Tick, SetupError> {
    let refused = |why: &str| SetupError {
        message: format!("ending.time_limit_s: {why}"),
    };
    let limit = ending.time_limit_s;
    if limit == 0 {
        return Err(refused("must be above 0"));
    }
    limit
        .checked_mul(seconds(1))
        .and_then(|ticks| start.checked_add(ticks))
        .ok_or_else(|| refused("ends after the last tick"))
}

/// A seat starts with its flagship's faction and the scenario's Aether, or the balance value.
fn start_player(data: &GameData, seat: Seat, scenario_aether: Option<[i32; 2]>) -> Player {
    let faction = data
        .map
        .islands
        .iter()
        .find(|island| island.home_of == Some(seat))
        .and_then(|island| island.faction)
        .expect("validated flagship");
    let whole = scenario_aether.map_or(data.balance.match_rules.start_aether, |pair| {
        pair[seat.index()]
    });
    Player {
        seat,
        faction,
        aether: aether(i64::from(whole)),
        tier2: false,
        reinforced_pylon: false,
        surrendered: false,
    }
}

fn spawn_squad(state: &mut MatchState, data: &GameData, spawn: &SquadSpawn) -> Result<(), String> {
    let unit = data
        .unit_named(&spawn.unit)
        .ok_or_else(|| format!("unknown unit {:?}", spawn.unit))?;
    let Dest {
        island,
        layer,
        cell,
    } = spawn.at;
    let grids = state
        .grids
        .get_mut(usize::from(island.0))
        .ok_or_else(|| format!("island {} is out of range", island.0))?;
    let grid = &mut grids[layer as usize];
    if !grid.walkable(cell) {
        return Err(format!("cell {cell:?} is outside the grid or unwalkable"));
    }
    if grid.resting(cell).is_some() {
        return Err(format!("cell {cell:?} is already occupied"));
    }

    let id = SquadId(state.next_id);
    state.next_id += 1;
    let def = data.unit(unit);
    let pos = grid.centre(cell);
    grid.set_resting(cell, Some(id));
    state.squads.insert(
        id,
        Squad {
            id,
            seat: spawn.seat,
            unit,
            hp: hp(i64::from(def.soldiers) * i64::from(def.soldier_hp)),
            place: Place::Ground { island, layer, pos },
            order: Order::Idle,
            step_carry: 0,
            still_ticks: 0,
            accumulator: 0,
            suppression: 0,
            last_fired_on: 0,
            target: None,
        },
    );
    Ok(())
}

/// A scenario can hand an anchor to a seat, except a flagship's, which is always its home's.
fn set_holder(state: &mut MatchState, anchor: AnchorId, seat: Seat) -> Result<(), String> {
    let anchor = state
        .anchors
        .get_mut(usize::from(anchor.0))
        .ok_or_else(|| format!("{anchor:?} does not exist"))?;
    if state.islands[usize::from(anchor.island.0)].kind == IslandKind::Flagship {
        return Err(format!("{:?} is on a flagship island", anchor.id));
    }
    anchor.holder = Some(seat);
    Ok(())
}

/// A scripted hit must name a Pylon, Core or pillar that exists, for damage above 0.
fn check_hit(state: &MatchState, hit: &ScriptedHit) -> Result<(), String> {
    let exists = match hit.target {
        Target::Pylon(id) | Target::Core(id) => usize::from(id.0) < state.anchors.len(),
        Target::Pillar(id) => usize::from(id.0) < state.pillars.len(),
        other => return Err(format!("{other:?} cannot be hit by a script")),
    };
    if !exists {
        return Err(format!("{:?} does not exist", hit.target));
    }
    if hit.hp <= 0 {
        return Err(format!("hp {} is not positive", hit.hp));
    }
    Ok(())
}

/// Phase 3: the scenario's hits for this tick, in file order, through the one damage path.
fn phase_hits(state: &mut MatchState, data: &GameData, events: &mut Vec<SimEvent>) {
    let due: Vec<ScriptedHit> = state
        .hits
        .iter()
        .filter(|hit| hit.tick == state.tick)
        .copied()
        .collect();
    for hit in due {
        hit_target(state, data, events, hit.target, hp(hit.hp.into()), hit.by);
    }
}

/// Phase 12: pending pools drain, and losses from damage are queued for the next tick.
fn phase_bodies(state: &mut MatchState, data: &GameData) {
    let caps = &data.balance.caps;
    let MatchState {
        anchors,
        pillars,
        squads,
        grids,
        islands,
        lips,
        destruction,
        ..
    } = state;
    for anchor in anchors {
        let (id, section) = (anchor.id, anchor.section);
        for (part, body) in [
            (AnchorPart::Pylon, &mut anchor.pylon),
            (AnchorPart::Core, &mut anchor.core),
        ] {
            if drain_until_dead(body, caps) {
                destruction.push(Destruction {
                    section,
                    what: Destroyed::AnchorPart(id, part),
                });
            }
        }
    }
    for pillar in pillars {
        if drain_until_dead(&mut pillar.body, caps) {
            destruction.push(Destruction {
                section: pillar.section,
                what: Destroyed::Pillar(pillar.id),
            });
        }
    }
    for squad in squads.values().filter(|squad| squad.hp == 0) {
        if destruction
            .iter()
            .any(|entry| matches!(entry.what, Destroyed::Squad(id, _) if id == squad.id))
        {
            continue;
        }
        let section = squad_section(grids, islands, lips, &squad.place)
            .expect("a squad on an island is on one of its sections");
        destruction.push(Destruction {
            section,
            what: Destroyed::Squad(squad.id, LossCause::Combat),
        });
    }
}

/// Drains the body and tells whether it reached 0 HP just now.
fn drain_until_dead(body: &mut Body, caps: &CapRules) -> bool {
    let was_alive = body.alive();
    body.drain(caps);
    was_alive && !body.alive()
}

/// Phase 4: each island's flood and seal flags follow the tide, and a flooded island hurts the
/// squads on it. Islands go in ID order.
fn phase_tide(state: &mut MatchState, data: &GameData, events: &mut Vec<SimEvent>) {
    for index in 0..state.islands.len() {
        if state.islands[index].swallowed {
            continue;
        }
        let island = update_tide_flags(
            &mut state.islands[index],
            &data.balance.tide,
            state.tick,
            events,
        );
        if island.seal_started {
            empty_pending_pools(state, island.id);
        }
        if !island.flooded {
            continue;
        }
        if state.islands[index].flooded_ticks == data.balance.tide.swallow_ticks {
            swallow_island(state, events, island.id);
        } else {
            flood_damage(state, data, island.id);
        }
    }
}

/// Req 19: the island, both its sections and every squad on it go, flood immune or not
/// (L2777). The squads go at once, not through the queue: every cell is removed, and a squad
/// left on a removed cell would have no free cell to be put on.
fn swallow_island(state: &mut MatchState, events: &mut Vec<SimEvent>, id: IslandId) {
    let island = &mut state.islands[usize::from(id.0)];
    island.swallowed = true;
    island.flooded = false;
    island.sealed = false;
    for section in island.sections {
        remove_section(state, events, section);
    }
    let lost: Vec<SquadId> = state
        .squads
        .values()
        .filter(|squad| place_island(&squad.place) == Some(id))
        .map(|squad| squad.id)
        .collect();
    for squad in lost {
        remove_squad(state, events, squad, LossCause::Swallow);
    }
    events.push(SimEvent::IslandSwallowed { island: id });
}

struct TideStep {
    id: IslandId,
    flooded: bool,
    seal_started: bool,
}

/// Sets `sealed`, `flooded` and `flooded_ticks` and raises the changes in the order
/// `SealStarted`, `FloodStarted`, `FloodEnded`, `SealEnded`.
fn update_tide_flags(
    island: &mut Island,
    tide: &TideRules,
    tick: Tick,
    events: &mut Vec<SimEvent>,
) -> TideStep {
    let id = island.id;
    let sealed = tide::sealed(tide, island.deck_alt, tick);
    let flooded = tide::flooded(tide, island.deck_alt, tick);
    let changes = [
        (
            sealed && !island.sealed,
            SimEvent::SealStarted { island: id },
        ),
        (
            flooded && !island.flooded,
            SimEvent::FloodStarted { island: id },
        ),
        (
            !flooded && island.flooded,
            SimEvent::FloodEnded { island: id },
        ),
        (!sealed && island.sealed, SimEvent::SealEnded { island: id }),
    ];
    events.extend(
        changes
            .into_iter()
            .filter(|(changed, _)| *changed)
            .map(|(_, event)| event),
    );
    let seal_started = sealed && !island.sealed;
    island.sealed = sealed;
    island.flooded = flooded;
    island.flooded_ticks = if flooded { island.flooded_ticks + 1 } else { 0 };
    TideStep {
        id,
        flooded,
        seal_started,
    }
}

/// A seal drops what the Pylons, Cores and pillars of the island had still to lose (AC26).
fn empty_pending_pools(state: &mut MatchState, island: IslandId) {
    let anchors = state.anchors.iter_mut().filter(|a| a.island == island);
    for anchor in anchors {
        anchor.pylon.pending = 0;
        anchor.core.pending = 0;
    }
    for pillar in state.pillars.iter_mut().filter(|p| p.island == island) {
        pillar.body.pending = 0;
    }
}

/// Flat, untyped and never capped (Req 18). A squad that reaches 0 is queued once.
fn flood_damage(state: &mut MatchState, data: &GameData, island: IslandId) {
    let damage = hp_per_tick(data.balance.tide.flood_hp_per_s.into());
    let MatchState {
        squads,
        grids,
        islands,
        lips,
        destruction,
        ..
    } = state;
    for squad in squads.values_mut() {
        let hurt = place_island(&squad.place) == Some(island)
            && squad.hp > 0
            && !data.unit(squad.unit).flood_immune;
        if !hurt {
            continue;
        }
        squad.hp = (squad.hp - damage).max(0);
        if squad.hp == 0 {
            let section = squad_section(grids, islands, lips, &squad.place)
                .expect("a squad on an island is on one of its sections");
            destruction.push(Destruction {
                section,
                what: Destroyed::Squad(squad.id, LossCause::Flood),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_accumulator_fills_at_the_fire_rate_and_holds_at_full() {
        use crate::testkit::{BELLWETHER, run, staged};
        let (mut sim, ids) =
            staged(&[(Seat::West, "Bulwark Squad", BELLWETHER, Layer::Deck, 10, 37)]); // fire_rate_pm 900
        run(&mut sim, &[], 21); // 22 steps
        assert_eq!(sim.squad(ids[0]).unwrap().accumulator, 19_800);
        run(&mut sim, &[], 22);
        assert_eq!(sim.squad(ids[0]).unwrap().accumulator, 20_000); // 20,700 held at full
    }

    #[test]
    fn a_scenario_squad_may_start_on_the_underside() {
        use crate::testkit::{BELLWETHER, staged};
        let (sim, ids) = staged(&[(
            Seat::West,
            "Salvage Crew",
            BELLWETHER,
            Layer::Underside,
            20,
            37,
        )]);
        let grid = sim.grid(BELLWETHER, Layer::Underside);
        let cell = Cell { col: 20, row: 37 };
        assert_eq!(
            sim.squad(ids[0]).unwrap().place,
            Place::Ground {
                island: BELLWETHER,
                layer: Layer::Underside,
                pos: grid.centre(cell)
            }
        );
        assert_eq!(grid.resting(cell), Some(ids[0]));
    }
    use super::*;
    use crate::{BridgeId, Cell, Faction, UnitTypeId, aether, metres, trace::Scenario};

    const STILLHOLD: IslandId = IslandId(0);
    const START: Cell = Cell { col: 64, row: 64 };

    #[test]
    fn task_1b_types_with_copy_fields_are_copy() {
        fn require_copy<T: Copy>() {}

        require_copy::<Body>();
        require_copy::<Anchor>();
        require_copy::<Pillar>();
        require_copy::<Player>();
        require_copy::<SimEvent>();
        require_copy::<Destruction>();
        require_copy::<Destroyed>();
        require_copy::<ScriptedHit>();
    }

    fn setup_from(text: &str) -> MatchSetup {
        MatchSetup {
            seed: 1,
            scenario: ron::from_str(text).unwrap(),
        }
    }

    fn skeleton_setup() -> MatchSetup {
        setup_from(include_str!("../../../data/scenarios/skeleton.ron"))
    }

    fn skeleton() -> Sim {
        Sim::new(GameData::builtin(), &skeleton_setup()).unwrap()
    }

    fn dest(cell: Cell) -> Dest {
        Dest {
            island: STILLHOLD,
            layer: Layer::Deck,
            cell,
        }
    }

    fn move_to(squads: Vec<SquadId>, to: Dest) -> Action {
        Action::Move {
            squads,
            to,
            attack: false,
        }
    }

    #[test]
    fn the_skeleton_scenario_puts_one_bulwark_squad_on_stillhold() {
        let sim = skeleton();
        let squad = sim.squad(SquadId(1)).unwrap();
        assert_eq!(
            (squad.seat, squad.unit, squad.hp, squad.order),
            (Seat::West, UnitTypeId(0), hp(700), Order::Idle)
        ); // L3018
        assert_eq!(squad.living(sim.data().unit(squad.unit)), 5);
        assert_eq!(
            sim.world_pos(squad),
            Pos3 {
                x: metres(-601),
                y: metres(-1),
                alt: metres(460)
            }
        );
        let deck = sim.grid(STILLHOLD, Layer::Deck);
        let underside = sim.grid(STILLHOLD, Layer::Underside);
        assert_eq!(
            (deck.cols(), deck.rows()),
            (underside.cols(), underside.rows())
        );
        assert_eq!(deck.resting(START), Some(SquadId(1)));
        assert_eq!(underside.resting(START), None);
        assert_eq!(
            (sim.tick(), sim.islands().len(), sim.squads().count()),
            (0, 7, 1)
        );
    }

    #[test] // L3927; architecture 3.12: Scenario::aether is applied from M2
    fn players_start_with_the_balance_aether_or_the_scenarios() {
        let setup = |scenario| MatchSetup { seed: 1, scenario };
        let s = Sim::new(GameData::builtin(), &setup(Scenario::default())).unwrap();
        assert_eq!(
            (s.player(Seat::West).aether, s.player(Seat::East).aether),
            (aether(300), aether(300))
        );
        assert_eq!(
            (s.player(Seat::West).faction, s.player(Seat::East).faction),
            (Faction::Ironcrown, Faction::Tidewardens)
        );
        assert_eq!(
            (
                s.islands()[0].owner,
                s.islands()[5].owner,
                s.islands()[6].owner
            ),
            (Some(Seat::West), Some(Seat::East), None)
        );
        let s = Sim::new(
            GameData::builtin(),
            &setup(Scenario {
                aether: Some([500, 40]),
                ..Default::default()
            }),
        )
        .unwrap();
        assert_eq!(
            (s.player(Seat::West).aether, s.player(Seat::East).aether),
            (aether(500), aether(40))
        );
    }

    #[test]
    fn living_soldiers_round_up() {
        let sim = skeleton();
        let mut squad = sim.squad(SquadId(1)).unwrap().clone();
        let unit = sim.data().unit(squad.unit);
        for (pool, living) in [(700_000, 5), (560_001, 5), (560_000, 4), (1, 1), (0, 0)] {
            squad.hp = pool;
            assert_eq!(squad.living(unit), living);
        }
    }

    #[test]
    fn a_step_advances_the_clock_by_one_tick() {
        let mut sim = skeleton();
        sim.step(&[]);
        sim.step(&[]);
        assert_eq!(sim.tick(), 2);
    }

    #[test]
    fn a_scenario_can_start_late() {
        let scenario: Scenario = ron::from_str("(start_tick: 600)").unwrap();
        let sim = Sim::new(GameData::builtin(), &MatchSetup { seed: 1, scenario }).unwrap();
        assert_eq!(sim.tick(), 600);
    }

    fn setup_error(setup: &MatchSetup) -> String {
        Sim::new(GameData::builtin(), setup).err().unwrap().message
    }

    #[test]
    fn a_time_limit_that_cannot_end_a_match_is_refused_by_name() {
        for (start_tick, time_limit_s) in [(0, 0), (0, u32::MAX), (Tick::MAX - 19, 1)] {
            let mut setup = skeleton_setup();
            setup.scenario.start_tick = start_tick;
            setup.scenario.ending = Some(Ending { time_limit_s });
            let message = setup_error(&setup);
            assert!(message.contains("ending.time_limit_s"), "{message}");
        }
    }

    #[test]
    fn a_time_limit_may_end_on_the_last_tick() {
        let mut setup = skeleton_setup();
        setup.scenario.start_tick = Tick::MAX - 20;
        setup.scenario.ending = Some(Ending { time_limit_s: 1 });
        assert!(Sim::new(GameData::builtin(), &setup).is_ok());
    }

    #[test]
    fn a_scenario_with_an_unknown_unit_names_it() {
        let mut setup = skeleton_setup();
        let spawn = setup.scenario.squads[0].clone();
        setup.scenario.squads[0].unit = "Line Rifle Squad".to_owned();
        let message = setup_error(&setup);
        assert!(
            message.contains("squads[0]") && message.contains("Line Rifle Squad"),
            "{message}"
        );

        for (at, field) in [
            (dest(Cell { col: 130, row: 0 }), "cell"),
            (
                Dest {
                    island: IslandId(7),
                    ..spawn.at
                },
                "island",
            ),
        ] {
            setup.scenario.squads[0] = SquadSpawn {
                at,
                ..spawn.clone()
            };
            let message = setup_error(&setup);
            assert!(
                message.contains("squads[0]") && message.contains(field),
                "{message}"
            );
        }

        setup.scenario.squads = vec![spawn.clone(), spawn];
        assert!(setup_error(&setup).contains("squads[1]"));
    }

    #[test]
    fn a_bad_command_is_refused_and_changes_nothing() {
        let mut setup = skeleton_setup();
        let goal = dest(Cell { col: 70, row: 70 });
        setup.scenario.squads.push(SquadSpawn {
            seat: Seat::East,
            unit: "Tideline Skirmishers".to_owned(),
            at: goal,
        });
        let west = vec![SquadId(1)];
        for (action, reason) in [
            (move_to(vec![], goal), Refusal::UnknownId),
            (move_to(vec![SquadId(99)], goal), Refusal::UnknownId),
            (
                move_to(vec![SquadId(1), SquadId(2)], goal),
                Refusal::NotYours,
            ),
            (
                move_to(vec![SquadId(2), SquadId(99)], goal),
                Refusal::NotYours,
            ),
            (
                Action::Stop {
                    squads: vec![SquadId(2)],
                },
                Refusal::NotYours,
            ),
            (
                move_to(
                    west.clone(),
                    Dest {
                        island: IslandId(1),
                        ..goal
                    },
                ),
                Refusal::Unreachable,
            ),
            (
                move_to(
                    west.clone(),
                    Dest {
                        layer: Layer::Underside,
                        ..goal
                    },
                ),
                Refusal::Unreachable,
            ),
            (
                move_to(west, dest(Cell { col: 500, row: 0 })),
                Refusal::Unreachable,
            ),
        ] {
            let mut sim = Sim::new(GameData::builtin(), &setup).unwrap();
            let mut twin = Sim::new(GameData::builtin(), &setup).unwrap();
            sim.step(&[]);
            twin.step(&[]);
            assert_eq!(sim.check(Seat::West, &action), Err(reason));
            sim.step(&[Command {
                tick: 1,
                seat: Seat::West,
                action,
            }]);
            twin.step(&[]);
            assert_eq!(
                sim.events(),
                &[SimEvent::Refused {
                    seat: Seat::West,
                    reason
                }]
            );
            assert_eq!(sim.state_hash(), twin.state_hash());
        }
    }

    #[test]
    fn a_squad_off_the_ground_cannot_be_ordered() {
        let mut sim = skeleton();
        sim.state.squads.get_mut(&SquadId(1)).unwrap().place = Place::Span {
            bridge: BridgeId(1),
            along: 0,
        };
        assert_eq!(
            sim.check(
                Seat::West,
                &Action::Stop {
                    squads: vec![SquadId(1)]
                }
            ),
            Err(Refusal::InTransfer)
        );
    }

    #[test]
    #[should_panic(expected = "M1 squads stay on the ground")]
    fn world_pos_requires_a_ground_squad_in_m1() {
        let sim = skeleton();
        let mut squad = sim.squad(SquadId(1)).unwrap().clone();
        squad.place = Place::Span {
            bridge: BridgeId(1),
            along: 0,
        };
        sim.world_pos(&squad);
    }

    #[test]
    fn a_command_for_another_tick_is_skipped() {
        let mut sim = skeleton();
        let mut twin = skeleton();
        sim.step(&[]);
        twin.step(&[]);
        sim.step(&[Command {
            tick: 5,
            seat: Seat::West,
            action: move_to(vec![SquadId(1)], dest(Cell { col: 74, row: 64 })),
        }]);
        twin.step(&[]);
        assert!(sim.events().is_empty());
        assert_eq!(sim.state_hash(), twin.state_hash());
    }

    #[test]
    fn events_last_one_step() {
        let mut sim = skeleton();
        sim.step(&[Command {
            tick: 0,
            seat: Seat::West,
            action: Action::Stop { squads: vec![] },
        }]);
        assert_eq!(sim.events().len(), 1);
        sim.step(&[]);
        assert!(sim.events().is_empty());
    }

    #[test]
    fn the_same_commands_give_the_same_hash() {
        let mut sim = skeleton();
        let mut twin = skeleton();
        let mut setup = skeleton_setup();
        setup.seed += 1;
        let mut different_seed = Sim::new(GameData::builtin(), &setup).unwrap();
        let commands = [Command {
            tick: 1,
            seat: Seat::West,
            action: move_to(vec![SquadId(1)], dest(Cell { col: 74, row: 64 })),
        }];
        for current in [&mut sim, &mut twin, &mut different_seed] {
            for _ in 0..3 {
                current.step(&commands);
            }
        }
        assert_eq!(sim.state_hash(), twin.state_hash());
        assert_ne!(sim.state_hash(), different_seed.state_hash());
    }
}

#[cfg(test)]
mod tide_tests {
    use crate::{
        Cell, IslandId, Layer, LossCause, Seat, SectionId, SimEvent, SquadId,
        data::GameData,
        hp,
        testkit::{run_to, sim, sim_with, spawn, step_on},
        trace::Scenario,
    };

    #[test] // Req 18, Req 20: 1,099 ticks x 500 = 549.5 HP
    fn a_bulwark_squad_left_on_the_sink_loses_549_5_hp_in_one_flood() {
        let mut s = sim(Scenario {
            squads: vec![spawn(Seat::West, "Bulwark Squad", 6, 20, 10)],
            ..Default::default()
        });
        let id = s.squads().next().unwrap().id;
        assert_eq!(
            step_on(&mut s, 3_351),
            [SimEvent::FloodStarted {
                island: IslandId(6)
            }]
        );
        assert_eq!(s.squad(id).unwrap().hp, hp(700) - 500);
        assert_eq!(
            step_on(&mut s, 4_450),
            [SimEvent::FloodEnded {
                island: IslandId(6)
            }]
        );
        assert_eq!(s.squad(id).unwrap().hp, 150_500);
        run_to(&mut s, 7_200);
        assert_eq!(s.squad(id).unwrap().hp, 150_500);
    }

    #[test] // Req 18, D5
    fn tidewarden_infantry_take_no_flood_damage() {
        let mut s = sim(Scenario {
            squads: vec![spawn(Seat::East, "Tideline Skirmishers", 6, 20, 10)],
            ..Default::default()
        });
        let id = s.squads().next().unwrap().id;
        run_to(&mut s, 5_000);
        assert_eq!(s.squad(id).unwrap().hp, hp(550));
    }

    #[test] // Req 20: only The Sink floods
    fn no_other_deck_is_ever_flooded_or_sealed() {
        let mut s = sim(Scenario::default());
        for _ in 0..7_200 {
            s.step(&[]);
            assert!(s.islands()[..6].iter().all(|i| !i.flooded && !i.sealed));
        }
    }

    #[test] // Req 21
    fn the_seal_events_come_on_ticks_2150_and_5350_and_the_flags_follow() {
        let mut s = sim(Scenario::default());
        assert_eq!(
            step_on(&mut s, 2_150),
            [SimEvent::SealStarted {
                island: IslandId(6)
            }]
        );
        assert!(s.islands()[6].sealed && !s.islands()[6].flooded);
        run_to(&mut s, 3_400);
        assert_eq!(s.islands()[6].flooded_ticks, 49); // ticks 3,351 to 3,399
        assert_eq!(
            step_on(&mut s, 5_350),
            [SimEvent::SealEnded {
                island: IslandId(6)
            }]
        );
        assert_eq!(s.islands()[6].flooded_ticks, 0);
    }

    #[test] // L3939: the flood kills Shieldline Engineers (500 HP)
    fn a_squad_that_reaches_zero_is_lost_to_the_flood_on_the_next_tick() {
        let mut s = sim(Scenario {
            squads: vec![spawn(Seat::West, "Shieldline Engineers", 6, 20, 10)],
            ..Default::default()
        });
        let id = s.squads().next().unwrap().id;
        // 1,000 flooded ticks: the last is 4,350; the queue is drained on 4,351
        run_to(&mut s, 4_351);
        assert_eq!(s.squad(id).unwrap().hp, 0);
        assert_eq!(
            step_on(&mut s, 4_351),
            [SimEvent::SquadLost {
                squad: id,
                seat: Seat::West,
                cause: LossCause::Flood
            }]
        );
        assert!(s.squad(id).is_none());
        assert!(
            s.grid(IslandId(6), Layer::Deck)
                .resting(Cell { col: 20, row: 10 })
                .is_none()
        );
    }

    #[test] // Req 19, Req 115, E68
    fn a_335_m_deck_is_swallowed_on_its_1200th_flooded_tick_with_everything_on_it() {
        let mut data = GameData::builtin();
        data.map.islands[6].deck_m = 335;
        let mut s = sim_with(
            data,
            Scenario {
                squads: vec![
                    spawn(Seat::West, "Bulwark Squad", 6, 20, 10),
                    spawn(Seat::East, "Tideline Skirmishers", 6, 20, 60),
                ],
                ..Default::default()
            },
        );
        let (bulwark, skirmishers) = (SquadId(1), SquadId(2));
        let events = step_on(&mut s, 4_487); // flooded from 3,288
        assert_eq!(
            events,
            [
                SimEvent::SectionGone {
                    section: SectionId(12)
                },
                SimEvent::SectionGone {
                    section: SectionId(13)
                },
                SimEvent::SquadLost {
                    squad: bulwark,
                    seat: Seat::West,
                    cause: LossCause::Swallow
                },
                SimEvent::SquadLost {
                    squad: skirmishers,
                    seat: Seat::East,
                    cause: LossCause::Swallow
                },
                SimEvent::IslandSwallowed {
                    island: IslandId(6)
                }
            ]
        );
        assert!(s.islands()[6].swallowed && !s.islands()[6].flooded);
        assert!(
            !s.grid(IslandId(6), Layer::Deck)
                .walkable(Cell { col: 20, row: 10 })
        );
        assert_eq!(s.squads().count(), 0);
        assert_eq!(step_on(&mut s, 10_488), []); // nothing floods or seals there again
    }

    #[test] // Req 19, Req 115
    fn a_336_m_deck_and_the_sink_are_never_swallowed() {
        for deck_m in [336, 340] {
            let mut data = GameData::builtin();
            data.map.islands[6].deck_m = deck_m;
            let mut s = sim_with(data, Scenario::default());
            let mut longest = 0;
            for _ in 0..42_000 {
                s.step(&[]);
                longest = longest.max(s.islands()[6].flooded_ticks);
            }
            assert!(!s.islands()[6].swallowed);
            assert_eq!(longest, if deck_m == 336 { 1_199 } else { 1_099 });
        }
    }
}

#[cfg(test)]
mod hit_tests {
    use crate::{
        AnchorId, AnchorPart, PillarId, Seat, SimEvent, SquadId, Target,
        data::GameData,
        fall::keel_open,
        hp,
        map::SectionState,
        sim::Sim,
        testkit::{hits, kill, run_to, sim, step_on},
        trace::{MatchSetup, ScriptedHit},
    };

    #[test] // Req 11, Req 41, Req 43
    fn a_plateau_core_under_scripted_fire_goes_offline_after_40_seconds() {
        let mut s = sim(hits(&[kill(
            Target::Core(AnchorId(4)),
            1600,
            100,
            Seat::West,
        )]));
        run_to(&mut s, 899);
        assert_eq!(s.anchors()[4].core.hp, 2_000);
        assert!(s.anchors()[4].online(s.sections()));
        let events = step_on(&mut s, 900);
        assert!(events.contains(&SimEvent::AnchorOffline {
            anchor: AnchorId(4),
            part: AnchorPart::Core
        }));
        assert!(!s.anchors()[4].online(s.sections()));
        assert_eq!(s.anchors()[4].pylon.hp, hp(1200));
        assert_eq!(s.anchors()[4].holder, None);
    }

    #[test] // Req 41, Req 44: a Pylon kill takes 30 s and only takes its anchor offline
    fn a_pylon_kill_takes_600_ticks_and_starts_no_fall() {
        let mut s = sim(hits(&[kill(
            Target::Pylon(AnchorId(4)),
            1200,
            100,
            Seat::West,
        )]));
        assert_eq!(
            step_on(&mut s, 700),
            [SimEvent::AnchorOffline {
                anchor: AnchorId(4),
                part: AnchorPart::Pylon
            }]
        );
        run_to(&mut s, 2_000);
        assert_eq!(s.sections()[2].state, SectionState::Stable);
        assert_eq!(s.anchors()[4].core.hp, hp(1600));
    }

    #[test] // Req 21, AC26: the seal is judged at the hit's own tick, not the previous one
    fn a_hit_is_gated_by_the_seal_of_its_own_tick_at_both_edges() {
        let hit = |tick, by| ScriptedHit {
            tick,
            target: Target::Pylon(AnchorId(14)),
            hp: 100,
            by,
        };
        // The Sink's seal is in-cycle ticks 2,150 to 5,349.
        let mut s = sim(hits(&[vec![
            hit(2_149, Seat::East),
            hit(2_150, Seat::West),
            hit(5_349, Seat::West),
            hit(5_350, Seat::West),
        ]]));
        let pylon = |s: &Sim| s.anchors()[14].pylon;
        run_to(&mut s, 2_150);
        let (hp_2149, by_2149) = (pylon(&s).hp, pylon(&s).last_hit_by);
        assert_eq!((hp_2149, by_2149), (hp(1200) - 2_000, Some(Seat::East)));
        run_to(&mut s, 2_151); // sealed from 2,150: the hit is discarded, not even attributed
        assert_eq!((pylon(&s).hp, pylon(&s).last_hit_by), (hp_2149, by_2149));
        run_to(&mut s, 5_350);
        assert_eq!((pylon(&s).hp, pylon(&s).last_hit_by), (hp_2149, by_2149));
        run_to(&mut s, 5_351); // dry from 5,350: the hit lands
        assert_eq!(
            (pylon(&s).hp, pylon(&s).last_hit_by),
            (hp_2149 - 2_000, Some(Seat::West))
        );
    }

    #[test] // Req 21, AC26; Review Focus 2
    fn hits_on_a_sealed_deck_are_discarded_and_its_pools_are_emptied_when_the_seal_starts() {
        let late = ScriptedHit {
            tick: 2_149,
            target: Target::Core(AnchorId(14)),
            hp: 160,
            by: Seat::West,
        };
        let sealed = [
            Target::Pylon(AnchorId(14)),
            Target::Core(AnchorId(15)),
            Target::Pillar(PillarId(24)),
        ]
        .map(|target| ScriptedHit {
            tick: 3_000,
            target,
            hp: 100,
            by: Seat::West,
        });
        let mut s = sim(hits(&[vec![late], sealed.to_vec()]));
        run_to(&mut s, 2_151);
        assert_eq!(
            (s.anchors()[14].core.hp, s.anchors()[14].core.pending),
            (hp(1600) - 2_000, 0)
        ); // one drain, then emptied
        assert!(!s.damageable(&Target::Pylon(AnchorId(14))));
        run_to(&mut s, 5_400);
        assert_eq!(s.anchors()[14].pylon.hp, hp(1200));
        assert_eq!(s.anchors()[15].core.hp, hp(1600));
        assert_eq!(s.pillars()[24].body.hp, hp(1600));
        assert!(s.damageable(&Target::Pylon(AnchorId(14)))); // the seal has lifted
    }

    #[test] // Req 45; Review Focus 2
    fn a_flagship_pillar_cannot_be_damaged() {
        let mut s = sim(hits(&[kill(
            Target::Pillar(PillarId(2)),
            1600,
            100,
            Seat::East,
        )]));
        assert!(!s.damageable(&Target::Pillar(PillarId(2))));
        run_to(&mut s, 1_000);
        assert_eq!(s.pillars()[2].body.hp, hp(1600));
    }

    #[test] // Req 45, E40
    fn keel_cores_and_pylons_are_protected_until_both_outer_cores_are_destroyed() {
        let early =
            [Target::Core(AnchorId(10)), Target::Pylon(AnchorId(11))].map(|target| ScriptedHit {
                tick: 100,
                target,
                hp: 160,
                by: Seat::West,
            });
        let mut s = sim(hits(&[
            early.to_vec(),
            kill(Target::Pylon(AnchorId(12)), 1200, 100, Seat::West), // a Pylon kill alone does not open the Keel
            kill(Target::Core(AnchorId(12)), 1600, 1_000, Seat::West),
            kill(Target::Core(AnchorId(13)), 1600, 1_000, Seat::West),
            kill(Target::Core(AnchorId(10)), 2400, 2_000, Seat::West),
        ]));
        run_to(&mut s, 900);
        assert_eq!(
            (s.anchors()[10].core.hp, s.anchors()[11].pylon.hp),
            (hp(2400), hp(1200))
        );
        assert!(!keel_open(&s.islands()[5], s.sections(), s.anchors()));
        run_to(&mut s, 1_801); // both Outer Cores reached 0 on tick 1,799
        assert!(keel_open(&s.islands()[5], s.sections(), s.anchors()));
        let events = step_on(&mut s, 3_200); // 2,000 + 2,400 / 2
        assert!(events.contains(&SimEvent::AnchorOffline {
            anchor: AnchorId(10),
            part: AnchorPart::Core
        }));
        assert_eq!(s.sections()[10].state, SectionState::Stable); // the Keel never starts a countdown
    }

    #[test] // Review Focus 2
    fn a_scenario_hit_that_names_no_existing_part_is_refused_at_setup() {
        for target in [
            Target::Core(AnchorId(16)),
            Target::Pillar(PillarId(28)),
            Target::Squad(SquadId(1)),
        ] {
            let scenario = hits(&[vec![ScriptedHit {
                tick: 5,
                target,
                hp: 10,
                by: Seat::West,
            }]]);
            let error = Sim::new(GameData::builtin(), &MatchSetup { seed: 1, scenario })
                .err()
                .unwrap();
            assert!(error.message.starts_with("hits[0]"), "{}", error.message);
        }
    }

    #[test] // Review Focus 2
    fn hits_on_a_dead_part_change_nothing_and_raise_nothing() {
        let mut s = sim(hits(&[
            kill(Target::Pillar(PillarId(4)), 1600, 100, Seat::West),
            kill(Target::Pillar(PillarId(4)), 1600, 1_000, Seat::East),
        ]));
        run_to(&mut s, 1_000);
        assert!(!s.damageable(&Target::Pillar(PillarId(4))));
        for tick in 1_000..2_000 {
            assert_eq!(step_on(&mut s, tick), []);
        }
        assert_eq!(s.pillars()[4].body.last_hit_by, Some(Seat::West));
    }
}
