//! Tick-stamped commands and camera looks used in playtest scripts.

use af_sim::{Action, Seat, Tick};

#[derive(Clone, Debug, PartialEq)]
pub struct ScriptEvent {
    pub tick: Tick,
    pub act: ScriptAct,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ScriptAct {
    Cmd { seat: Seat, action: Action },
    Look { x_m: f32, y_m: f32, distance_m: f32 },
}

pub fn parse(text: &str) -> Result<Vec<ScriptEvent>, String> {
    let mut events = Vec::new();
    for (index, event) in text
        .split(';')
        .map(str::trim)
        .filter(|event| !event.is_empty())
        .enumerate()
    {
        events.push(
            parse_event(event)
                .map_err(|error| format!("event {} {event:?}: {error}", index + 1))?,
        );
    }
    events.sort_by_key(|event| event.tick);
    Ok(events)
}

fn parse_event(event: &str) -> Result<ScriptEvent, String> {
    let (tick, rest) = word(event);
    let tick = tick
        .parse()
        .map_err(|error| format!("bad tick {tick:?}: {error}"))?;
    let (kind, rest) = word(rest);
    let act = match kind {
        "cmd" => {
            let (seat, action) = word(rest);
            ScriptAct::Cmd {
                seat: parse_seat(seat)?,
                action: ron::from_str(action).map_err(|error| format!("bad action: {error}"))?,
            }
        }
        "look" => {
            let values = rest.split_whitespace().collect::<Vec<_>>();
            let [x, y, distance] = values.as_slice() else {
                return Err("expected look <x_m> <y_m> <distance_m>".into());
            };
            ScriptAct::Look {
                x_m: coordinate(x)?,
                y_m: coordinate(y)?,
                distance_m: coordinate(distance)?,
            }
        }
        _ => return Err(format!("expected cmd or look, got {kind:?}")),
    };
    Ok(ScriptEvent { tick, act })
}

fn word(text: &str) -> (&str, &str) {
    let text = text.trim_start();
    text.split_once(char::is_whitespace).unwrap_or((text, ""))
}

fn coordinate(text: &str) -> Result<f32, String> {
    text.parse::<f32>()
        .ok()
        .filter(|value| value.is_finite())
        .ok_or_else(|| format!("expected a finite number, got {text:?}"))
}

pub(crate) fn parse_seat(text: &str) -> Result<Seat, String> {
    match text {
        "west" => Ok(Seat::West),
        "east" => Ok(Seat::East),
        _ => Err(format!("expected west or east, got {text:?}")),
    }
}

#[cfg(test)]
mod tests {
    use af_sim::{Cell, Dest, IslandId, Layer, SquadId};

    use super::*;

    #[test]
    fn a_script_is_commands_and_looks_in_tick_order() {
        let events = parse(
            "20 cmd west Move(squads: [1], to: (island: 0, layer: Deck, cell: (col: 90, row: 40)), attack: false); \
             0 look -600 0 300; 20\tcmd east Stop(squads: [2])",
        )
        .unwrap();
        assert_eq!(
            events,
            vec![
                ScriptEvent {
                    tick: 0,
                    act: ScriptAct::Look {
                        x_m: -600.0,
                        y_m: 0.0,
                        distance_m: 300.0
                    },
                },
                ScriptEvent {
                    tick: 20,
                    act: ScriptAct::Cmd {
                        seat: Seat::West,
                        action: Action::Move {
                            squads: vec![SquadId(1)],
                            to: Dest {
                                island: IslandId(0),
                                layer: Layer::Deck,
                                cell: Cell { col: 90, row: 40 }
                            },
                            attack: false,
                        },
                    },
                },
                ScriptEvent {
                    tick: 20,
                    act: ScriptAct::Cmd {
                        seat: Seat::East,
                        action: Action::Stop {
                            squads: vec![SquadId(2)]
                        }
                    },
                },
            ]
        );
    }

    #[test]
    fn an_empty_script_is_no_events() {
        assert!(parse("").unwrap().is_empty());
        assert!(parse(" ; ").unwrap().is_empty());
    }
}
