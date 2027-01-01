//! Player-facing Home copy and clock labels.

use af_cards::{
    pack::SlicePack,
    tree::TreeEntry,
    use_row::{Area, Effect, Field, Measure, Object, PatternRef, Use},
};
use af_home::{
    command::{HomeAction, HomeCommand, HomeRefusal, Prompt},
    covenant::{QuietBid, SliceEffect, UseButton, quiet_bid, slice_effect, tables_in_effect},
    data::{HomeData, TopicRules, WeighRules},
    docket::PegMark,
    events::{
        ChoiceNeeds, EventChoice, EventEffect, ScriptedEvent, most_progress, running_projects,
    },
    ids::{BenchId, PerFaction, ProjectId},
    jobs::{self, JobChoice},
    ledger::{
        Away, AwayReason, Bench, Covenant, DiscoveryState, HomeState, Job, Ledger, Project,
        QuietSay, Rider, TallyLine, Tender, Weighing,
    },
    measures::{BuildFrom, Cause, CauseLine, Measures, TrustReason},
    rate::HomeSpeed,
    sim::HomeSim,
    summary::{Aim, AimResult, Summary, format_seed},
    tender::TenderOption,
    time::{BenchDays, Day, DayPhase},
    weighing::{ResultName, WeighingReport, aether_home, dissent_to},
};
use af_sim::{
    fixed::{Aether60, aether},
    ids::Faction,
};
use bevy::prelude::Resource;
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    error::Error,
    fmt, fs, io,
    path::{Path, PathBuf},
};

use super::{
    covenant_scene::tally_text,
    hud_format::{signed, whole_aether},
    hud_model::job_name,
    month_words::words_of_day,
    save_slot::SaveError,
    tree_wall::can_ever_ask,
    views::hall_lines,
};

const TEXT_RON: &str = include_str!("../../../../data/home/text.ron");

// Required keys (M10 Tasks 10 to 12, M11 Tasks 6 and 7) and the fields their callers substitute.
const HUD_LINES: &[(&str, &[&str])] = &[
    ("measures.hearth", &[]),
    ("measures.guard", &[]),
    ("measures.accord", &[]),
    ("measures.learning", &[]),
    ("measures.share", &[]),
    ("measures.ground", &[]),
    ("cause.shelf", &[]),
    ("cause.use_say", &["use"]),
    ("cause.use_button", &["use"]),
    ("cause.echo", &[]),
    ("cause.trust.area_favoured", &["faction"]),
    ("cause.trust.area_wary", &["faction"]),
    ("cause.trust.result_win", &["faction"]),
    ("cause.trust.result_loss", &["faction"]),
    ("cause.trust.set_down", &["faction"]),
    ("cause.trust.kept_covenant", &["faction"]),
    ("cause.trust.open_trial", &["faction"]),
    ("no_change", &[]),
    ("purse.aether", &[]),
    ("purse.benches", &[]),
    ("pegs.today", &[]),
    ("pegs.weighing", &[]),
    ("pegs.lamp_out", &[]),
    ("pegs.covenant", &[]),
    ("pegs.trial", &["n"]),
    ("pegs.job_done", &["n"]),
    ("pegs.nets_pay", &["aether"]),
    ("pegs.shelf_ready", &[]),
    ("pegs.quiet_say", &[]),
    ("areas.war", &[]),
    ("areas.science", &[]),
    ("areas.planet", &[]),
    ("areas.people", &[]),
    ("areas.horizon", &[]),
    ("areas.common", &[]),
    ("stack.title", &[]),
    ("stack.you", &[]),
    ("stack.shorten", &[]),
    ("stack.days_left", &["n"]),
    ("stack.day_left", &[]),
    ("stack.holder_you", &["faction"]),
    ("jobs.ask_question", &[]),
    ("jobs.mending_nets", &[]),
    ("jobs.ready_use", &[]),
    ("hall.working", &["bench", "job", "done", "needed"]),
    ("hall.paused", &["bench", "job", "done", "needed"]),
    ("hall.idle", &["bench"]),
    ("bench_view.title", &["n"]),
    ("bench_view.idle", &[]),
    ("bench_view.paused", &[]),
    ("bench_view.proved_at", &["d"]),
    ("bench_view.done_at", &["d"]),
    ("bench_view.days_label", &[]),
    (
        "bench_view.research_detail",
        &["field", "tier", "aether", "lp"],
    ),
    ("bench_view.nets_detail", &["aether"]),
    ("question_detail", &["tag", "aether"]),
    ("bench_view.stop", &[]),
    ("bench_view.fly_to", &[]),
    ("away.nursing", &["d"]),
    ("away.mending_tear", &["d"]),
    ("away.lantern_nets", &["d"]),
    ("away.racing", &["d"]),
    ("away.shuttering_nets", &["d"]),
    ("away.clearing_queue", &["d"]),
    ("away.fetching_chime", &["d"]),
    ("away.mending_arcade", &["d"]),
    ("away.at_market", &["d"]),
    ("away.tending_lamps", &["d"]),
    ("alerts.project_done", &["job", "d"]),
    ("alerts.bench_free", &["n", "d"]),
    ("alerts.shelf_built", &["d"]),
    ("alerts.prompt.tender", &["d"]),
    ("alerts.prompt.call", &["d"]),
    ("alerts.prompt.await_result", &["d"]),
    ("alerts.prompt.say", &["d"]),
    ("alerts.prompt.event", &["event", "d"]),
    ("alerts.prompt.leads", &["d"]),
    ("alerts.echo", &["measure", "delta", "d"]),
    ("alerts.prompt.free_use", &["d"]),
    ("alerts.prompt.close", &["d"]),
    ("alerts.prompt.quiet_say", &["d"]),
    ("alerts.prompt.quiet_say_bid", &["d"]),
    ("alerts.prompt.trial", &["d"]),
    ("alerts.open_trial", &["faction", "delta", "d"]),
    ("faction_cards.tidewardens.name", &[]),
    ("faction_cards.tidewardens.field", &[]),
    ("faction_cards.tidewardens.method", &[]),
    ("faction_cards.tidewardens.blind_spot", &[]),
    ("faction_cards.tidewardens.favours", &[]),
    ("faction_cards.tidewardens.wary_of", &[]),
    ("faction_cards.ironcrown.name", &[]),
    ("faction_cards.ironcrown.field", &[]),
    ("faction_cards.ironcrown.method", &[]),
    ("faction_cards.ironcrown.blind_spot", &[]),
    ("faction_cards.ironcrown.favours", &[]),
    ("faction_cards.ironcrown.wary_of", &[]),
    ("faction_cards.labels.field", &[]),
    ("faction_cards.labels.method", &[]),
    ("faction_cards.labels.blind_spot", &[]),
    ("faction_cards.labels.favours", &[]),
    ("faction_cards.labels.wary_of", &[]),
    ("board.title", &[]),
    ("docket.title", &[]),
    ("docket.days", &["n"]),
    ("board.weigh_house", &[]),
    ("board.lift", &["lp"]),
    ("board.load", &["lp"]),
    ("board.discoveries", &[]),
    ("place_lines.weigh_house", &[]),
    ("place_lines.cradle", &[]),
    ("place_lines.tally_wall", &[]),
    ("place_lines.vault", &[]),
    ("vault.by_keepers", &["faction"]),
    ("rival_line", &["topic", "area", "use"]),
    ("keepers_line", &[]),
    ("place_lines.bench_hall_1", &[]),
    ("place_lines.bench_hall_2", &[]),
    ("place_lines.tree_wall", &[]),
    ("place_lines.covenant_lamp", &[]),
    ("place_lines.watch_stair", &[]),
    ("place_lines.plot_1", &[]),
    ("place_lines.plot_2", &[]),
    ("tree_wall.title", &[]),
    ("tree_wall.hint", &[]),
    ("tree_wall.pla_header", &[]),
    ("tree_wall.tier1", &[]),
    ("tree_wall.tier2", &["aether", "days"]),
    ("tree_wall.held", &[]),
    ("tree_wall.open", &[]),
    ("tree_wall.running", &["bench", "done", "needed"]),
    ("tree_wall.paused", &["done", "needed"]),
    ("tree_wall.proved", &[]),
    ("tree_wall.proved_used_for", &["area"]),
    ("tree_wall.proved_use_at_dawn", &[]),
    ("tree_wall.locked", &[]),
    ("tree_wall.no_areas", &[]),
    ("tree_wall.target", &["bench"]),
    ("tree_wall.close", &[]),
    // M16 Task 11's question tile and leads card (MOCK TreeWall, TrialLeads).
    ("tile_subtitle", &["tier"]),
    ("tile_opens", &["day"]),
    ("tile_last_day", &["day", "tables_day"]),
    ("tile_cost", &["aether", "days"]),
    ("tile_tables", &["days"]),
    ("tile_hint", &[]),
    ("tile_asked", &["tag"]),
    ("tile_paused", &[]),
    ("science_bench.title", &[]),
    ("science_bench.close", &[]),
    ("science_bench.close_help", &[]),
    ("science_bench.choose_topic", &[]),
    ("science_bench.choose_job", &[]),
    ("science_bench.no_job", &[]),
    ("science_bench.pick_a_lead", &[]),
    ("science_bench.stop", &[]),
    ("science_bench.stop_help", &[]),
    ("science_bench.tree_wall", &[]),
    ("science_bench.tree_wall_help", &[]),
    ("science_bench.assign", &[]),
    ("science_bench.assign_help", &[]),
    ("science_bench.findings", &[]),
    ("science_bench.no_finding", &[]),
    ("science_bench.proved", &["names"]),
    ("science_bench.answer_the_trial", &[]),
    ("science_bench.trial_waits", &["topic"]),
    ("science_bench.trial", &[]),
    ("science_bench.trial_help", &[]),
    ("science_bench.leads_wait", &[]),
    ("science_bench.leads", &[]),
    ("science_bench.leads_help", &[]),
    ("science_bench.tender_waits", &[]),
    ("science_bench.tender", &[]),
    ("science_bench.tender_help", &[]),
    ("science_bench.library", &[]),
    ("science_bench.library_help", &[]),
    ("leads_title", &[]),
    ("leads_intro", &[]),
    ("leads_bench", &["bench", "day", "needed"]),
    ("leads_first", &["n"]),
    ("leads_next", &["n"]),
    ("leads_missing", &[]),
    ("leads_pick", &["name"]),
    ("leads_default", &[]),
    ("leads_picked", &["name"]),
    ("leads_close", &[]),
    ("shelf.placed", &["day"]),
    ("shelf.built", &[]),
    ("shelf.gives", &["hearth"]),
    // M16 Task 10's reading strings (V3 L6058 to L6064, MOCK Library).
    ("real_science", &[]),
    ("primer_label", &[]),
    ("fiction_label", &[]),
    ("in_aetherfall", &[]),
    ("not_yet_weighed", &[]),
    ("explained_by", &[]),
    ("status_preprint", &[]),
    ("status_reviewed", &[]),
    ("status_established", &[]),
    ("heading_known", &[]),
    ("heading_found", &[]),
    ("heading_matters", &[]),
    ("heading_terms", &[]),
    ("show_original_abstract", &[]),
    ("hide_original_abstract", &[]),
    ("abstract_legible_symbols", &[]),
    ("abstract_exact_text", &[]),
    ("heading_arxiv_id", &[]),
    ("heading_paper_licence", &[]),
    ("unknown_licence", &[]),
    ("and_others", &[]),
    ("opens_in_browser", &[]),
    // M16 Task 12's Library panel and the board's proved line (V3 L6057, L6058; MOCK Library).
    ("library.title", &[]),
    ("library.place", &[]),
    ("library.hint", &[]),
    ("library.classics", &[]),
    ("library.proved", &[]),
    ("library.beside", &["name"]),
    ("library.no_pack", &[]),
    ("library.no_classics", &[]),
    ("library.close", &[]),
    ("board_proved", &["name"]),
    // M12 Task 9's Tender card (MOCK TenderCard; V2 L1540, L1541, L1546).
    ("tender_card.title", &[]),
    ("tender_card.discovery", &["id", "name"]),
    ("tender_card.proved", &["day"]),
    ("tender_card.finder", &["faction"]),
    ("tender_card.prompt", &["topic"]),
    ("tender_card.measures_label", &[]),
    ("tender_card.aether_label", &[]),
    ("tender_card.mark_label", &[]),
    ("tender_card.at_home_label", &[]),
    ("tender_card.aether_change", &["from", "to"]),
    ("tender_card.aether_same", &["aether"]),
    ("tender_card.bench_cut", &["percent", "nets", "ready"]),
    ("tender_card.none", &[]),
    ("tender_card.selected", &[]),
    (
        "tender_card.keepers",
        &["area", "use", "measures", "aether", "day"],
    ),
    (
        "tender_card.rival",
        &[
            "day",
            "rival",
            "names",
            "if_named",
            "weighing_day",
            "ground",
        ],
    ),
    ("tender_card.confirm", &["area"]),
    ("tender_card.confirm_unpicked", &[]),
    ("tender_card.close", &[]),
    ("quiet_say.title", &[]),
    ("quiet_say.prompt", &["topic"]),
    ("quiet_say.gain", &["aether"]),
    ("quiet_say.bid_title", &["faction"]),
    (
        "quiet_say.bid_prompt",
        &["topic", "faction", "aether", "area"],
    ),
    ("quiet_say.bid_gain", &[]),
    ("quiet_say.payment_label", &[]),
    ("quiet_say.payment", &["aether"]),
    ("trial_card.title", &[]),
    ("trial_card.question", &["topic"]),
    ("trial_card.open", &[]),
    ("trial_card.open_trust", &["faction", "trust", "topic"]),
    ("trial_card.open_bid", &["faction", "area", "aether"]),
    ("trial_card.closed", &[]),
    ("trial_card.closed_trust", &[]),
    ("trial_card.closed_gain", &["aether"]),
    ("trial_card.once", &[]),
    ("trial_card.default", &[]),
    ("trial_card.confirm_unpicked", &[]),
    ("trial_card.confirm_open", &[]),
    ("trial_card.confirm_closed", &[]),
    ("card_lines.PLA-2d.War", &[]),
    ("card_lines.PLA-2d.Science", &["discounted", "full"]),
    ("card_lines.PLA-2d.Planet", &[]),
    ("tree_brings.PLA-2c.People", &[]),
    ("tree_brings.PLA-2c.Planet", &[]),
    ("tree_brings.PLA-2c.Science", &[]),
    ("tree_brings.PLA-2d.War", &[]),
    ("tree_brings.PLA-2d.Science", &["discounted", "full"]),
    ("tree_brings.PLA-2d.Planet", &[]),
    ("objects.method", &[]),
    ("objects.work", &[]),
    ("objects.service", &[]),
    ("objects.venture", &[]),
    ("objects.pattern", &[]),
    ("use_home_lines.PLA-2c.People", &[]),
    ("use_home_lines.PLA-2c.Planet", &[]),
    ("use_home_lines.PLA-2c.Science", &[]),
    ("use_home_lines.PLA-2d.War", &[]),
    ("use_home_lines.PLA-2d.Science", &[]),
    ("use_home_lines.PLA-2d.Planet", &[]),
    // The lines over the Table for the built uses that show as words.
    ("use_lines.PLA-2c.Science", &[]),
    ("use_lines.PLA-2d.War", &[]),
    ("use_lines.PLA-2d.Science", &["discounted", "full"]),
    ("use_lines.PLA-2d.Planet", &[]),
    // M13 Task 10's Say card, the Cantor's box and the Tally line (MOCK SayCard; HA 4.7).
    ("say_card.title", &[]),
    ("say_card.subtitle", &["day", "id", "name", "ground"]),
    ("say_card.result", &[]),
    ("say_card.standing", &["faction"]),
    ("say_card.say_held", &["faction"]),
    ("say_card.say_value", &["area", "use", "effects"]),
    ("say_card.aether_income", &["from", "to"]),
    ("say_card.dissent", &[]),
    ("say_card.dissent_count", &["faction", "n"]),
    ("say_card.anchors_lost", &[]),
    ("say_card.hands_lost", &[]),
    ("say_card.side_count", &["faction", "n"]),
    ("say_card.aether_home", &[]),
    (
        "say_card.aether_banked",
        &["banked", "held", "cap", "halving"],
    ),
    ("say_card.not_halved", &["n", "limit"]),
    ("say_card.halved", &["n", "limit"]),
    ("say_card.notes", &[]),
    ("say_card.notes_value", &["field", "n"]),
    ("say_card.covenant", &[]),
    ("say_card.covenant_days", &["days", "date"]),
    ("say_card.covenant_days_shorten", &["days", "date"]),
    ("say_card.lamp", &[]),
    ("say_card.lamp_lit", &["area", "left", "days"]),
    ("say_card.lamp_out", &["area", "left", "days"]),
    ("say_card.mark", &[]),
    ("say_card.tally_wall", &[]),
    ("say_card.none", &[]),
    ("say_card.note", &[]),
    ("say_card.cantor_name", &[]),
    ("say_card.continue", &[]),
    (
        "cantor.weighed",
        &["discovery", "holder", "area", "use", "days", "other"],
    ),
    ("cantor.unweighed", &["discovery", "area", "use", "days"]),
    (
        "tally.head",
        &["date", "discovery", "result", "first", "second"],
    ),
    ("tally.tender", &["faction", "area", "use"]),
    // M13 Task 13's plate under a lit Covenant lamp (V2 L1925).
    ("lamp_plate.discovery", &["id", "discovery", "area", "use"]),
    ("lamp_plate.say", &["faction"]),
    ("lamp_plate.holders", &["factions"]),
    // M13 Task 11's Bench panel (MOCK SayCard, "Both Benches are free"; V2 L1569).
    ("bench_panel.title", &[]),
    ("bench_panel.title_one", &["n"]),
    ("bench_panel.hint", &[]),
    ("bench_panel.was_fixed", &["job", "day"]),
    ("bench_panel.keep", &[]),
    ("bench_panel.idle", &[]),
    ("bench_panel.assign", &[]),
    ("bench_panel.pick_a_job", &[]),
    ("bench_panel.changed", &[]),
    ("bench_panel.notes.mending_nets", &["aether"]),
    ("bench_panel.notes.ready_use", &["aether"]),
    ("bench_panel.notes.ask_question", &["aether"]),
    // M14 Task 9's Ready a use rows, free-use panel and lamp-out plate (HA 4.7).
    ("ready_use_title", &["use"]),
    ("ready_use_meta", &["n"]),
    ("free_use_title", &[]),
    ("free_use_note", &[]),
    ("free_use_later", &[]),
    ("free_use_build", &["use"]),
    ("free_use_free", &[]),
    ("free_use_price", &["n"]),
    ("free_use_short", &[]),
    ("free_use_aether", &["delta"]),
    ("free_use_no_measure", &[]),
    ("no_mark", &[]),
    ("tables_effect", &[]),
    ("lamp_out_plate", &[]),
    // M14 Task 10's close dialog and plain summary (HA 4.7).
    ("close_title", &[]),
    ("close_button", &[]),
    ("aim_hearth", &["n"]),
    ("aim_guard", &["n"]),
    ("aim_purse", &["n"]),
    ("aim_met", &[]),
    ("aim_missed", &[]),
    ("summary_say", &["discovery", "area", "holder"]),
    ("summary_quiet_say", &["topic", "area"]),
    ("summary_bid_taken", &["topic", "area", "faction"]),
    (
        "summary_bid_refused",
        &["topic", "area", "faction", "wanted"],
    ),
    ("summary_measures_head", &[]),
    ("summary_aims_head", &[]),
    ("start_a_new_month", &[]),
    // M16 Task 7's summary lines (HA 4.7).
    ("aim_question", &[]),
    ("sealed_line", &["name"]),
    ("age_seed_line", &["seed"]),
    // M13 Task 9's save alerts and the card a gate save opens on (HA 3.16, 3.26).
    ("save.failed", &["error"]),
    ("save.not_kept", &["error"]),
    ("save.set_aside", &["bad"]),
    ("save.past_days_unread", &[]),
    ("save.finished_days_unread", &[]),
    ("save.no_next_month", &["error"]),
    ("weighing_not_finished.title", &[]),
    ("weighing_not_finished.button", &[]),
    // The Save and the Load window over Pause, and why Pause offers neither.
    ("travel.won", &["faction"]),
    ("travel.draw", &[]),
    ("travel.surrendered", &["faction"]),
    ("travel.wiped_out", &["faction"]),
    ("travel.core_lost", &["faction"]),
    ("travel.time_up", &["minutes"]),
    ("travel.lasted", &["time"]),
    ("travel.back", &[]),
    ("travel.time_left", &["time"]),
    ("travel.surrender", &[]),
    ("travel.surrender_question", &[]),
    ("travel.surrender_hint", &[]),
    ("travel.surrender_yes", &[]),
    ("travel.surrender_no", &[]),
    ("saves.saved_at_the_call", &[]),
    ("saves.finished", &["n"]),
    ("saves.saved_first", &[]),
    ("saves.save_stays", &[]),
    ("saves.not_saved_first", &[]),
    ("saves.autosave_goes_too", &[]),
    ("saves.save_hint", &[]),
    ("saves.load_hint", &[]),
    ("saves.save_hint_with_delete", &[]),
    ("saves.load_hint_with_delete", &[]),
    ("saves.none", &[]),
    ("saves.slot", &["n"]),
    ("saves.autosave", &[]),
    ("saves.empty", &[]),
    ("saves.month", &["month", "date", "phase", "age"]),
    ("saves.earlier_rules", &["month"]),
    ("saves.age.now", &[]),
    ("saves.age.minute", &[]),
    ("saves.age.minutes", &["n"]),
    ("saves.age.hour", &[]),
    ("saves.age.hours", &["n"]),
    ("saves.age.day", &[]),
    ("saves.age.days", &["n"]),
    ("saves.age.unknown", &[]),
    ("saves.refused.unreadable", &[]),
    ("saves.refused.other_pack", &[]),
    ("saves.refused.other_rules", &[]),
    ("saves.refused.closed", &[]),
    ("saves.ask_save", &["save"]),
    ("saves.ask_save_hint", &[]),
    ("saves.ask_load", &[]),
    ("saves.ask_load_hint", &[]),
    ("saves.autosave_follows", &[]),
    ("saves.ask_delete", &["save"]),
    ("saves.ask_delete_hint", &[]),
    ("saves.save", &[]),
    ("saves.load", &[]),
    ("saves.delete", &[]),
    ("saves.cancel", &[]),
    ("saves.back", &[]),
    ("saves.save_failed", &[]),
    ("saves.load_failed", &[]),
    ("saves.delete_failed", &[]),
    ("saves.not_in_battle", &[]),
    ("saves.not_in_rock_city", &[]),
    ("saves.not_in_replay", &[]),
    ("saves.not_after_the_close", &[]),
    // M12 Task 11's Call: Nadia's box, the Sealing on the call banner, its hint and button.
    ("nadia_speaker", &[]),
    ("nadia", &[]),
    ("story_box.continue", &[]),
    ("sealing.0", &["ground"]),
    ("sealing.1", &[]),
    ("sealing.2", &["topic"]),
    ("call_button", &[]),
    ("call_hint", &[]),
    // M17 Task 10's event cards, their rows' effects and the Echo line (V2 L1548, L1570 to L1576).
    ("events.proof-hall-failure.title", &[]),
    ("events.proof-hall-failure.text", &[]),
    ("events.proof-hall-failure.pay", &[]),
    ("events.proof-hall-failure.lose-days", &[]),
    ("events.fever-on-a-terrace.title", &[]),
    ("events.fever-on-a-terrace.text", &[]),
    ("events.fever-on-a-terrace.courier", &[]),
    ("events.fever-on-a-terrace.nurse", &["bench"]),
    ("events.fever-on-a-terrace.nothing", &[]),
    ("events.mist-net-tear.title", &[]),
    ("events.mist-net-tear.text", &[]),
    ("events.mist-net-tear.mend", &["bench"]),
    ("events.mist-net-tear.leave", &[]),
    ("events.lantern-bloom.title", &[]),
    ("events.lantern-bloom.text", &[]),
    ("events.lantern-bloom.nets", &["bench"]),
    ("events.lantern-bloom.pass", &[]),
    ("events.old-script-found.title", &[]),
    ("events.old-script-found.text", &[]),
    ("events.old-script-found.give", &["job", "bench"]),
    ("events.cutter-race.title", &[]),
    ("events.cutter-race.text", &[]),
    ("events.cutter-race.enter", &["bench"]),
    ("events.cutter-race.watch", &[]),
    ("events.high-storm.title", &[]),
    ("events.high-storm.text", &[]),
    ("events.high-storm.shutter", &["bench"]),
    ("events.high-storm.wait", &[]),
    ("events.crowded-lift.title", &[]),
    ("events.crowded-lift.text", &[]),
    ("events.crowded-lift.clear", &["bench"]),
    ("events.crowded-lift.queue", &[]),
    ("events.chime-adrift.title", &[]),
    ("events.chime-adrift.text", &[]),
    ("events.chime-adrift.fetch", &["bench"]),
    ("events.chime-adrift.leave", &[]),
    ("events.cracked-arcade.title", &[]),
    ("events.cracked-arcade.text", &[]),
    ("events.cracked-arcade.mend", &["bench"]),
    ("events.cracked-arcade.leave", &[]),
    ("events.bumper-harvest.title", &[]),
    ("events.bumper-harvest.text", &[]),
    ("events.bumper-harvest.share", &[]),
    ("events.bumper-harvest.sell", &["bench"]),
    ("events.the-long-night.title", &[]),
    ("events.the-long-night.text", &[]),
    ("events.the-long-night.oil", &[]),
    ("events.the-long-night.lamps", &["bench"]),
    ("events.the-long-night.wait", &[]),
    ("events.file", &[]),
    ("events.over", &[]),
    ("events.a_bench", &[]),
    ("events.a_job", &[]),
    ("event_effects.pay", &["delta"]),
    ("event_effects.lose", &["job", "bench", "n", "change"]),
    ("event_effects.lose_one", &["job", "bench", "change"]),
    ("event_effects.lose_none", &[]),
    ("event_effects.gain", &["job", "bench", "n", "change"]),
    ("event_effects.gain_one", &["job", "bench", "change"]),
    ("event_effects.away", &["bench", "n", "d", "job"]),
    ("event_effects.away_one", &["bench", "d", "job"]),
    ("event_effects.away_idle", &["bench", "n", "d"]),
    ("event_effects.away_idle_one", &["bench", "d"]),
    ("event_effects.away_paid", &["away", "delta"]),
    ("event_effects.measure_on", &["measure", "delta", "d"]),
    ("event_effects.measure_until", &["measure", "delta", "d"]),
    ("event_effects.measure_held", &["measure", "n"]),
    ("event_effects.income_until", &["delta", "d"]),
    ("event_effects.nothing", &[]),
    ("echo_line", &[]),
    ("echo_dismiss", &[]),
    // The card a Month begins with; its later lines are H8's.
    ("placeholder.start_card", &[]),
    ("month_begins.findings", &["names"]),
    ("month_begins.uses", &["names"]),
    ("month_begins.cards", &["names"]),
    ("month_begins.no_topic", &[]),
    ("month_begins.nets", &["aether"]),
    ("month_begins.shelf", &["aether", "hearth"]),
    ("month_begins.question", &["day"]),
    // M18 Task 5's start card, the summary card's added lines and Tallis's box (V2 L1551 to L1553).
    ("start_card.title", &[]),
    ("start_card.aims_heading", &[]),
    ("start_card.first_step", &[]),
    ("start_card.begin", &[]),
    ("summary_card.dissents", &["t", "i"]),
    ("summary_card.hands", &["n"]),
    ("summary_card.notes", &["n"]),
    ("summary_card.mark", &["mark"]),
    ("summary_card.mark_none", &[]),
    ("summary_card.tally", &["head"]),
    ("summary_card.tally_none", &[]),
    ("summary_card.soundings", &["built"]),
    ("summary_card.quit", &[]),
    ("tallis_speaker", &[]),
    ("tallis", &[]),
    // The window "The Month".
    ("month.title", &[]),
    ("month.date", &["d", "days"]),
    ("month.aim", &["n"]),
    ("month.purse", &["n"]),
    ("month.today", &[]),
    ("month.key.bench", &[]),
    ("month.key.battle", &[]),
    ("month.key.event", &[]),
    ("month.key.aether", &[]),
    ("month.key.close", &[]),
    ("month.just_begun", &[]),
    ("month.written_from", &["d"]),
    ("month.days", &["first", "last"]),
    ("month.quiet_day", &[]),
    ("month.quiet_days", &[]),
    ("month.quiet_so_far", &[]),
    ("month.aether", &["n"]),
    ("month.parts", &["parts"]),
    ("month.at_past", &["d", "n", "told"]),
    ("month.at_today", &["n", "told"]),
    ("month.at", &["d", "told"]),
    ("month.not_written", &[]),
    ("month.nothing_planned", &[]),
    ("month.closes", &[]),
    ("month.job.ready_use", &["use"]),
    ("month.job.ask_question", &[]),
    ("month.its_bench", &[]),
    ("month.income_by_event", &["event", "aether"]),
    ("month.work_begun", &["bench", "job"]),
    ("month.work_resumed", &["bench", "job"]),
    ("month.work_stopped", &["bench", "job"]),
    ("month.work_done", &["bench", "job"]),
    ("month.bench_away", &["bench", "d"]),
    ("month.bench_back", &["bench"]),
    ("month.trial_held", &["job"]),
    ("month.trial_open", &["topic"]),
    ("month.trial_closed", &["topic"]),
    ("month.trial_unanswered", &["topic"]),
    ("month.leads_drawn", &["names"]),
    ("month.lead_picked", &["name"]),
    ("month.lead_unanswered", &["name"]),
    ("month.shelf_placed", &["plot"]),
    ("month.shelf_built", &["plot"]),
    ("month.tender_filed", &["faction", "area"]),
    ("month.tender_by_keepers", &["area", "faction"]),
    ("month.went_to_weighing", &[]),
    ("month.weighed", &["result"]),
    ("month.say", &["discovery", "area"]),
    ("month.say_unheld", &["discovery", "area"]),
    ("month.quiet_say", &["area", "discovery"]),
    ("month.use_built", &["use"]),
    ("month.mark_set", &["mark"]),
    ("month.lamp_out", &[]),
    ("month.event_answered", &["choice"]),
    ("month.closed", &[]),
    ("month.trust", &["faction"]),
    ("month.part.income", &[]),
    ("month.part.question", &[]),
    ("month.part.nets", &[]),
    ("month.part.trip", &["bench"]),
    ("month.part.shelf", &[]),
    ("month.part.weighing", &[]),
    ("month.part.quiet_say", &[]),
    ("month.part.other", &[]),
    ("month.part.event.proof-hall-failure", &[]),
    ("month.part.event.fever-on-a-terrace", &[]),
    ("month.part.event.mist-net-tear", &[]),
    ("month.part.event.cutter-race", &[]),
    ("month.part.event.cracked-arcade", &[]),
    ("month.part.event.the-long-night", &[]),
    // The hint line.
    ("next.label", &[]),
    ("next.work", &["bench", "job", "price"]),
    ("next.work_again", &["bench", "job", "price"]),
    ("next.ask", &["bench", "tag", "price"]),
    ("next.ask_again", &["bench", "tag", "price"]),
    ("next.ready_use", &["use"]),
    ("next.ask_about", &["tag"]),
    ("next.build", &["use", "price"]),
    ("next.shelf", &["plot", "price"]),
    ("next.or", &["order"]),
    ("next.or_late", &["bench", "job", "price"]),
    ("next.price", &["aether"]),
    ("next.free", &[]),
    ("next.time_until", &["d"]),
    ("next.time_dawn", &["d"]),
    ("next.time_dusk", &[]),
    ("next.time", &[]),
    ("next.begin_month", &[]),
    ("next.why.month_closed", &[]),
    ("next.why.new_finding", &[]),
    ("next.why.question_aim", &[]),
    ("next.why.nets_pay", &["aether"]),
    ("next.why.short_aim", &["aim", "lacks", "gains"]),
    ("next.why.clock_waits", &[]),
    ("next.why.settled_on", &["d"]),
    ("next.why.settled_at_once", &[]),
    ("next.why.settled_by_going", &[]),
    ("next.why.nothing_open", &[]),
    ("next.warn.purse_aim", &["n"]),
    ("next.warn.harm", &["aim", "to", "from"]),
    ("next.question", &[]),
    ("next.card.start_card", &[]),
    ("next.card.tender", &[]),
    ("next.card.call", &[]),
    ("next.card.await_result", &[]),
    ("next.card.say", &[]),
    ("next.card.event", &["event"]),
    ("next.card.leads", &[]),
    ("next.card.echo", &[]),
    ("next.card.free_use", &[]),
    ("next.card.close", &[]),
    ("next.card.quiet_say", &["topic"]),
    ("next.card.trial", &["topic"]),
];
const HUD_LISTS: &[(&str, usize)] = &[
    ("starting_discoveries", 12),
    ("nine_falls", 9),
    ("tree_wall.fields", 5),
];

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextEntry {
    pub text: String,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub source: String,
}

