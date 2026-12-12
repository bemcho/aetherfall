mod cards_pack {
    use af_cards::{card::*, pack::*, testkit::*};

    #[test]
    fn content_hash_is_sha256_of_the_bytes() {
        assert_eq!(
            content_hash(b""),
            "sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }
    #[test]
    fn writing_the_same_cards_twice_gives_the_same_bytes() {
        let mut cards = fixture_cards();
        let a = write_cards(&cards);
        cards.reverse();
        assert_eq!(a, write_cards(&cards));
        assert!(
            a.starts_with("#![enable(implicit_some)]") && a.ends_with('\n') && !a.contains('\r')
        );
    }
    #[test]
    fn the_fixture_slice_loads_with_six_in_the_pool_and_five_primers() {
        let s = fixture_slice();
        assert_eq!(
            (s.cards.len(), s.pool().len(), s.primers().len()),
            (11, 6, 5)
        );
        assert_eq!(s.stamp().version, (0, 1, 0));
    }
    fn load(pack: &str, cards: &str, other: &[&str]) -> Result<SlicePack, PackError> {
        let other: Vec<String> = other.iter().map(|s| s.to_string()).collect();
        load_pack(pack, cards.as_bytes(), &other, false)
    }
    #[test]
    fn a_wrong_format_is_refused() {
        let (p, c) = fixture_files();
        assert_eq!(
            load(&p.replace("format: 1", "format: 2"), &c, &[]).unwrap_err(),
            PackError::Format(2)
        );
    }
    #[test]
    fn a_wrong_card_count_is_refused() {
        let (p, c) = fixture_files();
        assert_eq!(
            load(&p.replace("card_count: 11", "card_count: 12"), &c, &[]).unwrap_err(),
            PackError::CardCount {
                said: 12,
                found: 11
            }
        );
    }
    #[test]
    fn a_wrong_content_hash_is_refused() {
        let (p, c) = fixture_files();
        assert!(matches!(
            load(&p, &format!("{c} "), &[]),
            Err(PackError::ContentHash { .. })
        ));
    }
    #[test]
    fn tags_ron_or_patterns_ron_in_a_non_core_pack_is_refused() {
        let (p, c) = fixture_files();
        assert_eq!(
            load(&p, &c, &["tags.ron"]).unwrap_err(),
            PackError::ForbiddenFile("tags.ron".into())
        );
        assert_eq!(
            load(&p, &c, &["patterns.ron"]).unwrap_err(),
            PackError::ForbiddenFile("patterns.ron".into())
        );
    }
    fn files_for(cards: &[Card]) -> (String, String) {
        let mut pack = fixture_slice().pack;
        let text = write_cards(cards);
        pack.content_hash = content_hash(text.as_bytes());
        pack.card_count = cards.len() as u32;
        (ron::to_string(&pack).unwrap(), text)
    }
    fn changed(change: impl FnOnce(&mut [Card])) -> Result<SlicePack, PackError> {
        let mut cards = fixture_cards();
        change(&mut cards);
        let (p, c) = files_for(&cards);
        load(&p, &c, &[])
    }
    #[test]
    fn a_fixed_card_in_a_non_core_pack_is_refused() {
        assert_eq!(
            changed(|c| c[0].fixed = true).unwrap_err(),
            PackError::Fixed {
                id: "arxiv:fixture.01".into()
            }
        );
    }
    #[test]
    fn a_relic_card_in_a_non_core_pack_is_refused() {
        assert_eq!(
            changed(|c| c[0].kind = CardKind::Relic).unwrap_err(),
            PackError::NotReal {
                id: "arxiv:fixture.01".into()
            }
        );
    }
    #[test]
    fn an_unknown_field_refuses_the_whole_pack() {
        let (mut p, c) = fixture_files();
        let bad = c.replacen("rev: 1,", "rev: 1, colour: 3,", 1);
        p = p.replace(&content_hash(c.as_bytes()), &content_hash(bad.as_bytes()));
        assert!(matches!(load(&p,&bad,&[]),Err(PackError::Parse{file,..}) if file=="cards.ron"));
    }
    #[test]
    fn an_unknown_field_inside_an_effect_refuses_the_whole_pack() {
        let (pack, cards) = fixture_files();
        let hash = content_hash(cards.as_bytes());
        for variant in ["BenchDayDiscount", "Research"] {
            let bad = cards.replacen(
                &format!("{variant}("),
                &format!("{variant}(typo: true, "),
                1,
            );
            assert_ne!(bad, cards, "missing {variant} in fixture");
            let pack = pack.replace(&hash, &content_hash(bad.as_bytes()));
            let error = load(&pack, &bad, &[]).unwrap_err();
            assert!(
                matches!(&error, PackError::Parse { file, message }
                    if file == "cards.ron" && message.contains("typo")),
                "{variant}: {error:?}"
            );
        }
    }
    #[test]
    fn a_non_primer_without_a_bridge_is_refused() {
        for missing in ["bridge", "common_use"] {
            let result = changed(|c| {
                let g = c[0].game.as_mut().unwrap();
                if missing == "bridge" {
                    g.bridge = None
                } else {
                    g.common_use = None
                }
            });
            assert!(
                matches!(result,Err(PackError::Invalid{id,field,..}) if id=="arxiv:fixture.01" && field==missing)
            );
        }
    }
    #[test]
    fn a_duplicate_id_is_refused() {
        assert!(
            matches!(changed(|c|c[1].id=c[0].id.clone()),Err(PackError::Invalid{field,..}) if field=="id")
        );
    }
    #[test]
    fn retired_cards_and_primers_are_not_in_the_pool() {
        let s = changed(|c| c[0].retired = true).unwrap();
        assert_eq!(s.pool().len(), 5);
        assert!(s.card("arxiv:fixture.01").is_some());
    }
    #[test]
    fn the_placeholder_cards_file_is_what_write_cards_writes_for_none() {
        assert_eq!(
            include_bytes!("../../../packs/slice/cards.ron").as_slice(),
            write_cards(&[]).as_bytes()
        );
    }
    #[test]
    fn the_builtin_slice_pack_loads() {
        let s = builtin_slice().unwrap();
        assert_eq!(s.pack.id, "slice");
        assert_eq!(
            load_pack_dir(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../packs/slice")
                    .as_path(),
                false
            )
            .unwrap(),
            s
        );
    }
}
