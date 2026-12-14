//! Player-facing Home copy and clock labels.

use af_cards::{
    tree::TreeEntry,
    use_row::{Area, Effect, Field, Measure, Object, Use},
};
use af_home::{
    data::{CalendarRules, HomeData},
    docket::PegMark,
    ids::BenchId,
    ledger::{Away, AwayReason, Job},
    measures::{BuildFrom, Cause, CauseLine, TrustReason},
    rate::HomeSpeed,
    tender::TenderOption,
    time::{Day, DayPhase},
};
use af_sim::ids::Faction;
use bevy::prelude::Resource;
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    error::Error,
    fmt, fs, io,
    path::{Path, PathBuf},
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
    ("bench_view.stop", &[]),
    ("bench_view.fly_to", &[]),
    ("away.nursing", &["d"]),
    ("away.mending_tear", &["d"]),
    ("away.lantern_nets", &["d"]),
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
    ("tree_wall.locked", &[]),
    ("tree_wall.no_areas", &[]),
    ("tree_wall.target", &["bench"]),
    ("tree_wall.close", &[]),
    ("shelf.placed", &["day"]),
    ("shelf.built", &[]),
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
    ("heading_arxiv_id", &[]),
    ("heading_paper_licence", &[]),
    ("unknown_licence", &[]),
    ("and_others", &[]),
    ("opens_in_browser", &[]),
    // M12 Task 9's Tender card (MOCK TenderCard; V2 L1540, L1541, L1546).
    ("tender_card.title", &[]),
    ("tender_card.discovery", &["id", "name"]),
    ("tender_card.proved", &["day"]),
    ("tender_card.finder", &["faction"]),
    ("tender_card.prompt", &[]),
    ("tender_card.measures_label", &[]),
    ("tender_card.aether_label", &[]),
    ("tender_card.mark_label", &[]),
    ("tender_card.at_home_label", &[]),
    ("tender_card.aether_change", &["from", "to"]),
    ("tender_card.aether_same", &["aether"]),
    ("tender_card.bench_cut", &["percent", "nets", "ready"]),
    ("tender_card.none", &[]),
    ("tender_card.selected", &[]),
    ("tender_card.keepers", &["day", "area"]),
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
    ("objects.method", &[]),
    ("objects.work", &[]),
    ("objects.service", &[]),
    ("objects.venture", &[]),
    ("use_home_lines.People", &[]),
    ("use_home_lines.Planet", &[]),
    ("use_home_lines.Science", &[]),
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
        Ok(catalog)
    }

    fn validate_line(&self, key: &str, placeholders: &[&str]) -> Result<(), HomeTextError> {
        let entry = self
            .entries
            .get(key)
            .ok_or_else(|| invalid_line(key, "missing key"))?;
        let text = &entry.text;
        let mut missing = placeholders.to_vec();
        let mut braces = text.match_indices(['{', '}']);
        while let Some((start, brace)) = braces.next() {
            let ("{", Some((end, "}"))) = (brace, braces.next()) else {
                return Err(invalid_line(key, "malformed placeholder"));
            };
            let field = &text[start + 1..end];
            if !placeholders.contains(&field) {
                return Err(invalid_line(
                    key,
                    format!("unexpected placeholder {field:?}"),
                ));
            }
            missing.retain(|&name| name != field);
        }
        if let Some(field) = missing.first() {
            return Err(invalid_line(key, format!("missing placeholder {field:?}")));
        }
        Ok(())
    }

    pub fn entry(&self, key: &str) -> &TextEntry {
        self.entries
            .get(key)
            .unwrap_or_else(|| panic!("text.ron: {key}: missing key"))
    }

    pub fn line(&self, key: &str) -> &str {
        &self.entry(key).text
    }

    pub fn list(&self, prefix: &str) -> Vec<&str> {
        (0..)
            .map_while(|index| self.entries.get(&format!("{prefix}.{index}")))
            .map(|entry| entry.text.as_str())
            .collect()
    }
}

pub fn date_line(cal: &CalendarRules, day: Day) -> String {
    let date = cal.date_of(day);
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
        HomeSpeed::Three => "clock.speed_3x",
    })
}