#[derive(Debug)]
pub enum HomeTextError {
    Read { path: PathBuf, source: io::Error },
    Parse(ron::error::SpannedError),
    InvalidEntry { key: String, source: ron::Error },
    InvalidLine { key: String, message: String },
}

impl fmt::Display for HomeTextError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read { path, source } => write!(formatter, "{}: {source}", path.display()),
            Self::Parse(source) => write!(formatter, "text.ron: (parse): {source}"),
            Self::InvalidEntry { key, source } => write!(formatter, "text.ron: {key}: {source}"),
            Self::InvalidLine { key, message } => write!(formatter, "text.ron: {key}: {message}"),
        }
    }
}

impl Error for HomeTextError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Read { source, .. } => Some(source),
            Self::Parse(source) => Some(source),
            Self::InvalidEntry { source, .. } => Some(source),
            Self::InvalidLine { .. } => None,
        }
    }
}

fn invalid_line(key: impl Into<String>, message: impl Into<String>) -> HomeTextError {
    HomeTextError::InvalidLine {
        key: key.into(),
        message: message.into(),
    }
}

/// The Home copy, loaded once and shared: screens read its lines, and the Settings rows built on
/// startup name themselves from it.
#[derive(Clone, Debug, Resource)]
pub struct HomeText {
    entries: BTreeMap<String, TextEntry>,
}

impl HomeText {
    /// Parse a text map or a fragment of one.
    pub fn parse(text: &str) -> Result<Self, HomeTextError> {
        let values: BTreeMap<String, ron::Value> =
            ron::from_str(text).map_err(HomeTextError::Parse)?;
        let mut entries = BTreeMap::new();
        for (key, value) in values {
            let entry: TextEntry =
                value
                    .into_rust()
                    .map_err(|source| HomeTextError::InvalidEntry {
                        key: key.clone(),
                        source,
                    })?;
            if entry.text.is_empty() {
                return Err(invalid_line(key, "empty text"));
            }
            entries.insert(key, entry);
        }
        Ok(Self { entries })
    }

    pub fn builtin() -> Result<Self, HomeTextError> {
        Self::parse_catalog(TEXT_RON)
    }

    pub fn from_dir(dir: &Path) -> Result<Self, HomeTextError> {
        let path = dir.join("home/text.ron");
        let text =
            fs::read_to_string(&path).map_err(|source| HomeTextError::Read { path, source })?;
        Self::parse_catalog(&text)
    }

    fn parse_catalog(text: &str) -> Result<Self, HomeTextError> {
        let catalog = Self::parse(text)?;
        for &(key, placeholders) in HUD_LINES {
            catalog.validate_line(key, placeholders)?;
        }
        for &(prefix, count) in HUD_LISTS {
            for index in 0..count {
                catalog.validate_line(&format!("{prefix}.{index}"), &[])?;
            }
        }
        catalog.refuse_unread_card_lines()?;
        Ok(catalog)
    }

    /// A card's own words are looked up only where the catalog has them, so a mistyped key would
    /// be passed over without a word: every one must be a key that is read.
    fn refuse_unread_card_lines(&self) -> Result<(), HomeTextError> {
        let unread = self.entries.keys().find(|&key| {
            key.starts_with("card_lines.") && !HUD_LINES.iter().any(|(read, _)| key == read)
        });
        match unread {
            Some(key) => Err(invalid_line(key.as_str(), "no card reads this key")),
            None => Ok(()),
        }
    }

    fn validate_line(&self, key: &str, placeholders: &[&str]) -> Result<(), HomeTextError> {
        let entry = self
            .entries
            .get(key)
            .ok_or_else(|| invalid_line(key, "missing key"))?;
        check_placeholders(&entry.text, placeholders).map_err(|why| invalid_line(key, why))
    }

    pub fn entry(&self, key: &str) -> &TextEntry {
        self.entries
            .get(key)
            .unwrap_or_else(|| panic!("text.ron: {key}: missing key"))
    }

    pub fn line(&self, key: &str) -> &str {
        &self.entry(key).text
    }

    /// The line of `key`, for a key that the catalog need not have.
    pub(super) fn optional_line(&self, key: &str) -> Option<&str> {
        self.entries.get(key).map(|entry| entry.text.as_str())
    }

    pub fn list(&self, prefix: &str) -> Vec<&str> {
        (0..)
            .map_while(|index| self.entries.get(&format!("{prefix}.{index}")))
            .map(|entry| entry.text.as_str())
            .collect()
    }
}

/// Refuses a text that does not name each of its `placeholders` in braces, and no other.
pub(super) fn check_placeholders(text: &str, placeholders: &[&str]) -> Result<(), String> {
    let mut missing = placeholders.to_vec();
    let mut braces = text.match_indices(['{', '}']);
    while let Some((start, brace)) = braces.next() {
        let ("{", Some((end, "}"))) = (brace, braces.next()) else {
            return Err("malformed placeholder".to_owned());
        };
        let field = &text[start + 1..end];
        if !placeholders.contains(&field) {
            return Err(format!("unexpected placeholder {field:?}"));
        }
        missing.retain(|&name| name != field);
    }
    match missing.first() {
        Some(field) => Err(format!("missing placeholder {field:?}")),
        None => Ok(()),
    }
}

/// The city's own date on `day` of the Month that `sim` plays, as the clock and the Tally lines name
/// it. The windows count the days of the Month: `month_words::words_of_day`.
pub fn date_line(sim: &HomeSim, day: Day) -> String {
    let date = sim.date_of(day);
    format!("Year {}, Month {}, day {}", date.year, date.month, date.day)
}

pub fn phase_name(text: &HomeText, phase: DayPhase) -> &str {
    text.line(match phase {
        DayPhase::Dawn => "clock.dawn",
        DayPhase::Work => "clock.work",
        DayPhase::Commons => "clock.commons",
        DayPhase::Night => "clock.night",
    })
}

pub fn speed_label(text: &HomeText, speed: HomeSpeed) -> &str {
    text.line(match speed {
        HomeSpeed::Paused => "clock.paused",
        HomeSpeed::One => "clock.speed_1x",
        HomeSpeed::Two => "clock.speed_2x",
        HomeSpeed::Three => "clock.speed_3x",
    })
}

/// What the clock shows now. The day is the tick's, so the date turns at dawn.
pub fn clock_line(text: &HomeText, sim: &HomeSim, speed: HomeSpeed) -> String {
    format!(
        "{}, {}, {}",
        date_line(sim, sim.day()),
        phase_name(text, sim.phase()),
        speed_label(text, speed)
    )
}

/// How many signs the longest `clock_line` of `sim`'s Month has, the day after its last included.
pub fn longest_clock_line(text: &HomeText, sim: &HomeSim) -> usize {
    let days = (1..=sim.data().clock.month_days + 1).map(|day| date_line(sim, day));
    let phases = [
        DayPhase::Dawn,
        DayPhase::Work,
        DayPhase::Commons,
        DayPhase::Night,
    ]
    .map(|phase| phase_name(text, phase));
    let speeds = [
        HomeSpeed::Paused,
        HomeSpeed::One,
        HomeSpeed::Two,
        HomeSpeed::Three,
    ]
    .map(|speed| speed_label(text, speed));
    let longest = |words: &[&str]| words.iter().map(|word| word.chars().count()).max();
    let date = days.map(|date| date.chars().count()).max();
    let separators = 2 * ", ".len();
    separators
        + [date, longest(&phases), longest(&speeds)]
            .into_iter()
            .flatten()
            .sum::<usize>()
}

/// The words on a Docket day's peg: the first event mark's, else "Today" on today's day.
/// A past day has none.
pub fn peg_label(marks: &[PegMark], t: &HomeText, data: &HomeData) -> String {
    let event = marks.iter().find_map(|&mark| event_words(mark, t, data));
    match event {
        Some(words) => words,
        None if marks.contains(&PegMark::Today) => t.line("pegs.today").to_owned(),
        None => String::new(),
    }
}

pub(super) fn event_words(mark: PegMark, t: &HomeText, data: &HomeData) -> Option<String> {
    let plain = |key: &str| t.line(key).to_owned();
    let words = match mark {
        PegMark::QuietSay => plain("pegs.quiet_say"),
        PegMark::Today | PegMark::Past => return None,
        PegMark::Weighing => plain("pegs.weighing"),
        PegMark::Covenant => plain("pegs.covenant"),
        PegMark::LampOut => plain("pegs.lamp_out"),
        PegMark::ShelfReady { .. } => plain("pegs.shelf_ready"),
        PegMark::Trial { bench } => bench_words(t, "pegs.trial", bench),
        PegMark::JobDone { bench } => bench_words(t, "pegs.job_done", bench),
        PegMark::NetsPay { .. } => nets_pay_words(t, data),
    };
    Some(words)
}

fn bench_words(t: &HomeText, key: &str, bench: BenchId) -> String {
    let number = u16::from(bench.0) + 1;
    t.line(key).replace("{n}", &number.to_string())
}

fn nets_pay_words(t: &HomeText, data: &HomeData) -> String {
    let aether = data.jobs.mending_nets.pays_aether.to_string();
    t.line("pegs.nets_pay").replace("{aether}", &aether)
}

/// The keys of a line that counts days: its words for one day, and for any other number.
struct DayCountLine {
    one: &'static str,
    other: &'static str,
}

impl DayCountLine {
    fn counting(&self, days: u16, t: &HomeText) -> String {
        match days {
            1 => t.line(self.one).to_owned(),
            _ => t.line(self.other).replace("{n}", &days.to_string()),
        }
    }
}

const DAYS_LEFT: DayCountLine = DayCountLine {
    one: "stack.day_left",
    other: "stack.days_left",
};
const BENCH_DAYS_LOST: DayCountLine = DayCountLine {
    one: "event_effects.lose_one",
    other: "event_effects.lose",
};
const BENCH_DAYS_GAINED: DayCountLine = DayCountLine {
    one: "event_effects.gain_one",
    other: "event_effects.gain",
};
const BENCH_AWAY: DayCountLine = DayCountLine {
    one: "event_effects.away_one",
    other: "event_effects.away",
};
const IDLE_BENCH_AWAY: DayCountLine = DayCountLine {
    one: "event_effects.away_idle_one",
    other: "event_effects.away_idle",
};

/// The days left on a covenant: "24 days left", "1 day left".
pub fn days_left(n: u16, t: &HomeText) -> String {
    DAYS_LEFT.counting(n, t)
}

/// A measure's last change in words: "Garden shelf +1, day 5". A zero change writes no line, so
/// the delta always carries a sign.
pub fn cause_line(c: &CauseLine, t: &HomeText, data: &HomeData) -> String {
    let cause = cause_words(&c.cause, t, data);
    format!("{cause} {:+}, day {}", c.delta, c.day)
}

/// The words for a measure that has not moved this Month.
pub fn no_cause_line(t: &HomeText) -> String {
    t.line("no_change").to_owned()
}

pub(super) fn cause_words(cause: &Cause, t: &HomeText, data: &HomeData) -> String {
    match cause {
        Cause::Shelf { .. } => t.line("cause.shelf").to_owned(),
        Cause::Use { use_id, from } => use_words(use_id, *from, t, data),
        Cause::Event { id, choice } => event_cause_words(id, &unpicked_label(id, choice, t), t),
        Cause::EventEnded { id } => event_cause_words(id, t.line("events.over"), t),
        Cause::Echo => t.line("cause.echo").to_owned(),
        Cause::Trust {
            faction,
            delta: _,
            reason,
        } => trust_words(*faction, *reason, t),
    }
}

fn use_words(use_id: &str, from: BuildFrom, t: &HomeText, data: &HomeData) -> String {
    let words = t.line(match from {
        BuildFrom::Say => "cause.use_say",
        BuildFrom::Button => "cause.use_button",
    });
    words.replace("{use}", use_object_name(use_id, data))
}

/// The name a built Use goes by in the tree or the Pattern book: "Season Board", "Fallow Trim",
/// "Salt-packed Seals".
pub fn use_object_name<'a>(use_id: &str, data: &'a HomeData) -> &'a str {
    let row = data
        .use_row(use_id)
        .unwrap_or_else(|| panic!("tree: {use_id}: no such use"));
    match &row.object {
        Object::Method(name)
        | Object::Work(name)
        | Object::Service(name)
        | Object::Venture(name) => name.as_str(),
        Object::Pattern(PatternRef::Named(id)) => pattern_name(id, data),
        Object::Pattern(PatternRef::Field) | Object::Common => {
            panic!("tree: {use_id}: a built use has an object name")
        }
    }
}

fn pattern_name<'a>(id: &str, data: &'a HomeData) -> &'a str {
    let row = data.patterns.iter().find(|row| row.id == id);
    &row.unwrap_or_else(|| panic!("pattern_book: {id}: no such Pattern"))
        .name
}

/// "<event title>: <detail>", the detail being a choice label or "over".
pub(super) fn event_cause_words(id: &str, detail: &str, t: &HomeText) -> String {
    format!("{}: {detail}", event_title(id, t))
}

/// An event's name: "Fever on a terrace".
pub fn event_title<'a>(id: &str, t: &'a HomeText) -> &'a str {
    t.line(&format!("events.{id}.title"))
}

/// What an event's card tells under its title.
pub fn event_body<'a>(id: &str, t: &'a HomeText) -> &'a str {
    t.line(&format!("events.{id}.text"))
}

pub(super) fn choice_words<'a>(event: &str, choice: &str, t: &'a HomeText) -> &'a str {
    t.line(&format!("events.{event}.{choice}"))
}

/// A choice's label where its pick is not known: a cause names the choice, not the Bench or job.
pub(super) fn unpicked_label(event: &str, choice: &str, t: &HomeText) -> String {
    choice_words(event, choice, t)
        .replace("{bench}", t.line("events.a_bench"))
        .replace("{job}", t.line("events.a_job"))
}

/// One button of an event card: what it offers, what it will do, and the answer it sends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChoiceRow {
    pub label: String,
    pub detail: String,
    pub enabled: bool,
    pub action: HomeAction,
}

/// What the player picks by pressing a row, together with the choice itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowPick {
    Nothing,
    Bench(BenchId),
    Project(ProjectId),
    /// The choice asks for a running project, and none runs.
    NoProject,
}

impl RowPick {
    fn bench(self) -> Option<BenchId> {
        match self {
            Self::Bench(bench) => Some(bench),
            Self::Nothing | Self::Project(_) | Self::NoProject => None,
        }
    }

    fn project(self) -> Option<ProjectId> {
        match self {
            Self::Project(project) => Some(project),
            Self::Nothing | Self::Bench(_) | Self::NoProject => None,
        }
    }
}

/// The home an effect would change, and the pick it would take.
#[derive(Clone, Copy)]
pub struct EffectContext<'a> {
    pub sim: &'a HomeSim,
    pub text: &'a HomeText,
    pub pick: RowPick,
}

/// The rows of `event`'s card, in the order of its choices: one for each pick a choice can take.
pub fn event_rows(sim: &HomeSim, event: &ScriptedEvent, text: &HomeText) -> Vec<ChoiceRow> {
    let rows_of = |choice| {
        row_picks(choice, sim.ledger())
            .into_iter()
            .map(move |pick| choice_row(&event.id, choice, &EffectContext { sim, text, pick }))
    };
    event.choices.iter().flat_map(rows_of).collect()
}

fn row_picks(choice: &EventChoice, ledger: &Ledger) -> Vec<RowPick> {
    match choice.needs {
        ChoiceNeeds::Nothing => vec![RowPick::Nothing],
        ChoiceNeeds::Bench => {
            let benches = ledger.benches.iter();
            benches.map(|bench| RowPick::Bench(bench.id)).collect()
        }
        ChoiceNeeds::RunningProject => {
            let running = running_projects(ledger);
            if running.is_empty() {
                return vec![RowPick::NoProject];
            }
            running.into_iter().map(RowPick::Project).collect()
        }
    }
}

fn choice_row(event: &str, choice: &EventChoice, ctx: &EffectContext) -> ChoiceRow {
    let effects = choice.effects.iter();
    let effects: Vec<String> = effects.map(|effect| effect_line(effect, ctx)).collect();
    let action = HomeAction::AnswerEvent {
        id: event.to_owned(),
        choice: choice.id.clone(),
        bench: ctx.pick.bench(),
        project: ctx.pick.project(),
    };
    ChoiceRow {
        label: row_label(event, &choice.id, ctx),
        detail: effects.join("; "),
        enabled: ctx.sim.check(&action).is_ok(),
        action,
    }
}

fn row_label(event: &str, choice: &str, ctx: &EffectContext) -> String {
    let words = choice_words(event, choice, ctx.text);
    match ctx.pick {
        RowPick::Nothing => words.to_owned(),
        RowPick::Bench(bench) => words.replace("{bench}", &bench_title(bench, ctx.text)),
        RowPick::Project(project) => on_its_bench(words, &ctx.sim.ledger().projects[&project], ctx),
        RowPick::NoProject => ctx.text.line("events.file").to_owned(),
    }
}

/// `words` with a running project's job and the Bench it holds.
fn on_its_bench(words: &str, project: &Project, ctx: &EffectContext) -> String {
    let bench = project.bench.expect("a running project holds a Bench");
    words
        .replace("{job}", &job_name(&project.job, ctx.sim.data(), ctx.text))
        .replace("{bench}", &bench_title(bench, ctx.text))
}

/// What `effect` will do if the card is answered now, as af_home's `events.rs` applies it.
pub fn effect_line(effect: &EventEffect, ctx: &EffectContext) -> String {
    let text = ctx.text;
    let today = ctx.sim.ledger().day;
    match *effect {
        EventEffect::PayAether(amount) => text
            .line("event_effects.pay")
            .replace("{delta}", &printed_sign(-amount)),
        EventEffect::LoseBenchDaysMostProgress(days) => lost_days_line(days, ctx),
        EventEffect::BenchAway {
            days,
            reason: _,
            pay_on_return_aether,
        } => bench_away_line(days, pay_on_return_aether, ctx),
        EventEffect::MeasureAfter {
            measure,
            delta,
            days,
        } => measure_move_line(
            "event_effects.measure_on",
            measure,
            delta,
            today + days,
            text,
        ),
        EventEffect::IncomeFor {
            aether_per_day,
            days,
        } => text
            .line("event_effects.income_until")
            .replace("{delta}", &printed_sign(aether_per_day))
            .replace("{d}", &(today + days).to_string()),
        EventEffect::MeasureFor {
            measure,
            delta,
            days,
        } => measure_until_line(measure, delta, today + days, ctx),
        EventEffect::AddBenchDays(days) => gained_days_line(days, ctx),
        EventEffect::Nothing => text.line("event_effects.nothing").to_owned(),
    }
}

/// `n` with its sign, the minus as print sets it: "+45", "\u{2212}30".
fn printed_sign(n: i32) -> String {
    signed(n.into()).replace('-', "\u{2212}")
}

/// A job has no more bench-days to lose than it has done.
fn lost_days_line(days: BenchDays, ctx: &EffectContext) -> String {
    let ledger = ctx.sim.ledger();
    let Some(leading) = most_progress(ledger) else {
        return ctx.text.line("event_effects.lose_none").to_owned();
    };
    let project = &ledger.projects[&leading];
    let lost = days.min(project.done);
    bench_days_line(&BENCH_DAYS_LOST, project, lost, project.done - lost, ctx)
}

/// With no job running there is none to gain the days.
fn gained_days_line(days: BenchDays, ctx: &EffectContext) -> String {
    let Some(picked) = ctx.pick.project() else {
        return ctx.text.line("event_effects.nothing").to_owned();
    };
    let project = &ctx.sim.ledger().projects[&picked];
    bench_days_line(&BENCH_DAYS_GAINED, project, days, project.done + days, ctx)
}

fn bench_days_line(
    line: &DayCountLine,
    project: &Project,
    days: BenchDays,
    done_after: BenchDays,
    ctx: &EffectContext,
) -> String {
    let change = format!("{} \u{2192} {done_after}", project.done);
    on_its_bench(&line.counting(days, ctx.text), project, ctx).replace("{change}", &change)
}

fn bench_away_line(days: u16, pay_on_return_aether: i32, ctx: &EffectContext) -> String {
    let bench = ctx.pick.bench();
    let bench = bench.expect("a checked choice that sends a Bench away picks one");
    let back_on = ctx.sim.ledger().day + days;
    let away = away_and_its_job(bench, days, ctx)
        .replace("{bench}", &bench_title(bench, ctx.text))
        .replace("{d}", &back_on.to_string());
    if pay_on_return_aether == 0 {
        return away;
    }
    ctx.text
        .line("event_effects.away_paid")
        .replace("{away}", &away)
        .replace("{delta}", &printed_sign(pay_on_return_aether))
}

