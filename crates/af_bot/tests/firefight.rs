//! The scripted opponent against the simulation, on Bellwether.

use af_bot::{Bot, BotRules};
use af_sim::{
    Action, Cell, Command, Dest, Len, Order, Place, Pos2, Seat, Sim, SimEvent, SquadId, TICK_HZ,
    Target, Tick,
    data::GameData,
    metres,
    testkit::{BELLWETHER, spawn},
    trace::{CommandLog, MatchSetup, Scenario, SquadSpawn, assert_lines_match, hash_line, run_log},
};

const FIFTEEN_MINUTES: Tick = 15 * 60 * TICK_HZ;
/// The log holds every order: more than this from one seat is a flood.
const MAX_COMMANDS_PER_MINUTE: usize = 90;

const MORTAR: &str = "Siege Mortar Team";
const MORTAR_MINIMUM_M: i64 = 40;
const BULWARK: &str = "Bulwark Squad";
const BREACHER: &str = "Breacher Squad";
const TIDELINE: &str = "Tideline Skirmishers";
const SALVAGE: &str = "Salvage Crew";
const STORMLANCE: &str = "Stormlance Team";

fn rules() -> BotRules {
    BotRules::builtin().expect("data/bot.ron")
}

fn plateau_firefight() -> Scenario {
    ron::from_str(include_str!(
        "../../../data/scenarios/plateau_firefight.ron"
    ))
    .unwrap()
}

fn on_bellwether(seat: Seat, unit: &str, col: u16, row: u16) -> SquadSpawn {
    spawn(seat, unit, BELLWETHER.0, col, row)
}

fn scenario(squads: Vec<SquadSpawn>) -> Scenario {
    Scenario {
        squads,
        ..Scenario::default()
    }
}

fn dest(col: u16, row: u16) -> Dest {
    Dest {
        island: BELLWETHER,
        layer: af_sim::Layer::Deck,
        cell: Cell { col, row },
    }
}

fn squads_of(action: &Action) -> &[SquadId] {
    match action {
        Action::Move { squads, .. }
        | Action::Attack { squads, .. }
        | Action::Hold { squads }
        | Action::Stop { squads } => squads,
    }
}

/// Ordering a squad that is firing would drop its target; a pinned one is ordered in vain.
fn assert_only_free_squads_are_ordered(sim: &Sim, action: &Action) {
    for &id in squads_of(action) {
        let squad = sim.squad(id).expect("a living squad");
        assert!(
            !squad.pinned(&sim.data().balance.suppression),
            "tick {}: pinned {id:?} was ordered",
            sim.tick()
        );
        assert!(
            !matches!(squad.target, Some(Target::Squad(_))),
            "tick {}: {id:?} was ordered while firing",
            sim.tick()
        );
    }
}

/// A battle in which the seats in `bots` are played by the opponent and the other gives no order.
struct Battle {
    sim: Sim,
    bots: Vec<Bot>,
    log: CommandLog,
    hashes: Vec<String>,
}

impl Battle {
    fn new(scenario: Scenario, seats: &[Seat]) -> Battle {
        Battle::with_data(GameData::builtin(), scenario, seats)
    }

    fn with_data(data: GameData, scenario: Scenario, seats: &[Seat]) -> Battle {
        let setup = MatchSetup { seed: 1, scenario };
        let log = CommandLog::new(data.hash(), setup);
        Battle {
            sim: Sim::new(data, &log.setup).unwrap(),
            bots: seats.iter().map(|&seat| Bot::new(seat, rules())).collect(),
            log,
            hashes: Vec::new(),
        }
    }

    /// Thinks and steps once, as the app does, and returns what the bots ordered.
    fn step(&mut self) -> Vec<Command> {
        let tick = self.sim.tick();
        let delay = self.sim.data().balance.match_rules.input_delay_ticks;
        let cadence = self.sim.data().balance.match_rules.hash_every_ticks;
        let mut ordered = Vec::new();
        for bot in &mut self.bots {
            for action in bot.think(&self.sim) {
                assert_only_free_squads_are_ordered(&self.sim, &action);
                ordered.push(Command {
                    tick: tick + delay,
                    seat: bot.seat(),
                    action,
                });
            }
        }
        for command in &ordered {
            self.log.push(command.clone());
        }
        self.sim.step(self.log.for_tick(tick));
        assert!(
            !self
                .sim
                .events()
                .iter()
                .any(|event| matches!(event, SimEvent::Refused { .. })),
            "tick {tick}: an order was refused: {:?}",
            self.sim.events()
        );
        if self.sim.tick().is_multiple_of(cadence) {
            self.hashes
                .push(hash_line(self.sim.tick(), self.sim.state_hash()));
        }
        ordered
    }

