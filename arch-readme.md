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

## The tick

## Data files

## Determinism

## The app

- `crates/aetherfall/src/lib.rs` defines app states, input actions and settings defaults.
- `crates/aetherfall/src/camera.rs` configures the fixed match view, pan and zoom.
- `crates/aetherfall/src/pick.rs` finds deck hits and measures distance to deck rectangles.

## Tests and walks

- `crates/af_sim/tests/guards.rs` checks the three pure crates' source and dependency boundaries.