pub fn clock_line(
    text: &HomeText,
    cal: &CalendarRules,
    day: Day,
    phase: DayPhase,
    speed: HomeSpeed,
) -> String {
    format!(
        "{}, {}, {}",
        date_line(cal, day),
        phase_name(text, phase),
        speed_label(text, speed)
    )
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

fn event_words(mark: PegMark, t: &HomeText, data: &HomeData) -> Option<String> {
    let plain = |key: &str| t.line(key).to_owned();
    let words = match mark {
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

/// The days left on a covenant: "24 days left", "1 day left".
pub fn days_left(n: u16, t: &HomeText) -> String {
    match n {
        1 => t.line("stack.day_left").to_owned(),
        _ => t.line("stack.days_left").replace("{n}", &n.to_string()),
    }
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

fn cause_words(cause: &Cause, t: &HomeText, data: &HomeData) -> String {
    match cause {
        Cause::Shelf { .. } => t.line("cause.shelf").to_owned(),
        Cause::Use { use_id, from } => use_words(use_id, *from, t, data),
        // The event keys are M17's: M11 writes none, so these arms panic naming the key until M17
        // adds them, as every other lookup in this file does.
        Cause::Event { id, choice } => event_cause_words(id, &format!("events.{id}.{choice}"), t),
        Cause::EventEnded { id } => event_cause_words(id, "events.over", t),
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

/// The name a built Use goes by in the tree: "Season Board", "Fallow Trim".
pub fn use_object_name<'a>(use_id: &str, data: &'a HomeData) -> &'a str {
    let row = data
        .use_row(use_id)
        .unwrap_or_else(|| panic!("tree: {use_id}: no such use"));
    match &row.object {
        Object::Method(name)
        | Object::Work(name)
        | Object::Service(name)
        | Object::Venture(name) => name.as_str(),
        Object::Pattern(_) | Object::Common => {
            panic!("tree: {use_id}: a built use has an object name")
        }
    }
}

/// "<event title>: <detail>", the detail being a choice label or "over".
fn event_cause_words(id: &str, detail_key: &str, t: &HomeText) -> String {
    let title = t.line(&format!("events.{id}.title"));
    format!("{title}: {}", t.line(detail_key))
}

fn trust_words(faction: Faction, reason: TrustReason, t: &HomeText) -> String {
    let words = t.line(match reason {
        TrustReason::AreaFavoured => "cause.trust.area_favoured",
        TrustReason::AreaWary => "cause.trust.area_wary",
        TrustReason::ResultWin => "cause.trust.result_win",
        TrustReason::ResultLoss => "cause.trust.result_loss",
        TrustReason::SetDown => "cause.trust.set_down",
        TrustReason::KeptCovenant => "cause.trust.kept_covenant",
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

/// The Tender card for `options`, Long Count having been proved at the dusk of `proved_on`.
pub fn tender_card_text(
    options: &[TenderOption],
    proved_on: Day,
    data: &HomeData,
    t: &HomeText,
) -> TenderCardText {
    TenderCardText {
        title: t.line("tender_card.title").to_owned(),
        header: tender_header(proved_on, data, t),
        prompt: t.line("tender_card.prompt").to_owned(),
        columns: options
            .iter()
            .map(|option| tender_column(option, data, t))
            .collect(),
        footer: tender_footer(data, t),
    }
}

/// "PLA-2c Long Count", "Proved at dusk, day 10", "Finder: Tidewardens - files free".
fn tender_header(proved_on: Day, data: &HomeData, t: &HomeText) -> [String; 3] {
    let discovery = &data.jobs.long_count.discovery;
    let name = &data
        .entry(discovery)
        .expect("validated Long Count row")
        .name;
    [
        t.line("tender_card.discovery")
            .replace("{id}", discovery)
            .replace("{name}", name),
        t.line("tender_card.proved")
            .replace("{day}", &proved_on.to_string()),
        t.line("tender_card.finder")
            .replace("{faction}", faction_name(data.tender.finder, t)),
    ]
}

/// Who files if the finder does not, and what the rival answers (V2 L1540 to L1542).
fn tender_footer(data: &HomeData, t: &HomeText) -> [String; 2] {
    let rules = &data.tender;
    let keepers = t
        .line("tender_card.keepers")
        .replace("{day}", &rules.keepers_by_day.to_string())
        .replace("{area}", area_name(rules.keepers_area, t));
    let rival = t
        .line("tender_card.rival")
        .replace("{day}", &rules.rival_day.to_string())
        .replace("{rival}", faction_name(rules.rival, t))
        .replace("{names}", area_name(rules.rival_names, t))
        .replace("{if_named}", area_name(rules.rival_if_people, t))
        .replace("{weighing_day}", &rules.weighing_day.to_string())
        .replace("{ground}", &data.weighing.ground);
    [keepers, rival]
}

fn tender_column(option: &TenderOption, data: &HomeData, t: &HomeText) -> TenderColumn {
    let row = data
        .use_row(&option.use_id)
        .unwrap_or_else(|| panic!("tree: {}: no such use", option.use_id));
    TenderColumn {
        area: area_name(option.area, t).to_owned(),
        use_name: use_object_name(&option.use_id, data).to_owned(),
        object: object_kind(&row.object, t).to_owned(),
        text: row.first_use.clone(),
        measures: tender_measures(option, row, data, t),
        aether: tender_aether(option.effect.glean_per_day, data, t),
        mark: option
            .mark
            .clone()
            .unwrap_or_else(|| t.line("tender_card.none").to_owned()),
        at_home: t
            .line(&format!("use_home_lines.{:?}", option.area))
            .to_owned(),
    }
}

/// What kind of use a built use is: "Service", "Work", "Method".
fn object_kind<'a>(object: &Object, t: &'a HomeText) -> &'a str {
    t.line(match object {
        Object::Method(_) => "objects.method",
        Object::Work(_) => "objects.work",
        Object::Service(_) => "objects.service",
        Object::Venture(_) => "objects.venture",
        Object::Pattern(_) | Object::Common => panic!("a Tender names a built use"),
    })
}

/// The slice's measure changes, then the Bench jobs' cut where the use makes one:
/// "Hearth +3, Guard -1", "Guard +1, and every Bench job takes 20% fewer bench-days (...)".
fn tender_measures(option: &TenderOption, row: &Use, data: &HomeData, t: &HomeText) -> String {
    let mut parts: Vec<String> = option
        .effect
        .measures
        .iter()
        .map(|&(measure, change)| format!("{} {change:+}", measure_word(measure, t)))
        .collect();
    if option.effect.bench_cut {
        parts.push(bench_cut_words(row, data, t));
    }
    if parts.is_empty() {
        return t.line("tender_card.none").to_owned();
    }
    parts.join(", ")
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

/// The Aether gleaned a day before and after the use: "15 -> 18 a day", "15 a day, unchanged".
fn tender_aether(glean_change: i32, data: &HomeData, t: &HomeText) -> String {
    let today = data.income.glean_per_day_aether;
    if glean_change == 0 {
        return t
            .line("tender_card.aether_same")
            .replace("{aether}", &today.to_string());
    }
    t.line("tender_card.aether_change")
        .replace("{from}", &today.to_string())
        .replace("{to}", &(today + glean_change).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use af_home::ids::PlotId;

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

    /// One of every cause M11 writes: both ways to build a Use, and every Trust reason for both
    /// factions. Event and EventEnded are M17's.
    fn m11_causes() -> Vec<Cause> {
        let reasons = [
            TrustReason::AreaFavoured,
            TrustReason::AreaWary,
            TrustReason::ResultWin,
            TrustReason::ResultLoss,
            TrustReason::SetDown,
            TrustReason::KeptCovenant,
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
        causes
    }

    fn is_printable_ascii(text: &str) -> bool {
        text.bytes().all(|byte| (b' '..=b'~').contains(&byte))
    }

    #[test]
    fn the_date_line_follows_the_30_day_month() {
        let cal = HomeData::builtin().unwrap().calendar;
        assert_eq!(date_line(&cal, 1), "Year 340, Month 1, day 1");
        assert_eq!(date_line(&cal, 31), "Year 340, Month 2, day 1");
        assert_eq!(date_line(&cal, 45), "Year 340, Month 2, day 15");
    }

    #[test]
    fn the_clock_line_adds_the_phase_and_the_speed() {
        let cal = HomeData::builtin().unwrap().calendar;
        let text = HomeText::builtin().unwrap();
        assert_eq!(
            clock_line(&text, &cal, 1, DayPhase::Dawn, HomeSpeed::One),
            "Year 340, Month 1, day 1, Dawn, 1x"
        );
        assert_eq!(
            clock_line(&text, &cal, 9, DayPhase::Night, HomeSpeed::Three),
            "Year 340, Month 1, day 9, Night, 3x"
        );
        assert_eq!(
            clock_line(&text, &cal, 9, DayPhase::Night, HomeSpeed::Paused),
            "Year 340, Month 1, day 9, Night, Paused"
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
        for cause in m11_causes() {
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
    fn every_trust_reason_and_non_event_cause_has_words() {
        let text = HomeText::builtin().unwrap();
        let data = HomeData::builtin().unwrap();
        for cause in m11_causes() {
            match &cause {
                // M17's keys: no M11 state holds such a line.
                Cause::Event { .. } | Cause::EventEnded { .. } => {}
                Cause::Shelf { .. } | Cause::Use { .. } | Cause::Echo | Cause::Trust { .. } => {
                    let words = cause_words(&cause, &text, &data);
                    assert!(!words.is_empty(), "{cause:?}");
                    assert!(!words.contains(['{', '}']), "{cause:?}: {words}");
                }
            }
        }
    }

    #[test]
    fn event_causes_read_m17s_title_choice_and_over_keys() {
        let text = HomeText::parse(
            r#"{
                "events.mist-net-tear.title": (text: "Mist-net tear"),
                "events.mist-net-tear.courier": (text: "Send the courier"),
                "events.over": (text: "over"),
            }"#,
        )
        .unwrap();
        let data = HomeData::builtin().unwrap();
        let chosen = Cause::Event {
            id: "mist-net-tear".to_owned(),
            choice: "courier".to_owned(),
        };
        let ended = Cause::EventEnded {
            id: "mist-net-tear".to_owned(),
        };
        assert_eq!(
            cause_line(&caused(Measure::Guard, 1, 20, chosen), &text, &data),
            "Mist-net tear: Send the courier +1, day 20"
        );
        assert_eq!(
            cause_line(&caused(Measure::Guard, -1, 24, ended), &text, &data),
            "Mist-net tear: over -1, day 24"
        );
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
        let t = tender_card_text(&options(&state_of(&sim), data), 10, data, &text);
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
            "If none is filed by dawn of day 11, the Keepers file Planet."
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
        let t = tender_card_text(&options, 10, data, &HomeText::builtin().unwrap());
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
            "Guard +1, and every Bench job takes 20% fewer bench-days (Mending nets 8, Ready a use 4)"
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
}
