//! How an arXiv abstract's commonest maths marks read in the Library. This is for the screen only:
//! the stored abstract stays as harvested, and so does every span outside this small set.

// The body font has a glyph for each of these forms and for the degree sign.
const MARKS: &str = "0123456789+-";
const SUBSCRIPTS: &str = "₀₁₂₃₄₅₆₇₈₉₊₋";
const SUPERSCRIPTS: &str = "⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻";

/// `abstract_text` with each supported `$…$` span written in Unicode: `H$_2$S` reads H₂S and
/// `$40^\circ$N` reads 40°N.
pub(super) fn plain_text(abstract_text: &str) -> String {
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

/// The maths of the span that `text` opens with. It holds no space, so that two sums of money are
/// not read as one span, and no second `$` follows it, so that display maths is left alone.
fn closed_span(text: &str) -> Option<&str> {
    let (maths, after) = text.strip_prefix('$')?.split_once('$')?;
    let is_span =
        !maths.is_empty() && !maths.contains(char::is_whitespace) && !after.starts_with('$');
    is_span.then_some(maths)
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
        assert_shown(&[("$p<5$ bars of H$_2$", "$p<5$ bars of H₂")]);
    }

    #[test]
    fn money_and_ordinary_text_stay_as_written() {
        assert_kept(&[
            "",
            "It cost $5, then $10.",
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
