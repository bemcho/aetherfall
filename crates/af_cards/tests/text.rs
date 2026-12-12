mod cards_text {
    use af_cards::{price::builtin_band, text::*};
    fn abbr() -> Vec<String> {
        builtin_band().text.abbreviations
    }

    #[test]
    fn words_count_tokens_with_a_letter_or_digit() {
        assert_eq!(words("The storm – it grew 0.194 degrees."), 6);
    }
    #[test]
    fn sentences_end_at_stops_but_not_after_abbreviations_or_inside_numbers() {
        assert_eq!(
            sentences("It lost 0.194 degrees, e.g. each year. It grew!", &abbr()).len(),
            2
        );
        assert_eq!(
            sentences("Simon et al. measured it. Then it moved.", &abbr()).len(),
            2
        );
    }
    #[test]
    fn a_sentence_may_end_inside_a_closing_quote_or_bracket() {
        assert_eq!(
            sentences(
                "They called it \"the spot.\" Then it shrank (slowly.) It is red.",
                &abbr()
            )
            .len(),
            3
        );
    }
    #[test]
    fn a_sentence_may_end_inside_guillemets() {
        let abbreviations = abbr();
        let text = "They called it «the spot.» Then it shrank.";
        assert_eq!(
            first_sentence(text, &abbreviations),
            "They called it «the spot.»"
        );
        assert_eq!(
            sentences(text, &abbreviations),
            ["They called it «the spot.»", "Then it shrank."]
        );
        assert_eq!(
            sentences("They called it ‹the spot.› Then it shrank.", &abbreviations),
            ["They called it ‹the spot.›", "Then it shrank."]
        );
    }
    #[test]
    fn the_first_sentence_is_a_slice_of_the_text_up_to_its_stop() {
        assert_eq!(
            first_sentence("Storms grew, e.g. on Jupiter. Then they shrank.", &abbr()),
            "Storms grew, e.g. on Jupiter."
        );
        assert_eq!(first_sentence("No stop at all", &abbr()), "No stop at all");
    }
}
