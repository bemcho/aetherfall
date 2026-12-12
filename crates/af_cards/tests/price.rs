mod cards_price {
    use Duration::*;
    use Measure::*;
    use af_cards::{price::*, testkit::fixture_cards, use_row::*};

    fn row(area: Area, effects: Vec<Effect>, measures: Vec<(Measure, i32, Duration)>) -> Use {
        Use {
            id: format!("t.{area:?}"),
            discovery: "t".into(),
            area,
            object: Object::Common,
            first_use: String::new(),
            effects,
            measures,
            gains: String::new(),
            prop: None,
            mark: None,
            sounding: area == Area::Horizon,
            keel_part: None,
        }
    }
    fn bench(p: u8) -> Effect {
        Effect::BenchDayDiscount {
            fields: vec![Field::PLA],
            tiers: vec![2, 3],
            percent: p,
        }
    }
    fn research(p: u8) -> Effect {
        Effect::AetherDiscount {
            target: DiscountTarget::Research {
                fields: vec![Field::PLA],
                tiers: vec![2, 3],
            },
            amount: Discount::Percent(p),
            days: None,
        }
    }
    fn studies(p: u8) -> Effect {
        Effect::AetherDiscount {
            target: DiscountTarget::Studies,
            amount: Discount::Percent(p),
            days: None,
        }
    }
    fn glean(a: i32) -> Effect {
        Effect::GleanPerDay {
            aether: a,
            days: None,
        }
    }

    #[test]
    fn the_tier_two_band_is_frame_4s() {
        let b = builtin_band();
        let t2 = b.tier(2).unwrap();
        assert_eq!((t2.min_half, t2.max_half, t2.largest_rise), (4, 6, 2)); // V3 L515-L516
        assert_eq!(
            (
                t2.limits.remaining_once,
                t2.limits.remaining_per_mending,
                t2.limits.headroom_lp,
                t2.limits.glean_per_day
            ),
            (8, 4, 20, 2)
        );
        assert_eq!((t2.planet_caps.once, t2.planet_caps.per_mending), (4, 2)); // V3 L542
        assert_eq!(
            (
                b.author_cap,
                b.text.max_words,
                b.text.found_first_max_words,
                b.text.known_max_words
            ),
            (3, 120, 22, 38)
        );
        assert_eq!(b.text.lead_max_words, 60); // V3 L2839
        assert!(b.text.abbreviations.iter().any(|a| a == "et al.") && b.tier(5).is_none());
    }
    #[test]
    fn pack_3_5s_tier_two_templates_price_as_written() {
        let b = builtin_band();
        let p = |u: Use| price_use(&u, &b).unwrap();
        assert_eq!(
            p(row(
                Area::Science,
                vec![bench(15)],
                vec![(Hearth, -1, Days(30))]
            )),
            5
        ); // SCI-2a 2.5
        assert_eq!(
            p(row(
                Area::Science,
                vec![bench(10), research(10)],
                vec![(Share, -1, Perm)]
            )),
            6
        ); // SCI-2b 3
        assert_eq!(
            p(row(
                Area::Science,
                vec![research(10), studies(10)],
                vec![(Share, -1, Perm)]
            )),
            6
        ); // SCI-2c 3
        assert_eq!(
            p(row(
                Area::Science,
                vec![research(10), glean(1)],
                vec![(Hearth, -1, Days(30))]
            )),
            5
        ); // SCI-2d 2.5
        assert_eq!(
            p(row(
                Area::Planet,
                vec![Effect::RemainingPerMending(2)],
                vec![(Ground, 2, Perm), (Hearth, -1, Perm)]
            )),
            4
        ); // PLN-2a 2
        assert_eq!(
            p(row(
                Area::Planet,
                vec![Effect::RemainingOnce(4)],
                vec![(Ground, 2, Perm), (Hearth, -1, Perm)]
            )),
            4
        ); // PLN-2b 2
        assert_eq!(
            p(row(
                Area::People,
                vec![],
                vec![(Hearth, 2, Perm), (Share, 1, Perm), (Guard, -1, Perm)]
            )),
            4
        ); // PEO-2a 2
        assert_eq!(
            p(row(
                Area::People,
                vec![Effect::HoldDiscount {
                    target: HoldTarget::Buildings,
                    lp: 5
                }],
                vec![(Hearth, 1, Perm), (Share, 1, Perm), (Guard, -1, Perm)]
            )),
            6
        ); // PEO-2e 3
        assert_eq!(
            p(row(
                Area::Horizon,
                vec![glean(2)],
                vec![(Guard, 1, Perm), (Hearth, -1, Days(60))]
            )),
            5
        ); // HOR-2a 2.5
    }
    #[test]
    fn an_unpriced_figure_is_an_error() {
        let b = builtin_band();
        assert!(
            price_use(
                &row(
                    Area::Horizon,
                    vec![Effect::GleanPerDay {
                        aether: 1,
                        days: Some(30)
                    }],
                    vec![]
                ),
                &b
            )
            .is_err()
        );
        assert!(
            price_use(
                &row(
                    Area::Science,
                    vec![Effect::BenchDayDiscount {
                        fields: vec![Field::PLA, Field::PHY],
                        tiers: vec![2],
                        percent: 10
                    }],
                    vec![]
                ),
                &b
            )
            .is_err()
        );
        assert!(
            price_use(
                &row(Area::Planet, vec![Effect::RemainingOnce(3)], vec![]),
                &b
            )
            .is_err()
        );
        assert!(price_use(&row(Area::People, vec![], vec![(Hearth, 1, Days(45))]), &b).is_err());
    }
    #[test]
    fn bench_day_discounts_price_by_distinct_fields() {
        let b = builtin_band();
        let mut u = row(
            Area::Science,
            vec![Effect::BenchDayDiscount {
                fields: vec![Field::PLA, Field::PLA],
                tiers: vec![2, 3],
                percent: 15,
            }],
            vec![(Hearth, -1, Days(30))],
        );
        assert_eq!(price_use(&u, &b).unwrap(), 5);
        assert!(
            band_findings(&u, 3, &b)
                .iter()
                .any(|f| f.contains("outside tier 3"))
        );

        u.effects[0] = Effect::BenchDayDiscount {
            fields: vec![Field::PLA, Field::PHY, Field::PLA],
            tiers: vec![2, 3],
            percent: 15,
        };
        assert_eq!(price_use(&u, &b).unwrap(), 7);
        assert!(band_findings(&u, 3, &b).is_empty());
    }
    fn refused(u: Use, reason: &str) {
        let findings = band_findings(&u, 2, &builtin_band());
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert!(findings[0].contains(reason), "{findings:?}");
    }
    #[test]
    fn a_tier_two_use_above_three_points_is_refused() {
        let b = builtin_band();
        let people = |cost_duration| {
            row(
                Area::People,
                vec![],
                vec![
                    (Hearth, 2, Perm),
                    (Share, 1, Perm),
                    (Guard, 1, Perm),
                    (Ground, -1, cost_duration),
                ],
            )
        };
        let at_limit = people(Perm);
        assert_eq!(price_use(&at_limit, &b).unwrap(), 6);
        assert!(band_findings(&at_limit, 2, &b).is_empty());

        // V3 frame 4 refunds only half a point for a 30-day cost.
        let above_limit = people(Days(30));
        assert_eq!(price_use(&above_limit, &b).unwrap(), 7);
        refused(above_limit, "7 half-points outside tier 2");
    }
    #[test]
    fn a_rise_of_three_at_tier_two_is_refused() {
        refused(
            row(
                Area::People,
                vec![],
                vec![(Hearth, 3, Perm), (Guard, -1, Perm)],
            ),
            "rise",
        );
    }
    #[test]
    fn repeated_rises_in_one_measure_share_the_tier_cap() {
        refused(
            row(
                Area::People,
                vec![],
                vec![(Hearth, 2, Perm), (Hearth, 2, Perm), (Guard, -1, Perm)],
            ),
            "rise",
        );
    }
    #[test]
    fn two_cost_lines_are_refused() {
        refused(
            row(
                Area::People,
                vec![Effect::Headroom(20)],
                vec![
                    (Hearth, 2, Perm),
                    (Share, 1, Perm),
                    (Ground, -1, Perm),
                    (Guard, -1, Perm),
                ],
            ),
            "cost",
        );
    }
    #[test]
    fn a_cost_of_minus_two_is_refused() {
        refused(
            row(
                Area::People,
                vec![Effect::Headroom(20)],
                vec![(Hearth, 2, Perm), (Share, 1, Perm), (Guard, -2, Perm)],
            ),
            "cost",
        );
    }
    #[test]
    fn an_effect_over_its_tier_limit_is_refused() {
        refused(
            row(
                Area::People,
                vec![Effect::Headroom(40)],
                vec![(Hearth, 1, Perm), (Guard, -1, Perm)],
            ),
            "Headroom",
        );
    }
    #[test]
    fn a_war_use_is_outside_the_points_band() {
        let war = row(
            Area::War,
            vec![Effect::Text],
            vec![(Guard, 2, Perm), (Hearth, -1, Perm)],
        );
        assert!(band_findings(&war, 2, &builtin_band()).is_empty());
    }
    fn wrong_shape(area: Area, change: impl FnOnce(&mut Use)) {
        let mut cards = fixture_cards();
        let card = &mut cards[if area == Area::Horizon { 3 } else { 0 }];
        let game = card.game.as_mut().unwrap();
        let u = game
            .uses
            .iter_mut()
            .chain(&mut game.common_use)
            .find(|u| u.area == area)
            .unwrap();
        change(u);
        let findings = shape_findings(card, &builtin_band());
        assert!(
            !findings.is_empty() && findings.iter().all(|f| f.contains(&format!("{area:?}"))),
            "{findings:?}"
        );
    }
    #[test]
    fn a_planet_use_without_ground_plus_two_is_refused() {
        wrong_shape(Area::Planet, |u| u.measures[0].1 = 1);
    }
    #[test]
    fn a_planet_remaining_over_fiction_7_4s_cap_is_refused() {
        wrong_shape(Area::Planet, |u| u.effects = vec![Effect::RemainingOnce(8)]);
    }
    #[test]
    fn a_people_use_with_two_optional_effects_is_refused() {
        wrong_shape(Area::People, |u| {
            u.effects = vec![Effect::Headroom(20), Effect::CityLoad(-300)]
        });
    }
    #[test]
    fn a_venture_without_hearth_minus_one_for_60_days_is_refused() {
        wrong_shape(Area::Horizon, |u| u.measures[1].2 = Days(30));
    }
    #[test]
    fn a_tier_two_venture_must_be_a_sounding() {
        wrong_shape(Area::Horizon, |u| u.sounding = false);
    }
    #[test]
    fn a_method_with_two_bench_day_discounts_is_refused() {
        wrong_shape(Area::Science, |u| u.effects.push(bench(10)));
    }
    #[test]
    fn a_method_with_glean_but_no_aether_discount_is_refused() {
        wrong_shape(Area::Science, |u| u.effects.push(glean(1)));
    }
    #[test]
    fn the_narrow_method_shape_refuses_sci_2c() {
        let mut b = builtin_band();
        b.shapes.method = MethodShape::Narrow;
        assert!(
            shape_findings(&fixture_cards()[1], &b)
                .iter()
                .any(|f| f.contains("Science"))
        );
    }
    #[test]
    fn a_tier_two_common_use_must_be_text() {
        wrong_shape(Area::Common, |u| u.effects = vec![glean(1)]);
    }
    #[test]
    fn a_use_moving_learning_is_refused() {
        wrong_shape(Area::People, |u| u.measures[2].0 = Learning);
    }
    #[test]
    fn a_forbidden_kind_is_forbidden_findings_alone() {
        let b = builtin_band();
        let mut cards = fixture_cards();
        let card = &mut cards[0];
        let u = &mut card.game.as_mut().unwrap().uses[1];
        u.effects.push(Effect::CityLift(1));
        assert!(
            forbidden_findings(u, &b)
                .iter()
                .any(|f| f.contains("CityLift"))
        );
        assert!(price_use(u, &b).is_err());
        assert!(band_findings(u, 2, &b).is_empty());
        assert!(shape_findings(card, &b).is_empty());
    }
    #[test]
    fn reordered_research_tiers_do_not_create_a_second_target() {
        wrong_shape(Area::Science, |u| {
            let mut other = research(10);
            if let Effect::AetherDiscount {
                target: DiscountTarget::Research { tiers, .. },
                ..
            } = &mut other
            {
                tiers.reverse();
            }
            u.effects = vec![research(10), other];
        });
    }

    #[test]
    fn an_extreme_custom_multiplier_returns_a_price_error() {
        let mut band = builtin_band();
        band.prices.perm_half = i32::MAX;
        let u = row(Area::People, vec![], vec![(Hearth, i32::MAX, Perm); 3]);
        assert!(price_use(&u, &band).is_err());
    }

    #[test]
    fn a_three_point_rise_must_lower_another_measure() {
        let mut u = row(
            Area::People,
            vec![Effect::Headroom(20)],
            vec![(Hearth, 3, Perm), (Hearth, -1, Perm)],
        );
        let b = builtin_band();
        assert!(
            band_findings(&u, 3, &b)
                .iter()
                .any(|f| f.contains("another measure"))
        );
        u.measures[1].0 = Guard;
        assert!(band_findings(&u, 3, &b).is_empty());

        u.measures = vec![(Hearth, 2, Perm), (Hearth, 1, Perm), (Hearth, -1, Perm)];
        assert!(
            band_findings(&u, 3, &b)
                .iter()
                .any(|f| f.contains("another measure"))
        );
        u.measures[2].0 = Guard;
        assert!(band_findings(&u, 3, &b).is_empty());
    }

    #[test]
    fn a_common_slot_cannot_use_another_area_to_bypass_its_cap() {
        let mut cards = fixture_cards();
        let game = cards[0].game.as_mut().unwrap();
        game.common_use = Some(game.uses[0].clone());
        assert!(!shape_findings(&cards[0], &builtin_band()).is_empty());
    }

    #[test]
    fn every_fixture_card_is_in_band_and_in_shape() {
        let b = builtin_band();
        for card in fixture_cards() {
            assert_eq!(
                shape_findings(&card, &b),
                Vec::<String>::new(),
                "{}",
                card.id
            );
            let game = card.game.unwrap();
            for u in game.uses {
                assert_eq!(
                    band_findings(&u, game.tier, &b),
                    Vec::<String>::new(),
                    "{}",
                    u.id
                );
            }
        }
    }
}
