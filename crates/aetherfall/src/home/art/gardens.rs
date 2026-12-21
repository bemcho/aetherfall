//! The owner's vegetation in Home (veg-01): the planting study's gardens, drawn as instanced plants
//! with the study's wind.
//!
//! - **Off by default.** The Settings row "Gardens" (`game.gardens`) is Off, Low or High; with Off
//!   nothing is read, loaded or spawned. Low draws the distance meshes alone, culled nearer and
//!   without wind; High draws both tiers with the wind. An unknown value is warned once and is Off.
//! - **The release.** `<city dir>/gardens/` (`layout.rs`, schema in
//!   `tools/check_garden_layout.py`), checked off the main thread the first time Home asks for the
//!   gardens. A missing folder, a file that differs from `SHA256SUMS` or a malformed file logs one
//!   line, `Home: gardens unavailable reason=<missing|pin|invalid>: <detail>`, and nothing spawns;
//!   the city and Home go on as before.
//! - **The plants** (`planting.rs`): one entity per plant and tier under the city root, in 64 m
//!   chunks, decoration only. Each tier shows over the distances its projected size gives it
//!   (`tiers.rs`), crossfading at the switch. They show in Home's city view only, hide with the
//!   city and with F2's district blocks, and leave with Home.
//! - **The wind** (`wind.rs`) runs on the weather's clock, so Pause, Settings and Reduce Motion
//!   hold it as they hold the clouds.
//! - **What the gardens take out of the city** (`subtractions.rs`) is a pure plan; stage 3 calls
//!   it from the city.
//! - **`gt_*`.** `gt_settings` for the row; `gt_stream`'s budgeted scene residency does not fit
//!   per-species mesh and material handles shared by thousands of instances. Bevy supplies the
//!   rest: `VisibilityRange`, `ExtendedMaterial` and GPU preprocessing.

#[path = "gardens/layout.rs"]
mod layout;
#[path = "gardens/planting.rs"]
mod planting;
#[cfg(test)]
#[path = "gardens/shader_check.rs"]
mod shader_check;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "stage 3 calls the subtraction plan from city.rs")
)]
#[path = "gardens/subtractions.rs"]
mod subtractions;
#[cfg(test)]
#[path = "gardens/tests.rs"]
mod tests;
#[path = "gardens/tiers.rs"]
mod tiers;
#[path = "gardens/wind.rs"]
mod wind;
