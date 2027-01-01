//! The words of the tooltips: one [`Tip`] for each line of `data/home/tooltips.ron`, loaded once.
//! A file that misses a line, has one more, or names another word in braces is refused.

use std::{
    collections::BTreeMap,
    error::Error,
    fmt, fs, io,
    path::{Path, PathBuf},
};

use bevy::prelude::*;

use crate::home::text::check_placeholders;

const BUILTIN: &str = include_str!("../../../../../data/home/tooltips.ron");
/// The file's place under a `--data` folder.
const FILE: &str = "home/tooltips.ron";

/// One line of the file: its key, and the words it takes in braces.
pub(super) struct Line {
    pub(super) key: &'static str,
    pub(super) slots: &'static [&'static str],
}

macro_rules! tips {
    ($($tip:ident = $key:literal [$($slot:literal),*],)+) => {
        /// A line of the file. One that nothing shows is a dead variant, which fails the build.
        #[deny(dead_code)]
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(crate) enum Tip {
            $($tip,)+
        }

        /// Every line the file must have, in the order of [`Tip`].
        pub(super) const CATALOGUE: &[Line] = &[
            $(Line {
                key: $key,
                slots: &[$($slot),*],
            },)+
        ];
    };
}

tips! {
    KeyPress = "key.press" ["key"],
    KeyHold = "key.hold" ["key"],

    DateAbout = "date.about" [],
    DateMonth = "date.month" ["date"],
    TimePause = "time.pause" [],
    TimePlay = "time.play" [],
    TimeDouble = "time.double" [],
    TimeTriple = "time.triple" [],
    TimeWalk = "time.walk" [],
    TimeLocked = "time.locked" ["date"],
    HeldByReplay = "time.held.replay" [],
    HeldByClose = "time.held.closed" [],
    HeldByBenches = "time.held.benches" [],
    HeldByCard = "time.held.card" [],

    PurseWindow = "purse.window" [],
    PurseAether = "purse.aether" [],
    PurseAetherMoves = "purse.aether.moves" [],
    PurseIncome = "purse.income" [],
    PurseIncomeMoves = "purse.income.moves" [],
    PurseBenches = "purse.benches" [],
    PurseBenchesMoves = "purse.benches.moves" [],
    PurseHeadroom = "purse.headroom" [],
    PurseHeadroomMoves = "purse.headroom.moves" [],

    BoardWindow = "board.window" [],
    Hearth = "board.hearth" [],
    HearthMoves = "board.hearth.moves" [],
    Guard = "board.guard" [],
    GuardMoves = "board.guard.moves" [],
    Accord = "board.accord" [],
    AccordMoves = "board.accord.moves" [],
    BoardCause = "board.cause" [],
    BoardMarks = "board.marks" [],
    BoardProved = "board.proved" [],
    BoardLift = "board.lift" [],
    BoardLoad = "board.load" [],
    BoardHeadroom = "board.headroom" [],
    BoardFixed = "board.fixed" [],
    BoardFaction = "board.faction" [],
    BoardDiscovery = "board.discovery" [],

    DocketWindow = "docket.window" [],
    DocketDays = "docket.days" [],
    DocketTitle = "docket.title" [],
    DayToday = "docket.today" [],
    DayPast = "docket.past" [],
    DayMarked = "docket.key" [],
    DayCovenant = "docket.covenant" [],
    DayPlain = "docket.plain" [],

    StackWindow = "stack.window" [],
    StackRow = "stack.row" [],
    StackFlashes = "stack.flashes" ["days"],
    AlertsWindow = "alerts.window" [],
    Alert = "alerts.alert" [],
    AlertKey = "alerts.alert.key" ["key"],
    AlertLatest = "alerts.latest" [],
    Notice = "notice" [],

    SelectionWindow = "selection.window" [],
    SelectionFaction = "selection.faction" [],
    SelectionJob = "selection.job" [],
    SelectionDetail = "selection.detail" [],
    SelectionDays = "selection.days" [],
    SelectionDaysMoves = "selection.days.moves" [],
    SelectionDue = "selection.due" [],
    SelectionStop = "selection.stop" [],
    SelectionFly = "selection.fly" [],
    SelectionLine = "selection.line" [],

    KeyHint = "city.hint" [],
    PlaceClick = "place.click" [],
    WeighHouse = "place.weigh_house" [],
    Cradle = "place.cradle" [],
    TallyWall = "place.tally_wall" [],
    Vault = "place.vault" [],
    BenchHall = "place.bench_hall" ["number"],
    TreeWallPlace = "place.tree_wall" [],
    CovenantLamp = "place.covenant_lamp" [],
    WatchStair = "place.watch_stair" [],
    Plot = "place.plot" [],
    District = "city.district" [],
    DistrictFaction = "city.district.faction" ["faction"],
    Fall = "city.fall" [],
    VaultCard = "city.vault_card" [],
    CityProp = "city.prop" [],
    TallyLine = "city.tally" [],
    LampPlate = "city.lamp" [],

    WindowMinimise = "window.minimise" [],
    WindowRestore = "window.restore" [],
    WindowHide = "window.hide" [],
    WindowChip = "window.chip" [],

    NewsButton = "news.open_panel" [],
    NewsSwitch = "news.switch" [],
    NewsWindow = "news.window" [],
    NewsStory = "news.story" [],
    NewsClose = "news.close" [],

    TenderWindow = "tender.window" [],
    TenderSeal = "tender.seal" [],
    TenderConfirm = "tender.confirm" [],
    TenderUnpicked = "tender.confirm.unpicked" [],
    TenderClose = "tender.close" [],
    SayWindow = "say.window" [],
    SayContinue = "say.continue" [],
    BenchesWindow = "benches.window" [],
    BenchesJob = "benches.job" [],
    BenchesKeep = "benches.keep" [],
    BenchesIdle = "benches.idle" [],
    BenchesAssign = "benches.assign" [],
    BenchesUnpicked = "benches.assign.unpicked" [],
    FreeUseWindow = "free_use.window" [],
    FreeUseBuild = "free_use.build" [],
    FreeUseLater = "free_use.later" [],
    MonthClose = "month.close" [],
    MonthNew = "month.new" [],
    MonthBack = "month.back" [],
    WeighingGo = "weighing.go" [],
    WeighingBack = "weighing.back" [],
    StoryContinue = "story.continue" [],
    EventChoice = "event.choice" [],
    EventNoAether = "event.short.aether" [],
    EventNoBench = "event.short.bench" [],
    EventNotNow = "event.short.other" [],
    EchoWindow = "echo.window" [],
    EchoDismiss = "echo.dismiss" [],
    EventWindow = "event.window" [],
    StartWindow = "start.window" [],
    StartBegin = "start.begin" [],
    StoryWindow = "story.window" [],
    WeighingBanner = "weighing.banner" [],
    WeighingUnfinished = "weighing.unfinished" [],
    MonthWindow = "month.window" [],
    CalendarWindow = "calendar.window" [],
    CalendarDay = "calendar.day" [],
    CalendarClose = "calendar.close" [],
    NextStep = "next_step.line" [],
    TenderFiled = "tender.filed" [],

    LibraryOpen = "library.open" [],
    LibraryWindow = "library.window" [],
    LibraryCard = "library.card" [],
    LibraryAbstract = "library.abstract" [],
    LibrarySource = "library.source" [],
    LibraryClose = "library.close" [],
    LibraryReal = "library.real" [],
    LibraryFiction = "library.fiction" [],
    LeadsWindow = "leads.window" [],
    LeadsPick = "leads.pick" [],
    LeadsClose = "leads.close" [],
    TrialWindow = "trial.window" [],
    TrialChoice = "trial.choice" [],
    TrialConfirm = "trial.confirm" [],

    TreeWindow = "tree.window" [],
    TreeCard = "tree.card" [],
    TreeCardDrag = "tree.card.drag" [],
    TreeTile = "tree.tile" [],
    TreeTileDrag = "tree.tile.drag" [],
    TreeTag = "tree.tag" [],
    TreeHall = "tree.hall" [],
    TreeField = "tree.field" [],
    TreeClose = "tree.close" [],

    MenuResume = "menu.resume" [],
    MenuSave = "menu.save" [],
    MenuLoad = "menu.load" [],
    MenuSurrender = "menu.surrender" [],
    MenuSettings = "menu.settings" [],
    MenuQuit = "menu.quit" [],
    MenuQuitYes = "menu.quit.yes" [],
    MenuQuitSaves = "menu.quit.saves" [],
    MenuQuitBattle = "menu.quit.battle" [],
    MenuQuitNo = "menu.quit.no" [],
    MenuNoSave = "menu.no_save" [],
    MenuSlot = "menu.slot" [],
    MenuEmptySlot = "menu.slot.empty" [],
    MenuFinishedMonth = "menu.slot.finished" [],
    MenuDelete = "menu.delete" [],
    MenuBack = "menu.back" [],
    MenuYes = "menu.yes" [],
    MenuNo = "menu.no" [],

    RowLabel = "row.label" [],
    RowOn = "row.on" [],
    RowOff = "row.off" [],
    RowAbout = "row.about" [],
    RowAboutOn = "row.about.on" [],
    RowAboutOff = "row.about.off" [],

    BattleOver = "battle.time.held.over" [],
    BattleClock = "battle.clock" [],
    BattleSea = "battle.clock.sea" ["low", "high"],
    NextPeak = "battle.peak" [],
    NextPeakNear = "battle.peak.near" ["notice"],
    NoMorePeaks = "battle.peak.none" ["end"],
    TimeLeft = "battle.time_left" [],
    TimeLeftWinner = "battle.time_left.winner" [],
    Island = "battle.island" [],
    IslandFloods = "battle.island.floods" [],
    IslandDry = "battle.island.dry" [],
    Sealed = "battle.sealed" [],
    SealedWhen = "battle.sealed.when" ["b", "a"],
    Flooded = "battle.flooded" ["hp"],
    FloodedLost = "battle.flooded.lost" ["s"],
    Falls = "battle.falls" [],
    FallsSquads = "battle.falls.squads" [],
    OwnSquad = "battle.squad.own" [],
    EnemySquad = "battle.squad.enemy" [],
    SquadParts = "battle.squad.parts" [],
    Health = "battle.health" [],
    HealthSoldiers = "battle.health.soldiers" ["n", "hp"],
    Living = "battle.living" ["n"],
    LivingFire = "battle.living.fire" [],
    Suppression = "battle.suppression" [],
    SuppressionPins = "battle.suppression.pins" ["full", "s"],
    Pinned = "battle.pinned" ["fire", "walk"],
    PinnedUntil = "battle.pinned.until" ["full"],
    HighCover = "battle.cover.high" ["m"],
    LowCover = "battle.cover.low" [],
    CoverHarm = "battle.cover.harm" ["k", "e", "x"],
    BattleWaits = "battle.waiting" [],
    NoWay = "battle.unreachable" [],
    OrderWaits = "battle.attack_move" [],
    FrameRate = "battle.frame_rate" [],
}