    fn a_side_is_gone(&self) -> bool {
        Seat::BOTH
            .iter()
            .any(|&seat| self.sim.squads().all(|squad| squad.seat != seat))
    }

    fn fight_to_the_end(&mut self) {
        while !self.a_side_is_gone() && self.sim.tick() < FIFTEEN_MINUTES {
            self.step();
        }
        let cadence = self.sim.data().balance.match_rules.hash_every_ticks;
        if !self.sim.tick().is_multiple_of(cadence) {
            self.hashes
                .push(hash_line(self.sim.tick(), self.sim.state_hash()));
        }
    }

    fn assert_ended_with_few_orders_all_accepted(&self, name: &str) {
        let ticks = self.sim.tick();
        assert!(
            self.a_side_is_gone(),
            "{name}: both sides still stand after {ticks} ticks: {:?}",
            self.sim
                .squads()
                .map(|squad| (squad.id, squad.seat, squad.place, squad.order))
                .collect::<Vec<_>>()
        );
        for bot in &self.bots {
            assert_eq!(bot.withheld(), 0, "{name}: {:?}", bot.seat());
            let given = self
                .log
                .commands
                .iter()
                .filter(|command| command.seat == bot.seat())
                .count();
            assert!(given > 0, "{name}: {:?} gave no order", bot.seat());
            assert!(
                given * (60 * TICK_HZ) as usize <= MAX_COMMANDS_PER_MINUTE * ticks as usize,
                "{name}: {:?} gave {given} orders in {ticks} ticks",
                bot.seat()
            );
        }
    }

    fn squad_dist2(&self, a: SquadId, b: SquadId) -> Option<Len> {
        let (a, b) = (self.sim.squad(a)?, self.sim.squad(b)?);
        Some(self.sim.world_pos(a).dist2(self.sim.world_pos(b)))
    }

    fn order_of(&self, id: SquadId) -> Order {
        self.sim.squad(id).expect("a living squad").order
    }
}

#[test]
fn it_brings_an_end_against_a_side_that_never_gives_an_order() {
    for seat in Seat::BOTH {
        let mut battle = Battle::new(plateau_firefight(), &[seat]);
        battle.fight_to_the_end();
        battle.assert_ended_with_few_orders_all_accepted(&format!("{seat:?} against nobody"));
    }
}

#[test]
fn opponent_against_opponent_one_side_is_gone_within_fifteen_minutes() {
    let mut battle = Battle::new(plateau_firefight(), &Seat::BOTH);
    battle.fight_to_the_end();
    battle.assert_ended_with_few_orders_all_accepted("opponent against opponent");
}

#[test]
fn the_same_battle_gives_the_same_orders() {
    let fought = || {
        let mut battle = Battle::new(plateau_firefight(), &Seat::BOTH);
        battle.fight_to_the_end();
        battle
    };
    let (first, second) = (fought(), fought());
    assert_eq!(first.log, second.log);
    assert_eq!(first.hashes, second.hashes);
}

#[test]
fn its_log_replays_to_the_same_hashes_without_it() {
    let mut battle = Battle::new(plateau_firefight(), &Seat::BOTH);
    battle.fight_to_the_end();
    let replayed = run_log(GameData::builtin(), &battle.log, battle.sim.tick());
    assert_lines_match(&battle.hashes, &replayed);
}

#[test]
fn it_thinks_only_on_its_ticks() {
    let mut battle = Battle::new(plateau_firefight(), &[]);
    let mut bot = Bot::new(Seat::West, rules());
    for _ in 0..=10 {
        let tick = battle.sim.tick();
        let orders = bot.think(&battle.sim);
        if !tick.is_multiple_of(rules().decide_every_ticks) {
            assert!(orders.is_empty(), "tick {tick}: {orders:?}");
        }
        battle.step();
    }
}

#[test]
fn squads_with_the_same_order_go_into_one_action_towards_the_nearest_seen_enemy() {
    // The Tideline Skirmishers see 45 m and so spot for the Bulwarks, which see 40 m.
    let mut battle = Battle::new(
        scenario(vec![
            on_bellwether(Seat::West, TIDELINE, 10, 37),
            on_bellwether(Seat::West, BULWARK, 5, 36),
            on_bellwether(Seat::West, BULWARK, 5, 38),
            on_bellwether(Seat::East, SALVAGE, 32, 34),
            on_bellwether(Seat::East, SALVAGE, 32, 37),
        ]),
        &[],
    );
    for _ in 0..rules().decide_every_ticks {
        battle.step();
    }
    let orders = Bot::new(Seat::West, rules()).think(&battle.sim);
    assert_eq!(
        orders,
        [Action::Move {
            squads: vec![SquadId(2), SquadId(3)],
            to: dest(32, 37),
            attack: true,
        }]
    );
}