fn away_and_its_job(bench: BenchId, days: u16, ctx: &EffectContext) -> String {
    let ledger = ctx.sim.ledger();
    match ledger.benches[usize::from(bench.0)].project {
        Some(project) => {
            let job = job_name(&ledger.projects[&project].job, ctx.sim.data(), ctx.text);
            BENCH_AWAY.counting(days, ctx.text).replace("{job}", &job)
        }
        None => IDLE_BENCH_AWAY.counting(days, ctx.text),
    }
}

/// The measure moves now as far as its clamp lets it, and only that much is given back.
fn measure_until_line(measure: Measure, delta: i32, until_day: Day, ctx: &EffectContext) -> String {
    let now = ctx.sim.ledger().measures.get(measure);
    let now = now.expect("a checked event moves Hearth or Guard");
    let applied = ctx.sim.data().clamp.limit(now + delta) - now;
    if applied == 0 {
        return ctx
            .text
            .line("event_effects.measure_held")
            .replace("{measure}", measure_name(measure, ctx.text))
            .replace("{n}", &now.to_string());
    }
    let key = "event_effects.measure_until";
    measure_move_line(key, measure, applied, until_day, ctx.text)
}

fn measure_move_line(key: &str, measure: Measure, delta: i32, day: Day, t: &HomeText) -> String {
    t.line(key)
        .replace("{measure}", measure_name(measure, t))
        .replace("{delta}", &printed_sign(delta))
        .replace("{d}", &day.to_string())
}

fn trust_words(faction: Faction, reason: TrustReason, t: &HomeText) -> String {
    let words = t.line(match reason {
        TrustReason::AreaFavoured => "cause.trust.area_favoured",
        TrustReason::AreaWary => "cause.trust.area_wary",
        TrustReason::ResultWin => "cause.trust.result_win",
        TrustReason::ResultLoss => "cause.trust.result_loss",
        TrustReason::SetDown => "cause.trust.set_down",
        TrustReason::KeptCovenant => "cause.trust.kept_covenant",
        TrustReason::OpenTrial => "cause.trust.open_trial",
    });
    words.replace("{faction}", faction_name(faction, t))
}

fn faction_card_key(faction: Faction) -> &'static str {
    match faction {
        Faction::Tidewardens => "faction_cards.tidewardens",
        Faction::Ironcrown => "faction_cards.ironcrown",
    }
}

/// A faction's name: "Tidewardens", "Ironcrown".
pub fn faction_name(faction: Faction, t: &HomeText) -> &str {
    t.line(&format!("{}.name", faction_card_key(faction)))
}

/// The five lines of a faction's card, each "<label>: <value>": field, method, blind spot,
/// favours, wary of.
pub fn faction_card_lines(faction: Faction, t: &HomeText) -> [String; 5] {
    let card = faction_card_key(faction);
    ["field", "method", "blind_spot", "favours", "wary_of"].map(|part| {
        let label = t.line(&format!("faction_cards.labels.{part}"));
        format!("{label}: {}", t.line(&format!("{card}.{part}")))
    })
}

/// The first holders of a covenant, the player's own marked: "Tidewardens (you), Ironcrown".
pub fn holders_line(holders: &[Faction], player: Option<Faction>, t: &HomeText) -> String {
    let holder_words = |holder: Faction| {
        let name = faction_name(holder, t);
        if Some(holder) == player {
            t.line("stack.holder_you").replace("{faction}", name)
        } else {
            name.to_owned()
        }
    };
    let words: Vec<String> = holders.iter().copied().map(holder_words).collect();
    words.join(", ")
}

/// A board measure's name: "Hearth", "Guard", "Accord". Learning, Share and Ground are constants,
/// not numbers on the board (R41), so the board never asks for theirs.
pub fn measure_name(measure: Measure, t: &HomeText) -> &str {
    match measure {
        Measure::Hearth | Measure::Guard | Measure::Accord => measure_word(measure, t),
        Measure::Learning | Measure::Share | Measure::Ground => {
            panic!("{measure:?} is not a board measure")
        }
    }
}

/// A measure's name wherever a card states what its use changes, the board's three and the
/// constants a use may still set: "Hearth", "Ground".
pub fn measure_word(measure: Measure, t: &HomeText) -> &str {
    t.line(match measure {
        Measure::Hearth => "measures.hearth",
        Measure::Guard => "measures.guard",
        Measure::Accord => "measures.accord",
        Measure::Learning => "measures.learning",
        Measure::Share => "measures.share",
        Measure::Ground => "measures.ground",
    })
}

/// An area's name: "War", "Planet".
pub fn area_name(area: Area, t: &HomeText) -> &str {
    t.line(match area {
        Area::War => "areas.war",
        Area::Science => "areas.science",
        Area::Planet => "areas.planet",
        Area::People => "areas.people",
        Area::Horizon => "areas.horizon",
        Area::Common => "areas.common",
    })
}

/// A field's name in the tree: "Planetary science", "Engineering". The five ring fields are the
/// Tree wall's, in ring order; Planetary science is the Tidewardens' own.
pub fn field_name(field: Field, t: &HomeText) -> &str {
    t.line(match field {
        Field::ENG => "tree_wall.fields.0",
        Field::MAT => "tree_wall.fields.1",
        Field::PHY => "tree_wall.fields.2",
        Field::COM => "tree_wall.fields.3",
        Field::BIO => "tree_wall.fields.4",
        Field::PLA => "faction_cards.tidewardens.field",
    })
}

/// The Bench panel's title: "Bench 1".
pub fn bench_title(bench: BenchId, t: &HomeText) -> String {
    bench_words(t, "bench_view.title", bench)
}

/// Where an away Bench is and until when: "Away (nursing) until day 14".
pub fn away_line(away: &Away, t: &HomeText) -> String {
    let words = t.line(match away.reason {
        AwayReason::Nursing => "away.nursing",
        AwayReason::MendingTear => "away.mending_tear",
        AwayReason::LanternNets => "away.lantern_nets",
        AwayReason::Racing => "away.racing",
        AwayReason::ShutteringNets => "away.shuttering_nets",
        AwayReason::ClearingQueue => "away.clearing_queue",
        AwayReason::FetchingChime => "away.fetching_chime",
        AwayReason::MendingArcade => "away.mending_arcade",
        AwayReason::AtMarket => "away.at_market",
        AwayReason::TendingLamps => "away.tending_lamps",
    });
    words.replace("{d}", &away.back_on.to_string())
}

/// When a job ends: "Proved at dusk, day 10" for Research, "Done at dusk, day 10" for the rest.
pub fn due_line(job: &Job, day: Day, t: &HomeText) -> String {
    let words = t.line(match job {
        Job::Research { .. } => "bench_view.proved_at",
        Job::MendingNets | Job::ReadyUse { .. } | Job::AskQuestion => "bench_view.done_at",
    });
    words.replace("{d}", &day.to_string())
}

/// The Research job's detail, `aether_paid` in whole Aether:
/// "Planetary science, tier 2. 200 Aether, paid, holding 20 LP".
pub fn research_detail(entry: &TreeEntry, aether_paid: i64, t: &HomeText) -> String {
    let held_lp = entry
        .cost
        .expect("a researched discovery has a cost")
        .headroom_lp;
    t.line("bench_view.research_detail")
        .replace("{field}", field_name(entry.field, t))
        .replace("{tier}", &entry.tier.to_string())
        .replace("{aether}", &aether_paid.to_string())
        .replace("{lp}", &held_lp.to_string())
}

/// The Mending nets job's detail: "Pays 60 Aether when done".
pub fn nets_detail(t: &HomeText, data: &HomeData) -> String {
    let aether = data.jobs.mending_nets.pays_aether.to_string();
    t.line("bench_view.nets_detail")
        .replace("{aether}", &aether)
}

/// The question by its tag: "Ask a question: weather".
pub fn question_label(tag: &str, t: &HomeText) -> String {
    format!("{}: {tag}", t.line("jobs.ask_question"))
}

/// The Ask a question job's detail: "weather. 200 Aether, paid".
pub fn question_detail(tag: &str, aether_paid: i64, t: &HomeText) -> String {
    t.line("question_detail")
        .replace("{tag}", tag)
        .replace("{aether}", &aether_paid.to_string())
}

/// One column of the Tender card: a seal the finder may break and what its use would do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TenderColumn {
    pub area: String,
    pub use_name: String,
    pub object: String,
    pub text: String,
    pub measures: String,
    pub aether: String,
    pub mark: String,
    pub at_home: String,
    /// What a rival's bid pays for this use; none where nobody bids.
    pub payment: Option<String>,
}

/// The Tender card's words (MOCK TenderCard): its title, the three header lines, the prompt, one
/// column per offered seal and the two footer lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TenderCardText {
    pub title: String,
    pub header: [String; 3],
    pub prompt: String,
    pub columns: Vec<TenderColumn>,
    pub footer: [String; 2],
}

/// The Tender card for `options`, their topic having been proved at the dusk of `proved_on` and
/// `income` coming in a day before the use.
pub fn tender_card_text(
    options: &[TenderOption],
    proved_on: Day,
    income: Aether60,
    data: &HomeData,
    t: &HomeText,
) -> TenderCardText {
    let topic = topic_of(options, data);
    TenderCardText {
        title: t.line("tender_card.title").to_owned(),
        header: tender_header(topic, proved_on, data, t),
        prompt: t
            .line("tender_card.prompt")
            .replace("{topic}", discovery_name(&topic.discovery, data)),
        columns: seal_columns(options, income, data, t),
        footer: tender_footer(topic, proved_on, options, income, data, t),
    }
}

/// The quiet Say card's words: its title, the finding, the prompt, one column per use and what
/// every faction receives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuietSayCardText {
    pub title: String,
    pub name: String,
    pub prompt: String,
    pub columns: Vec<TenderColumn>,
    pub gain: String,
}

/// The quiet Say card for `options`, `income` coming in a day before the use. After an open Trial
/// it names the rival's bid and what each use would be paid.
pub fn quiet_say_card_after_the_trial(
    options: &[TenderOption],
    income: Aether60,
    ledger: &Ledger,
    data: &HomeData,
    t: &HomeText,
) -> QuietSayCardText {
    let discovery = &topic_of(options, data).discovery;
    let unopposed = quiet_say_card_text(options, income, data, t);
    match quiet_bid(ledger, data, discovery) {
        Some(bid) => with_the_bid(unopposed, bid, options, discovery_name(discovery, data), t),
        None => unopposed,
    }
}

fn with_the_bid(
    card: QuietSayCardText,
    bid: QuietBid,
    options: &[TenderOption],
    topic: &str,
    t: &HomeText,
) -> QuietSayCardText {
    let rival = faction_name(bid.faction, t);
    let paid_for = |area: Area| if area == bid.area { bid.aether } else { 0 };
    let payment = |area: Area| {
        t.line("quiet_say.payment")
            .replace("{aether}", &paid_for(area).to_string())
    };
    let columns = card.columns.into_iter().zip(options);
    QuietSayCardText {
        title: t.line("quiet_say.bid_title").replace("{faction}", rival),
        prompt: t
            .line("quiet_say.bid_prompt")
            .replace("{topic}", topic)
            .replace("{faction}", rival)
            .replace("{aether}", &bid.aether.to_string())
            .replace("{area}", area_name(bid.area, t)),
        columns: columns
            .map(|(column, option)| TenderColumn {
                payment: Some(payment(option.area)),
                ..column
            })
            .collect(),
        gain: t.line("quiet_say.bid_gain").to_owned(),
        name: card.name,
    }
}

/// The card of a finding that nobody bids for.
pub fn quiet_say_card_text(
    options: &[TenderOption],
    income: Aether60,
    data: &HomeData,
    t: &HomeText,
) -> QuietSayCardText {
    let discovery = &topic_of(options, data).discovery;
    QuietSayCardText {
        title: t.line("quiet_say.title").to_owned(),
        name: discovery_title(discovery, data, t),
        prompt: t
            .line("quiet_say.prompt")
            .replace("{topic}", discovery_name(discovery, data)),
        columns: seal_columns(options, income, data, t),
        gain: t
            .line("quiet_say.gain")
            .replace("{aether}", &data.quiet_say.aether.to_string()),
    }
}

fn seal_columns(
    options: &[TenderOption],
    income: Aether60,
    data: &HomeData,
    t: &HomeText,
) -> Vec<TenderColumn> {
    options
        .iter()
        .map(|option| tender_column(option, income, data, t))
        .collect()
}

/// "PLA-2c Long Count".
fn discovery_title(discovery: &str, data: &HomeData, t: &HomeText) -> String {
    t.line("tender_card.discovery")
        .replace("{id}", discovery)
        .replace("{name}", discovery_name(discovery, data))
}

/// The research topic whose uses `options` offer.
fn topic_of<'a>(options: &[TenderOption], data: &'a HomeData) -> &'a TopicRules {
    options
        .first()
        .and_then(|option| data.use_row(&option.use_id))
        .and_then(|row| data.jobs.research.topic(&row.discovery))
        .expect("a card of seals offers the uses of a research topic")
}

/// "PLA-2c Long Count", "Proved at dusk, day 10", "Finder: Tidewardens - files free".
fn tender_header(topic: &TopicRules, proved_on: Day, data: &HomeData, t: &HomeText) -> [String; 3] {
    let discovery = &topic.discovery;
    [
        discovery_title(discovery, data, t),
        t.line("tender_card.proved")
            .replace("{day}", &proved_on.to_string()),
        t.line("tender_card.finder")
            .replace("{faction}", faction_name(data.tender.finder, t)),
    ]
}

/// What the Keepers file if the finder names nothing, and what the rival answers (V2 L1540 to
/// L1542).
fn tender_footer(
    topic: &TopicRules,
    proved_on: Day,
    options: &[TenderOption],
    income: Aether60,
    data: &HomeData,
    t: &HomeText,
) -> [String; 2] {
    let rules = &data.tender;
    let keepers = keepers_warning(proved_on, options, income, data, t);
    let rival_day = first_dawn_from(rules.rival_day, proved_on);
    let rival = t
        .line("tender_card.rival")
        .replace("{day}", &rival_day.to_string())
        .replace("{rival}", faction_name(rules.rival, t))
        .replace("{names}", area_name(topic.rival_names, t))
        .replace("{if_named}", area_name(topic.rival_if_named, t))
        .replace("{weighing_day}", &rules.weighing_day.to_string())
        .replace("{ground}", &data.weighing.ground);
    [keepers, rival]
}

/// The dawn on which a filing the rules hold until `from_day` falls for a finding proved at the
/// dusk of `proved_on` (af_home `tender`).
fn first_dawn_from(from_day: Day, proved_on: Day) -> Day {
    from_day.max(proved_on + 1)
}

/// "If you name nothing, the Keepers file for the Planet: {use}.", with what that use moves.
fn keepers_warning(
    proved_on: Day,
    options: &[TenderOption],
    income: Aether60,
    data: &HomeData,
    t: &HomeText,
) -> String {
    let rules = &data.tender;
    let option = options
        .iter()
        .find(|option| option.area == rules.keepers_area)
        .expect("every research topic has a use in the Keepers' area");
    let filed = tender_column(option, income, data, t);
    t.line("tender_card.keepers")
        .replace("{area}", &filed.area)
        .replace("{use}", &filed.use_name)
        .replace("{measures}", &filed.measures)
        .replace("{aether}", &filed.aether)
        .replace(
            "{day}",
            &first_dawn_from(rules.keepers_by_day, proved_on).to_string(),
        )
}

fn tender_column(
    option: &TenderOption,
    income: Aether60,
    data: &HomeData,
    t: &HomeText,
) -> TenderColumn {
    let row = data
        .use_row(&option.use_id)
        .unwrap_or_else(|| panic!("tree: {}: no such use", option.use_id));
    TenderColumn {
        area: area_name(option.area, t).to_owned(),
        use_name: use_object_name(&option.use_id, data).to_owned(),
        object: object_kind(&row.object, t).to_owned(),
        text: what_it_brings(row, data, t),
        measures: tender_measures(option, row, data, t),
        aether: tender_aether(option.effect.glean_per_day, income, t),
        mark: option
            .mark
            .clone()
            .unwrap_or_else(|| t.line("tender_card.none").to_owned()),
        at_home: t
            .line(&format!("use_home_lines.{}", option.use_id))
            .to_owned(),
        payment: None,
    }
}

/// What a use brings, as its column says it: the tree's first use, unless the catalog words it for
/// what the Month's rules count (lead 24/12/2026).
fn what_it_brings(row: &Use, data: &HomeData, t: &HomeText) -> String {
    let words = t
        .optional_line(&format!("card_lines.{}", row.id))
        .unwrap_or(&row.first_use);
    with_question_prices(words, row, data)
}

/// The catalog's `{prefix}.{use id}` line for `row`, its prices filled in.
pub fn use_line(prefix: &str, row: &Use, data: &HomeData, t: &HomeText) -> String {
    with_question_prices(t.line(&format!("{prefix}.{}", row.id)), row, data)
}

/// `words` about `row`'s use with the question's prices from the data: `{full}` what asking costs
/// by itself, `{discounted}` what it costs once this use is built.
fn with_question_prices(words: &str, row: &Use, data: &HomeData) -> String {
    let question = &data.jobs.question;
    let full = aether(question.aether.into());
    let discounted = slice_effect(row, BuildFrom::Say, &data.free_use).study_price(
        question.field,
        question.tier,
        full,
    );
    words
        .replace("{full}", &whole_aether(full).to_string())
        .replace("{discounted}", &whole_aether(discounted).to_string())
}

/// What kind of use a built use is: "Service", "Work", "Method", "Pattern".
fn object_kind<'a>(object: &Object, t: &'a HomeText) -> &'a str {
    t.line(match object {
        Object::Method(_) => "objects.method",
        Object::Work(_) => "objects.work",
        Object::Service(_) => "objects.service",
        Object::Venture(_) => "objects.venture",
        Object::Pattern(_) => "objects.pattern",
        Object::Common => panic!("a Tender names a built use"),
    })
}

/// The slice's measure changes, then the Bench jobs' cut where the use makes one:
/// "Hearth +3, Guard -1", "Guard +1, and new Bench jobs take 20% less time (...)".
fn tender_measures(option: &TenderOption, row: &Use, data: &HomeData, t: &HomeText) -> String {
    let parts = effect_words(&option.effect, row, data, t);
    if parts.is_empty() {
        return t.line("tender_card.none").to_owned();
    }
    parts.join(", ")
}

/// What a use moves in the slice, a phrase each: its measure changes, then the Bench jobs' cut
/// where it makes one.
fn effect_words(effect: &SliceEffect, row: &Use, data: &HomeData, t: &HomeText) -> Vec<String> {
    let mut parts: Vec<String> = effect
        .measures
        .iter()
        .map(|&(measure, change)| format!("{} {change:+}", measure_word(measure, t)))
        .collect();
    if effect.bench_cut {
        parts.push(bench_cut_words(row, data, t));
    }
    parts
}

fn bench_cut_words(row: &Use, data: &HomeData, t: &HomeText) -> String {
    let percent = row
        .effects
        .iter()
        .find_map(|effect| match effect {
            Effect::BenchDayDiscount { percent, .. } => Some(*percent),
            _ => None,
        })
        .expect("a use that cuts the Bench jobs has a BenchDayDiscount");
    t.line("tender_card.bench_cut")
        .replace("{percent}", &percent.to_string())
        .replace(
            "{nets}",
            &data.jobs.mending_nets.tables_bench_days.to_string(),
        )
        .replace(
            "{ready}",
            &data.jobs.ready_use.tables_bench_days.to_string(),
        )
}

/// The Aether coming in a day before and after the use: "15 -> 18 a day", "15 a day, unchanged".
fn tender_aether(glean_change: i32, income: Aether60, t: &HomeText) -> String {
    let today = whole_aether(income);
    if glean_change == 0 {
        return t
            .line("tender_card.aether_same")
            .replace("{aether}", &today.to_string());
    }
    t.line("tender_card.aether_change")
        .replace("{from}", &today.to_string())
        .replace("{to}", &(today + i64::from(glean_change)).to_string())
}

/// A Tender card on the Vault, in the Tally Wall's "Faction: Area, Use" wording: "Ironcrown:
/// Science, Season Tables", or "Tidewardens (filed by the Keepers): Planet, Fallow Trim" (V2 L1523).
pub fn vault_line(t: &Tender, data: &HomeData, text: &HomeText) -> String {
    let faction = faction_name(t.faction, text);
    let filer = if t.by_keepers {
        text.line("vault.by_keepers").replace("{faction}", faction)
    } else {
        faction.to_owned()
    };
    text.line("tally.tender")
        .replace("{faction}", &filer)
        .replace("{area}", area_name(t.area, text))
        .replace("{use}", tender_use_name(t, data))
}

/// The Sealing on the call banner (V2 L5479): the ground, the tide table and the question, in
/// `text.ron`'s `sealing` order, the Weighing's ground and finding filled in.
pub fn sealing_lines(w: &Weighing, data: &HomeData, text: &HomeText) -> [String; 3] {
    let topic = discovery_name(&w.tenders[0].discovery, data);
    ["sealing.0", "sealing.1", "sealing.2"].map(|key| {
        text.line(key)
            .replace("{ground}", &w.ground)
            .replace("{topic}", topic)
    })
}

/// The line the Table tells when the Keepers or the rival file a Tender (V2 L1540, L1541); the
/// finder's own filing is the player's, and tells none.
pub fn filed_line(t: &Tender, data: &HomeData, text: &HomeText) -> Option<String> {
    if t.by_keepers {
        Some(text.line("keepers_line").to_owned())
    } else if t.faction == data.tender.rival {
        let line = text
            .line("rival_line")
            .replace("{topic}", discovery_name(&t.discovery, data))
            .replace("{area}", area_name(t.area, text))
            .replace("{use}", tender_use_name(t, data));
        Some(line)
    } else {
        None
    }
}

/// The name of the use a Tender names: its discovery's use for the Tender's area. A filed Tender
/// always names one of them, so a missing one is a broken ledger.
fn tender_use_name<'a>(t: &Tender, data: &'a HomeData) -> &'a str {
    let row = data
        .entry(&t.discovery)
        .and_then(|entry| entry.uses.iter().find(|row| row.area == t.area))
        .unwrap_or_else(|| panic!("tree: {} has no use for {:?}", t.discovery, t.area));
    use_object_name(&row.id, data)
}

/// A discovery's name in the tree: "Long Count".
pub fn discovery_name<'a>(id: &str, data: &'a HomeData) -> &'a str {
    &data
        .entry(id)
        .unwrap_or_else(|| panic!("tree: {id}: no such discovery"))
        .name
}

/// A Weighing's result in words (V2 L582 to L586).
pub fn result_name_text(r: ResultName) -> &'static str {
    match r {
        ResultName::Carried => "Carried",
        ResultName::SetDown => "Set down",
        ResultName::WeighedClose => "Weighed close",
        ResultName::Weighed => "Weighed",
        ResultName::Unweighed => "Unweighed",
    }
}

/// A whole number with a comma every three digits: 1050 is "1,050".
pub fn grouped(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut words = String::new();
    if n < 0 {
        words.push('-');
    }
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            words.push(',');
        }
        words.push(digit);
    }
    words
}

/// The Say card's words (MOCK SayCard): the title and subtitle; V2's rows, then the slice's day-16
/// consequences, each a (label, value) pair; the Bench-idle note; and the Cantor's line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SayCardText {
    pub title: String,
    pub subtitle: String,
    pub rows: Vec<(String, String)>,
    pub note: String,
    pub cantor: String,
}

/// The Say card, once the Say has made the covenant.
pub fn say_card(sim: &HomeSim, text: &HomeText) -> Option<SayCardText> {
    let (ledger, data) = (sim.ledger(), sim.data());
    let say = SayRecord::of(ledger)?;
    Some(SayCardText {
        title: text.line("say_card.title").to_owned(),
        subtitle: say_subtitle(&say, data, text),
        rows: [
            verdict_rows(&say, data, text),
            loss_rows(&say, ledger, data, text),
            consequence_rows(&say, sim, text),
        ]
        .concat(),
        note: text.line("say_card.note").to_owned(),
        cantor: cantor_line(&say, data, text),
    })
}

/// What the Say wrote: the covenant, the Weighing it read and its report, and the Tally line.
struct SayRecord<'a> {
    covenant: &'a Covenant,
    weighing: &'a Weighing,
    report: &'a WeighingReport,
    tally: &'a TallyLine,
}

impl<'a> SayRecord<'a> {
    /// The Say writes the covenant and the Tally line from a recorded Weighing in one dawn step, so
    /// a covenant without them is a broken ledger.
    fn of(ledger: &'a Ledger) -> Option<Self> {
        let covenant = ledger.covenant.as_ref()?;
        let weighing = ledger
            .weighing
            .as_ref()
            .expect("the Say covenants a Weighing");
        Some(Self {
            covenant,
            weighing,
            report: weighing
                .report
                .as_ref()
                .expect("the Say reads a recorded report"),
            tally: ledger
                .tally_line
                .as_ref()
                .expect("the Say writes the Tally line with the covenant"),
        })
    }
}

/// "Weigh House steps, dawn of day 16, PLA-2c Long Count, Cinder Strait".
fn say_subtitle(say: &SayRecord, data: &HomeData, t: &HomeText) -> String {
    let discovery = &say.covenant.discovery;
    t.line("say_card.subtitle")
        .replace("{day}", &say.covenant.day_begun.to_string())
        .replace("{id}", discovery)
        .replace("{name}", discovery_name(discovery, data))
        .replace("{ground}", &say.weighing.ground)
}

/// A row labelled with the `text.ron` line `label_key`.
fn say_row(t: &HomeText, label_key: &str, value: String) -> (String, String) {
    (t.line(label_key).to_owned(), value)
}

/// The result, both Standings with the player's first, and the Say (V2 L1543, L1880).
fn verdict_rows(say: &SayRecord, data: &HomeData, t: &HomeText) -> Vec<(String, String)> {
    let player = data.tender.finder;
    let standing = |faction: Faction| {
        let side = holders_line(&[faction], Some(player), t);
        (
            t.line("say_card.standing").replace("{faction}", &side),
            grouped(say.tally.standing.get(faction).into()),
        )
    };
    let holder = faction_name(say.covenant.say_holder, t);
    vec![
        say_row(
            t,
            "say_card.result",
            result_name_text(say.tally.result).to_owned(),
        ),
        standing(player),
        standing(data.tender.rival),
        (
            t.line("say_card.say_held").replace("{faction}", holder),
            say_value(say.covenant, data, t),
        ),
    ]
}

