//! The unfolded arXiv abstract in the Library. It opens as the stored text (H49); where that text
//! holds common maths marks, a switch reads them as legible symbols and back (H6). Either way the
//! stored abstract stays as harvested.

use bevy::{prelude::*, ui_widgets::Activate};

use super::{CardLook, OpenedAbstract};
use crate::{home::driver::HomeLook, widgets};

/// The switch under an open abstract's button, with what it switches.
#[derive(Component)]
pub(super) struct SymbolSwitch {
    stored: String,
    /// The entity that shows the abstract.
    body: Entity,
    reading: Reading,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Reading {
    Exact,
    Legible,
}

impl Reading {
    fn other(self) -> Self {
        match self {
            Self::Exact => Self::Legible,
            Self::Legible => Self::Exact,
        }
    }

    fn words_of(self, stored: &str) -> String {
        match self {
            Self::Exact => stored.to_owned(),
            Self::Legible => plain_text(stored),
        }
    }

    /// The text key of the switch, which names the reading it leads to.
    fn offer_key(self) -> &'static str {
        match self {
            Self::Exact => "abstract_legible_symbols",
            Self::Legible => "abstract_exact_text",
        }
    }
}

/// Adds the exact abstract to `fold`, with the switch over it if another reading would differ. Both
/// go when the fold closes or the page turns, so every opening starts from the exact text.
pub(super) fn spawn_opened(commands: &mut Commands, look: &CardLook, fold: Entity, stored: &str) {
    let reading = Reading::Exact;
    let body = commands.spawn_empty().id();
    if plain_text(stored) != stored {
        let switch = SymbolSwitch {
            stored: stored.to_owned(),
            body,
            reading,
        };
        let words = look.text.line(reading.offer_key());
        commands
            .spawn((
                ChildOf(fold),
                OpenedAbstract,
                widgets::secondary_button(look.theme, words, switch),
            ))
            .observe(switch_the_reading);
    }
    // Joined to the fold after the switch, so that a long abstract does not push the switch away.
    commands.entity(body).insert((
        ChildOf(fold),
        OpenedAbstract,
        look.body(&reading.words_of(stored)),
    ));
}

/// Rewords the abstract and the switch in place, so the switch keeps the keyboard focus and the
/// page its scroll position.
fn switch_the_reading(
    activate: On<Activate>,
    mut switches: Query<(&mut SymbolSwitch, &Children)>,
    children: Query<&Children>,
    look: Res<HomeLook>,
    mut commands: Commands,
) {
    let Ok((mut switch, faces)) = switches.get_mut(activate.entity) else {
        return;
    };
    switch.reading = switch.reading.other();
    let words = switch.reading.words_of(&switch.stored);
    commands.entity(switch.body).insert(Text::new(words));
    let parts = children.get(faces[0]).expect("the switch's label");
    let offer = look.text.line(switch.reading.offer_key());
    commands
        .entity(*parts.last().unwrap())
        .insert(Text::new(offer));
}

// The body font has a glyph for each of these forms and for the degree sign.
const MARKS: &str = "0123456789+-";
const SUBSCRIPTS: &str = "₀₁₂₃₄₅₆₇₈₉₊₋";
const SUPERSCRIPTS: &str = "⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻";

/// `abstract_text` with each supported `$…$` span written in Unicode: `H$_2$S` reads H₂S and
/// `$40^\circ$N` reads 40°N.
fn plain_text(abstract_text: &str) -> String {
    let mut shown = String::with_capacity(abstract_text.len());
    let mut rest = abstract_text;
    while let Some(start) = rest.find('$') {
        shown.push_str(&rest[..start]);
        rest = &rest[start..];
        let span = closed_span(rest).filter(|_| !shown.ends_with('\\'));
        let length = match span {
            Some(maths) => maths.len() + 2,
            None => rest.len() - rest.trim_start_matches('$').len(),
        };
        match span.and_then(rendered) {
            Some(plain) => shown.push_str(&plain),
            None => shown.push_str(&rest[..length]),
        }
        rest = &rest[length..];
    }
    shown.push_str(rest);
    shown
}

/// The maths of the span that `text` opens with. No second `$` follows it, so that display maths
/// is left alone.
fn closed_span(text: &str) -> Option<&str> {
    let (maths, after) = text.strip_prefix('$')?.split_once('$')?;
    (reads_as_maths(maths) && !after.starts_with('$')).then_some(maths)
}

/// Whether the text between two `$` is maths and not the words between two sums of money. With a
/// space in it, it must hold a TeX mark and touch both signs. Such a span is kept whole, and its
/// closing `$` does not open the next one.
fn reads_as_maths(between: &str) -> bool {
    const TEX_MARKS: [char; 6] = ['\\', '^', '_', '=', '<', '>'];
    if !between.contains(char::is_whitespace) {
        return !between.is_empty();
    }
    between.trim() == between && between.contains(TEX_MARKS)
}

/// `maths` in Unicode, if it is numeric subscripts, powers or degrees among letters, digits,
/// points and hyphens.
fn rendered(maths: &str) -> Option<String> {
    let mut shown = String::new();
    let mut rest = maths;
    let mut has_script = false;
    while let Some(mark) = rest.chars().next() {
        let after = &rest[mark.len_utf8()..];
        rest = match mark {
            '_' => script(after, SUBSCRIPTS, &mut shown)?,
            '^' => match after_degree(after) {
                Some(after) => {
                    shown.push('°');
                    after
                }
                None => script(after, SUPERSCRIPTS, &mut shown)?,
            },
            _ if mark.is_ascii_alphanumeric() || matches!(mark, '.' | '-') => {
                shown.push(mark);
                after
            }
            _ => return None,
        };
        if matches!(mark, '_' | '^') {
            // TeX refuses the same script twice in a row.
            if rest.starts_with(mark) {
                return None;
            }
            has_script = true;
        }
    }
    has_script.then_some(shown)
}

