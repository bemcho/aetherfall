# Aetherfall architecture

## Crates

- `af_sim` owns the deterministic match state and its rules.
- `af_bot` will issue commands for the scripted opponent.
- `af_headless` will replay and re-record logs and run headless matches and duels.
- `aetherfall` will wire the simulation to the Bevy app, presentation and controls.

- `crates/af_sim/src/lib.rs` declares the simulation modules and re-exports shared types.
- `crates/af_sim/src/fixed.rs` defines fixed-point units, distances and grid step vectors.
- `crates/af_sim/src/ids.rs` defines simulation IDs, map coordinates and shared enums.
- `crates/af_sim/src/hash.rs` provides FNV-1a hashing and the trace layout version.
- `crates/af_sim/src/data.rs` loads and validates the RON data and hashes its source texts.
- `crates/af_sim/src/map.rs` derives island geometry and section IDs from the map data.
- `crates/af_sim/src/grid.rs` tracks cell geometry, walkability, resting squads and grid revisions.
- `crates/af_sim/src/squad.rs` defines squad places, orders and living-soldier counts.
- `crates/af_sim/src/command.rs` defines tick-stamped commands, actions and refusal reasons.
- `crates/af_sim/src/event.rs` defines the events a step emits.
- `crates/af_sim/src/movement.rs` steps squads along cell routes, handles arrival and replans after grid changes.
- `crates/af_sim/src/sim.rs` builds the starting state and runs the tick phases.
- `crates/af_sim/src/trace.rs` defines the serializable match setup.

## The tick

A step clears prior events, applies commands stamped for the current tick, runs movement and advances the clock.

## Data files

- `data/balance.ron` defines match timing and starting resources.
- `data/units.ron` defines the eight unit types in unit ID order.
- `data/buildings.ron` holds the building definitions, currently an empty list.
- `data/maps/cinder_strait.ron` defines the seven islands in island ID order.
- `data/scenarios/skeleton.ron` places the starting Bulwark Squad on Stillhold.

## Determinism

## The app

## Tests and walks

- `crates/af_sim/tests/guards.rs` checks the three pure crates' source and dependency boundaries.