#[test]
fn a_search_begins_on_the_far_side_of_the_island() {
    let battle = Battle::new(
        scenario(vec![on_bellwether(Seat::West, BULWARK, 10, 37)]),
        &[],
    );
    let orders = Bot::new(Seat::West, rules()).think(&battle.sim);
    assert_eq!(
        orders,
        [Action::Move {
            squads: vec![SquadId(1)],
            to: dest(64, 37),
            attack: true,
        }]
    );
}

#[test]
fn no_enemy_can_hide_from_the_search_for_ever() {
    for (col, row) in [(1, 1), (73, 1), (1, 73), (73, 73)] {
        // A crew that sees one metre never shoots first: only the search can find it.
        let mut data = GameData::builtin();
        let salvage = data.unit_named(SALVAGE).unwrap();
        data.units[usize::from(salvage.0)].sight_m = 1;
        let squads = vec![
            on_bellwether(Seat::West, BREACHER, 10, 37),
            on_bellwether(Seat::East, SALVAGE, col, row),
        ];
        let mut battle = Battle::with_data(data, scenario(squads), &[Seat::West]);
        while !battle.sim.sees(Seat::West, SquadId(2)) {
            assert!(
                battle.sim.tick() < FIFTEEN_MINUTES,
                "({col}, {row}) was never found"
            );
            battle.step();
        }
    }
}

#[test]
fn the_faster_wait_for_the_slowest() {
    let mut battle = Battle::new(
        scenario(vec![
            on_bellwether(Seat::West, TIDELINE, 10, 37),
            on_bellwether(Seat::West, MORTAR, 10, 39),
        ]),
        &[Seat::West],
    );
    // The lead over the slowest is what the rule limits. On the straight way to the first point
    // that is the distance between them; at a turn both can stand anywhere near the point.
    let lead = i64::from(rules().wait_beyond_m);
    let on_the_way = metres(lead + 8);
    let at_a_turn = metres(lead + 2 * i64::from(rules().arrived_within_m));
    let far_side = battle
        .sim
        .grid(BELLWETHER, af_sim::Layer::Deck)
        .centre(Cell { col: 64, row: 36 });
    let arrived = metres(i64::from(rules().arrived_within_m) + 2);
    let mut turned = false;
    let mut furthest_east = Len::MIN;
    for _ in 0..1_200 {
        battle.step();
        let dist2 = battle.squad_dist2(SquadId(1), SquadId(2)).unwrap();
        turned |= ground_pos(&battle, SquadId(2)).dist2(far_side) <= arrived.pow(2);
        let apart = if turned { at_a_turn } else { on_the_way };
        assert!(
            dist2 <= apart * apart,
            "tick {}: the squads strung out",
            battle.sim.tick()
        );
        let mortar = battle.sim.squad(SquadId(2)).unwrap();
        furthest_east = furthest_east.max(battle.sim.world_pos(mortar).x);
    }
    let start = battle.sim.islands()[usize::from(BELLWETHER.0)].centre.x;
    assert!(furthest_east > start + metres(30), "they did not set out");
}

#[test]
fn nobody_waits_for_a_lost_squad() {
    // The West sees one metre, so a Stormlance it never sees can kill its slow squad.
    let mut data = GameData::builtin();
    for name in [BULWARK, MORTAR] {
        let unit = data.unit_named(name).unwrap();
        data.units[usize::from(unit.0)].sight_m = 1;
    }
    let mortar = data.unit_named(MORTAR).unwrap();
    data.units[usize::from(mortar.0)].soldier_hp = 1;
    let squads = vec![
        on_bellwether(Seat::West, BULWARK, 30, 37),
        on_bellwether(Seat::West, MORTAR, 3, 37),
        on_bellwether(Seat::East, STORMLANCE, 3, 12),
    ];
    let mut battle = Battle::with_data(data, scenario(squads), &[Seat::West]);
    let (fast, slow) = (SquadId(1), SquadId(2));

    for _ in 0..20 {
        battle.step();
    }
    assert_eq!(battle.order_of(fast), Order::Idle, "it waits");
    assert!(matches!(battle.order_of(slow), Order::AttackMove { .. }));

    while battle.sim.squad(slow).is_some() {
        assert!(battle.sim.tick() < 200, "the slow squad was not lost");
        battle.step();
    }
    for _ in 0..2 * rules().decide_every_ticks {
        battle.step();
    }
    assert!(matches!(battle.order_of(fast), Order::AttackMove { .. }));
}

