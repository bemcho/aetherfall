use bevy::{
    ecs::system::SystemParam,
    image::TextureAtlasLayout,
    prelude::*,
    text::{FontSource, TextElement},
    ui::ComputedStackIndex,
};

use super::observed::{self, Observed};

#[derive(Resource)]
pub(super) struct MockReadiness {
    pub(super) board: u8,
    previous: Option<Vec<NodeGeometry>>,
    ready: bool,
    pub(super) stable: bool,
}

#[derive(PartialEq)]
struct NodeGeometry {
    entity: Entity,
    bounds: ComputedNode,
    transform: UiGlobalTransform,
    clip: Option<CalculatedClip>,
    stack: u32,
}

type BoardNodes<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Node,
        &'static ComputedNode,
        &'static UiGlobalTransform,
        &'static ComputedUiRenderTargetInfo,
        &'static InheritedVisibility,
        &'static ComputedStackIndex,
        Option<&'static CalculatedClip>,
        Option<&'static ImageNode>,
        Has<Text>,
    ),
>;

#[derive(SystemParam)]
struct BoardAssets<'w> {
    fonts: Res<'w, Assets<Font>>,
    images: Res<'w, Assets<Image>>,
    atlases: Res<'w, Assets<TextureAtlasLayout>>,
}

pub(super) fn add(app: &mut App, board: u8) {
    observed::configure(app, board);
    app.insert_resource(MockReadiness {
        board,
        previous: None,
        ready: false,
        stable: false,
    });
    if app.world().contains_resource::<Observed>() {
        app.add_systems(Last, (check_readiness, observed::export).chain());
    } else {
        app.add_systems(Last, check_readiness);
    }
}

impl MockReadiness {
    #[cfg(test)]
    pub(super) fn is_ready(&self) -> bool {
        self.ready
    }
}

fn check_readiness(
    mut readiness: ResMut<MockReadiness>,
    observer: Option<Res<Observed>>,
    nodes: BoardNodes,
    mut text: TextUiReader,
    inline_images: Query<&InlineImage>,
    BoardAssets {
        fonts,
        images,
        atlases,
    }: BoardAssets,
) {
    if readiness.ready && !observer.as_ref().is_some_and(|observer| observer.active()) {
        return;
    }
    readiness.stable = false;

    // Last samples layout, clipping and stack order after PostUpdate has finished.
    let mut geometry = Vec::new();
    for (entity, node, bounds, transform, target, visible, stack, clip, image, has_text) in &nodes {
        if !visible.get()
            || node.display == Display::None
            || target.physical_size().min_element() == 0
            || clip.is_some_and(CalculatedClip::is_fully_clipped)
        {
            continue;
        }

        // A missing font or texture can give its node a zero intrinsic size.
        let art_loaded = image.is_none_or(|image| {
            images.contains(image.image.id())
                && image
                    .texture_atlas
                    .as_ref()
                    .is_none_or(|atlas| atlases.contains(atlas.layout.id()))
        });
        let text_loaded = !has_text
            || text.iter(entity).all(|(span, _, element)| match element {
                TextElement::Text { text, font, .. } if !text.is_empty() => {
                    let faces = font.font.flatten();
                    !faces.is_empty()
                        && faces.iter().all(|face| {
                            matches!(face, FontSource::Handle(handle) if fonts.contains(handle.id()))
                        })
                }
                TextElement::Text { .. } => true,
                TextElement::Box(_) => inline_images
                    .get(span)
                    .ok()
                    .is_none_or(|image| images.contains(image.image.id())),
            });
        if !art_loaded || !text_loaded {
            readiness.previous = None;
            return;
        }

        if !bounds.is_empty() {
            geometry.push(NodeGeometry {
                entity,
                bounds: *bounds,
                transform: *transform,
                clip: clip.cloned(),
                stack: stack.0,
            });
        }
    }

    geometry.sort_unstable_by_key(|node| node.entity);
    let current = (!geometry.is_empty()).then_some(geometry);
    readiness.stable = current.is_some() && current == readiness.previous;
    readiness.previous = current;
    if readiness.stable && !readiness.ready {
        readiness.ready = true;
        info!("Mock ready board={}", readiness.board);
        if observer.is_none() {
            readiness.previous = None;
        }
    }
}