/// "People: Season Board. Hearth +3, Guard -1, Aether income 15 to 18 a day".
fn say_value(covenant: &Covenant, data: &HomeData, t: &HomeText) -> String {
    let row = covenant_row(covenant, data);
    let effect = slice_effect(row, BuildFrom::Say, &data.free_use);
    let mut parts = effect_words(&effect, row, data, t);
    parts.extend(income_words(effect.glean_per_day, data, t));
    let effects = if parts.is_empty() {
        t.line("say_card.none").to_owned()
    } else {
        parts.join(", ")
    };
    t.line("say_card.say_value")
        .replace("{area}", area_name(covenant.area, t))
        .replace("{use}", use_object_name(&covenant.use_id, data))
        .replace("{effects}", &effects)
}

/// Loading validates the tree, and the Say builds one of its uses.
fn covenant_row<'a>(covenant: &Covenant, data: &'a HomeData) -> &'a Use {
    data.use_row(&covenant.use_id)
        .unwrap_or_else(|| panic!("tree: {}: no such use", covenant.use_id))
}

/// "Aether income 15 to 18 a day", or nothing when the use gleans no more.
fn income_words(glean_change: i32, data: &HomeData, t: &HomeText) -> Option<String> {
    let today = data.income.glean_per_day_aether;
    (glean_change != 0).then(|| {
        t.line("say_card.aether_income")
            .replace("{from}", &today.to_string())
            .replace("{to}", &(today + glean_change).to_string())
    })
}

/// The Dissent, what each side lost, the Aether carried home and the Notes (V2 L1880 to L1892).
fn loss_rows(
    say: &SayRecord,
    ledger: &Ledger,
    data: &HomeData,
    t: &HomeText,
) -> Vec<(String, String)> {
    let (player, rival) = (data.tender.finder, data.tender.rival);
    let report = say.report;
    // A side loses the anchors the other side destroys; the rival's losses are the player's work.
    let anchors_lost = [
        (rival, report.anchors_destroyed.get(player)),
        (player, report.anchors_destroyed.get(rival)),
    ];
    let hands_lost = [player, rival].map(|faction| (faction, report.hands_lost.get(faction)));
    let rules = &data.weighing;
    vec![
        say_row(
            t,
            "say_card.dissent",
            dissent_value(report, ledger, rules, t),
        ),
        say_row(t, "say_card.anchors_lost", side_counts(&anchors_lost, t)),
        say_row(t, "say_card.hands_lost", side_counts(&hands_lost, t)),
        say_row(
            t,
            "say_card.aether_home",
            aether_carried(report, player, rules, t),
        ),
        say_row(t, "say_card.notes", notes_value(ledger, player, rules, t)),
    ]
}

/// "Ironcrown: 1 Dissent": the side this Weighing's Dissent went to, with its count in the ledger;
/// "none" on a draw or an early surrender.
fn dissent_value(
    report: &WeighingReport,
    ledger: &Ledger,
    rules: &WeighRules,
    t: &HomeText,
) -> String {
    match dissent_to(report, rules) {
        Some(faction) => t
            .line("say_card.dissent_count")
            .replace("{faction}", faction_name(faction, t))
            .replace("{n}", &ledger.dissents.get(faction).to_string()),
        None => t.line("say_card.none").to_owned(),
    }
}

/// "Ironcrown 3, Tidewardens 2".
fn side_counts(counts: &[(Faction, u16)], t: &HomeText) -> String {
    let words: Vec<String> = counts
        .iter()
        .map(|&(faction, n)| {
            t.line("say_card.side_count")
                .replace("{faction}", faction_name(faction, t))
                .replace("{n}", &n.to_string())
        })
        .collect();
    words.join(", ")
}

/// "300 banked (held 410 at the bell; at most 300). Not halved: you destroyed 3 anchors, not more
/// than 4" (V2 L2052, R79).
fn aether_carried(
    report: &WeighingReport,
    player: Faction,
    rules: &WeighRules,
    t: &HomeText,
) -> String {
    let destroyed = report.anchors_destroyed.get(player);
    let halving_key = if destroyed > rules.halve_above_anchors {
        "say_card.halved"
    } else {
        "say_card.not_halved"
    };
    let halving = t
        .line(halving_key)
        .replace("{n}", &destroyed.to_string())
        .replace("{limit}", &rules.halve_above_anchors.to_string());
    t.line("say_card.aether_banked")
        .replace(
            "{banked}",
            &grouped(aether_home(report, player, rules).into()),
        )
        .replace("{held}", &grouped(report.aether_at_bell.get(player).into()))
        .replace("{cap}", &grouped(rules.hold_cap_aether.into()))
        .replace("{halving}", &halving)
}

/// "PLA 3": the Notes the player holds in their home field.
fn notes_value(ledger: &Ledger, player: Faction, rules: &WeighRules, t: &HomeText) -> String {
    let field = rules
        .home_fields
        .iter()
        .find_map(|&(faction, field)| (faction == player).then_some(field))
        .expect("validated weighing rules assign each faction a home field");
    let notes = ledger.notes.get(&(player, field)).copied().unwrap_or(0);
    t.line("say_card.notes_value")
        .replace("{field}", &format!("{field:?}"))
        .replace("{n}", &notes.to_string())
}

/// The slice's day-16 consequences (V2 L1569): the covenant's length, the lamp, the Mark and the
/// Tally line.
fn consequence_rows(say: &SayRecord, sim: &HomeSim, t: &HomeText) -> Vec<(String, String)> {
    let covenant = say.covenant;
    let mark = mark_value(sim.ledger(), covenant, sim.data(), t);
    vec![
        say_row(t, "say_card.covenant", covenant_value(covenant, sim, t)),
        say_row(t, "say_card.lamp", lamp_value(covenant, t)),
        say_row(t, "say_card.mark", mark),
        say_row(t, "say_card.tally_wall", tally_text(say.tally, sim, t).head),
    ]
}

/// "30 days, to Day 45 of 45": the length, to the lamp's last covenant day.
fn covenant_value(covenant: &Covenant, sim: &HomeSim, t: &HomeText) -> String {
    let key = match covenant.rider {
        Some(Rider::Shorten) => "say_card.covenant_days_shorten",
        None => "say_card.covenant_days",
    };
    let last_day = covenant.day_begun + covenant.length_days - 1;
    t.line(key)
        .replace("{days}", &covenant.length_days.to_string())
        .replace("{date}", &words_of_day(last_day, sim, t))
}

/// "Lit, People, 30 / 30": the lamp, its area and the rings left of the covenant's length.
fn lamp_value(covenant: &Covenant, t: &HomeText) -> String {
    let key = if covenant.out {
        "say_card.lamp_out"
    } else {
        "say_card.lamp_lit"
    };
    t.line(key)
        .replace("{area}", area_name(covenant.area, t))
        .replace("{left}", &covenant.rings_left.to_string())
        .replace("{days}", &covenant.length_days.to_string())
}

/// The Mark the covenant's use set, "Open Almanac", or "none" where the slice keeps none.
fn mark_value(ledger: &Ledger, covenant: &Covenant, data: &HomeData, t: &HomeText) -> String {
    covenant_row(covenant, data)
        .mark
        .as_ref()
        .filter(|mark| ledger.marks.contains(mark.as_str()))
        .cloned()
        .unwrap_or_else(|| t.line("say_card.none").to_owned())
}

/// The Cantor reads the Say (V2 L1551): who holds it and what stands, or the Keepers' rule on a
/// draw.
fn cantor_line(say: &SayRecord, data: &HomeData, t: &HomeText) -> String {
    let covenant = say.covenant;
    let line = if covenant.weighed {
        let other = other_side(say.weighing, covenant.say_holder);
        t.line("cantor.weighed")
            .replace("{holder}", faction_name(covenant.say_holder, t))
            .replace("{other}", faction_name(other, t))
    } else {
        t.line("cantor.unweighed").to_owned()
    };
    line.replace("{discovery}", discovery_name(&covenant.discovery, data))
        .replace("{area}", area_name(covenant.area, t))
        .replace("{use}", use_object_name(&covenant.use_id, data))
        .replace("{days}", &covenant.length_days.to_string())
}

/// The side whose Tender does not hold the Say.
fn other_side(weighing: &Weighing, holder: Faction) -> Faction {
    weighing
        .tenders
        .iter()
        .map(|tender| tender.faction)
        .find(|&faction| faction != holder)
        .expect("a Weighing weighs two sides' Tenders")
}

/// A Bench's pick on the day-16 panel (V2 L1569): keep its running job, leave it idle, or give it
/// one of the jobs the sim offers it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Keep,
    Idle,
    Job(JobChoice),
}

/// One Bench on the panel: its hall line, whether it was the fixed nets Bench, its picks with
/// their words in the order shown, and the pick the panel opens on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenchRow {
    pub bench: BenchId,
    pub now: String,
    pub was_fixed: bool,
    pub options: Vec<(Pick, PickWords)>,
    opens_on: Option<Pick>,
}

/// A pick's label, and the line under it where the pick has one: a Ready a use row's bench-days
/// (MOCK SayCard), or what a job takes from the purse.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PickWords {
    pub label: String,
    pub meta: Option<String>,
}

impl PickWords {
    fn one_line(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            meta: None,
        }
    }
}

impl BenchRow {
    /// Keep for a busy Bench; for a free one the first job it can be given that costs nothing,
    /// and nothing where it has none (owner 24/12/2026, question 177c650c).
    pub fn default_pick(&self) -> Option<&Pick> {
        self.opens_on.as_ref()
    }
}

/// The Bench panel while a Bench is idle, after the Say and whenever a job ends from then on (MOCK
/// SayCard, "Both Benches are free"; V2 L1569, R58).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenchPanel {
    pub title: String,
    pub hint: String,
    pub rows: [BenchRow; 2],
    pub notes: Vec<String>,
}

// The panel's rows read the hall lines' words; the hall's ring is not drawn on the panel.
const NO_RING_SEGMENTS: u16 = 0;

/// The panel as the sim stands: each Bench's row lists Keep (when it has a project), Idle, and one
/// Job per `sim.offers(bench)`; the notes explain the kinds of job that cost nothing. None while
/// both Benches work.
pub fn bench_panel(sim: &HomeSim, text: &HomeText) -> Option<BenchPanel> {
    let benches = &sim.ledger().benches;
    let title = bench_panel_title(benches, text)?;
    let halls = hall_lines(sim, text, NO_RING_SEGMENTS);
    let first_jobs = first_jobs(sim);
    let rows = std::array::from_fn(|index| {
        let (bench, hall) = (&benches[index], &halls[index].line);
        bench_row(sim, bench, hall, first_jobs[index].clone(), text)
    });
    let notes = job_notes(&rows, sim.data(), text);
    Some(BenchPanel {
        title,
        hint: text.line("bench_panel.hint").to_owned(),
        rows,
        notes,
    })
}

/// "Both Benches are free", or "Bench 2 is free" while the other one works. None while both work.
fn bench_panel_title(benches: &[Bench; 2], text: &HomeText) -> Option<String> {
    let one_free = |bench: &Bench| bench_words(text, "bench_panel.title_one", bench.id);
    let [first, second] = benches;
    match (first.project, second.project) {
        (None, None) => Some(text.line("bench_panel.title").to_owned()),
        (None, Some(_)) => Some(one_free(first)),
        (Some(_), None) => Some(one_free(second)),
        (Some(_), Some(_)) => None,
    }
}

/// The free job each free Bench opens on once the Benches before it have theirs. None for a busy
/// Bench, which is offered nothing.
fn first_jobs(sim: &HomeSim) -> [Option<JobChoice>; 2] {
    let mut scratch = scratch_home(sim);
    std::array::from_fn(|index| {
        let bench = sim.ledger().benches[index].id;
        give_first_free_job(sim, &mut scratch, bench)
    })
}

/// The panel's picks once the player has picked `pick` for the Bench of `row`. The other Bench keeps
/// its pick, unless that job can no longer be given beside the new one: then it takes its next that
/// costs nothing, or none, as a click on one Bench must not spend Aether on the other.
pub fn picks_after(
    sim: &HomeSim,
    picks: &[Option<Pick>; 2],
    row: usize,
    pick: &Pick,
) -> [Option<Pick>; 2] {
    let benches = &sim.ledger().benches;
    let mut scratch = scratch_home(sim);
    if let Pick::Job(job) = pick {
        give_if_allowed(&mut scratch, benches[row].id, job);
    }
    std::array::from_fn(|index| {
        if index == row {
            return Some(pick.clone());
        }
        let bench = benches[index].id;
        let Some(Pick::Job(job)) = &picks[index] else {
            return picks[index].clone();
        };
        if give_if_allowed(&mut scratch, bench, job) {
            return picks[index].clone();
        }
        give_first_free_job(sim, &mut scratch, bench).map(Pick::Job)
    })
}

/// Gives `bench` the first job it is offered that costs nothing and that `scratch` allows, and
/// names it.
fn give_first_free_job(sim: &HomeSim, scratch: &mut HomeSim, bench: BenchId) -> Option<JobChoice> {
    sim.offers(bench)
        .into_iter()
        .filter(|job| sim.price(job) == 0)
        .find(|job| give_if_allowed(scratch, bench, job))
}

/// A copy of `sim` to try orders on, so that the sim's own rules answer. The Say card's Continue
/// opens the panel before its dismissal reaches the sim, so the copy dismisses the Say first; with
/// no Say open that order changes nothing.
fn scratch_home(sim: &HomeSim) -> HomeSim {
    let save = sim.save();
    let mut scratch = HomeSim::from_save(sim.data().clone(), save, sim.pack().cloned())
        .expect("a running home loads from its own save");
    order(&mut scratch, HomeAction::Dismiss(Prompt::Say));
    scratch
}

fn order(sim: &mut HomeSim, action: HomeAction) {
    let tick = sim.tick();
    sim.apply_held(&[HomeCommand { tick, action }]);
}

/// Gives `job` to `bench` on `scratch` when its rules allow that, and says whether they did.
fn give_if_allowed(scratch: &mut HomeSim, bench: BenchId, job: &JobChoice) -> bool {
    let assign = HomeAction::Assign {
        bench,
        job: job.clone(),
    };
    let allowed = scratch.check(&assign).is_ok();
    if allowed {
        order(scratch, assign);
    }
    allowed
}

fn bench_row(
    sim: &HomeSim,
    bench: &Bench,
    now: &str,
    first_job: Option<JobChoice>,
    t: &HomeText,
) -> BenchRow {
    let data = sim.data();
    let keep = bench
        .project
        .map(|_| (Pick::Keep, PickWords::one_line(t.line("bench_panel.keep"))));
    let idle = (Pick::Idle, PickWords::one_line(t.line("bench_panel.idle")));
    let jobs = sim.offers(bench.id).into_iter().map(|job| {
        let words = panel_job_words(sim, &job, t);
        (Pick::Job(job), words)
    });
    let nets = &data.jobs.mending_nets;
    let kept = bench.project.map(|_| Pick::Keep);
    BenchRow {
        bench: bench.id,
        now: now.to_owned(),
        was_fixed: bench.id.0 == nets.fixed_bench && sim.ledger().day > nets.fixed_to_day,
        options: keep.into_iter().chain([idle]).chain(jobs).collect(),
        opens_on: first_job.map(Pick::Job).or(kept),
    }
}

/// An offered job's words on the panel: those of every list, and under a job that takes Aether
/// what it takes, since the player may pick that job.
fn panel_job_words(sim: &HomeSim, job: &JobChoice, t: &HomeText) -> PickWords {
    let words = offered_job_words(sim, job, t);
    let cost_line = match job {
        JobChoice::Research { discovery } => research_cost_line(sim, discovery, t),
        JobChoice::AskQuestion { .. } => t.line("bench_panel.notes.ask_question").to_owned(),
        // Neither takes Aether; a Ready a use row's second line states its bench-days.
        JobChoice::MendingNets | JobChoice::ReadyUse { .. } => return words,
    };
    let cost = sim.price(job);
    PickWords {
        meta: (cost > 0).then(|| cost_line.replace("{aether}", &whole_aether(cost).to_string())),
        ..words
    }
}

/// The tree wall's cost line for `discovery`, its Aether still to be filled in.
fn research_cost_line(sim: &HomeSim, discovery: &str, t: &HomeText) -> String {
    let job = Job::Research {
        discovery: discovery.to_owned(),
    };
    let days = jobs::needed(sim.data(), &job, sim.tables_in_effect());
    t.line("tile_cost").replace("{days}", &days.to_string())
}

/// The plain summary after "Close the Month" (M14 Task 10, MOCK SummaryCard's order and words): the
/// Say, each finding settled quietly, the measures at day 1 and at the close, V2's three Aims each
/// met or missed, and the purse. A Month closed with no Say has no Say line. The fourth Aim is
/// `summary_v3_lines`'s.
pub fn summary_dialog_lines(s: &Summary, data: &HomeData, text: &HomeText) -> Vec<String> {
    let say = s.say.as_ref().map(|(holder, area, use_id)| {
        text.line("summary_say")
            .replace(
                "{discovery}",
                discovery_name(discovery_of_use(use_id, data), data),
            )
            .replace("{area}", area_name(*area, text))
            .replace("{holder}", faction_name(*holder, text))
    });
    let mut lines: Vec<String> = say.into_iter().collect();
    lines.extend(
        s.quiet_says
            .iter()
            .map(|quiet| quiet_say_summary(quiet, data, text)),
    );
    lines.push(text.line("summary_measures_head").to_owned());
    lines.extend(measure_rows(&s.start, &s.end, text));
    lines.push(text.line("summary_aims_head").to_owned());
    let v2_aims = s.aims.iter().filter(|a| a.aim != Aim::Question);
    lines.extend(v2_aims.map(|aim| aim_result_line(aim, text)));
    lines.push(format!(
        "{}: {}",
        text.line("purse.aether"),
        whole_aether(s.aether)
    ));
    lines
}

/// What a finding settled quietly was first used for, and what became of a rival's bid.
fn quiet_say_summary(quiet: &QuietSay, data: &HomeData, text: &HomeText) -> String {
    let key = match quiet.bid {
        None => "summary_quiet_say",
        Some(_) if quiet.refuses_the_bid() => "summary_bid_refused",
        Some(_) => "summary_bid_taken",
    };
    let wanted = quiet.bid.unwrap_or(quiet.area);
    text.line(key)
        .replace("{topic}", discovery_name(&quiet.discovery, data))
        .replace("{area}", area_name(quiet.area, text))
        .replace("{faction}", faction_name(data.tender.rival, text))
        .replace("{wanted}", area_name(wanted, text))
}

/// What V3 adds to the summary (V3 L6060, L6061): the fourth Aim met or missed, the card sealed
/// for next Month when a question was answered, and the Age seed.
pub fn summary_v3_lines(s: &Summary, pack: Option<&SlicePack>, text: &HomeText) -> Vec<String> {
    let question = s.aims.iter().filter(|a| a.aim == Aim::Question);
    let mut lines: Vec<String> = question.map(|aim| question_aim_line(aim, text)).collect();
    lines.extend(s.sealed.as_deref().map(|id| {
        text.line("sealed_line")
            .replace("{name}", play_name(id, pack))
    }));
    lines.push(
        text.line("age_seed_line")
            .replace("{seed}", &format_seed(s.age_seed)),
    );
    lines
}

/// What the card at the start of `sim`'s Month says: that it begins, what stayed of the Months before
/// and, with no topic left to research, what the player can do instead (H8).
pub fn month_begins_lines(sim: &HomeSim, text: &HomeText) -> Vec<String> {
    let mut lines = vec![text.line("placeholder.start_card").to_owned()];
    lines.extend(kept_lines(sim, text));
    if !has_an_open_topic(sim) {
        lines.extend(without_a_topic_lines(sim, text));
    }
    lines
}

/// The findings, uses and cards of the Months before, a line for each kind there is any of.
fn kept_lines(sim: &HomeSim, text: &HomeText) -> Vec<String> {
    let (carried, data) = (&sim.setup().carried, sim.data());
    let findings = carried.findings.iter().map(|id| discovery_name(id, data));
    let uses = carried.uses.iter();
    let uses = uses.map(|built| use_object_name(&built.use_id, data));
    let cards = carried.cards.iter().map(|id| play_name(id, sim.pack()));
    let kinds: [(&str, Vec<&str>); 3] = [
        ("month_begins.findings", findings.collect()),
        ("month_begins.uses", uses.collect()),
        ("month_begins.cards", cards.collect()),
    ];
    kinds
        .into_iter()
        .filter(|(_, names)| !names.is_empty())
        .map(|(key, names)| text.line(key).replace("{names}", &names.join(", ")))
        .collect()
}

fn has_an_open_topic(sim: &HomeSim) -> bool {
    let mut topics = sim.data().jobs.research.topics.iter();
    topics.any(|topic| sim.ledger().discoveries[&topic.discovery] == DiscoveryState::Open)
}

fn without_a_topic_lines(sim: &HomeSim, text: &HomeText) -> Vec<String> {
    let (jobs, shelf) = (&sim.data().jobs, &sim.data().shelf);
    let mut lines = vec![
        text.line("month_begins.no_topic").to_owned(),
        text.line("month_begins.nets")
            .replace("{aether}", &jobs.mending_nets.pays_aether.to_string()),
        text.line("month_begins.shelf")
            .replace("{aether}", &shelf.aether.to_string())
            .replace("{hearth}", &signed(shelf.hearth.into())),
    ];
    if can_ever_ask(sim) {
        let from_day = jobs.question.from_day.to_string();
        lines.push(
            text.line("month_begins.question")
                .replace("{day}", &from_day),
        );
    }
    lines
}

/// The start card's words (V2 L1552): the title, the Aims under their heading, the first step and
/// the Begin button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartCardText {
    pub title: String,
    pub aims_heading: String,
    pub aims: Vec<String>,
    pub first_step: String,
    pub begin: String,
}

/// The start card with one line for each Aim of `targets`, in the summary's words.
pub fn start_card_lines(targets: &[(Aim, i64)], text: &HomeText) -> StartCardText {
    let line = |key: &str| text.line(key).to_owned();
    StartCardText {
        title: line("start_card.title"),
        aims_heading: line("start_card.aims_heading"),
        aims: targets
            .iter()
            .map(|&(aim, target)| aim_label(aim, target, text))
            .collect(),
        first_step: line("start_card.first_step"),
        begin: line("start_card.begin"),
    }
}

/// The full summary card's words (V2 L1553, V3 L6060 and L6061).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SummaryText {
    pub title: String,
    pub lines: Vec<String>,
    /// Dr. Tallis's name, then the line they speak.
    pub tallis: (String, String),
    /// "Start a new Month", then "Quit".
    pub buttons: [String; 2],
}

/// The summary card: the plain summary's lines, V3's, then the rest of V2's.
pub fn summary_text(s: &Summary, sim: &HomeSim, text: &HomeText) -> SummaryText {
    let line = |key: &str| text.line(key).to_owned();
    SummaryText {
        title: line("close_title"),
        lines: [
            summary_dialog_lines(s, sim.data(), text),
            summary_v3_lines(s, sim.pack(), text),
            summary_more_lines(s, sim, text),
        ]
        .concat(),
        tallis: (line("tallis_speaker"), line("tallis")),
        buttons: [line("start_a_new_month"), line("summary_card.quit")],
    }
}

/// The rest of V2's summary (V2 L1553): the Dissents, the player's Hands lost, the Notes, the
/// Mark, the Tally line and the Soundings.
pub fn summary_more_lines(s: &Summary, sim: &HomeSim, text: &HomeText) -> Vec<String> {
    let count = |key: &str, n: u16| text.line(key).replace("{n}", &n.to_string());
    let hands_lost = s.hands_lost.get(sim.data().tender.finder);
    let mut lines = vec![
        dissents_line(s.dissents, text),
        count("summary_card.hands", hands_lost),
        count("summary_card.notes", s.notes_pla),
        mark_line(s.mark.as_deref(), text),
    ];
    lines.extend(tally_lines(s.tally.as_ref(), sim, text));
    lines.push(
        text.line("summary_card.soundings")
            .replace("{built}", &s.soundings_built.to_string()),
    );
    lines
}

/// "Dissents: Tidewardens 0, Ironcrown 1".
fn dissents_line(dissents: PerFaction<u16>, text: &HomeText) -> String {
    text.line("summary_card.dissents")
        .replace("{t}", &dissents.tidewardens.to_string())
        .replace("{i}", &dissents.ironcrown.to_string())
}

/// "Mark: Open Almanac", or "Mark: none".
fn mark_line(mark: Option<&str>, text: &HomeText) -> String {
    match mark {
        Some(mark) => text.line("summary_card.mark").replace("{mark}", mark),
        None => text.line("summary_card.mark_none").to_owned(),
    }
}

/// The Tally Wall's line and the two Tenders under it, or "Tally line: none" for a Month without
/// a Weighing.
fn tally_lines(tally: Option<&TallyLine>, sim: &HomeSim, text: &HomeText) -> Vec<String> {
    let Some(tally) = tally else {
        return vec![text.line("summary_card.tally_none").to_owned()];
    };
    let words = tally_text(tally, sim, text);
    let head = text
        .line("summary_card.tally")
        .replace("{head}", &words.head);
    vec![head, words.held, words.lost]
}

/// A card's play name; its id when `pack` does not hold the card.
pub fn play_name<'a>(id: &'a str, pack: Option<&'a SlicePack>) -> &'a str {
    pack.and_then(|pack| pack.card(id))
        .and_then(|card| card.game.as_ref())
        .map_or(id, |game| game.name.as_str())
}

/// The board's line once the question is proved: "Proved: <play name>. Real science, shelved in the
/// Library." (V3 L6057).
pub fn board_proved_line(id: &str, pack: Option<&SlicePack>, text: &HomeText) -> String {
    text.line("board_proved")
        .replace("{name}", play_name(id, pack))
}

/// The id of the discovery in the tree whose uses hold `use_id`: "PLA-2c" for "PLA-2c.Science".
fn discovery_of_use<'a>(use_id: &str, data: &'a HomeData) -> &'a str {
    &data
        .tree
        .iter()
        .find(|entry| entry.rows().any(|row| row.id == use_id))
        .unwrap_or_else(|| panic!("tree: {use_id}: no such use"))
        .id
}

/// "Hearth, 55, 57": each board measure at day 1 and at the close, under "Measure, Day 1, Day 46".
fn measure_rows(start: &Measures, end: &Measures, text: &HomeText) -> [String; 3] {
    let row = |measure: Measure, at_start: i32, at_end: i32| {
        format!("{}, {at_start}, {at_end}", measure_name(measure, text))
    };
    [
        row(Measure::Hearth, start.hearth, end.hearth),
        row(Measure::Guard, start.guard, end.guard),
        row(Measure::Accord, start.accord, end.accord),
    ]
}

/// "Hearth 58 or more: 57, missed"; "300 Aether in the purse: 910, met" (V2 L1552).
fn aim_result_line(a: &AimResult, text: &HomeText) -> String {
    format!(
        "{}: {}, {}",
        aim_label(a.aim, a.target, text),
        a.value,
        aim_verdict(a, text)
    )
}

