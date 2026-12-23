//! The scripted opponent against the simulation, on Bellwether.

use af_bot::{Bot, BotRules};
use af_sim::{
    Action, Cell, Command, Dest, Len, Order, Place, Pos2, Seat, Sim, SimEvent, SquadId, TICK_HZ,
    Target, Tick,
    data::GameData,
    isqrt, metres,
    testkit::{BELLWETHER, VIGIL, spawn},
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
        Action::Surrender => &[],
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
fn it_is_silent_once_the_battle_is_over() {
    let mut battle = Battle::new(plateau_firefight(), &[]);
    let last_tick = rules().decide_every_ticks - 1;
    while battle.sim.tick() < last_tick {
        battle.step();
    }
    battle.sim.step(&[Command {
        tick: last_tick,
        seat: Seat::East,
        action: Action::Surrender,
    }]);
    assert!(battle.sim.outcome().is_some());

    let mut bot = Bot::new(Seat::West, rules());

    assert_eq!(bot.think(&battle.sim), []);
    assert_eq!(
        bot.withheld(),
        0,
        "it asked for orders in a battle that is over"
    );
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

/// The goal the squads' own orders name, while one of them walks.
fn walking_to(battle: &Battle, ids: [SquadId; 2]) -> Option<Dest> {
    ids.into_iter().find_map(|id| match battle.order_of(id) {
        Order::AttackMove { to } => Some(to),
        _ => None,
    })
}

/// What the leader can gain after it should have stopped: it walks on until the next thought
/// and the order's delay, and then finishes the cell it is crossing.
const LEAD_MARGIN_M: i64 = 6;

#[test]
fn the_faster_wait_for_the_slowest() {
    let mut battle = Battle::new(
        scenario(vec![
            on_bellwether(Seat::West, TIDELINE, 10, 37),
            on_bellwether(Seat::West, MORTAR, 10, 39),
        ]),
        &[Seat::West],
    );
    let (fast, slow) = (SquadId(1), SquadId(2));
    let limit = metres(i64::from(rules().wait_beyond_m) + LEAD_MARGIN_M);
    let mut goals = Vec::<Pos2>::new();
    for _ in 0..1_200 {
        battle.step();
        if let Some(to) = walking_to(&battle, [fast, slow]) {
            let goal = battle.sim.grid(to.island, to.layer).centre(to.cell);
            if goals.last() != Some(&goal) {
                goals.push(goal);
            }
        }
        let Some(&goal) = goals.last() else {
            continue;
        };
        let to_go = |id| {
            let dist2 = ground_pos(&battle, id).dist2(goal);
            isqrt(dist2.unsigned_abs()).cast_signed()
        };
        let lead = to_go(fast).abs_diff(to_go(slow));
        assert!(
            lead <= limit.unsigned_abs(),
            "tick {}: a lead of {lead}",
            battle.sim.tick()
        );
    }
    let turned = goals
        .iter()
        .any(|goal| goal.dist2(goals[0]) > metres(30).pow(2));
    assert!(turned, "no second leg was walked: {goals:?}");
}

#[test]
fn a_pinned_squad_is_waited_for_and_not_ordered() {
    // The West sees one metre, so a Stormlance it never sees can pin its slow squad.
    let mut data = GameData::builtin();
    for name in [BULWARK, MORTAR] {
        let unit = data.unit_named(name).unwrap();
        data.units[usize::from(unit.0)].sight_m = 1;
    }
    let mortar = data.unit_named(MORTAR).unwrap();
    data.units[usize::from(mortar.0)].soldier_hp = 1_000;
    let stormlance = data.unit_named(STORMLANCE).unwrap();
    data.units[usize::from(stormlance.0)].weapon.suppression = 1_000;
    let squads = vec![
        on_bellwether(Seat::West, BULWARK, 30, 37),
        on_bellwether(Seat::West, MORTAR, 3, 37),
        on_bellwether(Seat::East, STORMLANCE, 3, 12),
    ];
    let mut battle = Battle::with_data(data, scenario(squads), &[Seat::West]);
    let (fast, slow) = (SquadId(1), SquadId(2));
    let pinned = |battle: &Battle| {
        let squad = battle.sim.squad(slow).expect("the slow squad");
        squad.pinned(&battle.sim.data().balance.suppression)
    };

    while !pinned(&battle) {
        assert!(battle.sim.tick() < 200, "the slow squad was not pinned");
        battle.step();
    }
    for _ in 0..2 * rules().decide_every_ticks {
        battle.step();
    }
    assert!(pinned(&battle));
    assert_eq!(battle.order_of(fast), Order::Idle, "it waits");

    while !matches!(battle.order_of(fast), Order::AttackMove { .. }) {
        assert!(battle.sim.tick() < 1_200, "it waits for ever");
        battle.step();
    }
}

#[test]
fn a_party_that_is_pinned_to_the_last_squad_is_given_no_order() {
    let mut data = GameData::builtin();
    data.balance.suppression.pinned_at = 0;
    let squads = vec![
        on_bellwether(Seat::West, TIDELINE, 10, 37),
        on_bellwether(Seat::West, MORTAR, 10, 39),
    ];
    let mut battle = Battle::with_data(data, scenario(squads), &[Seat::West]);

    for _ in 0..4 * rules().decide_every_ticks {
        assert!(battle.step().is_empty());
    }
    assert_eq!(battle.bots[0].withheld(), 0);
}

#[test]
fn of_two_enemies_as_near_it_makes_for_the_lower_id() {
    // Both 30 m away: seen by the Breachers, and beyond their 25 m range.
    let mut battle = Battle::new(
        scenario(vec![
            on_bellwether(Seat::West, BREACHER, 13, 37),
            on_bellwether(Seat::East, SALVAGE, 27, 42),
            on_bellwether(Seat::East, SALVAGE, 27, 32),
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
            squads: vec![SquadId(1)],
            to: dest(27, 42),
            attack: true,
        }]
    );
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

/// An idle West mortar with an idle crew too near to fire at, which cannot shoot back.
fn assert_an_idle_mortar_steps_back_and_wins(mortar: (u16, u16), crew: (u16, u16)) {
    let mut battle = Battle::new(
        scenario(vec![
            on_bellwether(Seat::West, MORTAR, mortar.0, mortar.1),
            on_bellwether(Seat::East, SALVAGE, crew.0, crew.1),
        ]),
        &[],
    );
    // The bot joins once the crew is in sight, so that no search walk moves the mortar first.
    for _ in 0..rules().decide_every_ticks {
        battle.step();
    }
    battle.bots.push(Bot::new(Seat::West, rules()));
    let mut orders = Vec::new();
    while battle.sim.squad(SquadId(2)).is_some() {
        assert!(battle.sim.tick() < 1_800, "it never fires: {orders:?}");
        orders.extend(battle.step());
    }
    assert_eq!(orders.len(), 1, "{orders:?}");
}

/// The spot 55 m from the crew is off the deck, and the edge leaves one 6 m from the mortar.
#[test]
fn a_mortar_near_the_decks_edge_steps_back_the_few_metres_it_needs() {
    assert_an_idle_mortar_steps_back_and_wins((3, 37), (21, 37));
}

#[test]
fn a_mortar_near_the_decks_corner_steps_back_the_few_metres_it_needs() {
    assert_an_idle_mortar_steps_back_and_wins((2, 2), (15, 15));
}

#[test]
fn a_mortar_in_range_steps_back_when_an_enemy_closes_in() {
    let mut data = GameData::builtin();
    let salvage = data.unit_named(SALVAGE).unwrap();
    // It must live to walk into the dead zone.
    data.units[usize::from(salvage.0)].soldier_hp = 10_000;
    let squads = vec![
        on_bellwether(Seat::West, MORTAR, 3, 37),
        on_bellwether(Seat::East, SALVAGE, 35, 37),
    ];
    let mut battle = Battle::with_data(data, scenario(squads), &[]);
    let (mortar, crew) = (SquadId(1), SquadId(2));
    for _ in 0..rules().decide_every_ticks {
        battle.step();
    }
    battle.bots.push(Bot::new(Seat::West, rules()));
    // The crew walks to 36 m from the mortar: inside its minimum range, beyond the crew's own.
    let tick = battle.sim.tick() + battle.sim.data().balance.match_rules.input_delay_ticks;
    battle.log.push(Command {
        tick,
        seat: Seat::East,
        action: Action::Move {
            squads: vec![crew],
            to: dest(21, 37),
            attack: false,
        },
    });
    let there = battle
        .sim
        .grid(BELLWETHER, af_sim::Layer::Deck)
        .centre(Cell { col: 21, row: 37 });

    while ground_pos(&battle, crew) != there
        || battle.sim.squad(mortar).unwrap().target != Some(Target::Squad(crew))
    {
        assert!(battle.sim.tick() < 1_200, "it does not fire again");
        battle.step();
    }
    let minimum = metres(MORTAR_MINIMUM_M);
    assert!(battle.squad_dist2(mortar, crew).unwrap() >= minimum * minimum);
}

#[test]
fn a_mortar_with_no_point_it_could_fire_from_is_left_alone() {
    // From the middle of a 60 m spire only the very corners are 40 m away.
    let mut battle = Battle::new(
        scenario(vec![
            spawn(Seat::West, MORTAR, VIGIL.0, 7, 15),
            spawn(Seat::East, SALVAGE, VIGIL.0, 15, 15),
        ]),
        &[],
    );
    for _ in 0..rules().decide_every_ticks {
        battle.step();
    }

    let orders = Bot::new(Seat::West, rules()).think(&battle.sim);
    assert!(orders.is_empty(), "{orders:?}");
}

/// What the West orders at its first thought about one enemy it sees.
fn first_orders_against(mortar: SquadSpawn, enemy: SquadSpawn) -> Vec<Action> {
    let mut battle = Battle::new(scenario(vec![mortar, enemy]), &[]);
    for _ in 0..rules().decide_every_ticks {
        battle.step();
    }
    Bot::new(Seat::West, rules()).think(&battle.sim)
}

#[test]
fn where_no_spot_keeps_the_standoff_a_mortar_makes_for_one_beyond_its_minimum() {
    let orders = first_orders_against(
        spawn(Seat::West, MORTAR, VIGIL.0, 2, 2),
        spawn(Seat::East, SALVAGE, VIGIL.0, 7, 7),
    );

    let corner = Dest {
        island: VIGIL,
        layer: af_sim::Layer::Deck,
        cell: Cell { col: 22, row: 22 },
    };
    assert_eq!(
        orders,
        [Action::Move {
            squads: vec![SquadId(1)],
            to: corner,
            attack: true,
        }]
    );
}

#[test]
fn a_spot_that_keeps_the_standoff_is_chosen_before_a_nearer_one_that_does_not() {
    // The edge is behind the mortar; the nearest point it could fire from is only 40 m out.
    let orders = first_orders_against(
        on_bellwether(Seat::West, MORTAR, 5, 37),
        on_bellwether(Seat::East, SALVAGE, 10, 37),
    );

    assert_eq!(
        orders,
        [Action::Move {
            squads: vec![SquadId(1)],
            to: dest(9, 9),
            attack: true,
        }]
    );
}
