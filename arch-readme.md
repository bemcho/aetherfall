# Aetherfall architecture

## Crates

- `af_sim` owns the deterministic match state and its rules.
- `af_bot` will issue commands for the scripted opponent.
- `af_headless` will replay and re-record logs and run headless matches and duels.
- `aetherfall` will wire the simulation to the Bevy app, presentation and controls.

## The tick

## Data files

## Determinism

## The app

## Tests and walks

- `crates/af_sim/tests/guards.rs` checks the three pure crates' source and dependency boundaries.