/// "A question asked and answered: met": a yes or no, so it shows no count (V3 L6060).
fn question_aim_line(a: &AimResult, text: &HomeText) -> String {
    format!(
        "{}: {}",
        aim_label(a.aim, a.target, text),
        aim_verdict(a, text)
    )
}

/// "Hearth 58 or more": what an Aim asks for, on the start card and the summary.
fn aim_label(aim: Aim, target: i64, text: &HomeText) -> String {
    let key = match aim {
        Aim::Hearth => "aim_hearth",
        Aim::Guard => "aim_guard",
        Aim::Purse => "aim_purse",
        Aim::Question => "aim_question",
    };
    text.line(key).replace("{n}", &target.to_string())
}

fn aim_verdict<'a>(a: &AimResult, text: &'a HomeText) -> &'a str {
    text.line(if a.met { "aim_met" } else { "aim_missed" })
}

/// The alert of a save that could not be written: "The Table could not be saved: <error>".
pub fn save_failed_line(error: &SaveError, t: &HomeText) -> String {
    let (key, cause) = match error {
        SaveError::NotKept(cause) => ("save.not_kept", cause),
        SaveError::NotWritten(cause) => ("save.failed", cause),
    };
    t.line(key).replace("{error}", cause)
}

/// The alert of a save that could not be loaded and was renamed to `bad` (HA 3.16).
pub fn set_aside_line(bad: &Path, t: &HomeText) -> String {
    t.line("save.set_aside")
        .replace("{bad}", &bad.display().to_string())
}

/// The alert of a finished Month that none can follow, for `error`.
pub fn no_next_month_line(error: &str, t: &HomeText) -> String {
    t.line("save.no_next_month").replace("{error}", error)
}

/// "(was fixed on Mending nets to day 15)", beside the fixed nets Bench's row (MOCK SayCard).
pub fn was_fixed_line(data: &HomeData, t: &HomeText) -> String {
    t.line("bench_panel.was_fixed")
        .replace("{job}", t.line("jobs.mending_nets"))
        .replace("{day}", &data.jobs.mending_nets.fixed_to_day.to_string())
}

/// An offered job's words: "Mending nets"; "Ask a question: weather"; "Ready a use: Fallow Trim"
/// over its bench-days.
pub fn offered_job_words(sim: &HomeSim, job: &JobChoice, t: &HomeText) -> PickWords {
    let data = sim.data();
    match job {
        JobChoice::Research { discovery } => PickWords::one_line(discovery_name(discovery, data)),
        JobChoice::MendingNets => PickWords::one_line(t.line("jobs.mending_nets")),
        JobChoice::ReadyUse { use_id } => {
            let needed = ready_use_needed(sim, use_id);
            let [label, meta] = ready_use_lines(use_object_name(use_id, data), needed, t);
            PickWords {
                label,
                meta: Some(meta),
            }
        }
        JobChoice::AskQuestion { tag } => PickWords::one_line(question_label(tag, t)),
    }
}

/// The bench-days readying `use_id` takes if it starts now: fewer while Season Tables stands
/// (V2 L1546, L1569).
fn ready_use_needed(sim: &HomeSim, use_id: &str) -> BenchDays {
    let state = HomeState {
        tick: sim.tick(),
        ledger: sim.ledger().clone(),
    };
    let job = Job::ReadyUse {
        use_id: use_id.to_owned(),
    };
    jobs::needed(sim.data(), &job, tables_in_effect(&state, sim.data()))
}

/// A Ready a use row's two lines (MOCK SayCard): "Ready a use: Fallow Trim" and "5 bench-days,
/// banked against the locked use".
pub fn ready_use_lines(use_name: &str, needed: BenchDays, text: &HomeText) -> [String; 2] {
    [
        text.line("ready_use_title").replace("{use}", use_name),
        text.line("ready_use_meta")
            .replace("{n}", &needed.to_string()),
    ]
}

/// A free-use button's words (V2 L1550, L1578): its title, its price, what it moves and whether
/// the purse can pay for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UseButtonText {
    pub title: String,
    pub price: String,
    pub effect: String,
    pub affordable: bool,
}

/// "Build Season Board", "free (readied)" or "100 Aether", and "Hearth +1, Guard -1, Aether +3 a
/// day. No Mark."; a button never sets a Mark (V2 L2026).
pub fn use_button_lines(
    b: &UseButton,
    use_name: &str,
    purse: Aether60,
    text: &HomeText,
) -> UseButtonText {
    let price = if b.readied {
        text.line("free_use_free").to_owned()
    } else {
        text.line("free_use_price")
            .replace("{n}", &whole_aether(b.price).to_string())
    };
    UseButtonText {
        title: text.line("free_use_build").replace("{use}", use_name),
        price,
        effect: button_effect_line(&b.effect, text),
        affordable: purse >= b.price,
    }
}

/// The measures and Aether a button build moves, or that it moves none; then the Bench jobs' cut
/// where it makes one; then "No Mark.".
fn button_effect_line(effect: &SliceEffect, text: &HomeText) -> String {
    let mut moves: Vec<String> = effect
        .measures
        .iter()
        .map(|&(measure, change)| format!("{} {change:+}", measure_word(measure, text)))
        .collect();
    if effect.glean_per_day != 0 {
        let delta = format!("{:+}", effect.glean_per_day);
        moves.push(text.line("free_use_aether").replace("{delta}", &delta));
    }
    let moved = if moves.is_empty() {
        text.line("free_use_no_measure").to_owned()
    } else {
        format!("{}.", moves.join(", "))
    };
    let cut = effect.bench_cut.then(|| text.line("tables_effect"));
    [moved.as_str()]
        .into_iter()
        .chain(cut)
        .chain([text.line("no_mark")])
        .collect::<Vec<&str>>()
        .join(" ")
}

/// One note per kind of job offered on either row, in the order the rows offer them.
fn job_notes(rows: &[BenchRow; 2], data: &HomeData, t: &HomeText) -> Vec<String> {
    let mut notes = Vec::new();
    let offered = rows.iter().flat_map(|row| &row.options);
    for (pick, _) in offered {
        let Pick::Job(job) = pick else {
            continue;
        };
        if let Some(note) = job_note(job, data, t)
            && !notes.contains(&note)
        {
            notes.push(note);
        }
    }
    notes
}

/// The `bench_panel.notes` line of a job's kind. Research and the question have none below the
/// rows: what they cost stands on the job itself (`panel_job_words`).
fn job_note(job: &JobChoice, data: &HomeData, t: &HomeText) -> Option<String> {
    let note = match job {
        JobChoice::Research { .. } | JobChoice::AskQuestion { .. } => return None,
        JobChoice::MendingNets => t
            .line("bench_panel.notes.mending_nets")
            .replace("{aether}", &data.jobs.mending_nets.pays_aether.to_string()),
        JobChoice::ReadyUse { .. } => t
            .line("bench_panel.notes.ready_use")
            .replace("{aether}", &data.free_use.button_aether.to_string()),
    };
    Some(note)
}

/// The home actions that carry out the panel's picks, Bench 1's first. The panel holds the clock,
/// so the driver applies them in order at one held tick (HA 3.26 "Paused input").
pub fn panel_commands(sim: &HomeSim, picks: &[Pick; 2]) -> Vec<HomeAction> {
    let ledger = sim.ledger();
    ledger
        .benches
        .iter()
        .zip(picks)
        .flat_map(|(bench, pick)| bench_commands(ledger, bench, pick))
        .collect()
}

/// `panel_commands`, each tried in order on a copy of the home as it stands now, so that nothing is
/// sent when the purse or a Bench can no longer carry one of them out.
pub fn checked_panel_commands(
    sim: &HomeSim,
    picks: &[Pick; 2],
) -> Result<Vec<HomeAction>, HomeRefusal> {
    let actions = panel_commands(sim, picks);
    let mut scratch = scratch_home(sim);
    for action in &actions {
        scratch.check(action)?;
        order(&mut scratch, action.clone());
    }
    Ok(actions)
}

/// Keep gives nothing; Idle stops a busy Bench; a job the Bench already runs gives nothing, and
/// any other job stops a busy Bench, then assigns the job.
fn bench_commands(ledger: &Ledger, bench: &Bench, pick: &Pick) -> Vec<HomeAction> {
    let running = bench.project.map(|id| &ledger.projects[&id].job);
    let stop = running.map(|_| HomeAction::Stop { bench: bench.id });
    match pick {
        Pick::Keep => vec![],
        Pick::Idle => stop.into_iter().collect(),
        Pick::Job(job) if running.is_some_and(|running| runs(running, job)) => vec![],
        Pick::Job(job) => {
            let assign = HomeAction::Assign {
                bench: bench.id,
                job: job.clone(),
            };
            stop.into_iter().chain([assign]).collect()
        }
    }
}

