//! The surveyor and resident skins need m04's animation targets and clips.
//! Bevy 0.20.1 processes textures and primitives even with empty glTF usage
//! flags. Omit those tables only from the motion source's in-memory header.
use std::collections::BTreeMap;

use bevy::prelude::*;
use serde_json::{
    Value,
    value::{RawValue, to_raw_value},
};

pub(super) const PATH: &str = "walk-motion://m04-moves.glb";

pub(super) fn strip_visuals(json: &mut [u8]) {
    let Some(header) = motion_header(json).filter(|bytes| bytes.len() <= json.len()) else {
        debug!(target: "walk_memory", "Walk motion: retaining full m04 document");
        return;
    };
    json[..header.len()].copy_from_slice(&header);
    json[header.len()..].fill(b' ');
    debug!(target: "walk_memory", "Walk motion: m04 clips and nodes only");
}

type Object<'a> = BTreeMap<&'a str, &'a RawValue>;

fn motion_header(json: &[u8]) -> Option<Vec<u8>> {
    // Preserve every node index and the exact numbers in transforms,
    // animation samplers, accessors and buffer views. No binary offsets move.
    let mut root: Object = serde_json::from_slice(json).ok()?;
    if root.contains_key("extensionsUsed") || root.contains_key("extensionsRequired") {
        return None;
    }
    let animations: Vec<Value> = serde_json::from_str(root.get("animations")?.get()).ok()?;
    for animation in &animations {
        for channel in animation.get("channels")?.as_array()? {
            // Morph weights, for example, require the original mesh.
            if !matches!(
                channel.pointer("/target/path")?.as_str()?,
                "translation" | "rotation" | "scale"
            ) {
                return None;
            }
        }
    }
    let mut nodes: Vec<Object> = serde_json::from_str(root.get("nodes")?.get()).ok()?;
    for node in &mut nodes {
        node.remove("mesh");
        node.remove("skin");
        node.remove("weights");
    }
    let nodes = to_raw_value(&nodes).ok()?;
    root.insert("nodes", &nodes);
    for key in [
        "meshes",
        "skins",
        "materials",
        "textures",
        "images",
        "samplers",
    ] {
        root.remove(key);
    }
    serde_json::to_vec(&root).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_drawing_data_is_removed_and_unknown_animation_targets_keep_the_original() {
        let model = json!({
            "nodes": [{"mesh": 0, "skin": 0, "children": [1]}, {"name": "Root"}],
            "meshes": [{}], "skins": [{}], "images": [{}], "textures": [{}],
            "materials": [{}], "samplers": [{}],
            "animations": [{"channels": [{"target": {"node": 1, "path": "rotation"}}]}]
        });
        let mut bytes = serde_json::to_vec(&model).unwrap();
        strip_visuals(&mut bytes);
        let result: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            result,
            json!({
                "nodes": [{"children": [1]}, {"name": "Root"}],
                "animations": model["animations"]
            })
        );

        let mut morph = model.clone();
        morph["animations"][0]["channels"][0]["target"]["path"] = json!("weights");
        let mut extension = model;
        extension["extensionsUsed"] = json!(["KHR_animation_pointer"]);
        for doc in [morph, extension] {
            let original = serde_json::to_vec(&doc).unwrap();
            let mut bytes = original.clone();
            strip_visuals(&mut bytes);
            assert_eq!(bytes, original);
        }
    }

    #[test]
    #[ignore = "compares the installed m04 character and its animation-only view"]
    fn installed_motion_view_keeps_every_clip_and_joint_without_render_assets() {
        use crate::home::on_foot::model_files::with_header;
        use bevy::{
            asset::io::{Reader, VecReader},
            gltf::gltf,
            tasks::block_on,
        };
        let file = crate::home::art::city::walk_folder()
            .unwrap()
            .join("figures/m04-moves.glb");
        let original = std::fs::read(file).unwrap();
        let mut reader =
            block_on(with_header(VecReader::new(original.clone()), strip_visuals)).unwrap();
        let mut bytes = Vec::new();
        block_on(Reader::read_to_end(&mut reader, &mut bytes)).unwrap();
        let full = gltf::Glb::from_slice(&original).unwrap();
        let motion = gltf::Glb::from_slice(&bytes).unwrap();
        assert!(full.bin == motion.bin);
        let before: Object = serde_json::from_slice(&full.json).unwrap();
        let after: Object = serde_json::from_slice(&motion.json).unwrap();
        for key in [
            "scenes",
            "animations",
            "accessors",
            "bufferViews",
            "buffers",
        ] {
            assert!(before[key].get() == after[key].get(), "{key}");
        }
        let mut nodes: Value = serde_json::from_str(before["nodes"].get()).unwrap();
        for node in nodes.as_array_mut().unwrap() {
            let fields = node.as_object_mut().unwrap();
            fields.remove("mesh");
            fields.remove("skin");
        }
        assert_eq!(
            nodes,
            serde_json::from_str::<Value>(after["nodes"].get()).unwrap()
        );
        let model = gltf::Gltf::from_slice(&bytes).unwrap();
        assert_eq!(model.animations().len(), 14);
        assert_eq!(model.meshes().len(), 0);
        assert_eq!(model.textures().len(), 0);
        assert_eq!(model.images().len(), 0);
    }
}
