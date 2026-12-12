use af_cards::{
    card::*,
    tags::*,
    use_row::{Area, Field},
};

fn example() -> Card {
    ron::from_str(include_str!("fixtures/real_tier3_example.ron")).unwrap()
}

#[test]
fn v3s_complete_card_parses_with_every_library_field() {
    let card = example();
    assert_eq!(
        (
            card.id.as_str(),
            card.rev,
            card.kind,
            card.fixed,
            card.retired
        ),
        ("arxiv:2110.09422", 1, CardKind::Real, false, false)
    );
    let real = card.real.as_ref().unwrap();
    assert_eq!(
        (real.year, real.venue.as_str(), &real.status),
        (2021, "Nature Geoscience", &Status::Reviewed)
    );
    assert_eq!(
        (
            real.authors.len(),
            real.author_count,
            real.byline.as_deref()
        ),
        (2, 2, None)
    );
    assert_eq!(real.terms.len(), 2);
    assert_eq!(real.source_url, "https://arxiv.org/abs/2110.09422");
    assert!(real.abstract_text.is_some());
    let game = card.game.as_ref().unwrap();
    assert_eq!(
        (game.field, game.tier, game.tags.clone()),
        (
            Field::PLA,
            3,
            vec!["giant-planets".to_string(), "weather".to_string()]
        )
    );
    assert_eq!(
        game.uses.iter().map(|u| u.area).collect::<Vec<_>>(),
        [Area::Science, Area::Planet, Area::Horizon]
    );
    assert!(game.bridge.is_some() && game.common_use.is_some() && game.primer_of.is_none());
    assert_eq!(card.prov.licence_seen_by, SeenBy::Tool);
}

#[test]
fn a_primer_may_leave_out_bridge_and_common_use() {
    let card: Card = ron::from_str(include_str!("fixtures/primer_form.ron")).unwrap();
    let game = card.game.unwrap();
    assert_eq!(
        (
            game.tier,
            game.primer_of.as_deref(),
            game.bridge,
            game.common_use
        ),
        (1, Some("PHY-1a"), None, None)
    );
    assert!(game.uses.is_empty());
    assert_eq!(card.real.unwrap().status, Status::Established);
}

#[test]
fn an_unknown_field_refuses_the_card() {
    let text = include_str!("fixtures/real_tier3_example.ron").replacen(
        "rev: 1,",
        "rev: 1, colour: 3,",
        1,
    );
    assert!(ron::from_str::<Card>(&text).is_err());
}

#[test]
fn the_slice_tag_table_is_frame_3s_planetary_rows() {
    use Area::*;
    let tags = builtin_tags();
    assert_eq!(tags.len(), 6);
    assert_eq!(
        tag(&tags, "weather").unwrap().areas,
        [Science, People, Planet]
    );
    assert_eq!(
        tag(&tags, "climate").unwrap().areas,
        [Science, Planet, People]
    );
    assert_eq!(
        tag(&tags, "giant-planets").unwrap().areas,
        [Science, Planet, Horizon]
    );
    assert_eq!(
        tag(&tags, "deep-survey").unwrap().areas,
        [War, Science, Horizon]
    );
    assert_eq!(
        tag(&tags, "recovery").unwrap().areas,
        [War, Planet, Horizon]
    );
    let tide = tag(&tags, "the-tide").unwrap();
    assert_eq!((tide.relic, tide.areas), (true, [War, Planet, People]));
    assert!(
        tags.iter()
            .all(|t| t.field == Field::PLA && (t.relic == (t.id == "the-tide")))
    );
}