/// The orders of 200 ticks of a West that cannot see the East squad standing at `hidden`.
fn orders_while_unseen(seen_enemy: bool, hidden: Option<(u16, u16)>) -> Vec<Command> {
    let mut squads = vec![
        on_bellwether(Seat::West, BULWARK, 10, 37),
        on_bellwether(Seat::West, BULWARK, 20, 34),
        on_bellwether(Seat::West, BREACHER, 20, 40),
    ];
    if seen_enemy {
        squads.push(on_bellwether(Seat::East, SALVAGE, 30, 37));
    }
    // Last, so that the other squads keep their IDs without it.
    let hidden_id = SquadId(u32::try_from(squads.len()).unwrap() + 1);
    if let Some((col, row)) = hidden {
        squads.push(on_bellwether(Seat::East, TIDELINE, col, row));
    }
    let mut battle = Battle::new(scenario(squads), &[Seat::West]);
    let mut orders = Vec::new();
    for _ in 0..200 {
        orders.extend(battle.step());
        assert!(
            !battle.sim.sees(Seat::West, hidden_id),
            "it came into sight"
        );
    }
    orders
}

#[test]
fn an_unseen_enemys_place_does_not_change_its_orders() {
    for seen_enemy in [false, true] {
        let north = orders_while_unseen(seen_enemy, Some((70, 10)));
        assert!(!north.is_empty());
        assert_eq!(north, orders_while_unseen(seen_enemy, Some((70, 65))));
        assert_eq!(north, orders_while_unseen(seen_enemy, None));
    }
}

fn ground_pos(battle: &Battle, id: SquadId) -> Pos2 {
    match battle.sim.squad(id).expect("a living squad").place {
        Place::Ground { pos, .. } => pos,
        other => panic!("{id:?} is not on the ground: {other:?}"),
    }
}

#[test]
fn a_mortar_keeps_its_distance_while_it_closes_in() {
    let mut battle = Battle::new(
        scenario(vec![
            on_bellwether(Seat::West, MORTAR, 10, 37),
            on_bellwether(Seat::East, SALVAGE, 65, 37),
        ]),
        &[Seat::West],
    );
    let (mortar, crew) = (SquadId(1), SquadId(2));
    let minimum = metres(MORTAR_MINIMUM_M);
    while battle.sim.squad(crew).is_some() {
        assert!(battle.sim.tick() < FIFTEEN_MINUTES, "the crew still stands");
        battle.step();
        if let Some(dist2) = battle.squad_dist2(mortar, crew) {
            assert!(dist2 >= minimum * minimum, "tick {}", battle.sim.tick());
        }
        assert!(battle.sim.squad(mortar).is_some(), "the mortar was lost");
    }
}

/// A mortar with an idle crew 20 m away must get beyond its minimum range and win.
fn assert_backs_off_and_wins(mortar_col: u16, crew_col: u16) {
    let mut battle = Battle::new(
        scenario(vec![
            on_bellwether(Seat::West, MORTAR, mortar_col, 37),
            on_bellwether(Seat::East, SALVAGE, crew_col, 37),
        ]),
        &[Seat::West],
    );
    let (mortar, crew) = (SquadId(1), SquadId(2));
    let minimum = metres(MORTAR_MINIMUM_M);
    let crew_at = ground_pos(&battle, crew);
    let mut retreats = 0;
    while battle.sim.squad(crew).is_some() {
        assert!(battle.sim.tick() < FIFTEEN_MINUTES, "the crew still stands");
        // The order of tick 0 is given before anything has been seen.
        let saw_it = battle.sim.tick() > 0;
        for command in battle.step() {
            let Action::Move { to, .. } = command.action else {
                continue;
            };
            if saw_it {
                let goal = battle.sim.grid(to.island, to.layer).centre(to.cell);
                assert!(goal.dist2(crew_at) >= minimum * minimum, "{to:?}");
                retreats += 1;
            }
        }
        assert!(battle.sim.squad(mortar).is_some(), "the mortar was lost");
    }
    assert!(retreats > 0, "it never moved away");
}

#[test]
fn a_mortar_inside_its_minimum_range_backs_off() {
    assert_backs_off_and_wins(30, 40);
}

#[test]
fn a_mortar_with_the_decks_edge_behind_it_goes_round_to_its_range() {
    assert_backs_off_and_wins(1, 11);
}
