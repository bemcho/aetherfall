//! Stroke icons and research labels for the Brass and Slate theme.

use bevy::prelude::*;

use super::{BADGE_ICON_PX, UiTheme};
use crate::widgets::{BadgeForm, research_badge};

/// A decorative stroke image that inherits the caller's ink color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StrokeIcon {
    Book,
    Spark,
    /// Two bars.
    Pause,
    /// One arrow.
    Play,
    /// Two arrows.
    Fast,
    /// Three arrows.
    Fastest,
    Lock,
}

impl StrokeIcon {
    /// Bevy loads the PNG masks rasterized from the matching SVG sources.
    pub(crate) fn path(self) -> &'static str {
        match self {
            Self::Book => "ui/icons/book.png",
            Self::Spark => "ui/icons/spark.png",
            Self::Pause => "ui/icons/pause.png",
            Self::Play => "ui/icons/play.png",
            Self::Fast => "ui/icons/fast.png",
            Self::Fastest => "ui/icons/fastest.png",
            Self::Lock => "ui/icons/lock.png",
        }
    }

    pub fn bundle(self, assets: &AssetServer, ink: Color, size_px: f32) -> impl Bundle {
        (
            Node {
                width: px(size_px),
                height: px(size_px),
                flex_shrink: 0.0,
                ..default()
            },
            ImageNode::new(assets.load(self.path())).with_color(ink),
            Pickable::IGNORE,
        )
    }
}

/// The research brief's labels for real and invented science.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResearchPill {
    RealScience,
    AetherfallFiction,
    InAetherfallInvented,
}

impl ResearchPill {
    pub fn bundle(self, theme: &UiTheme, assets: &AssetServer) -> impl Bundle {
        let text = match self {
            Self::RealScience => "Real science",
            Self::AetherfallFiction => "Aetherfall fiction",
            Self::InAetherfallInvented => "In Aetherfall (invented)",
        };
        let (icon, background, ink) = match self {
            Self::RealScience => (
                StrokeIcon::Book,
                UiTheme::REAL_PILL_BG,
                UiTheme::REAL_PILL_TEXT,
            ),
            Self::AetherfallFiction | Self::InAetherfallInvented => (
                StrokeIcon::Spark,
                UiTheme::FICTION_PILL_BG,
                UiTheme::FICTION_PILL_TEXT,
            ),
        };

        let (face, words) = research_badge(theme, text, background, ink, BadgeForm::OneLine);
        (
            face,
            children![icon.bundle(assets, ink, BADGE_ICON_PX), words],
        )
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, path::Path};

    use bevy::{
        asset::RenderAssetUsages,
        image::{CompressedImageFormats, ImageFormat, ImageLoader, ImageSampler, ImageType},
        text::LineBreak,
    };

    use super::*;
    use crate::{
        tests::{Scratch, base_app},
        ui_theme::{UiFont, add_ui_theme},
    };

    #[test]
    fn research_badges_are_raised_rounded_rectangles() {
        let scratch = Scratch::new("research-pills");
        let mut app = base_app(&scratch, &[]);
        app.init_asset::<Image>()
            .register_asset_loader(ImageLoader::new(CompressedImageFormats::empty()));
        add_ui_theme(&mut app);
        app.update();
        let mut world = World::new();
        let theme = app.world().resource::<UiTheme>();
        let assets = app.world().resource::<AssetServer>();

        for (pill, words, path, background, ink) in [
            (
                ResearchPill::RealScience,
                "Real science",
                "ui/icons/book.png",
                UiTheme::REAL_PILL_BG,
                UiTheme::REAL_PILL_TEXT,
            ),
            (
                ResearchPill::AetherfallFiction,
                "Aetherfall fiction",
                "ui/icons/spark.png",
                UiTheme::FICTION_PILL_BG,
                UiTheme::FICTION_PILL_TEXT,
            ),
            (
                ResearchPill::InAetherfallInvented,
                "In Aetherfall (invented)",
                "ui/icons/spark.png",
                UiTheme::FICTION_PILL_BG,
                UiTheme::FICTION_PILL_TEXT,
            ),
        ] {
            let root = world.spawn(pill.bundle(theme, assets)).id();
            crate::widgets::assert_research_badge(&world, root, background);
            assert_eq!(
                world.get::<Node>(root).unwrap().padding,
                crate::widgets::CHIP_PADDING
            );
            assert_eq!(world.get::<BackgroundColor>(root).unwrap().0, background);
            let &[icon, text] = &**world.get::<Children>(root).unwrap() else {
                panic!("expected an icon and label for {words}");
            };
            let image = world.get::<ImageNode>(icon).unwrap();
            assert_eq!(image.image.path().unwrap().path(), Path::new(path));
            assert_eq!(image.color, ink);
            assert_eq!(world.get::<Text>(text).unwrap().0, words);
            assert_eq!(world.get::<TextColor>(text).unwrap().0, ink);
            assert_eq!(
                world.get::<TextFont>(text).unwrap().font,
                theme.font(UiFont::BodyMedium, 12.0).font
            );
            assert_eq!(
                world.get::<TextLayout>(text).unwrap().linebreak,
                LineBreak::NoWrap
            );
            assert_eq!(world.get::<Visibility>(text), Some(&Visibility::Inherited));
            for entity in [root, icon, text] {
                assert_eq!(world.get::<Pickable>(entity), Some(&Pickable::IGNORE));
            }
        }
    }

    #[test]
    fn stroke_icon_pngs_decode_as_distinct_white_alpha_masks() {
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/ui/icons");
        let masks = [
            "book.png",
            "spark.png",
            "pause.png",
            "play.png",
            "fast.png",
            "fastest.png",
        ]
        .map(|file| {
            let bytes = fs::read(assets.join(file)).unwrap();
            let image = Image::from_buffer(
                &bytes,
                ImageType::Format(ImageFormat::Png),
                CompressedImageFormats::empty(),
                true,
                ImageSampler::Default,
                RenderAssetUsages::default(),
            )
            .unwrap();
            assert_eq!(image.size(), UVec2::splat(48));
            let data = image.data.unwrap();
            let (pixels, remainder) = data.as_chunks::<4>();
            assert!(remainder.is_empty());
            assert!(pixels.iter().all(|pixel| pixel[..3] == [255; 3]));
            assert!(pixels.iter().any(|pixel| pixel[3] == 0));
            assert!(pixels.iter().any(|pixel| pixel[3] == 255));
            data
        });
        for (index, mask) in masks.iter().enumerate() {
            assert!(
                !masks[index + 1..].contains(mask),
                "two signs look the same"
            );
        }
    }
}