/// Whether a running project's job is the offered `job`.
fn runs(running: &Job, job: &JobChoice) -> bool {
    match (running, job) {
        (Job::Research { discovery }, JobChoice::Research { discovery: offered }) => {
            discovery == offered
        }
        (Job::MendingNets, JobChoice::MendingNets) => true,
        (Job::ReadyUse { use_id }, JobChoice::ReadyUse { use_id: offered }) => use_id == offered,
        (Job::AskQuestion, JobChoice::AskQuestion { .. }) => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home::{
        cards::card_homes::weighed_salt_sim,
        covenant_scene::say_homes::{SAY_FIXTURES, at_the_say, staged_save},
        hud_model::alert_for,
        layout::builtin_table,
        library::question_homes::{after_the_proof, ask, day16},
    };
    use af_cards::testkit::test_pack;
    use af_home::{
        carried::{CarriedOver, CarriedUse},
        command::{HomeCommand, Prompt},
        data::JobKind,
        ids::PlotId,
        sim::HomeSetup,
        testkit,
        time::dawn_of,
    };
    use af_sim::fixed::aether;
    use std::num::NonZeroU16;

    fn caused(measure: Measure, delta: i32, day: Day, cause: Cause) -> CauseLine {
        CauseLine {
            day,
            measure,
            delta,
            cause,
        }
    }

    fn use_cause(use_id: &str, from: BuildFrom) -> Cause {
        Cause::Use {
            use_id: use_id.to_owned(),
            from,
        }
    }

    fn trust_cause(faction: Faction, delta: i32, reason: TrustReason) -> Cause {
        Cause::Trust {
            faction,
            delta,
            reason,
        }
    }

    /// One of every cause: both ways to build a Use, every Trust reason for both factions, and
    /// every event's choices and end.
    fn every_cause(events: &[ScriptedEvent]) -> Vec<Cause> {
        let reasons = [
            TrustReason::AreaFavoured,
            TrustReason::AreaWary,
            TrustReason::ResultWin,
            TrustReason::ResultLoss,
            TrustReason::SetDown,
            TrustReason::KeptCovenant,
            TrustReason::OpenTrial,
        ];
        let mut causes = vec![
            Cause::Shelf { plot: PlotId(0) },
            use_cause("PLA-2c.People", BuildFrom::Say),
            use_cause("PLA-2c.Planet", BuildFrom::Button),
            Cause::Echo,
        ];
        for faction in [Faction::Ironcrown, Faction::Tidewardens] {
            causes.extend(reasons.map(|reason| trust_cause(faction, 1, reason)));
        }
        causes.extend(events.iter().flat_map(event_causes));
        causes
    }

    fn event_causes(event: &ScriptedEvent) -> Vec<Cause> {
        let choices = event.choices.iter().map(|choice| Cause::Event {
            id: event.id.clone(),
            choice: choice.id.clone(),
        });
        let ended = Cause::EventEnded {
            id: event.id.clone(),
        };
        choices.chain([ended]).collect()
    }

    fn is_printable_ascii(text: &str) -> bool {
        text.bytes().all(|byte| (b' '..=b'~').contains(&byte))
    }

    #[test]
    fn the_date_line_follows_the_30_day_month() {
        let sim = testkit::home();
        assert_eq!(date_line(&sim, 1), "Year 340, Month 1, day 1");
        assert_eq!(date_line(&sim, 31), "Year 340, Month 2, day 1");
        assert_eq!(date_line(&sim, 45), "Year 340, Month 2, day 15");
    }

    #[test]
    fn the_clock_line_adds_the_phase_and_the_speed() {
        let text = HomeText::builtin().unwrap();
        let mut sim = testkit::home();
        assert_eq!(
            clock_line(&text, &sim, HomeSpeed::One),
            "Year 340, Month 1, day 1, Dawn, 1x"
        );
        testkit::dismiss_start_card(&mut sim);
        testkit::run_to_tick(&mut sim, dawn_of(10) - 1);
        assert_eq!(
            clock_line(&text, &sim, HomeSpeed::Three),
            "Year 340, Month 1, day 9, Night, 3x"
        );
        assert_eq!(
            clock_line(&text, &sim, HomeSpeed::Paused),
            "Year 340, Month 1, day 9, Night, Paused"
        );
    }

    #[test]
    fn every_text_of_a_second_month_names_the_same_date() {
        let text = HomeText::builtin().unwrap();
        let mut first = testkit::home();
        testkit::play_a_month(&mut first, "PLA-2c", Area::People);
        let mut sim = testkit::month_after(&first);
        assert_eq!(
            clock_line(&text, &sim, HomeSpeed::One),
            "Year 340, Month 2, day 16, Dawn, 1x"
        );
        testkit::research_on_day_one(&mut sim, "PLA-2d");
        testkit::weigh_the_finding(&mut sim, Area::Planet);

        assert_eq!(sim.day(), 16);
        assert_eq!(date_line(&sim, 16), "Year 340, Month 3, day 1");
        let weighed = "Year 340, Month 2, day 30: Storm Salt, Carried, 1,050 to 450";
        let card = say_card(&sim, &text).unwrap();
        let value = |label: &str| {
            let row = card.rows.iter().find(|(name, _)| name == label);
            row.unwrap().1.as_str()
        };
        assert_eq!(value("Covenant"), "30 days, to Day 45 of 45");
        assert_eq!(value("Tally Wall"), weighed);
        let sim = closed(sim);
        let lines = summary_more_lines(&summary_of(&sim), &sim, &text);
        assert!(
            lines.contains(&format!("Tally line: {weighed}")),
            "{lines:?}"
        );
    }

    #[test]
    fn numbered_entries_list_in_order() {
        let text = HomeText::parse(
            r#"{
                "a.1": (text: "one"),
                "a.0": (text: "zero"),
                "a.10": (text: "ten"),
                "a.2": (text: "two"),
            }"#,
        )
        .unwrap();
        assert_eq!(text.list("a"), ["zero", "one", "two"]);
        assert!(text.list("missing").is_empty());
    }

    #[test]
    fn a_broken_text_entry_names_its_key() {
        for (source, message) in [
            (r#"{ "a.b": (draft: true) }"#, "text"),
            (r#"{ "a.b": (text: "x", colour: 1) }"#, "colour"),
        ] {
            let error = HomeText::parse(source).unwrap_err();
            assert!(matches!(&error, HomeTextError::InvalidEntry { key, .. } if key == "a.b"));
            let report = error.to_string();
            let detail = report.strip_prefix("text.ron: a.b: ").unwrap();
            assert!(detail.contains(message), "{error}");
        }

        let empty = HomeText::parse(r#"{ "a.b": (text: "") }"#).unwrap_err();
        assert!(matches!(&empty, HomeTextError::InvalidLine { key, .. } if key == "a.b"));
        assert_eq!(empty.to_string(), "text.ron: a.b: empty text");

        let syntax_error = HomeText::parse(r#"{ "a.b": ("#).unwrap_err();
        assert!(matches!(&syntax_error, HomeTextError::Parse(_)));
        assert!(
            syntax_error.to_string().starts_with("text.ron: (parse):"),
            "{syntax_error}"
        );
    }

    #[test]
    fn a_text_read_error_names_the_requested_file() {
        let scratch = crate::tests::Scratch::new("home-text-missing-file");
        let expected = scratch.0.join("home/text.ron");
        let error = HomeText::from_dir(&scratch.0).unwrap_err();
        assert!(
            matches!(&error, HomeTextError::Read { path, source }
                if path == &expected && source.kind() == io::ErrorKind::NotFound),
            "{error}"
        );
        assert!(
            error
                .to_string()
                .starts_with(&format!("{}:", expected.display()))
        );
    }

    #[test]
    fn a_catalog_rejects_missing_hud_keys() {
        let scratch = crate::tests::Scratch::new("home-text-missing-keys");
        let home = scratch.0.join("home");
        fs::create_dir(&home).unwrap();
        let path = home.join("text.ron");
        for key in [
            "stack.you",
            "bench_view.research_detail",
            "starting_discoveries.5",
            "nine_falls.8",
            "place_lines.plot_2",
            "jobs.mending_nets",
            "hall.idle",
            "tree_wall.target",
            "tree_wall.fields.4",
            "shelf.placed",
        ] {
            let prefix = format!("{key:?}:");
            let incomplete: String = TEXT_RON
                .split_inclusive('\n')
                .filter(|line| !line.trim_start().starts_with(prefix.as_str()))
                .collect();
            fs::write(&path, incomplete).unwrap();
            let error = HomeText::from_dir(&scratch.0).unwrap_err();
            assert_eq!(error.to_string(), format!("text.ron: {key}: missing key"));
        }
    }

    #[test]
    fn a_catalog_rejects_invalid_hud_placeholders() {
        for (original, edited, key, detail) in [
            (
                "holding {lp} LP",
                "holding 20 LP",
                "bench_view.research_detail",
                "missing placeholder \"lp\"",
            ),
            (
                "Lift {lp}",
                "Lift {load}",
                "board.lift",
                "unexpected placeholder \"load\"",
            ),
            (
                "Lift {lp}",
                "Lift {lp",
                "board.lift",
                "malformed placeholder",
            ),
            (
                "1 day left",
                "1 day left {n}",
                "stack.day_left",
                "unexpected placeholder \"n\"",
            ),
            (
                "Bench {bench}: idle",
                "Bench: idle",
                "hall.idle",
                "missing placeholder \"bench\"",
            ),
            (
                "{days} bench-days",
                "{day} bench-days",
                "tree_wall.tier2",
                "unexpected placeholder \"day\"",
            ),
            (
                "ready on day {day}",
                "ready on day {date}",
                "shelf.placed",
                "unexpected placeholder \"date\"",
            ),
        ] {
            let invalid = TEXT_RON.replacen(original, edited, 1);
            let error = HomeText::parse_catalog(&invalid).unwrap_err();
            assert_eq!(error.to_string(), format!("text.ron: {key}: {detail}"));
        }
    }

    #[test]
    fn every_hud_string_is_ascii() {
        let text = HomeText::builtin().unwrap();
        for (key, entry) in &text.entries {
            assert!(is_printable_ascii(&entry.text), "{key}");
        }
        let data = HomeData::builtin().unwrap();
        for cause in every_cause(&data.events) {
            let line = cause_line(&caused(Measure::Hearth, -1, 5, cause), &text, &data);
            assert!(is_printable_ascii(&line), "{line}");
        }
        let no_change = no_cause_line(&text);
        assert!(is_printable_ascii(&no_change), "{no_change}");
        for &(key, _) in HUD_LINES {
            assert!(!text.entry(key).source.is_empty(), "{key}");
        }
        for &(prefix, count) in HUD_LISTS {
            for index in 0..count {
                let key = format!("{prefix}.{index}");
                assert!(!text.entry(&key).source.is_empty(), "{key}");
            }
        }
        assert!(text.entry("cause.use_say").draft);
        assert!(text.entry("bench_view.research_detail").draft);
        assert!(!text.entry("bench_view.proved_at").draft);
        assert!(!text.entry("measures.hearth").draft);
    }

    #[test]
    fn the_faction_cards_twelve_discoveries_and_nine_falls_are_v2s() {
        let text = HomeText::builtin().unwrap();
        assert_eq!(
            text.line("faction_cards.tidewardens.method"),
            "watch for years, predict, then go and look"
        );
        assert_eq!(
            text.line("faction_cards.ironcrown.method"),
            "build it, load it until it fails, write down the number"
        );
        assert_eq!(
            text.list("starting_discoveries"),
            [
                "The Count",
                "Salvage Raising",
                "Storm Sealing",
                "Tide Harvest",
                "Storm Hold",
                "Hanging Gardens",
                "Graftwork",
                "Load Tables",
                "Counterweight Lifts",
                "Pale-stone Cutting",
                "Lift Reckoning",
                "The Link",
            ]
        );
        assert_eq!(
            text.list("nine_falls"),
            [
                "Highforge",
                "Marrow Down",
                "Kelder Low",
                "Sistren Rock",
                "Old Cairn",
                "Twinholt",
                "Pell's Table",
                "Lanternwick",
                "Ember Shelf",
            ]
        );
    }

    fn filled(text: &HomeText, key: &str, fields: &[(&str, &str)]) -> String {
        let mut line = text.line(key).to_owned();
        for (name, value) in fields {
            line = line.replace(&format!("{{{name}}}"), value);
        }
        line
    }

    #[test]
    fn the_hall_labels_fill_in_as_mock_main_writes_them() {
        let text = HomeText::builtin().unwrap();
        let hall = |key: &str, bench: &str, job: &str, done: &str| {
            let fields = [
                ("bench", bench),
                ("job", job),
                ("done", done),
                ("needed", "10"),
            ];
            filled(&text, key, &fields)
        };
        assert_eq!(
            hall("hall.working", "1", "Long Count", "3"),
            "Bench 1: Long Count 3 / 10"
        );
        assert_eq!(
            hall("hall.working", "2", text.line("jobs.mending_nets"), "6"),
            "Bench 2: Mending nets 6 / 10"
        );
        assert_eq!(
            hall("hall.paused", "1", "Long Count", "3"),
            "Bench 1: paused, Long Count 3 / 10"
        );
        assert_eq!(
            filled(&text, "hall.idle", &[("bench", "1")]),
            "Bench 1: idle"
        );
        assert_eq!(text.line("jobs.ready_use"), "Ready a use");
    }

    #[test]
    fn the_tree_wall_names_five_dim_fields_in_ring_order() {
        let text = HomeText::builtin().unwrap();
        assert_eq!(
            text.list("tree_wall.fields"),
            [
                "Engineering",
                "Materials",
                "Physics",
                "Computation",
                "Biology",
            ]
        );
    }

    #[test]
    fn the_tree_wall_lines_fill_in_with_long_counts_figures() {
        let text = HomeText::builtin().unwrap();
        let figures = [("aether", "200"), ("days", "10")];
        let progress = [("bench", "1"), ("done", "3"), ("needed", "10")];
        assert_eq!(
            filled(&text, "tree_wall.tier2", &figures),
            "Tier 2 - an open card costs 200 Aether, 10 bench-days"
        );
        assert_eq!(
            filled(&text, "tree_wall.running", &progress),
            "Running - Bench 1, 3 of 10"
        );
        assert_eq!(
            filled(&text, "tree_wall.paused", &progress),
            "Running - paused, 3 of 10"
        );
        assert_eq!(
            filled(&text, "tree_wall.target", &progress),
            "Bench 1 - Bench hall 1"
        );
    }

    #[test]
    fn the_shelf_lines_name_the_ready_day_and_the_built_shelf() {
        let text = HomeText::builtin().unwrap();
        assert_eq!(
            filled(&text, "shelf.placed", &[("day", "5")]),
            "Garden shelf: ready on day 5"
        );
        assert_eq!(text.line("shelf.built"), "Garden shelf");
        assert_eq!(
            filled(&text, "shelf.gives", &[("hearth", "+1")]),
            "Gives Hearth +1"
        );
    }

    #[test]
    fn m10_names_from_the_specs_are_final_and_mock_wording_is_draft() {
        let text = HomeText::builtin().unwrap();
        for key in [
            "jobs.mending_nets",
            "jobs.ready_use",
            "tree_wall.fields.0",
            "tree_wall.fields.4",
        ] {
            assert!(!text.entry(key).draft, "{key}");
        }
        for key in [
            "places.plot_1",
            "places.plot_2",
            "hall.working",
            "tree_wall.title",
            "tree_wall.target",
            "shelf.placed",
            "shelf.built",
            "shelf.gives",
        ] {
            assert!(text.entry(key).draft, "{key}");
        }
    }

    #[test]
    fn every_place_has_a_selection_line() {
        let text = HomeText::builtin().unwrap();
        for place in super::super::layout::builtin_table().places {
            let key = format!("place_lines.{}", place.place.key());
            assert!(text.entry(&key).draft, "{key}");
        }
    }

    #[test]
    fn peg_labels_take_the_first_mark_with_words() {
        let text = HomeText::builtin().unwrap();
        let data = HomeData::builtin().unwrap();
        let label = |marks: &[PegMark]| peg_label(marks, &text, &data);
        let trial = PegMark::Trial { bench: BenchId(0) };
        let job_done = PegMark::JobDone { bench: BenchId(0) };
        let nets_pay = PegMark::NetsPay { bench: BenchId(1) };
        assert_eq!(label(&[PegMark::Today]), "Today");
        assert_eq!(label(&[PegMark::Today, trial]), "Trial: Bench 1");
        assert_eq!(label(&[job_done, nets_pay]), "Bench 1: job done");
        assert_eq!(label(&[PegMark::Past]), "");
        assert_eq!(label(&[]), "");
    }

    #[test]
    fn every_peg_with_words_reads_its_own_line() {
        let text = HomeText::builtin().unwrap();
        let data = HomeData::builtin().unwrap();
        let label = |mark: PegMark| peg_label(&[mark], &text, &data);
        assert_eq!(label(PegMark::Weighing), "Weighing, Cinder Strait");
        assert_eq!(label(PegMark::Covenant), "Covenant");
        assert_eq!(label(PegMark::LampOut), "Lamp out");
        let second = BenchId(1);
        assert_eq!(label(PegMark::Trial { bench: second }), "Trial: Bench 2");
        assert_eq!(label(PegMark::NetsPay { bench: second }), "Nets pay 60");
        assert_eq!(
            label(PegMark::ShelfReady { plot: PlotId(0) }),
            "Garden shelf ready"
        );
        assert_eq!(label(PegMark::QuietSay), "Quiet Say");
    }

    #[test]
    fn days_left_reads_plural_singular_and_zero() {
        let text = HomeText::builtin().unwrap();
        assert_eq!(days_left(24, &text), "24 days left");
        assert_eq!(days_left(1, &text), "1 day left");
        assert_eq!(days_left(0, &text), "0 days left");
    }

    #[test]
    fn cause_lines_name_the_cause_the_change_and_the_day() {
        let text = HomeText::builtin().unwrap();
        let data = HomeData::builtin().unwrap();
        let line = |measure, delta, day, cause| {
            cause_line(&caused(measure, delta, day, cause), &text, &data)
        };
        let garden_shelf = Cause::Shelf { plot: PlotId(0) };
        let people_say = use_cause("PLA-2c.People", BuildFrom::Say);
        let planet_button = use_cause("PLA-2c.Planet", BuildFrom::Button);
        let ironcrown_loss = trust_cause(Faction::Ironcrown, -1, TrustReason::ResultLoss);
        assert_eq!(
            line(Measure::Hearth, 1, 5, garden_shelf),
            "Garden shelf +1, day 5"
        );
        assert_eq!(
            line(Measure::Hearth, 3, 16, people_say),
            "Season Board +3, day 16"
        );
        assert_eq!(
            line(Measure::Hearth, -1, 31, planet_button),
            "Fallow Trim (built) -1, day 31"
        );
        assert_eq!(
            line(Measure::Accord, -1, 16, ironcrown_loss),
            "Ironcrown lost the Weighing -1, day 16"
        );
        assert_eq!(
            line(Measure::Hearth, 1, 35, Cause::Echo),
            "The Echo: Table-folk read the tide +1, day 35"
        );
        assert_eq!(no_cause_line(&text), "No change this Month");
    }

    #[test]
    fn every_cause_has_words() {
        let text = HomeText::builtin().unwrap();
        let data = HomeData::builtin().unwrap();
        for cause in every_cause(&data.events) {
            let words = cause_words(&cause, &text, &data);
            assert!(!words.is_empty(), "{cause:?}");
            assert!(!words.contains(['{', '}']), "{cause:?}: {words}");
        }
    }

    #[test]
    fn event_causes_name_the_event_and_the_choice_or_its_end() {
        let text = HomeText::builtin().unwrap();
        let data = HomeData::builtin().unwrap();
        let line = |measure, delta, day, cause| {
            cause_line(&caused(measure, delta, day, cause), &text, &data)
        };
        let chosen = |id: &str, choice: &str| Cause::Event {
            id: id.to_owned(),
            choice: choice.to_owned(),
        };
        let ended = Cause::EventEnded {
            id: "mist-net-tear".to_owned(),
        };
        assert_eq!(
            line(
                Measure::Hearth,
                -1,
                29,
                chosen("fever-on-a-terrace", "nothing")
            ),
            "Fever on a terrace: Do nothing -1, day 29"
        );
        assert_eq!(
            line(Measure::Hearth, 1, 40, ended),
            "Mist-net tear: over +1, day 40"
        );
        let nursed = cause_words(&chosen("fever-on-a-terrace", "nurse"), &text, &data);
        assert_eq!(nursed, "Fever on a terrace: Put a Bench on nursing");
    }

    const BENCH_1: BenchId = BenchId(0);
    const BENCH_2: BenchId = BenchId(1);

    /// Puts `job`, with `done` of its 10 bench-days, on `bench`.
    fn put_to_work(ledger: &mut Ledger, bench: BenchId, job: Job, done: BenchDays) {
        let id = ProjectId(u32::from(bench.0) + 1);
        let project = Project {
            id,
            job,
            bench: Some(bench),
            done,
            needed: 10,
            trial_after: None,
            trial_fired: false,
            aether_paid: 0,
            started_day: 1,
        };
        ledger.projects.insert(id, project);
        ledger.benches[usize::from(bench.0)].project = Some(id);
    }

    /// Bench 1 has 3 of its bench-days done and Bench 2, which leads, has 4.
    fn put_both_to_work(ledger: &mut Ledger) {
        let ready = Job::ReadyUse {
            use_id: "PLA-2c.Planet".to_owned(),
        };
        put_to_work(ledger, BENCH_1, ready, 3);
        put_to_work(ledger, BENCH_2, Job::MendingNets, 4);
    }

    /// A home on the first Month's day of event `id` with no job running, changed by `edit`, its
    /// card open.
    fn home_at_event(id: &str, edit: impl FnOnce(&mut Ledger)) -> HomeSim {
        let day = testkit::home().schedule().day_of(id);
        home_with_the_card(id, day.expect("an event of the first Month"), edit)
    }

    /// The same on `day`, for an event of any Month.
    fn home_with_the_card(id: &str, day: Day, edit: impl FnOnce(&mut Ledger)) -> HomeSim {
        let new_home = testkit::home();
        let mut state = testkit::state_of(&new_home);
        state.tick = dawn_of(day) + 1;
        state.ledger.day = day;
        edit(&mut state.ledger);
        let (data, setup) = (new_home.data().clone(), new_home.setup().clone());
        let mut sim = testkit::from_state(data, setup, state);
        testkit::open_event(&mut sim, id);
        sim
    }

    fn rows_at(sim: &HomeSim) -> Vec<ChoiceRow> {
        let Some(Prompt::Event { id }) = sim.ledger().prompts.last() else {
            panic!("no event card is open: {:?}", sim.ledger().prompts);
        };
        let event = af_home::events::event(sim.data(), id).unwrap();
        event_rows(sim, event, &HomeText::builtin().unwrap())
    }

    fn rows_of(id: &str, edit: impl FnOnce(&mut Ledger)) -> Vec<ChoiceRow> {
        rows_at(&home_at_event(id, edit))
    }

    fn details(rows: &[ChoiceRow]) -> Vec<&str> {
        rows.iter().map(|row| row.detail.as_str()).collect()
    }

    fn labels_of(rows: &[ChoiceRow]) -> Vec<&str> {
        rows.iter().map(|row| row.label.as_str()).collect()
    }

    fn enabled(rows: &[ChoiceRow]) -> Vec<bool> {
        rows.iter().map(|row| row.enabled).collect()
    }

    #[test]
    fn every_choice_row_names_the_number_its_rule_changes() {
        // R93; V2 L1570 to L1576
        for (id, expected) in [
            (
                "proof-hall-failure",
                vec![
                    "\u{2212}30 Aether",
                    "Mending nets on Bench 2 loses 2 bench-days (4 \u{2192} 2)",
                ],
            ),
            (
                "fever-on-a-terrace",
                vec![
                    "\u{2212}40 Aether",
                    "Bench 1 away 3 days, back on day 27: Ready a use loses 3 bench-days",
                    "Bench 2 away 3 days, back on day 27: Mending nets loses 3 bench-days",
                    "Hearth \u{2212}1 on day 29",
                ],
            ),
            (
                "mist-net-tear",
                vec![
                    "\u{2212}20 Aether; Bench 1 away 2 days, back on day 32: Ready a use loses 2 bench-days",
                    "\u{2212}20 Aether; Bench 2 away 2 days, back on day 32: Mending nets loses 2 bench-days",
                    "Aether income \u{2212}5 a day until day 40; Hearth \u{2212}1 until day 40",
                ],
            ),
            (
                "lantern-bloom",
                vec![
                    "Bench 1 away 3 days, back on day 41: Ready a use loses 3 bench-days, then +45 Aether",
                    "Bench 2 away 3 days, back on day 41: Mending nets loses 3 bench-days, then +45 Aether",
                    "Nothing changes",
                ],
            ),
            (
                "old-script-found",
                vec![
                    "Ready a use on Bench 1 gains 2 bench-days (3 \u{2192} 5)",
                    "Mending nets on Bench 2 gains 2 bench-days (4 \u{2192} 6)",
                ],
            ),
        ] {
            assert_eq!(details(&rows_of(id, put_both_to_work)), expected, "{id}");
        }
    }

    #[test]
    fn every_row_of_a_later_months_event_counts_from_the_day_it_came() {
        for (id, expected) in [
            (
                "cutter-race",
                vec![
                    "\u{2212}5 Aether; Bench 1 away 1 day, back on day 21: Ready a use loses 1 bench-day; Hearth +1 on day 21",
                    "\u{2212}5 Aether; Bench 2 away 1 day, back on day 21: Mending nets loses 1 bench-day; Hearth +1 on day 21",
                    "Nothing changes",
                ],
            ),
            (
                "high-storm",
                vec![
                    "Bench 1 away 1 day, back on day 21: Ready a use loses 1 bench-day; Aether income \u{2212}15 a day until day 21",
                    "Bench 2 away 1 day, back on day 21: Mending nets loses 1 bench-day; Aether income \u{2212}15 a day until day 21",
                    "Aether income \u{2212}15 a day until day 22",
                ],
            ),
            (
                "crowded-lift",
                vec![
                    "Bench 1 away 1 day, back on day 21: Ready a use loses 1 bench-day",
                    "Bench 2 away 1 day, back on day 21: Mending nets loses 1 bench-day",
                    "Mending nets on Bench 2 loses 2 bench-days (4 \u{2192} 2)",
                ],
            ),
            (
                "chime-adrift",
                vec![
                    "Bench 1 away 1 day, back on day 21: Ready a use loses 1 bench-day",
                    "Bench 2 away 1 day, back on day 21: Mending nets loses 1 bench-day",
                    "Aether income \u{2212}5 a day until day 23",
                ],
            ),
            (
                "cracked-arcade",
                vec![
                    "\u{2212}60 Aether; Bench 1 away 4 days, back on day 24: Ready a use loses 4 bench-days",
                    "\u{2212}60 Aether; Bench 2 away 4 days, back on day 24: Mending nets loses 4 bench-days",
                    "Guard \u{2212}1 on day 30",
                ],
            ),
            (
                "bumper-harvest",
                vec![
                    "Hearth +1 on day 21",
                    "Bench 1 away 1 day, back on day 21: Ready a use loses 1 bench-day, then +40 Aether",
                    "Bench 2 away 1 day, back on day 21: Mending nets loses 1 bench-day, then +40 Aether",
                ],
            ),
            (
                "the-long-night",
                vec![
                    "\u{2212}80 Aether",
                    "Bench 1 away 4 days, back on day 24: Ready a use loses 4 bench-days",
                    "Bench 2 away 4 days, back on day 24: Mending nets loses 4 bench-days",
                    "Hearth \u{2212}1 on day 25",
                ],
            ),
        ] {
            let sim = home_with_the_card(id, 20, put_both_to_work);
            assert_eq!(details(&rows_at(&sim)), expected, "{id}");
        }
    }

    #[test]
    fn the_row_labels_name_the_bench_and_the_job_they_pick() {
        assert_eq!(
            labels_of(&rows_of("fever-on-a-terrace", put_both_to_work)),
            [
                "Send the courier to the Bower",
                "Put Bench 1 on nursing",
                "Put Bench 2 on nursing",
                "Do nothing",
            ]
        );
        assert_eq!(
            labels_of(&rows_of("old-script-found", put_both_to_work)),
            [
                "Give it to Ready a use on Bench 1",
                "Give it to Mending nets on Bench 2",
            ]
        );
    }

    #[test]
    fn the_sim_changes_bench_days_as_the_rows_say() {
        for (id, row, bench, done) in [
            ("proof-hall-failure", 1, BENCH_2, 2),
            ("old-script-found", 0, BENCH_1, 5),
            ("old-script-found", 1, BENCH_2, 6),
        ] {
            let mut sim = home_at_event(id, put_both_to_work);
            let action = rows_at(&sim)[row].action.clone();
            testkit::act_accepted(&mut sim, action);
            let ledger = sim.ledger();
            let project = ledger.benches[usize::from(bench.0)].project.unwrap();
            assert_eq!(ledger.projects[&project].done, done, "{id}, row {row}");
        }
    }

    #[test]
    fn a_tie_for_most_progress_names_bench_1() {
        let rows = rows_of("proof-hall-failure", |ledger| {
            put_to_work(ledger, BENCH_1, Job::MendingNets, 4);
            put_to_work(ledger, BENCH_2, Job::MendingNets, 4);
        });
        assert_eq!(
            rows[1].detail,
            "Mending nets on Bench 1 loses 2 bench-days (4 \u{2192} 2)"
        );
    }

    #[test]
    fn a_job_loses_no_more_bench_days_than_it_has_done() {
        let rows = rows_of("proof-hall-failure", |ledger| {
            put_to_work(ledger, BENCH_2, Job::MendingNets, 1);
        });
        assert_eq!(
            rows[1].detail,
            "Mending nets on Bench 2 loses 1 bench-day (1 \u{2192} 0)"
        );
    }

    #[test]
    fn a_line_that_counts_days_reads_singular_plural_and_zero() {
        let text = HomeText::builtin().unwrap();
        let sim = home_at_event("proof-hall-failure", |ledger| {
            put_to_work(ledger, BENCH_2, Job::MendingNets, 4);
        });
        let line = |effect: EventEffect, pick| {
            let ctx = EffectContext {
                sim: &sim,
                text: &text,
                pick,
            };
            effect_line(&effect, &ctx)
        };
        let lose = |days| {
            let effect = EventEffect::LoseBenchDaysMostProgress(days);
            line(effect, RowPick::Nothing)
        };
        let gain = |days| {
            let nets = RowPick::Project(ProjectId(2));
            line(EventEffect::AddBenchDays(days), nets)
        };
        let away = |days, bench| {
            let effect = EventEffect::BenchAway {
                days,
                reason: AwayReason::Nursing,
                pay_on_return_aether: 0,
            };
            line(effect, RowPick::Bench(bench))
        };

        let nets = "Mending nets on Bench 2";
        assert_eq!(lose(0), format!("{nets} loses 0 bench-days (4 \u{2192} 4)"));
        assert_eq!(lose(1), format!("{nets} loses 1 bench-day (4 \u{2192} 3)"));
        assert_eq!(lose(2), format!("{nets} loses 2 bench-days (4 \u{2192} 2)"));
        assert_eq!(gain(1), format!("{nets} gains 1 bench-day (4 \u{2192} 5)"));
        assert_eq!(gain(2), format!("{nets} gains 2 bench-days (4 \u{2192} 6)"));
        // The Proof Hall's card opens on day 19.
        assert_eq!(
            away(1, BENCH_2),
            "Bench 2 away 1 day, back on day 20: Mending nets loses 1 bench-day"
        );
        assert_eq!(
            away(2, BENCH_2),
            "Bench 2 away 2 days, back on day 21: Mending nets loses 2 bench-days"
        );
        assert_eq!(
            away(1, BENCH_1),
            "Bench 1 away 1 day, back on day 20: no job to lose"
        );
        assert_eq!(
            away(2, BENCH_1),
            "Bench 1 away 2 days, back on day 21: no job to lose"
        );
    }

    #[test]
    fn a_measure_at_its_floor_is_said_to_stay() {
        let mut sim = home_at_event("mist-net-tear", |ledger| ledger.measures.hearth = 0);
        let leave = rows_at(&sim).pop().unwrap();
        assert_eq!(
            leave.detail,
            "Aether income \u{2212}5 a day until day 40; Hearth stays at 0"
        );
        testkit::act_accepted(&mut sim, leave.action);
        assert_eq!(sim.ledger().measures.hearth, 0);
    }

    #[test]
    fn a_row_the_purse_cannot_pay_is_disabled() {
        let short = |ledger: &mut Ledger| ledger.aether = aether(10);
        let proof = rows_of("proof-hall-failure", short);
        assert_eq!(enabled(&proof), [false, true]);
        let fever = rows_of("fever-on-a-terrace", short);
        assert_eq!(enabled(&fever), [false, true, true, true]);
        let mist = rows_of("mist-net-tear", short);
        assert_eq!(enabled(&mist), [false, false, true]);

        let exact = rows_of("proof-hall-failure", |ledger| ledger.aether = aether(30));
        assert_eq!(enabled(&exact), [true, true]);
    }

    #[test]
    fn an_away_benchs_rows_are_disabled() {
        let bench_1_away = |ledger: &mut Ledger| {
            ledger.benches[0].away = Some(Away {
                back_on: 40,
                reason: AwayReason::Nursing,
                pay_on_return: 0,
            });
        };
        let fever = rows_of("fever-on-a-terrace", bench_1_away);
        assert_eq!(enabled(&fever), [true, false, true, true]);
        let mist = rows_of("mist-net-tear", bench_1_away);
        assert_eq!(enabled(&mist), [false, true, true]);
        let lantern = rows_of("lantern-bloom", bench_1_away);
        assert_eq!(enabled(&lantern), [false, true, true]);
    }

    #[test]
    fn the_rows_say_when_no_job_is_running() {
        let idle = |_: &mut Ledger| {};
        let proof = rows_of("proof-hall-failure", idle);
        assert_eq!(proof[1].detail, "No job is running: nothing is lost");
        let fever = rows_of("fever-on-a-terrace", idle);
        assert_eq!(
            fever[1].detail,
            "Bench 1 away 3 days, back on day 27: no job to lose"
        );
        let script = rows_of("old-script-found", idle);
        assert_eq!(labels_of(&script), ["File it in the Roots"]);
        assert_eq!(details(&script), ["Nothing changes"]);
        assert_eq!(enabled(&script), [true]);
    }

    #[test]
    fn every_choice_has_a_label_and_every_event_a_title_and_a_body() {
        let text = HomeText::builtin().unwrap();
        let checked_at_load = |key: &str| HUD_LINES.iter().any(|(line, _)| *line == key);
        for event in HomeData::builtin().unwrap().events {
            let title = format!("events.{}.title", event.id);
            let body = format!("events.{}.text", event.id);
            assert!(!text.entry(&title).draft, "{title} is V2's own name");
            assert!(!text.entry(&body).draft, "{body}");
            let choices = event.choices.iter();
            let labels = choices.map(|choice| format!("events.{}.{}", event.id, choice.id));
            for key in labels.chain([title, body]) {
                assert!(checked_at_load(&key), "{key}");
            }
        }
    }

    #[test]
    fn an_opened_event_raises_an_alert_with_its_title() {
        let text = HomeText::builtin().unwrap();
        assert_eq!(text.line("events.cutter-race.title"), "Cutter race");
        for event in HomeData::builtin().unwrap().events {
            let title = text.line(&format!("events.{}.title", event.id));
            let sim = home_with_the_card(&event.id, 20, |_| {});
            let alerts: Vec<String> = sim
                .events()
                .iter()
                .filter_map(|event| {
                    let (ledger, data, table) = (sim.ledger(), sim.data(), builtin_table());
                    alert_for(event, sim.events(), ledger.day, ledger, data, &text, &table)
                })
                .map(|alert| alert.text)
                .collect();
            assert_eq!(alerts, [format!("{title}, day 20")]);
        }
    }

    #[test]
    fn areas_fields_and_board_measures_read_their_names() {
        let text = HomeText::builtin().unwrap();
        let areas = [
            (Area::War, "War"),
            (Area::Science, "Science"),
            (Area::Planet, "Planet"),
            (Area::People, "People"),
            (Area::Horizon, "Horizon"),
            (Area::Common, "Common"),
        ];
        for (area, name) in areas {
            assert_eq!(area_name(area, &text), name);
        }
        let fields = [
            (Field::ENG, "Engineering"),
            (Field::MAT, "Materials"),
            (Field::PHY, "Physics"),
            (Field::COM, "Computation"),
            (Field::BIO, "Biology"),
            (Field::PLA, "Planetary science"),
        ];
        for (field, name) in fields {
            assert_eq!(field_name(field, &text), name);
        }
        let board = [
            (Measure::Hearth, "Hearth"),
            (Measure::Guard, "Guard"),
            (Measure::Accord, "Accord"),
        ];
        for (measure, name) in board {
            assert_eq!(measure_name(measure, &text), name);
        }
    }

    #[test]
    #[should_panic(expected = "Learning is not a board measure")]
    fn a_constant_measure_has_no_name_on_the_board() {
        measure_name(Measure::Learning, &HomeText::builtin().unwrap());
    }

    #[test]
    fn faction_cards_and_holders_read_as_the_board_shows_them() {
        let text = HomeText::builtin().unwrap();
        assert_eq!(faction_name(Faction::Tidewardens, &text), "Tidewardens");
        assert_eq!(
            faction_card_lines(Faction::Ironcrown, &text),
            [
                "Field: Engineering",
                "Method: build it, load it until it fails, write down the number",
                "Blind spot: every problem is solved by adding",
                "Favours: War",
                "Wary of: Horizon",
            ]
        );
        let holders = [Faction::Tidewardens, Faction::Ironcrown];
        let you = Some(Faction::Tidewardens);
        assert_eq!(
            holders_line(&holders, you, &text),
            "Tidewardens (you), Ironcrown"
        );
        assert_eq!(
            holders_line(&holders, None, &text),
            "Tidewardens, Ironcrown"
        );
        assert_eq!(holders_line(&[], you, &text), "");
    }

    #[test]
    fn bench_words_name_the_bench_the_reason_and_the_day() {
        let text = HomeText::builtin().unwrap();
        assert_eq!(bench_title(BenchId(0), &text), "Bench 1");
        assert_eq!(bench_title(BenchId(1), &text), "Bench 2");
        let away = |reason| Away {
            back_on: 14,
            reason,
            pay_on_return: 0,
        };
        assert_eq!(
            away_line(&away(AwayReason::Nursing), &text),
            "Away (nursing) until day 14"
        );
        assert_eq!(
            away_line(&away(AwayReason::MendingTear), &text),
            "Away (mending the net) until day 14"
        );
        assert_eq!(
            away_line(&away(AwayReason::LanternNets), &text),
            "Away (at the rim nets) until day 14"
        );
        assert_eq!(
            away_line(&away(AwayReason::Racing), &text),
            "Away (in the cutter race) until day 14"
        );
        let research = Job::Research {
            discovery: "PLA-2c".to_owned(),
        };
        assert_eq!(due_line(&research, 10, &text), "Proved at dusk, day 10");
        assert_eq!(
            due_line(&Job::MendingNets, 10, &text),
            "Done at dusk, day 10"
        );
    }

    #[test]
    fn the_job_details_fill_in_long_counts_and_the_nets_figures() {
        let text = HomeText::builtin().unwrap();
        let data = HomeData::builtin().unwrap();
        let long_count = data.entry("PLA-2c").unwrap();
        assert_eq!(
            research_detail(long_count, 200, &text),
            "Planetary science, tier 2. 200 Aether, paid, holding 20 LP"
        );
        assert_eq!(nets_detail(&text, &data), "Pays 60 Aether when done");
    }

    #[test]
    #[should_panic(expected = "places.nowhere")]
    fn a_missing_key_panics_naming_it() {
        HomeText::builtin().unwrap().entry("places.nowhere");
    }

    #[test]
    fn the_placeholder_texts_are_drafts() {
        let text = HomeText::builtin().unwrap();
        for key in ["placeholder.start_card", "placeholder.begin"] {
            let entry = text.entry(key);
            assert!(entry.draft);
            assert!(!entry.source.is_empty());
        }
        let label = text.entry("places.weigh_house");
        assert!(!label.draft);
        assert!(label.source.is_empty());
    }

    /// Long Count proved at the dusk of day ten: the Tender card is open from tick 2,341.
    fn proved_sim() -> af_home::sim::HomeSim {
        use af_home::{
            testkit::{home, run_to_tick, start_day1},
            time::dusk_of,
        };
        let mut sim = home();
        start_day1(&mut sim);
        run_to_tick(&mut sim, dusk_of(10) + 1);
        sim
    }

    #[test]
    fn the_tender_card_reads_as_the_mockup_with_the_slice_numbers() {
        use super::super::views::confirm_label;
        use af_home::{tender::options, testkit::state_of};
        let sim = proved_sim();
        let data = sim.data();
        let text = HomeText::builtin().unwrap();
        let t = tender_card_text(
            &options(&state_of(&sim), data),
            10,
            sim.income_per_day(),
            data,
            &text,
        );
        assert_eq!(t.columns[0].measures, "Hearth +3, Guard -1");
        assert_eq!(
            (t.columns[0].aether.as_str(), t.columns[0].mark.as_str()),
            ("15 -> 18 a day", "Open Almanac")
        );
        assert_eq!(
            (
                t.columns[1].measures.as_str(),
                t.columns[1].aether.as_str(),
                t.columns[1].mark.as_str()
            ),
            ("Guard +2, Hearth -1", "15 -> 13 a day", "none")
        );
        assert!(
            t.columns[2].measures.starts_with("Guard +1")
                && t.columns[2]
                    .measures
                    .contains("(Mending nets 8, Ready a use 4)")
        );
        assert_eq!(t.columns[2].aether, "15 a day, unchanged");
        assert_eq!(
            t.footer[0],
            "If you name nothing, the Keepers file for the Planet: Fallow Trim. Measures: Guard +2, \
             Hearth -1. Aether: 15 -> 13 a day. They file at dawn of day 11."
        );
        assert_eq!(
            confirm_label(Area::People, &text),
            "Confirm: break the People seal"
        );
    }

    #[test]
    fn the_tender_card_names_the_proof_the_finder_and_each_use() {
        use af_home::{tender::options, testkit::state_of};
        let sim = proved_sim();
        let data = sim.data();
        let options = options(&state_of(&sim), data);
        let t = tender_card_text(
            &options,
            10,
            aether(15),
            data,
            &HomeText::builtin().unwrap(),
        );
        assert_eq!(t.title, "Tender at the Vault - break one seal");
        assert_eq!(
            t.header,
            [
                "PLA-2c Long Count",
                "Proved at dusk, day 10",
                "Finder: Tidewardens - files free",
            ]
        );
        assert_eq!(
            t.columns
                .iter()
                .map(|c| (c.area.as_str(), c.use_name.as_str(), c.object.as_str()))
                .collect::<Vec<_>>(),
            [
                ("People", "Season Board", "Service"),
                ("Planet", "Fallow Trim", "Work"),
                ("Science", "Season Tables", "Method"),
            ]
        );
        for (column, option) in t.columns.iter().zip(&options) {
            assert_eq!(column.text, data.use_row(&option.use_id).unwrap().first_use);
        }
        assert_eq!(
            t.columns[2].measures,
            "Guard +1, and new Bench jobs take 20% less time (Mending nets 8, Ready a use 4)"
        );
        assert_eq!(
            t.columns[1].at_home,
            "three island impostors drawn one step higher and a number on the Watch Stair."
        );
        assert_eq!(
            t.footer[1],
            "On day 11 Ironcrown files a rival Tender for a different area: People, or Science if you name People. The Weighing is on day 15 at Cinder Strait."
        );
    }

    #[test]
    fn the_tender_card_names_the_days_the_sim_files_on() {
        use af_home::{ids::BenchId, tender::options, time::dusk_of};
        for (from_day, proof_day, filing_day) in [(1, 10, 11), (4, 13, 14)] {
            let mut sim = testkit::home();
            testkit::dismiss_start_card(&mut sim);
            testkit::run_quietly_to_tick(&mut sim, dawn_of(from_day) + 1);
            let long_count = JobChoice::Research {
                discovery: "PLA-2c".into(),
            };
            testkit::act_accepted(
                &mut sim,
                HomeAction::Assign {
                    bench: BenchId(0),
                    job: long_count,
                },
            );
            testkit::run_to_tick(&mut sim, dusk_of(proof_day) + 1);
            let data = sim.data().clone();
            let offered = options(&testkit::state_of(&sim), &data);
            let card = tender_card_text(
                &offered,
                sim.ledger().day,
                sim.income_per_day(),
                &data,
                &HomeText::builtin().unwrap(),
            );

            testkit::run_to_tick(&mut sim, dawn_of(proof_day + 1) + 1);

            let filed = &sim.ledger().tenders;
            assert_eq!(
                [filed[0].day_filed, filed[1].day_filed],
                [filing_day, filing_day]
            );
            let keepers = format!("They file at dawn of day {filing_day}.");
            assert!(card.footer[0].ends_with(&keepers), "{}", card.footer[0]);
            let rival = format!("On day {filing_day} Ironcrown files");
            assert!(card.footer[1].starts_with(&rival), "{}", card.footer[1]);
        }
    }

    fn say_people_win_card() -> SayCardText {
        let sim = staged_save("say_people_win");
        say_card(&sim, &HomeText::builtin().unwrap()).unwrap()
    }

    #[test]
    fn the_say_card_lists_v2s_lines_in_order() {
        let card = say_people_win_card();
        let labels: Vec<&str> = card.rows.iter().map(|(l, _)| l.as_str()).collect();
        assert_eq!(
            labels,
            [
                "Result",
                "Standing, Tidewardens (you)",
                "Standing, Ironcrown",
                "The Say, held by the Tidewardens",
                "Dissent",
                "Anchors lost",
                "Hands lost to the storm",
                "Aether carried home",
                "Notes earned",
                "Covenant",
                "The lamp",
                "Mark",
                "Tally Wall"
            ]
        );
        assert_eq!(card.rows[0].1, "Carried");
        assert_eq!(
            (card.rows[1].1.as_str(), card.rows[2].1.as_str()),
            ("1,050", "450")
        );
        assert!(card.rows[3].1.starts_with("People: Season Board"));
        assert_eq!(card.rows[4].1, "Ironcrown: 1 Dissent");
        assert!(
            card.rows[7]
                .1
                .starts_with("300 banked (held 410 at the bell; at most 300)")
        );
        assert_eq!(card.rows[8].1, "PLA 3");
        assert_eq!(card.rows[11].1, "Open Almanac");
        assert!(
            card.cantor.contains("Tidewardens")
                && card.cantor.contains("Season Board")
                && card.cantor.contains("30")
        );
    }

    #[test]
    fn the_say_card_writes_the_mocks_values_for_a_people_win() {
        let card = say_people_win_card();
        let value = |index: usize| card.rows[index].1.as_str();
        assert_eq!(card.title, "The Say");
        assert_eq!(
            card.subtitle,
            "Weigh House steps, dawn of day 16, PLA-2c Long Count, Cinder Strait"
        );
        assert_eq!(
            value(3),
            "People: Season Board. Hearth +3, Guard -1, Aether income 15 to 18 a day"
        );
        assert_eq!(value(5), "Ironcrown 3, Tidewardens 2");
        assert_eq!(value(6), "Tidewardens 2, Ironcrown 3");
        assert_eq!(
            value(7),
            "300 banked (held 410 at the bell; at most 300). Not halved: you destroyed 3 anchors, not more than 4"
        );
        assert_eq!(value(9), "30 days, to Day 45 of 45");
        assert_eq!(value(10), "Lit, People, 30 / 30");
        assert_eq!(
            value(12),
            "Year 340, Month 1, day 15: Long Count, Carried, 1,050 to 450"
        );
        assert_eq!(
            card.note,
            "Every 4 Hands lost idles a Bench for 5 days in the full game. It is not applied in this slice."
        );
        assert_eq!(
            card.cantor,
            "Long Count is weighed. The Tidewardens hold the Say: People. The Season Board stands for 30 days. The Tender of the Ironcrown is cut beside it, in shallower letters. Nothing on the wall is ever taken down."
        );
    }

    #[test]
    fn a_drawn_say_reads_the_keepers_rule_with_no_dissent_and_shorten() {
        let sim = at_the_say("say_draw");
        let card = say_card(&sim, &HomeText::builtin().unwrap()).unwrap();
        assert_eq!(card.rows[0].1, "Unweighed");
        assert_eq!(card.rows[4].1, "none");
        assert!(card.rows[9].1.ends_with("(Shorten)"), "{}", card.rows[9].1);
        assert!(
            card.cantor.starts_with(
                "Long Count is unweighed. By the Keepers' rule the finder's Tender stands: Planet."
            ),
            "{}",
            card.cantor
        );
    }

    #[test]
    fn there_is_no_say_card_before_the_covenant() {
        let sim = af_home::testkit::home();
        assert_eq!(say_card(&sim, &HomeText::builtin().unwrap()), None);
    }

    /// T4 for this card (HA 3.26): its numbers are the ledger's, and all its words are printable
    /// ASCII, over the eight fixtures' states at the Say.
    #[test]
    fn every_number_on_the_say_card_equals_the_ledger() {
        let text = HomeText::builtin().unwrap();
        for fixture in SAY_FIXTURES {
            let sim = at_the_say(fixture);
            let (ledger, data) = (sim.ledger(), sim.data());
            let card = say_card(&sim, &text).unwrap();
            let value = |index: usize| card.rows[index].1.as_str();
            let line = ledger.tally_line.as_ref().unwrap();
            let (player, rival) = (data.tender.finder, data.tender.rival);
            assert_eq!(
                value(1),
                grouped(line.standing.get(player).into()),
                "{fixture}"
            );
            assert_eq!(
                value(2),
                grouped(line.standing.get(rival).into()),
                "{fixture}"
            );
            let report = ledger.weighing.as_ref().unwrap().report.as_ref().unwrap();
            let banked = aether_home(report, player, &data.weighing);
            assert!(
                value(7).starts_with(&format!("{banked} banked")),
                "{fixture}"
            );
            let notes = ledger.notes[&(player, Field::PLA)];
            assert_eq!(value(8), format!("PLA {notes}"), "{fixture}");
            let dissent = match dissent_to(report, &data.weighing) {
                Some(faction) => format!(
                    "{}: {} Dissent",
                    faction_name(faction, &text),
                    ledger.dissents.get(faction)
                ),
                None => "none".to_owned(),
            };
            assert_eq!(value(4), dissent, "{fixture}");
            let covenant = ledger.covenant.as_ref().unwrap();
            let rings = format!("{} / {}", covenant.rings_left, covenant.length_days);
            assert!(value(10).ends_with(&rings), "{fixture}");
            let tally = tally_text(line, &sim, &text);
            let mut every_line = vec![
                card.title.as_str(),
                card.subtitle.as_str(),
                card.note.as_str(),
                card.cantor.as_str(),
            ];
            every_line.extend(card.rows.iter().flat_map(|(l, v)| [l.as_str(), v.as_str()]));
            every_line.extend([
                tally.head.as_str(),
                tally.held.as_str(),
                tally.lost.as_str(),
            ]);
            for words in every_line {
                assert!(is_printable_ascii(words), "{fixture}: {words:?}");
            }
        }
    }

    #[test]
    fn the_cantor_the_tally_line_and_the_bench_idle_note_are_drafts() {
        let text = HomeText::builtin().unwrap();
        for key in [
            "cantor.weighed",
            "cantor.unweighed",
            "tally.head",
            "tally.tender",
            "say_card.note",
        ] {
            assert!(text.entry(key).draft, "{key}");
        }
    }

    /// `say_people_win` loaded and its Say dismissed at the held tick, as the Say card's Continue
    /// leaves it: Bench 1 idle, Bench 2 on its nets round.
    fn loaded_after_say() -> HomeSim {
        let mut sim = staged_save("say_people_win");
        let tick = sim.tick();
        sim.apply_held(&[HomeCommand {
            tick,
            action: HomeAction::Dismiss(Prompt::Say),
        }]);
        assert!(testkit::refusal(sim.events()).is_none());
        sim
    }

    #[test]
    fn bench_2_keeps_its_nets_round_when_kept() {
        let sim = loaded_after_say();
        assert!(panel_commands(&sim, &[Pick::Idle, Pick::Keep]).is_empty());
    }

    #[test]
    fn choosing_the_question_for_bench_1_assigns_it() {
        let ask = JobChoice::AskQuestion {
            tag: "weather".into(),
        };
        assert_eq!(
            panel_commands(&loaded_after_say(), &[Pick::Job(ask.clone()), Pick::Keep]),
            vec![HomeAction::Assign {
                bench: BenchId(0),
                job: ask
            }]
        );
    }

    #[test]
    fn idling_a_busy_bench_stops_it() {
        let sim = loaded_after_say();
        assert_eq!(
            panel_commands(&sim, &[Pick::Idle, Pick::Idle]),
            vec![HomeAction::Stop { bench: BenchId(1) }]
        );
    }

    #[test]
    fn choosing_the_running_job_gives_nothing_and_another_stops_first() {
        let sim = loaded_after_say();
        assert!(panel_commands(&sim, &[Pick::Idle, Pick::Job(JobChoice::MendingNets)]).is_empty());
        let ready = JobChoice::ReadyUse {
            use_id: "PLA-2c.Planet".into(),
        };
        assert_eq!(
            panel_commands(&sim, &[Pick::Keep, Pick::Job(ready.clone())]),
            vec![
                HomeAction::Stop { bench: BenchId(1) },
                HomeAction::Assign {
                    bench: BenchId(1),
                    job: ready
                }
            ]
        );
    }

    fn labels(row: &BenchRow) -> Vec<&str> {
        row.options
            .iter()
            .map(|(_, words)| words.label.as_str())
            .collect()
    }

    #[test]
    fn the_panel_names_the_one_free_bench_and_lists_its_halls_jobs() {
        // Owner decision 2026-12-15 (R-HALL): Bench 1 keeps its question, Bench 2 is free.
        let mut sim = day16(Some(test_pack()));
        ask(&mut sim, "weather");
        testkit::run_quietly_to_tick(&mut sim, af_home::time::dusk_of(20) + 1);
        let p = bench_panel(&sim, &HomeText::builtin().unwrap()).unwrap();
        assert_eq!(p.title, "Bench 2 is free");
        assert_eq!(labels(&p.rows[0]), ["Keep its job", "Idle"]);
        assert_eq!(
            labels(&p.rows[1]),
            [
                "Idle",
                "Mending nets",
                "Ready a use: Fallow Trim",
                "Ready a use: Season Tables"
            ]
        );
        assert!(p.rows[1].was_fixed);
        assert_eq!(
            p.notes,
            [
                "Mending nets pays 60 Aether a round and can be repeated.",
                "A readied use is free when it opens; otherwise 100 Aether."
            ]
        );
    }

    #[test]
    fn the_panel_says_both_benches_are_free_only_when_both_are_idle() {
        let mut sim = day16(Some(test_pack()));
        testkit::run_quietly_to_tick(&mut sim, af_home::time::dusk_of(20) + 1); // the nets round ended
        let p = bench_panel(&sim, &HomeText::builtin().unwrap()).unwrap();
        assert_eq!(p.title, "Both Benches are free");
        assert_eq!(
            labels(&p.rows[0]),
            [
                "Idle",
                "Storm Salt",
                "Ready a use: Fallow Trim",
                "Ready a use: Season Tables",
                "Ask a question: weather",
                "Ask a question: climate",
                "Ask a question: giant-planets"
            ]
        );
        assert_eq!(labels(&p.rows[1])[..2], ["Idle", "Mending nets"]);
    }

    #[test]
    fn the_panel_reads_as_the_mockup_and_opens_on_the_default_picks() {
        let sim = loaded_after_say();
        let text = HomeText::builtin().unwrap();
        let p = bench_panel(&sim, &text).unwrap();
        assert_eq!(p.title, "Bench 1 is free"); // Bench 2 still mends its nets
        assert_eq!(p.hint, "Choose one job for each Bench, then press Assign.");
        // V2 L1569 writes the title of two free Benches; the rest is the mockup's or our wording.
        assert!(!text.entry("bench_panel.title").draft);
        for key in [
            "title_one",
            "hint",
            "was_fixed",
            "keep",
            "idle",
            "assign",
            "pick_a_job",
        ] {
            assert!(text.entry(&format!("bench_panel.{key}")).draft, "{key}");
        }
        assert_eq!(
            p.rows.each_ref().map(|row| row.bench),
            [BenchId(0), BenchId(1)]
        );
        assert_eq!(p.rows[0].now, "Bench 1: idle");
        assert!(
            p.rows[1].now.starts_with("Bench 2: Mending nets "),
            "{}",
            p.rows[1].now
        );
        assert!(!p.rows[0].was_fixed);
        assert_eq!(
            was_fixed_line(sim.data(), &text),
            "(was fixed on Mending nets to day 15)"
        );
        // The shipped pack has no card to lead with, so Bench 1's hall has no question to offer.
        assert_eq!(
            labels(&p.rows[0]),
            [
                "Idle",
                "Storm Salt",
                "Ready a use: Fallow Trim",
                "Ready a use: Season Tables"
            ]
        );
        assert_eq!(labels(&p.rows[1]), ["Keep its job", "Idle"]);
        assert_eq!(
            (p.rows[0].default_pick(), p.rows[1].default_pick()),
            (Some(&ready_pick("PLA-2c.Planet")), Some(&Pick::Keep))
        );
        assert_eq!(
            p.notes,
            ["A readied use is free when it opens; otherwise 100 Aether."]
        );
        for words in [&p.title, &p.hint]
            .into_iter()
            .chain(&p.notes)
            .chain(p.rows.iter().flat_map(|row| {
                std::iter::once(&row.now).chain(
                    row.options
                        .iter()
                        .flat_map(|(_, words)| std::iter::once(&words.label).chain(&words.meta)),
                )
            }))
        {
            assert!(is_printable_ascii(words), "{words:?}");
        }
    }

    #[test]
    fn the_ready_note_shows_only_with_a_ready_offer() {
        let text = HomeText::builtin().unwrap();
        let data = HomeData::builtin().unwrap();
        let row = |job: JobChoice| BenchRow {
            bench: BenchId(0),
            now: String::new(),
            was_fixed: false,
            options: vec![
                (Pick::Idle, PickWords::default()),
                (Pick::Job(job), PickWords::default()),
            ],
            opens_on: None,
        };
        let nets_only = [row(JobChoice::MendingNets), row(JobChoice::MendingNets)];
        assert_eq!(job_notes(&nets_only, &data, &text).len(), 1);
        let ready = JobChoice::ReadyUse {
            use_id: "PLA-2c.Planet".into(),
        };
        let with_ready = [row(JobChoice::MendingNets), row(ready)];
        assert!(job_notes(&with_ready, &data, &text)[1].starts_with("A readied use is free"));
    }

    #[test]
    fn ready_rows_read_as_the_say_card_mockup() {
        let t = HomeText::builtin().unwrap();
        assert_eq!(
            ready_use_lines("Fallow Trim", 5, &t),
            [
                "Ready a use: Fallow Trim",
                "5 bench-days, banked against the locked use"
            ]
        );
        assert_eq!(
            ready_use_lines("Season Board", 4, &t)[1],
            "4 bench-days, banked against the locked use"
        );
    }

    #[test]
    fn the_bench_panel_shows_a_ready_offer_with_its_bench_days() {
        let sim = loaded_after_say();
        let p = bench_panel(&sim, &HomeText::builtin().unwrap()).unwrap();
        let ready = Pick::Job(JobChoice::ReadyUse {
            use_id: "PLA-2c.Planet".into(),
        });
        let words = p.rows[0]
            .options
            .iter()
            .find_map(|(pick, words)| (*pick == ready).then_some(words))
            .expect("Bench 1 is offered Fallow Trim after the Say");
        // Season Board stands, not Season Tables: the full length (V2 L1539, L1546).
        let needed = sim.data().jobs.ready_use.bench_days;
        assert_eq!(needed, 5);
        assert_eq!(words.label, "Ready a use: Fallow Trim");
        assert_eq!(
            words.meta.as_deref(),
            Some("5 bench-days, banked against the locked use")
        );
    }

    #[test]
    fn each_question_on_the_bench_panel_states_its_cost() {
        const COST: &str = "Ask a question costs 200 Aether, once a Month; it changes no measure.";
        let t = HomeText::builtin().unwrap();

        let offered = bench_panel(&day16(Some(test_pack())), &t).unwrap();
        for tag in ["weather", "climate", "giant-planets"] {
            let question = Pick::Job(JobChoice::AskQuestion { tag: tag.into() });
            let words = words_of(&offered.rows[0], &question);
            assert_eq!(words.label, format!("Ask a question: {tag}"));
            assert_eq!(words.meta.as_deref(), Some(COST));
        }
        // The cost stands on the jobs, so no note below repeats it.
        assert!(!offered.notes.iter().any(|note| note == COST));

        let without_a_pack = bench_panel(&day16(None), &t).unwrap();
        assert!(
            without_a_pack
                .rows
                .iter()
                .flat_map(|row| &row.options)
                .all(|(pick, _)| !matches!(pick, Pick::Job(JobChoice::AskQuestion { .. })))
        );
    }

    fn words_of<'a>(row: &'a BenchRow, wanted: &Pick) -> &'a PickWords {
        row.options
            .iter()
            .find_map(|(pick, words)| (pick == wanted).then_some(words))
            .unwrap_or_else(|| panic!("{wanted:?} is not offered in {:?}", row.options))
    }

    fn ready_pick(use_id: &str) -> Pick {
        Pick::Job(JobChoice::ReadyUse {
            use_id: use_id.into(),
        })
    }

    fn long_count() -> Pick {
        Pick::Job(JobChoice::Research {
            discovery: "PLA-2c".into(),
        })
    }

    fn defaults_of(sim: &HomeSim) -> [Option<Pick>; 2] {
        let panel = bench_panel(sim, &HomeText::builtin().unwrap()).expect("a Bench is free");
        panel.rows.each_ref().map(|row| row.default_pick().cloned())
    }

    /// Day 1 with the start card put away and `purse` whole Aether: Bench 1 is free and offered
    /// the two topics, Bench 2 mends its nets.
    fn day_one_with(purse: i64) -> HomeSim {
        let mut sim = testkit::home();
        testkit::dismiss_start_card(&mut sim);
        let mut state = testkit::state_of(&sim);
        state.ledger.aether = aether(purse);
        testkit::from_state(sim.data().clone(), sim.setup().clone(), state)
    }

    /// Day 20 after the Say and Bench 2's last nets round: both Benches are free.
    fn both_free(pack: Option<SlicePack>) -> HomeSim {
        let mut sim = day16(pack);
        testkit::run_quietly_to_tick(&mut sim, af_home::time::dusk_of(20) + 1);
        assert!(sim.ledger().benches.iter().all(|b| b.project.is_none()));
        sim
    }

    #[test]
    fn a_free_bench_opens_on_its_first_job_while_the_say_still_holds_the_clock() {
        // The Say card's Continue opens the panel before the dismissal reaches the sim.
        let sim = staged_save("say_people_win");
        assert!(sim.blocked());
        assert_eq!(
            defaults_of(&sim),
            [Some(ready_pick("PLA-2c.Planet")), Some(Pick::Keep)]
        );
    }

    #[test]
    fn bench_2_opens_on_its_next_job_when_bench_1_takes_the_only_one() {
        let sim = both_free(None);
        let mut data = sim.data().clone();
        // Both halls ready uses and nothing else, so both lists start on the same use.
        data.jobs.hall_jobs = vec![vec![JobKind::ReadyUse], vec![JobKind::ReadyUse]];
        let sim = testkit::from_state(data, sim.setup().clone(), testkit::state_of(&sim));
        assert_eq!(sim.offers(BenchId(1))[0], sim.offers(BenchId(0))[0]);
        assert_eq!(
            defaults_of(&sim),
            [
                Some(ready_pick("PLA-2c.Planet")),
                Some(ready_pick("PLA-2c.Science"))
            ]
        );
    }

    #[test]
    fn a_bench_gives_up_its_only_job_to_the_bench_the_player_picks_it_for() {
        let sim = both_free(None);
        let mut data = sim.data().clone();
        data.jobs.hall_jobs[1] = vec![JobKind::ReadyUse];
        let sim = testkit::from_state(data, sim.setup().clone(), testkit::state_of(&sim));
        let (planet, science) = (ready_pick("PLA-2c.Planet"), ready_pick("PLA-2c.Science"));
        let opened = defaults_of(&sim);

        let taken = picks_after(&sim, &opened, 1, &planet);
        assert_eq!(taken, [Some(science), Some(planet.clone())]);
        // A pick that takes nothing from the other Bench leaves it alone, Idle included.
        let idle = [Some(Pick::Idle), opened[1].clone()];
        assert_eq!(
            picks_after(&sim, &idle, 1, &planet),
            [Some(Pick::Idle), Some(planet)]
        );
    }

    #[test]
    fn a_bench_that_gives_up_its_job_is_never_moved_to_one_that_costs() {
        let sim = both_free(Some(test_pack()));
        let mut data = sim.data().clone();
        data.jobs.hall_jobs[0] = vec![JobKind::ReadyUse, JobKind::AskQuestion];
        data.jobs.hall_jobs[1] = vec![JobKind::ReadyUse];
        let mut save = sim.save();
        save.data_hash = data.hash();
        save.state.ledger.aether = aether(400);
        save.state.ledger.readied.insert("PLA-2c.Science".into());
        let sim = HomeSim::from_save(data, save, Some(test_pack())).unwrap();
        let planet = ready_pick("PLA-2c.Planet");
        let opened = defaults_of(&sim);
        assert_eq!(opened, [Some(planet.clone()), None]);
        assert!(matches!(
            sim.offers(BenchId(0))[1],
            JobChoice::AskQuestion { .. }
        ));

        let taken = picks_after(&sim, &opened, 1, &planet);
        assert_eq!(taken, [None, Some(planet)]);
    }

    #[test]
    fn both_benches_may_open_on_a_job_that_can_be_given_twice() {
        let sim = both_free(None);
        let mut data = sim.data().clone();
        data.jobs.hall_jobs[0] = vec![JobKind::MendingNets];
        let sim = testkit::from_state(data, sim.setup().clone(), testkit::state_of(&sim));
        let nets = Pick::Job(JobChoice::MendingNets);
        assert_eq!(defaults_of(&sim), [Some(nets.clone()), Some(nets)]);
    }

    /// `sim`, waiting at the Say, run on until Bench 2's nets round has ended too.
    fn run_on_until_both_free(mut sim: HomeSim) -> HomeSim {
        let events = testkit::act(&mut sim, HomeAction::Dismiss(Prompt::Say));
        assert_eq!(testkit::refusal(&events), None);
        testkit::run_quietly_to_tick(&mut sim, af_home::time::dusk_of(20) + 1);
        assert!(sim.ledger().benches.iter().all(|b| b.project.is_none()));
        sim
    }

    #[test]
    fn assigning_the_untouched_panel_is_never_refused() {
        let staged = run_on_until_both_free(staged_save("say_people_win"));
        let mut homes = vec![
            ("say_people_win", staged),
            ("day 16", both_free(None)),
            ("day 16, test pack", both_free(Some(test_pack()))),
        ];
        homes.extend(SAY_FIXTURES.map(|name| (name, run_on_until_both_free(at_the_say(name)))));
        for (name, mut sim) in homes {
            let picks = defaults_of(&sim).map(|pick| pick.expect("a free job on each Bench"));
            let commands: Vec<HomeCommand> = panel_commands(&sim, &picks)
                .into_iter()
                .map(|action| HomeCommand {
                    tick: sim.tick(),
                    action,
                })
                .collect();
            assert_eq!(commands.len(), 2, "{name}: {commands:?}");
            sim.apply_held(&commands);
            assert_eq!(testkit::refusal(sim.events()), None, "{name}");
        }
    }

    #[test]
    fn on_day_1_neither_topic_is_marked_whatever_the_purse() {
        for purse in [199, 200, 800] {
            let sim = day_one_with(purse);
            assert_eq!(sim.offers(BenchId(0)).len(), 2, "{purse}");
            assert_eq!(defaults_of(&sim), [None, Some(Pick::Keep)], "{purse}");
        }
    }

    #[test]
    fn on_day_15_the_second_topic_is_not_marked() {
        let mut sim = testkit::home();
        testkit::start_day1(&mut sim);
        testkit::run_quietly_to_tick(&mut sim, af_home::time::dawn_of(15));
        let storm_salt = JobChoice::Research {
            discovery: "PLA-2d".into(),
        };
        assert_eq!(sim.offers(BenchId(0)), [storm_salt]);
        assert_eq!(defaults_of(&sim), [None, Some(Pick::Keep)]);
    }

    #[test]
    fn a_bench_without_a_free_job_has_nothing_marked() {
        let sim = both_free(None);
        let mut data = sim.data().clone();
        data.jobs.hall_jobs[1] = vec![JobKind::Research];
        let sim = testkit::from_state(data, sim.setup().clone(), testkit::state_of(&sim));
        assert_eq!(sim.offers(BenchId(1)).len(), 1);
        assert_eq!(defaults_of(&sim), [Some(ready_pick("PLA-2c.Planet")), None]);
    }

    #[test]
    fn research_states_its_cost_even_when_the_purse_cannot_pay_it() {
        let t = HomeText::builtin().unwrap();
        for purse in [199, 400] {
            let panel = bench_panel(&day_one_with(purse), &t).unwrap();
            assert_eq!(
                words_of(&panel.rows[0], &long_count()).meta.as_deref(),
                Some("200 Aether, 10 bench-days, one Bench"),
                "{purse}"
            );
        }
    }

    #[test]
    fn a_job_that_resumes_for_nothing_names_no_cost() {
        let mut sim = day_one_with(400);
        let bench = BenchId(0);
        let Pick::Job(job) = long_count() else {
            unreachable!("Long Count is a job");
        };
        for action in [
            HomeAction::Assign { bench, job },
            HomeAction::Stop { bench },
        ] {
            let events = testkit::act(&mut sim, action);
            assert_eq!(testkit::refusal(&events), None);
        }
        let panel = bench_panel(&sim, &HomeText::builtin().unwrap()).unwrap();
        assert_eq!(words_of(&panel.rows[0], &long_count()).meta, None);
        assert_eq!(panel.rows[0].default_pick(), Some(&long_count()));
    }

    #[test]
    fn button_lines_show_price_effect_and_no_mark() {
        let t = HomeText::builtin().unwrap();
        let board = UseButton {
            use_id: "PLA-2c.People".into(),
            price: aether(0),
            readied: true,
            effect: SliceEffect {
                measures: vec![(Measure::Hearth, 1), (Measure::Guard, -1)],
                glean_per_day: 3,
                bench_cut: false,
                study_discounts: vec![],
            },
        };
        let l = use_button_lines(&board, "Season Board", aether(0), &t);
        assert_eq!(
            (
                l.title.as_str(),
                l.price.as_str(),
                l.effect.as_str(),
                l.affordable
            ),
            (
                "Build Season Board",
                "free (readied)",
                "Hearth +1, Guard -1, Aether +3 a day. No Mark.",
                true
            )
        );
        let trim = UseButton {
            use_id: "PLA-2c.Planet".into(),
            price: aether(100),
            readied: false,
            effect: SliceEffect {
                measures: vec![(Measure::Guard, 1), (Measure::Hearth, -1)],
                glean_per_day: -2,
                bench_cut: false,
                study_discounts: vec![],
            },
        };
        let short = use_button_lines(&trim, "Fallow Trim", aether(100) - 1, &t);
        assert!(!short.affordable);
        assert_eq!(short.price, "100 Aether");
        assert_eq!(
            short.effect,
            "Guard +1, Hearth -1, Aether -2 a day. No Mark."
        );
        assert!(use_button_lines(&trim, "Fallow Trim", aether(100), &t).affordable);
    }

    /// `free_use_close` replayed to its close (M14 Task 8): a Science Say the Tidewardens win close,
    /// Season Board and Fallow Trim built from the buttons, the Month closed.
    fn free_use_close_summary() -> af_home::summary::Summary {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../af_home/tests/fixtures/free_use_close.log"
        );
        let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let log = af_home::trace::HomeLog::from_text(&text).unwrap();
        let (sim, _) = testkit::replay_events(&log, af_home::time::dusk_of(46));
        sim.summary().expect("free_use_close closes the Month")
    }

    #[test]
    fn summary_dialog_lines_show_the_say_the_measures_and_v2s_three_aims() {
        let s = free_use_close_summary();
        let l = summary_dialog_lines(
            &s,
            &HomeData::builtin().unwrap(),
            &HomeText::builtin().unwrap(),
        );
        assert_eq!(
            l,
            [
                "The Say: Long Count, named for Science (Tidewardens)",
                "Measure, Day 1, Day 46",
                "Hearth, 55, 57",
                "Guard, 60, 61",
                "Accord, 50, 50",
                "Aims",
                "Hearth 58 or more: 57, missed",
                "Guard 60 or more: 61, met",
                "800 Aether in the purse: 910, met",
                "Aether: 910",
            ]
        ); // its purse has paid the 120 of the quiet answers (V2 L1570 to L1576)
    }

    #[test]
    fn the_summary_names_the_finding_settled_quietly() {
        let mut s = free_use_close_summary();
        s.quiet_says = vec![af_home::ledger::QuietSay {
            discovery: "PLA-2d".into(),
            area: Area::War,
            use_id: "PLA-2d.War".into(),
            day: 26,
            bid: None,
        }];
        let lines = summary_dialog_lines(
            &s,
            &HomeData::builtin().unwrap(),
            &HomeText::builtin().unwrap(),
        );
        assert_eq!(
            lines[..2],
            [
                "The Say: Long Count, named for Science (Tidewardens)",
                "Storm Salt: first used for War. Nobody objected.",
            ]
        );
    }

    #[test]
    fn the_summary_tells_what_became_of_a_bid() {
        for (area, line) in [
            (
                Area::War,
                "Storm Salt: first used for War, Ironcrown's bid.",
            ),
            (
                Area::Planet,
                "Storm Salt: first used for Planet. Ironcrown's bid for War was refused.",
            ),
        ] {
            let mut s = free_use_close_summary();
            s.quiet_says = vec![QuietSay {
                discovery: "PLA-2d".into(),
                area,
                use_id: format!("PLA-2d.{area:?}"),
                day: 26,
                bid: Some(Area::War),
            }];
            let data = HomeData::builtin().unwrap();
            let lines = summary_dialog_lines(&s, &data, &HomeText::builtin().unwrap());
            assert_eq!(lines[1], line);
        }
    }

    /// `free_use_close`'s summary as if its Month had proved `test:w1`.
    fn answered_summary() -> Summary {
        let mut s = free_use_close_summary();
        let question = s.aims.iter_mut().find(|a| a.aim == Aim::Question).unwrap();
        (question.value, question.met) = (1, true);
        s.sealed = Some("test:w1".into());
        s
    }

    #[test]
    fn the_v3_summary_lines_name_the_sealed_card() {
        let t = HomeText::builtin().unwrap();
        let pack = test_pack();
        let name = &pack.card("test:w1").unwrap().game.as_ref().unwrap().name;
        assert_eq!(
            summary_v3_lines(&answered_summary(), Some(&pack), &t),
            [
                "A question asked and answered: met".to_owned(),
                format!("Sealed for next Month: {name}"),
                "Age seed: 0x0000000000000001".to_owned(),
            ]
        );
    }

    #[test]
    fn the_v3_summary_lines_of_a_month_with_no_question_name_no_sealed_card() {
        let t = HomeText::builtin().unwrap();
        assert_eq!(
            summary_v3_lines(&free_use_close_summary(), Some(&test_pack()), &t),
            [
                "A question asked and answered: missed",
                "Age seed: 0x0000000000000001",
            ]
        );
    }

    #[test]
    fn a_sealed_card_the_pack_does_not_hold_is_named_by_its_id() {
        let t = HomeText::builtin().unwrap();
        let lines = summary_v3_lines(&answered_summary(), None, &t);
        assert_eq!(lines[1], "Sealed for next Month: test:w1");
    }

    /// `sim` once its Month has run to the close and been closed.
    fn closed(mut sim: HomeSim) -> HomeSim {
        testkit::run_to_close(&mut sim);
        testkit::act_accepted(&mut sim, HomeAction::CloseMonth);
        sim
    }

    fn summary_of(sim: &HomeSim) -> Summary {
        sim.summary().expect("the Month is closed")
    }

    /// A People Say the Tidewardens carry 1,050 to 450, losing 2 Hands to the Ironcrown's 3, and a
    /// question proved on the test pack.
    fn won_month() -> HomeSim {
        closed(after_the_proof(test_pack()))
    }

    /// The Ironcrown win a People Tender as a Weighed close, so Science stands; no question asked.
    fn lost_month() -> HomeSim {
        let mut sim = testkit::home();
        testkit::to_covenant(&mut sim, Area::People, testkit::report_c());
        closed(sim)
    }

    /// Long Count never assigned: no Tender, so no Weighing and no covenant.
    fn month_without_a_weighing() -> HomeSim {
        let mut sim = testkit::home();
        testkit::dismiss_start_card(&mut sim);
        closed(sim)
    }

    fn begins(sim: &HomeSim) -> Vec<String> {
        month_begins_lines(sim, &HomeText::builtin().unwrap())
    }

    /// The third Month of a home on the test pack that begins with these, each use built by a Say.
    fn month_with(findings: &[&str], uses: &[&str], cards: &[&str]) -> HomeSim {
        let owned = |ids: &[&str]| ids.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>();
        let uses = uses.iter().map(|id| CarriedUse {
            use_id: (*id).to_owned(),
            from: BuildFrom::Say,
        });
        let setup = HomeSetup {
            carried: CarriedOver {
                month: NonZeroU16::new(3).unwrap(),
                findings: owned(findings).into_iter().collect(),
                uses: uses.collect(),
                cards: owned(cards),
                ..CarriedOver::default()
            },
            ..HomeSetup::first_month(1)
        };
        testkit::home_with(HomeData::builtin().unwrap(), setup, Some(test_pack()))
    }

    #[test]
    fn the_first_month_begins_with_one_line() {
        assert_eq!(
            begins(&testkit::home()),
            ["A new Month begins at the Table."]
        );
    }

    #[test]
    fn a_month_with_a_topic_left_begins_with_what_stayed() {
        let sim = testkit::month_after(&won_month());
        let card = &sim.setup().carried.cards[0];
        let name = play_name(card, sim.pack());
        assert_eq!(
            begins(&sim),
            [
                "A new Month begins at the Table.",
                "Findings you keep: Long Count",
                "Uses that stand: Season Board",
                &format!("Proved cards in the Library: {name}"),
            ]
        );
    }

    #[test]
    fn a_month_with_no_topic_left_begins_with_what_can_be_done_instead() {
        let sim = month_with(&["PLA-2c", "PLA-2d"], &["PLA-2c.People", "PLA-2d.War"], &[]);
        assert_eq!(
            begins(&sim),
            [
                "A new Month begins at the Table.",
                "Findings you keep: Long Count, Storm Salt",
                "Uses that stand: Season Board, Salt-packed Seals",
                "No topic is left to research, so there is no Weighing this Month.",
                "Bench 2 mends the nets: 60 Aether for each round.",
                "Press B, then click a free Plot, to place a Garden shelf: 90 Aether, Hearth +1.",
                "From day 16, Bench 1 can take a science question.",
            ]
        );
    }

    #[test]
    fn with_every_card_proved_the_month_begins_without_a_word_of_a_question() {
        let pack = test_pack();
        let cards: Vec<&str> = pack.pool().into_iter().map(|c| c.id.as_str()).collect();
        let lines = begins(&month_with(&["PLA-2c", "PLA-2d"], &[], &cards));
        assert!(lines.iter().any(|line| line.starts_with("Bench 2")));
        assert!(lines.iter().all(|line| !line.contains("question")));
    }

    #[test]
    fn the_start_card_lists_four_aims_with_the_data_targets() {
        let targets = [
            (Aim::Hearth, 58),
            (Aim::Guard, 60),
            (Aim::Purse, 300),
            (Aim::Question, 1),
        ];
        assert_eq!(
            start_card_lines(&targets, &HomeText::builtin().unwrap()),
            StartCardText {
                title: "The Month begins".into(),
                aims_heading: "Aims for the dawn of day 46".into(),
                aims: vec![
                    "Hearth 58 or more".into(),
                    "Guard 60 or more".into(),
                    "300 Aether in the purse".into(),
                    "A question asked and answered".into(),
                ],
                first_step:
                    "First: choose a topic on the tree wall, Long Count or Storm Salt, and drop it \
                     on Bench 1's hall."
                        .into(),
                begin: "Begin".into(),
            }
        );
    }

    #[test]
    fn the_summary_lines_are_m14s_then_m16s_then_m18s() {
        let (sim, t) = (won_month(), HomeText::builtin().unwrap());
        let s = summary_of(&sim);
        assert_eq!(
            summary_text(&s, &sim, &t).lines,
            [
                summary_dialog_lines(&s, sim.data(), &t),
                summary_v3_lines(&s, Some(&test_pack()), &t),
                summary_more_lines(&s, &sim, &t),
            ]
            .concat()
        );
    }

    #[test]
    fn the_win_month_adds_v2s_remaining_lines() {
        let sim = won_month();
        assert_eq!(
            summary_more_lines(&summary_of(&sim), &sim, &HomeText::builtin().unwrap()),
            [
                "Dissents: Tidewardens 0, Ironcrown 1",
                "Hands lost to the storm: 2",
                "Notes: PLA 3",
                "Mark: Open Almanac",
                "Tally line: Year 340, Month 1, day 15: Long Count, Carried, 1,050 to 450",
                "Tidewardens: People, Season Board",
                "Ironcrown: Science, Season Tables",
                "Soundings built: 0 of 3",
            ]
        );
    }

    #[test]
    fn the_summary_card_has_its_title_tallis_and_two_buttons() {
        let sim = won_month();
        let card = summary_text(&summary_of(&sim), &sim, &HomeText::builtin().unwrap());
        assert_eq!(card.title, "The Month closes");
        assert_eq!(
            card.tallis,
            (
                "Dr. Imre Tallis".to_owned(),
                // V2 L6203
                "Under the plaster of the Tally Wall, Dr. Tallis has found older names.".to_owned()
            )
        );
        assert_eq!(card.buttons, ["Start a new Month", "Quit"]);
    }

    #[test]
    fn a_month_with_no_question_has_no_sealed_line() {
        let sim = lost_month();
        let lines = summary_text(&summary_of(&sim), &sim, &HomeText::builtin().unwrap()).lines;
        assert!(!lines.iter().any(|l| l.starts_with("Sealed")), "{lines:?}");
        assert!(
            lines
                .iter()
                .any(|l| l.starts_with("800 Aether in the purse: ")),
            "{lines:?}"
        );
    }

    #[test]
    fn a_month_without_a_weighing_reads_none_on_the_card() {
        let sim = month_without_a_weighing();
        assert_eq!(
            summary_more_lines(&summary_of(&sim), &sim, &HomeText::builtin().unwrap()),
            [
                "Dissents: Tidewardens 0, Ironcrown 0",
                "Hands lost to the storm: 0",
                "Notes: PLA 0",
                "Mark: none",
                "Tally line: none",
                "Soundings built: 0 of 3",
            ]
        );
    }

    #[test]
    fn every_story_box_fits_and_names_its_speaker() {
        // Architect's call A18-5: the 60 words V3 L2033 allows a lead.
        const STORY_BOX_MAX_WORDS: usize = 60;
        let t = HomeText::builtin().unwrap();
        // The longest value each placeholder can take.
        let longest = [
            ("discovery", "Long Count"),
            ("holder", "Tidewardens"),
            ("other", "Tidewardens"),
            ("area", "Science"),
            ("use", "Season Tables"),
            ("days", "30"),
        ];
        for key in ["nadia", "cantor.weighed", "cantor.unweighed", "tallis"] {
            let spoken = filled(&t, key, &longest);
            assert!(!spoken.contains('{'), "{key}: {spoken}");
            let words = spoken.split_whitespace().count();
            assert!(words <= STORY_BOX_MAX_WORDS, "{key}: {words} words");
        }
        for speaker in ["nadia_speaker", "say_card.cantor_name", "tallis_speaker"] {
            assert!(!t.line(speaker).is_empty(), "{speaker}");
        }
    }

    #[test]
    fn no_cantor_line_puts_a_possessive_on_a_placeholder() {
        let t = HomeText::builtin().unwrap();
        for key in ["cantor.weighed", "cantor.unweighed"] {
            assert!(!t.line(key).contains("}'s"), "{key}");
        }
    }

    #[test]
    fn the_m18_templates_have_exactly_their_placeholders() {
        let t = HomeText::builtin().unwrap();
        let templates: [(&str, &[&str]); 17] = [
            ("nadia_speaker", &[]),
            ("tallis_speaker", &[]),
            ("tallis", &[]),
            ("start_card.title", &[]),
            ("start_card.aims_heading", &[]),
            ("start_card.first_step", &[]),
            ("start_card.begin", &[]),
            (
                "cantor.weighed",
                &["discovery", "holder", "area", "use", "days", "other"],
            ),
            ("summary_card.dissents", &["t", "i"]),
            ("summary_card.hands", &["n"]),
            ("summary_card.notes", &["n"]),
            ("summary_card.mark", &["mark"]),
            ("summary_card.mark_none", &[]),
            ("summary_card.tally", &["head"]),
            ("summary_card.tally_none", &[]),
            ("summary_card.soundings", &["built"]),
            ("summary_card.quit", &[]),
        ];
        for (key, placeholders) in templates {
            t.validate_line(key, placeholders)
                .unwrap_or_else(|e| panic!("{e}"));
        }
    }

    #[test]
    fn no_home_text_speaks_of_death() {
        // The game says "lost" (V1 tone guardrail 4).
        const WORDS_OF_DEATH: [&str; 9] = [
            "die", "dies", "died", "dead", "death", "kill", "killed", "kills", "blood",
        ];
        for (key, entry) in &HomeText::builtin().unwrap().entries {
            let text = entry.text.to_lowercase();
            for word in text.split(|c: char| !c.is_alphabetic()) {
                assert!(!WORDS_OF_DEATH.contains(&word), "{key} says {word:?}");
            }
        }
    }

    /// Run with `--nocapture` to read the lines the owner has still to approve.
    #[test]
    fn the_draft_lines_are_listed_for_the_owner() {
        let t = HomeText::builtin().unwrap();
        for (key, entry) in t.entries.iter().filter(|(_, entry)| entry.draft) {
            println!("{key}: {}", entry.text);
        }
        for key in [
            "say_card.cantor_name",
            "cantor.weighed",
            "start_card.title",
            "start_card.aims_heading",
            "start_card.first_step",
            "start_card.begin",
            "summary_card.dissents",
            "summary_card.notes",
            "summary_card.mark",
            "summary_card.tally",
            "summary_card.tally_none",
        ] {
            assert!(t.entry(key).draft, "{key}");
        }
        for key in [
            "nadia_speaker",
            "tallis_speaker",
            "tallis",
            "summary_card.hands",
            "summary_card.mark_none",
            "summary_card.soundings",
            "summary_card.quit",
        ] {
            assert!(!t.entry(key).draft, "{key}");
        }
    }

    #[test]
    fn a_season_tables_button_moves_no_measure_and_cuts_the_bench_jobs() {
        let t = HomeText::builtin().unwrap();
        let tables = UseButton {
            use_id: "PLA-2c.Science".into(),
            price: aether(100),
            readied: false,
            effect: SliceEffect {
                measures: vec![],
                glean_per_day: 0,
                bench_cut: true,
                study_discounts: vec![],
            },
        };
        assert_eq!(
            use_button_lines(&tables, "Season Tables", aether(100), &t).effect,
            "No measure moves. New Bench jobs take 20% less time. No Mark."
        );
    }

    #[test]
    fn the_buttons_of_the_staged_close_read_in_tree_order() {
        let sim = staged_save("free_use_d46");
        let t = HomeText::builtin().unwrap();
        let purse = sim.ledger().aether;
        let lines: Vec<UseButtonText> = sim
            .buttons()
            .iter()
            .map(|b| use_button_lines(b, use_object_name(&b.use_id, sim.data()), purse, &t))
            .collect();
        let shown: Vec<(&str, &str)> = lines
            .iter()
            .map(|l| (l.title.as_str(), l.price.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                ("Build Season Board", "free (readied)"),
                ("Build Fallow Trim", "100 Aether")
            ]
        );
        assert!(lines.iter().all(|l| l.affordable));
        for words in lines.iter().flat_map(|l| [&l.title, &l.price, &l.effect]) {
            assert!(is_printable_ascii(words), "{words:?}");
        }
    }

    #[test]
    fn the_bench_panel_commands_apply_in_one_tick_after_the_say() {
        let mut s = loaded_after_say();
        let t = s.tick();
        let ready = Pick::Job(JobChoice::ReadyUse {
            use_id: "PLA-2c.Planet".into(),
        });
        let cmds: Vec<HomeCommand> = panel_commands(&s, &[ready, Pick::Idle])
            .into_iter()
            .map(|a| HomeCommand { tick: t, action: a })
            .collect();
        assert_eq!(cmds.len(), 2);
        // The panel holds the clock paused: the driver's path (HA 3.26 "Paused input").
        s.apply_held(&cmds);
        assert_eq!(s.tick(), t);
        assert!(testkit::refusal(s.events()).is_none());
        assert!(s.ledger().benches[0].project.is_some() && s.ledger().benches[1].project.is_none());
    }

    #[test]
    fn grouped_puts_commas_every_three_digits() {
        assert_eq!(
            (grouped(450), grouped(1050), grouped(144000)),
            ("450".into(), "1,050".into(), "144,000".into())
        );
        assert_eq!((grouped(0), grouped(-1050)), ("0".into(), "-1,050".into()));
    }

    #[test]
    fn result_names_follow_v2() {
        let names = [
            ResultName::Carried,
            ResultName::SetDown,
            ResultName::WeighedClose,
            ResultName::Weighed,
            ResultName::Unweighed,
        ]
        .map(result_name_text);
        assert_eq!(
            names,
            [
                "Carried",
                "Set down",
                "Weighed close",
                "Weighed",
                "Unweighed"
            ]
        );
    }

    #[test]
    fn the_save_alerts_name_the_error_and_the_kept_file() {
        let text = HomeText::builtin().unwrap();
        assert_eq!(
            save_failed_line(&SaveError::NotWritten("disk full".into()), &text),
            "The Table could not be saved: disk full"
        );
        assert_eq!(
            save_failed_line(&SaveError::NotKept("disk full".into()), &text),
            "The finished Month could not be kept, so the Table was not saved: disk full"
        );
        assert_eq!(
            set_aside_line(Path::new("/d/save.bad.ron"), &text),
            "Your save could not be read and was kept as /d/save.bad.ron. A new Month has begun."
        );
        assert_eq!(
            text.line("save.past_days_unread"),
            "The list of past days could not be read. It begins again today."
        );
        for key in [
            "save.failed",
            "save.set_aside",
            "weighing_not_finished.title",
            "weighing_not_finished.button",
        ] {
            let entry = text.entry(key);
            assert!(entry.draft && entry.source == "M13", "{key}");
        }
    }

    fn long_count_tender(faction: Faction, area: Area, by_keepers: bool) -> Tender {
        Tender {
            discovery: HomeData::builtin().unwrap().jobs.research.topics[0]
                .discovery
                .clone(),
            faction,
            area,
            day_filed: 11,
            by_keepers,
        }
    }

    #[test]
    fn the_vault_cards_read_faction_area_and_use() {
        let (data, text) = (HomeData::builtin().unwrap(), HomeText::builtin().unwrap());
        assert_eq!(
            vault_line(
                &long_count_tender(Faction::Ironcrown, Area::Science, false),
                &data,
                &text
            ),
            "Ironcrown: Science, Season Tables"
        );
        assert_eq!(
            vault_line(
                &long_count_tender(Faction::Tidewardens, Area::Planet, true),
                &data,
                &text
            ),
            "Tidewardens (filed by the Keepers): Planet, Fallow Trim"
        );
    }

    #[test]
    fn the_rival_and_the_keepers_tell_their_filing_and_the_finder_does_not() {
        let (data, text) = (HomeData::builtin().unwrap(), HomeText::builtin().unwrap());
        let rival = long_count_tender(Faction::Ironcrown, Area::People, false);
        assert_eq!(
            filed_line(&rival, &data, &text).as_deref(),
            Some("Ironcrown files a rival Tender: Long Count for People, Season Board.")
        );
        let keepers = long_count_tender(Faction::Tidewardens, Area::Planet, true);
        let keepers_line = filed_line(&keepers, &data, &text).unwrap();
        assert_eq!(
            keepers_line,
            "No Tender came down by dawn. The Keepers file Planet for the Tidewardens."
        );
        // The line is fixed text: it must still name home.ron's Keepers' area and finder.
        assert!(keepers_line.contains(area_name(data.tender.keepers_area, &text)));
        assert!(keepers_line.contains(faction_name(data.tender.finder, &text)));
        let finders = long_count_tender(Faction::Tidewardens, Area::Planet, false);
        assert_eq!(filed_line(&finders, &data, &text), None);
    }

    /// The Weighing of the staged save at the Call: Long Count's Planet Tender, the rival's, and
    /// the ground of `home.ron`'s `weighing` block.
    fn weighing() -> Weighing {
        staged_save("call_planet")
            .ledger()
            .weighing
            .clone()
            .expect("the Call save holds its Weighing")
    }

    #[test]
    fn the_header_and_the_panel_say_180_under_weighed_salt_and_the_question_takes_180() {
        let text = HomeText::builtin().unwrap();
        let mut sim = weighed_salt_sim();
        assert_eq!(
            crate::home::views::tier2_header(&sim, &text),
            "Tier 2 - an open card costs 180 Aether, 10 bench-days"
        );
        let panel = bench_panel(&sim, &text).expect("a Bench is free");
        let weather = Pick::Job(JobChoice::AskQuestion {
            tag: "weather".into(),
        });
        assert_eq!(
            words_of(&panel.rows[0], &weather).meta.as_deref(),
            Some("Ask a question costs 180 Aether, once a Month; it changes no measure.")
        );

        let purse = sim.ledger().aether;
        ask(&mut sim, "weather");

        assert_eq!(purse - sim.ledger().aether, aether(180));
    }

    #[test]
    fn a_card_line_no_card_reads_is_refused_by_name() {
        let mistyped = TEXT_RON.replacen(
            "\"card_lines.PLA-2d.War\":",
            "\"card_lines.PLA-2c.Peple\": (text: \"x\", source: \"test\"),\n    \
             \"card_lines.PLA-2d.War\":",
            1,
        );
        let error = HomeText::parse_catalog(&mistyped).unwrap_err().to_string();
        assert!(error.contains("card_lines.PLA-2c.Peple"), "{error}");
    }

    fn storm_salt_tender(faction: Faction, area: Area) -> Tender {
        Tender {
            discovery: "PLA-2d".into(),
            ..long_count_tender(faction, area, false)
        }
    }

    #[test]
    fn the_tender_card_and_the_rivals_line_name_storm_salt_and_its_uses() {
        use af_home::{ledger::DiscoveryState, tender::options};
        let (data, text) = (HomeData::builtin().unwrap(), HomeText::builtin().unwrap());
        let mut state = testkit::state_of(&testkit::home());
        let proved = ("PLA-2d".to_owned(), DiscoveryState::Proved);
        state.ledger.discoveries.extend([proved]);
        state.ledger.prompts = vec![Prompt::Tender];

        let card = tender_card_text(&options(&state, &data), 10, aether(15), &data, &text);

        assert_eq!(card.header[0], "PLA-2d Storm Salt");
        assert!(card.prompt.contains("Storm Salt"), "{}", card.prompt);
        assert!(!card.prompt.contains("Long Count"), "{}", card.prompt);
        assert!(
            card.footer[0].contains("for the Planet: Salt the Race."),
            "{}",
            card.footer[0]
        );
        assert!(
            card.footer[1].contains("War, or Science if you name War."),
            "{}",
            card.footer[1]
        );
        let rival = storm_salt_tender(Faction::Ironcrown, Area::War);
        assert_eq!(
            filed_line(&rival, &data, &text).as_deref(),
            Some("Ironcrown files a rival Tender: Storm Salt for War, Salt-packed Seals.")
        );
    }

    #[test]
    fn the_sealing_asks_about_storm_salt_at_its_weighing() {
        let text = HomeText::builtin().unwrap();
        let mut weighed = weighing();
        for tender in &mut weighed.tenders {
            tender.discovery = "PLA-2d".into();
        }
        let lines = sealing_lines(&weighed, &HomeData::builtin().unwrap(), &text);
        assert_eq!(lines[2], "What is Storm Salt first used for?");
    }

    #[test]
    fn the_sealing_is_the_ground_the_tide_table_and_the_question() {
        let text = HomeText::builtin().unwrap();
        let s = sealing_lines(&weighing(), &HomeData::builtin().unwrap(), &text);
        assert_eq!(
            (s[0].as_str(), s[2].as_str()),
            (
                "The ground: Cinder Strait, Bare Ground.",
                "What is Long Count first used for?"
            )
        );
        assert_eq!(
            s[1],
            "The tide table: the Count House's posted tides for the Strait."
        );
        // V2 L5479 writes the question; the rest of the Call's words are drafts (H13).
        assert!(!text.entry("sealing.2").draft);
        for key in [
            "nadia",
            "story_box.continue",
            "sealing.0",
            "sealing.1",
            "call_button",
            "call_hint",
        ] {
            assert!(text.entry(key).draft, "{key}");
        }
    }
}
