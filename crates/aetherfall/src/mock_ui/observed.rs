//! Post-layout evidence for the mock walker.

use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    fmt::Write as _,
    fs::{self, OpenOptions},
    io::{self, Write as _},
    path::{Path, PathBuf},
};

use bevy::{
    color::{Alpha, ColorToPacked},
    ecs::system::SystemParam,
    input_focus::InputFocus,
    math::Affine2,
    picking::hover::Hovered,
    prelude::*,
    text::{ComputedTextBlock, FontCx, TextElement},
    ui::{
        Checked, ComputedUiTargetCamera, InteractionDisabled, IsDefaultUiCamera, Pressed, Selected,
    },
    window::PrimaryWindow,
};

use super::{MockBoardVariant, MockControl, MockRegion, MockStyleRole, readiness::MockReadiness};

const DEFAULT_VARIANT: &str = "default";

#[derive(Resource)]
pub(super) struct Observed {
    path: PathBuf,
    requested: OsString,
    status: Status,
}

enum Status {
    Waiting(Option<String>),
    Published(String),
    Failed,
}

impl Observed {
    pub(super) fn new(path: PathBuf, requested: OsString) -> Self {
        Self {
            path,
            requested,
            status: Status::Waiting(None),
        }
    }

    pub(super) fn active(&self) -> bool {
        !matches!(self.status, Status::Failed)
    }

    fn fail(&mut self, board: u8, reason: impl std::fmt::Display) {
        if matches!(self.status, Status::Published(_))
            && let Err(error) = fs::remove_file(&self.path)
        {
            error!("Could not invalidate {}: {error}", self.path.display());
        }
        self.status = Status::Failed;
        error!("Mock observation failed board={board}: {reason}");
    }
}

pub(super) fn configure(app: &mut App, board: u8) {
    if !app.world().contains_resource::<Observed>()
        && let Some(path) = std::env::var_os("AETHERFALL_MOCK_OBSERVED")
    {
        let requested = std::env::var_os("AETHERFALL_MOCK_REQUESTED_STATE")
            .unwrap_or_else(|| DEFAULT_VARIANT.into());
        app.insert_resource(Observed::new(path.into(), requested));
    }
    if let Some(mut observed) = app.world_mut().get_resource_mut::<Observed>()
        && let Err(error) = fs::remove_file(&observed.path)
        && error.kind() != io::ErrorKind::NotFound
    {
        let reason = format!("could not clear {}: {error}", observed.path.display());
        observed.fail(board, reason);
    }
}

type Regions<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static ComputedNode,
        &'static UiGlobalTransform,
        &'static ComputedUiTargetCamera,
        &'static ComputedUiRenderTargetInfo,
        &'static InheritedVisibility,
        Option<&'static CalculatedClip>,
        Option<&'static MockRegion>,
        Option<&'static MockControl>,
        Option<&'static MockStyleRole>,
        Option<&'static BackgroundColor>,
        Option<&'static ImageNode>,
        Option<&'static ComputedTextBlock>,
    ),
    Or<(With<MockRegion>, With<MockControl>)>,
>;

type Controls<'w, 's> = Query<
    'w,
    's,
    (
        Has<InteractionDisabled>,
        Has<Pressed>,
        Has<Selected>,
        Has<Checked>,
        Option<&'static Hovered>,
    ),
    With<MockControl>,
>;