/// What follows the degree sign, if a superscript's `argument` is one.
fn after_degree(argument: &str) -> Option<&str> {
    argument.strip_prefix(r"{\circ}").or_else(|| {
        argument
            .strip_prefix(r"\circ")
            // `\circC` would be another command.
            .filter(|after| !after.starts_with(|next: char| next.is_ascii_alphabetic()))
    })
}

/// Writes a script's `argument`, one mark or several in braces, in `forms`, and returns what
/// follows it.
fn script<'a>(argument: &'a str, forms: &str, shown: &mut String) -> Option<&'a str> {
    let (marks, after) = match argument.strip_prefix('{') {
        Some(braced) => braced.split_once('}')?,
        // Without braces TeX raises one mark only: `10^12` and `x^2.5` stay as written.
        None => argument.split_at_checked(1).filter(|(_, after)| {
            !after
                .trim_start_matches('.')
                .starts_with(|next: char| next.is_ascii_digit())
        })?,
    };
    if marks.is_empty() {
        return None;
    }
    for mark in marks.chars() {
        shown.push(forms.chars().nth(MARKS.find(mark)?)?);
    }
    Some(after)
}

#[cfg(test)]
mod tests {
    use super::plain_text;

    #[track_caller]
    fn assert_shown(cases: &[(&str, &str)]) {
        for &(stored, shown) in cases {
            assert_eq!(plain_text(stored), shown, "{stored}");
        }
    }

    #[track_caller]
    fn assert_kept(cases: &[&str]) {
        for &stored in cases {
            assert_eq!(plain_text(stored), stored);
        }
    }

    #[test]
    fn numeric_subscripts_are_lowered() {
        assert_shown(&[
            ("H$_2$S and NH$_4$SH clouds", "H₂S and NH₄SH clouds"),
            ("(H$_2$S)", "(H₂S)"),
            ("$H_2S$, $CH_4$ and $C_2H_2$", "H₂S, CH₄ and C₂H₂"),
            ("$T_{12}$", "T₁₂"),
        ]);
    }

    #[test]
    fn numeric_powers_and_charges_are_raised() {
        assert_shown(&[
            ("$10^6$ km$^2$", "10⁶ km²"),
            ("$10^{-3}$ cm$^{-3}$", "10⁻³ cm⁻³"),
            ("H$_3^+$ and e$^-$", "H₃⁺ and e⁻"),
            ("$^{13}$CO and Ca$^{2+}$", "¹³CO and Ca²⁺"),
            ("reaching $10^4$.", "reaching 10⁴."),
            ("$0123456789^{0123456789}$", "0123456789⁰¹²³⁴⁵⁶⁷⁸⁹"),
            ("$x_{0123456789}$", "x₀₁₂₃₄₅₆₇₈₉"),
        ]);
    }

    #[test]
    fn degrees_take_the_degree_sign() {
        assert_shown(&[
            ("poleward of $40^\\circ$N", "poleward of 40°N"),
            ("near $66-70^\\circ$N", "near 66-70°N"),
            ("$52.3^\\circ$N, $45-80^{\\circ}$S", "52.3°N, 45-80°S"),
            ("$40^{\\circ}N$ at 90$^\\circ$", "40°N at 90°"),
        ]);
    }

    #[test]
    fn spans_outside_the_small_set_stay_as_written() {
        assert_kept(&[
            "Fixture abstract $alpha$.",
            "$\\alpha$, $\\pm$, $\\sim100$ bars and $T$",
            "($p<5$ bars) and ($p>10$ bars)",
            "${M}_\\oplus$, $R_J$, $_{n-1}$ and $_{\\rm{eff}}$",
            "$\\mathrm{H}_2$",
            "$40^\\circ N$ and $40^\\circC$",
            "$g = 4.05^2$",
        ]);
    }

    #[test]
    fn malformed_spans_stay_as_written() {
        assert_kept(&[
            "$_$, $^$ and $$",
            "$_{}$, $_{2$ and $x^{2}}$",
            "$10^12$ and $x^2.5$",
            "$x_2_3$ and $x^\\circ^2$",
            "$$40^\\circ$$ and $40^\\circ$$",
            "H$_2 unclosed",
            "\\$_2$",
        ]);
    }

    #[test]
    fn a_kept_span_does_not_lend_its_closing_dollar_to_the_next() {
        assert_kept(&["$\\alpha$_2$"]);
        assert_shown(&[
            ("$p<5$ bars of H$_2$", "$p<5$ bars of H₂"),
            ("$\\sim 5$-$10^6$ K", "$\\sim 5$-10⁶ K"),
            ("$T = 10$K/H$_2$O", "$T = 10$K/H₂O"),
        ]);
    }

    #[test]
    fn money_and_ordinary_text_stay_as_written() {
        assert_kept(&[
            "",
            "It cost $5, then $10.",
            "$5 = 1 share, $10 = 2",
            "US$ 40 and 40 $",
            "snake_case, 2^10 and 40\\circ without dollars",
            "Ураганът на Юпитер: 木星の嵐 — “Jupiter’s” storms; ≈ 40 °N… H₂S",
        ]);
    }

    #[test]
    fn a_span_after_money_or_other_scripts_is_still_read() {
        assert_shown(&[
            ("$5 buys a model of H$_2$O", "$5 buys a model of H₂O"),
            ("Юпитер, $40^\\circ$N — ночь", "Юпитер, 40°N — ночь"),
        ]);
    }
}
