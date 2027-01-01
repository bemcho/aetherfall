//! Every kind of hint with its longest names and prices, in the smallest window that has The Month
//! right under the line.

use super::*;
use af_cards::use_row::{Measure, Use};
use af_home::{
    data::HomeData,
    next_step::{HarmedAim, ShortAim},
    summary::Aim,
};

/// The widest in Inter of all that a purse can lack of its Aim, which is 1 to 800 Aether.
const FAR_OUT_OF_REACH: PurseAim = PurseAim::OutOfReach { lacks: aether(444) };

/// Two lines are 35 px high with their border, and a third adds 15.
const MOST_OF_TWO_LINES_PX: f32 = 40.;

/// Beside the reason in the line, so that it does not fit by a hair only.
const LEAST_ROOM_TO_SPARE_PX: f32 = 4.;

fn uses(data: &HomeData) -> impl Iterator<Item = &Use> {
    let topics = data.jobs.research.topics.iter();
    topics.flat_map(|topic| &data.entry(&topic.discovery).expect("a topic").uses)
}

fn every_job(data: &HomeData) -> Vec<JobChoice> {
    let topics = data.jobs.research.topics.iter();
    let tags = data.jobs.question.tags.iter();
    topics
        .map(|topic| JobChoice::Research {
            discovery: topic.discovery.clone(),
        })
        .chain([JobChoice::MendingNets])
        .chain(uses(data).map(|row| JobChoice::ReadyUse {
            use_id: row.id.clone(),
        }))
        .chain(tags.map(|tag| JobChoice::AskQuestion { tag: tag.clone() }))
        .collect()
}

/// Every job on each Bench whose hall does it.
fn every_job_on_its_benches(data: &HomeData) -> Vec<(BenchId, JobChoice)> {
    let jobs = every_job(data);
    let benches = (0..).map(BenchId).take(data.jobs.hall_jobs.len());
    benches
        .flat_map(|bench| {
            let of_the_hall = jobs
                .iter()
                .filter(move |job| data.jobs.hall_does(bench, job.kind()));
            of_the_hall.map(move |job| (bench, job.clone()))
        })
        .collect()
}

fn every_work(data: &HomeData, end: WorkEnd) -> Vec<Work> {
    let jobs = every_job_on_its_benches(data).into_iter();
    let begun = jobs.map(|(bench, job)| Work {
        price: match job {
            JobChoice::Research { .. } | JobChoice::AskQuestion { .. } => aether(200),
            JobChoice::MendingNets | JobChoice::ReadyUse { .. } => 0,
        },
        bench,
        job,
        start: WorkStart::Begin,
        end,
        purse_aim: FAR_OUT_OF_REACH,
    });
    begun
        .flat_map(|work| {
            let stopped = Work {
                start: WorkStart::GoOn,
                price: 0,
                ..work.clone()
            };
            [work, stopped]
        })
        .collect()
}

/// The Aims that the use puts further off by what it takes from Hearth and Guard.
fn harms_of(row: &Use) -> Vec<HarmedAim> {
    let taken = row.measures.iter().filter(|(_, by, _)| *by < 0);
    taken
        .filter_map(|(measure, by, _)| {
            let aim = match measure {
                Measure::Hearth => Aim::Hearth,
                Measure::Guard => Aim::Guard,
                _ => return None,
            };
            Some(HarmedAim {
                aim,
                from: 58,
                to: 58 + by,
            })
        })
        .collect()
}

fn every_card(data: &HomeData) -> Vec<Prompt> {
    let topics = data.jobs.research.topics.iter();
    let of_a_topic = topics.flat_map(|topic| {
        let discovery = topic.discovery.clone();
        [
            Prompt::QuietSay {
                discovery: discovery.clone(),
            },
            Prompt::Trial { discovery },
        ]
    });
    let events = data.events.iter().map(|event| Prompt::Event {
        id: event.id.clone(),
    });
    let others = [
        Prompt::StartCard,
        Prompt::Tender,
        Prompt::Call,
        Prompt::AwaitResult,
        Prompt::Say,
        Prompt::Leads {
            project: ProjectId(1),
        },
        Prompt::Echo,
        Prompt::FreeUse,
        Prompt::Close,
    ];
    of_a_topic.chain(events).chain(others).collect()
}

fn every_open_order(data: &HomeData) -> Vec<OpenOrder> {
    let in_time = every_work(data, WorkEnd::OnDay(45));
    let late = every_work(data, WorkEnd::AfterTheMonth);
    let work = in_time.into_iter().chain(late).map(OpenOrder::PutToWork);
    let uses = uses(data).map(|row| OpenOrder::BuildUse {
        use_id: row.id.clone(),
        price: aether(100),
        purse_aim: FAR_OUT_OF_REACH,
        harms: harms_of(row),
    });
    let shelf = OpenOrder::PlaceShelf {
        plot: PlotId(1),
        price: aether(90),
        purse_aim: FAR_OUT_OF_REACH,
    };
    work.chain(uses).chain([shelf]).collect()
}

fn every_hint(data: &HomeData) -> Vec<NextStep> {
    let work = every_work(data, WorkEnd::OnDay(45));
    let uses = uses(data).map(|row| NextStep::BuildUse {
        use_id: row.id.clone(),
        price: aether(100),
        reason: ShortAim {
            aim: Aim::Hearth,
            lacks: 10,
            gains: 3,
        },
        harms: harms_of(row),
    });
    let cards = every_card(data).into_iter().flat_map(|card| {
        [
            NextStep::Answer(card.clone()),
            NextStep::LookAt {
                card,
                settled_on: 45,
            },
        ]
    });
    let orders = every_open_order(data).into_iter().map(Some).chain([None]);
    let time_runs = orders.map(|open| NextStep::LetTimeRun {
        until: Some(45),
        open,
    });
    work.into_iter()
        .map(put_to_work)
        .chain(uses)
        .chain(cards)
        .chain(time_runs)
        .chain([NextStep::BeginNextMonth])
        .collect()
}

/// How much wider the reason could be before it takes a line more.
fn room_beside_the_reason(app: &mut App) -> f32 {
    let (entity, _) = line(app).expect("a hint");
    let world = app.world();
    let inner = world.get::<ComputedNode>(entity).unwrap().content_box();
    let reason = *world.get::<Children>(entity).unwrap().last().unwrap();
    inner.width() - rect_on_screen(app, reason).width()
}

#[test]
fn no_hint_takes_more_than_two_lines() {
    let scratch = Scratch::new("hint-every-kind");
    let (mut app, _) = table(&scratch);
    paused_in(&mut app, staged_save("board_day8"));
    let hints = every_hint(game(&app).sim.data());
    let mut too_long = vec![];
    let mut least_room = f32::INFINITY;
    for hint in hints {
        always_answer(&mut app, hint);
        let (words, height) = (line(&mut app).unwrap().1, hint_rect(&mut app).height());
        let room = room_beside_the_reason(&mut app);
        least_room = least_room.min(room);
        if height > MOST_OF_TWO_LINES_PX || room < LEAST_ROOM_TO_SPARE_PX {
            too_long.push(format!("{height} high, {room} to spare: {words:?}"));
        }
    }
    println!("the longest reason leaves {least_room} px");
    assert!(too_long.is_empty(), "{}", too_long.join("\n"));
}