type Semantics = Vec<(&'static str, String)>;

#[derive(SystemParam)]
pub(super) struct Scene<'w, 's> {
    windows: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    cameras: Query<'w, 's, (Entity, &'static Camera), With<IsDefaultUiCamera>>,
    regions: Regions<'w, 's>,
    controls: Controls<'w, 's>,
    focus: Option<Res<'w, InputFocus>>,
    rem_size: Res<'w, RemSize>,
    text: TextUiReader<'w, 's>,
    colors: Query<'w, 's, &'static TextColor>,
    faces: Local<'s, FaceNames>,
}

impl Scene<'_, '_> {
    fn sample(&mut self, board: u8, variant: &str) -> Result<Option<String>, String> {
        let (Ok(window), Ok((camera_entity, camera))) =
            (self.windows.single(), self.cameras.single())
        else {
            return Ok(None);
        };
        let Some(viewport) = camera.physical_viewport_size() else {
            return Ok(None);
        };
        let pointer = window.physical_cursor_position();
        let is_default = variant == DEFAULT_VARIANT;
        // Default shots require a parked pointer. Variant inputs may move it onto a control.
        if viewport.min_element() == 0
            || viewport != window.resolution.physical_size()
            || (is_default
                && pointer.is_none_or(|pointer| pointer.floor() != viewport.as_vec2() - Vec2::ONE))
        {
            return Ok(None);
        }

        let frame = Rect::from_corners(Vec2::ZERO, viewport.as_vec2());
        let mut measured = BTreeMap::from([("frame", region(frame, frame, "{}"))]);
        for (
            entity,
            node,
            transform,
            target,
            target_info,
            visible,
            clip,
            marker,
            control,
            role,
            background,
            image,
            block,
        ) in &self.regions
        {
            if target.get() != Some(camera_entity) || !visible.get() || node.is_empty() {
                continue;
            }
            let local_box = Rect::from_center_size(Vec2::ZERO, node.size());
            let Some((bounds, clipped)) = measure(local_box, Affine2::from(transform), frame, clip)
            else {
                continue;
            };
            let id = match (marker, control) {
                (Some(marker), Some(control)) if marker.0 != control.0 => {
                    return Err(format!(
                        "conflicting region IDs {:?} and {:?}",
                        marker.0, control.0
                    ));
                }
                (Some(marker), _) => marker.0,
                (_, Some(control)) => control.0,
                (None, None) => unreachable!("query requires a region or control marker"),
            };
            if id.is_empty() || measured.contains_key(id) {
                return Err(format!("empty or duplicate region ID {id:?}"));
            }

            let mut semantics = Vec::new();
            if let Some(role) = role {
                semantics.push(("style_role", quote(role.0)));
            }
            if let Ok((disabled, pressed, selected, checked, hovered)) = self.controls.get(entity) {
                let hovered = hovered.is_some_and(Hovered::get);
                if is_default
                    && (pressed
                        || hovered
                        || pointer.is_some_and(|pointer| {
                            node.contains_point(*transform, pointer)
                                && clip.is_none_or(|clip| clip.contains_point(pointer))
                        }))
                {
                    return Ok(None);
                }
                let state = if disabled {
                    "disabled"
                } else if pressed {
                    "pressed"
                } else if hovered {
                    "hovered"
                } else if selected {
                    "selected"
                } else if checked {
                    "checked"
                } else if self
                    .focus
                    .as_ref()
                    .is_some_and(|focus| focus.get() == Some(entity))
                {
                    "focused"
                } else {
                    "default"
                };
                semantics.push(("state", quote(state)));
            }
            if let Some(background) = background.filter(|color| color.0.alpha() > 0.0) {
                semantics.push(("background_rgba", rgba(background.0)));
            }
            if let Some(image) = image {
                semantics.push(("image_tint_rgba", rgba(image.color)));
            }
            if let Some(block) = block {
                let mut content = String::new();
                let viewport = target_info.logical_size();
                for (_, _, element) in self.text.iter(entity) {
                    // The text pipeline skips spans whose resolved size is nonpositive.
                    if let TextElement::Text { text, font, .. } = element
                        && font.font_size.eval(viewport, *self.rem_size) > 0.0
                    {
                        content.push_str(text);
                    }
                }
                if !content.is_empty() {
                    let Some(fields) = text_fields(
                        block,
                        &content,
                        node,
                        transform,
                        &self.colors,
                        &mut self.faces,
                    )?
                    else {
                        return Ok(None);
                    };
                    semantics.extend(fields);
                }
            }
            measured.insert(id, region(bounds, clipped, &object(semantics)));
        }
        if measured.len() == 1 {
            return Ok(None);
        }

        let regions = object(measured);
        Ok(Some(format!(
            "{{\"board\":{board},\"state\":{},\"viewport\":[{},{}],\"regions\":{regions}}}\n",
            quote(variant),
            viewport.x,
            viewport.y
        )))
    }
}

pub(super) fn export(
    mut observed: ResMut<Observed>,
    readiness: Res<MockReadiness>,
    variant: Option<Res<MockBoardVariant>>,
    mut scene: Scene,
) {
    if !observed.active() {
        return;
    }

    let board = readiness.board;
    let variant = variant.map_or(DEFAULT_VARIANT, |actual| actual.0);
    let sample = if readiness.stable && observed.requested.as_os_str() == OsStr::new(variant) {
        scene.sample(board, variant)
    } else {
        Ok(None)
    };
    let sample = match sample {
        Ok(sample) => sample,
        Err(reason) => {
            observed.fail(board, reason);
            return;
        }
    };
    match (&observed.status, sample) {
        (Status::Published(published), sample) if sample.as_ref() != Some(published) => {
            // The walker reads the sidecar after the shot. Withdraw it if the
            // board stops matching the sample during that capture window.
            observed.fail(board, "capture state changed after publication");
        }
        (Status::Waiting(Some(previous)), Some(metadata)) if previous == &metadata => {
            match publish(&observed.path, &metadata) {
                Ok(()) => {
                    observed.status = Status::Published(metadata);
                    info!("Mock observed board={board} state={variant}");
                }
                Err(error) => {
                    let reason = format!("{}: {error}", observed.path.display());
                    observed.fail(board, reason);
                }
            }
        }
        (Status::Waiting(_), sample) => observed.status = Status::Waiting(sample),
        _ => {}
    }
}

#[derive(Default)]
struct FaceNames {
    fonts: FontCx,
    names: BTreeMap<(u64, u32), String>,
}

fn text_fields(
    block: &ComputedTextBlock,
    content: &str,
    node: &ComputedNode,
    transform: &UiGlobalTransform,
    colors: &Query<&TextColor>,
    faces: &mut FaceNames,
) -> Result<Option<Semantics>, String> {
    let layout = block.buffer();
    if layout.lines().len() == 0 || block.needs_rerender(false, false) {
        return Ok(None);
    }
    let mut font_styles = Vec::new();
    let mut line_boxes = Vec::new();
    let text_transform =
        Affine2::from(transform) * Affine2::from_translation(node.content_box().min);
    for line in layout.lines() {
        let metrics = line.metrics();
        let local = Rect {
            min: Vec2::new(
                metrics.offset + metrics.inline_min_coord,
                metrics.block_min_coord,
            ),
            max: Vec2::new(
                metrics.offset + metrics.inline_max_coord,
                metrics.block_max_coord,
            ),
        };
        let bounds = enclose(&corners(local, text_transform))
            .ok_or_else(|| "invalid text line box".to_owned())?;
        line_boxes.push(rectangle(bounds));

        for run in line.runs() {
            let face = run.font();
            let key = (face.data.id(), face.index);
            if let std::collections::btree_map::Entry::Vacant(entry) = faces.names.entry(key) {
                // Read the family from the actual shaped face. Bevy registers
                // asset aliases in the live collection, so use a private one.
                let families = faces
                    .fonts
                    .collection
                    .register_fonts(face.data.clone(), None);
                let family_id = families
                    .into_iter()
                    .find(|(_, fonts)| fonts.iter().any(|font| font.index() == face.index))
                    .map(|(id, _)| id)
                    .ok_or_else(|| "shaped font has no readable face".to_owned())?;
                let family = faces
                    .fonts
                    .collection
                    .family_name(family_id)
                    .ok_or_else(|| "shaped font has no readable family".to_owned())?;
                entry.insert(family.to_owned());
            }
            let weight = run.font_attrs().weight.value();
            if !weight.is_finite() {
                return Err("invalid shaped font weight".to_owned());
            }
            let font = object([
                ("family", quote(&faces.names[&key])),
                ("weight", weight.to_string()),
            ]);
            let mut last_section = None;
            for glyph in run.visual_clusters().flat_map(|cluster| cluster.glyphs()) {
                let section = layout.styles()[glyph.style_index()].brush.section_index as usize;
                if last_section == Some(section) {
                    continue;
                }
                last_section = Some(section);
                let color = block
                    .entities()
                    .get(section)
                    .and_then(|span| colors.get(span.entity).ok())
                    .ok_or_else(|| "shaped span has no text color".to_owned())?;
                font_styles.push((font.clone(), rgba(color.0)));
            }
        }
    }

    let mut fields = vec![
        ("text", quote(content)),
        ("line_boxes", format!("[{}]", line_boxes.join(","))),
    ];
    if let Some(first) = font_styles.first() {
        if font_styles.iter().all(|style| style == first) {
            let (font, rgba) = first;
            fields.extend([("font", font.clone()), ("rgba", rgba.clone())]);
        } else {
            let runs: Vec<_> = font_styles
                .into_iter()
                .map(|(font, rgba)| object([("font", font), ("rgba", rgba)]))
                .collect();
            fields.push(("run_styles", format!("[{}]", runs.join(","))));
        }
    }
    Ok(Some(fields))
}

fn corners(rect: Rect, transform: Affine2) -> [Vec2; 4] {
    [
        rect.min,
        Vec2::new(rect.max.x, rect.min.y),
        rect.max,
        Vec2::new(rect.min.x, rect.max.y),
    ]
    .map(|point| transform.transform_point2(point))
}

fn enclose(points: &[Vec2]) -> Option<Rect> {
    let &first = points.first()?;
    let mut bounds = Rect {
        min: first,
        max: first,
    };
    for &point in points {
        if !point.is_finite() {
            return None;
        }
        bounds.min = bounds.min.min(point);
        bounds.max = bounds.max.max(point);
    }
    Some(bounds)
}

fn measure(
    local: Rect,
    transform: Affine2,
    frame: Rect,
    clip: Option<&CalculatedClip>,
) -> Option<(Rect, Rect)> {
    let points = corners(local, transform);
    let bounds = enclose(&points)?;
    let mut polygon = points.to_vec();
    clip_to_rect(&mut polygon, frame, Affine2::IDENTITY);
    if let Some(clip) = clip {
        for ancestor in clip.rects()? {
            clip_to_rect(&mut polygon, ancestor.rect, ancestor.world_to_clip_local);
        }
    }
    let clipped = enclose(&polygon)?;
    (clipped.size().min_element() > 0.0).then_some((bounds, clipped))
}

fn clip_to_rect(polygon: &mut Vec<Vec2>, rect: Rect, world_to_local: Affine2) {
    for (axis, limit, sign) in [
        (0, rect.min.x, 1.0),
        (0, rect.max.x, -1.0),
        (1, rect.min.y, 1.0),
        (1, rect.max.y, -1.0),
    ] {
        if !limit.is_finite() || polygon.is_empty() {
            continue;
        }
        // Clip the transformed quad before taking its bounding rectangle.
        let distance = |point| (world_to_local.transform_point2(point)[axis] - limit) * sign;
        let input = std::mem::take(polygon);
        let mut previous = input[input.len() - 1];
        let mut from = distance(previous);
        for current in input {
            let to = distance(current);
            if (from >= 0.0) != (to >= 0.0) {
                polygon.push(previous.lerp(current, from / (from - to)));
            }
            if to >= 0.0 {
                polygon.push(current);
            }
            previous = current;
            from = to;
        }
    }
}

fn rectangle(rect: Rect) -> String {
    format!(
        "[{},{},{},{}]",
        rect.min.x,
        rect.min.y,
        rect.width(),
        rect.height()
    )
}

fn region(bounds: Rect, clipped: Rect, semantics: &str) -> String {
    format!(
        "{{\"bounds\":{},\"clipped\":{},\"semantics\":{semantics}}}",
        rectangle(bounds),
        rectangle(clipped)
    )
}

fn rgba(color: Color) -> String {
    format!("{:?}", color.to_srgba().to_u8_array())
}

fn object<'a>(fields: impl IntoIterator<Item = (&'a str, String)>) -> String {
    let mut json = String::from("{");
    for (name, value) in fields {
        if json.len() > 1 {
            json.push(',');
        }
        write!(json, "{}:{value}", quote(name)).unwrap();
    }
    json.push('}');
    json
}

fn quote(value: &str) -> String {
    let mut json = String::from("\"");
    for ch in value.chars() {
        match ch {
            '"' | '\\' => {
                json.push('\\');
                json.push(ch);
            }
            '\0'..='\u{001f}' => write!(json, "\\u{:04x}", u32::from(ch)).unwrap(),
            _ => json.push(ch),
        }
    }
    json.push('"');
    json
}

fn publish(path: &Path, metadata: &str) -> io::Result<()> {
    let mut name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "missing sidecar file name"))?
        .to_os_string();
    name.push(format!(".{}.tmp", std::process::id()));
    let temporary = path.with_file_name(name);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    let written = file.write_all(metadata.as_bytes());
    drop(file);
    let result = written.and_then(|()| fs::rename(&temporary, path));
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}