#[derive(Debug)]
pub(super) enum TipWordsError {
    Read { path: PathBuf, source: io::Error },
    Parse(ron::error::SpannedError),
    Missing(&'static str),
    Unknown(String),
    Slot { key: &'static str, why: String },
}

impl fmt::Display for TipWordsError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read { path, source } => write!(formatter, "{}: {source}", path.display()),
            Self::Parse(source) => write!(formatter, "tooltips.ron: (parse): {source}"),
            Self::Missing(key) => write!(formatter, "tooltips.ron: {key}: missing key"),
            Self::Unknown(key) => write!(formatter, "tooltips.ron: {key}: unknown key"),
            Self::Slot { key, why } => write!(formatter, "tooltips.ron: {key}: {why}"),
        }
    }
}

impl Error for TipWordsError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Read { source, .. } => Some(source),
            Self::Parse(source) => Some(source),
            Self::Missing(_) | Self::Unknown(_) | Self::Slot { .. } => None,
        }
    }
}

/// The loaded lines, in the order of [`CATALOGUE`].
#[derive(Resource, Debug)]
pub(crate) struct TipWords(Vec<String>);

impl TipWords {
    /// The file under the `--data` folder, or the one built in.
    pub(super) fn load(data: Option<&Path>) -> Result<Self, TipWordsError> {
        let Some(folder) = data else {
            return Self::parse(BUILTIN);
        };
        let path = folder.join(FILE);
        let text =
            fs::read_to_string(&path).map_err(|source| TipWordsError::Read { path, source })?;
        Self::parse(&text)
    }

    pub(super) fn parse(text: &str) -> Result<Self, TipWordsError> {
        let mut entries: BTreeMap<String, String> =
            ron::from_str(text).map_err(TipWordsError::Parse)?;
        let lines = CATALOGUE
            .iter()
            .map(|line| {
                let words = entries
                    .remove(line.key)
                    .ok_or(TipWordsError::Missing(line.key))?;
                check_placeholders(&words, line.slots)
                    .map_err(|why| TipWordsError::Slot { key: line.key, why })?;
                Ok(words)
            })
            .collect::<Result<Vec<_>, _>>()?;
        match entries.into_keys().next() {
            Some(key) => Err(TipWordsError::Unknown(key)),
            None => Ok(Self(lines)),
        }
    }

    pub(super) fn line(&self, tip: Tip) -> &str {
        &self.0[tip as usize]
    }

    /// The line with each value in place of its `{slot}`.
    pub(super) fn filled(&self, tip: Tip, values: &[(&str, &dyn fmt::Display)]) -> String {
        values
            .iter()
            .fold(self.line(tip).to_owned(), |line, (slot, value)| {
                line.replace(&format!("{{{slot}}}"), &value.to_string())
            })
    }
}
