//! The Weigh House approach has 40 glTF textures for 18 embedded images.
//! Bevy decodes one image per texture. Share equivalent bindings before the
//! loader starts, only for this scene. The file and its binary chunk stay intact.

use std::{
    collections::BTreeMap,
    path::Path,
    pin::Pin,
    task::{Context, Poll},
};

use bevy::{
    asset::io::{
        AssetReader, AssetReaderError, PathStream, Reader, ReaderNotSeekableError, SeekableReader,
        VecReader, file::FileAssetReader,
    },
    prelude::*,
    tasks::futures_lite::io::{AsyncRead, AsyncReadExt},
};
use serde_json::{
    Value,
    value::{RawValue, to_raw_value},
};

pub(super) struct HouseFiles(pub(super) FileAssetReader);

impl AssetReader for HouseFiles {
    async fn read<'a>(&'a self, path: &'a Path) -> Result<impl Reader + 'a, AssetReaderError> {
        let file = self.0.read(path).await?;
        let reader: Box<dyn Reader + 'a> = if path == Path::new("Approach.glb") {
            Box::new(approach(file).await?)
        } else {
            Box::new(file)
        };
        Ok(reader)
    }

    async fn read_meta<'a>(&'a self, path: &'a Path) -> Result<impl Reader + 'a, AssetReaderError> {
        self.0.read_meta(path).await
    }

    async fn read_directory<'a>(
        &'a self,
        path: &'a Path,
    ) -> Result<Box<PathStream>, AssetReaderError> {
        self.0.read_directory(path).await
    }

    async fn is_directory<'a>(&'a self, path: &'a Path) -> Result<bool, AssetReaderError> {
        self.0.is_directory(path).await
    }
}

/// Keep only the header and JSON in scratch memory. The loader reads the
/// 125 MiB binary payload straight from the original reader.
async fn approach(mut file: impl Reader) -> std::io::Result<impl Reader> {
    let mut prefix = Vec::new();
    (&mut file).take(20).read_to_end(&mut prefix).await?;
    if prefix.len() == 20 && &prefix[..8] == b"glTF\x02\0\0\0" && &prefix[16..] == b"JSON" {
        let len = u32::from_le_bytes(prefix[12..16].try_into().unwrap()) as usize;
        if len <= 1024 * 1024 {
            (&mut file)
                .take(len as u64)
                .read_to_end(&mut prefix)
                .await?;
            if let Some(json) = prefix.get_mut(20..20 + len) {
                compact_header(json);
            }
        }
    }
    Ok(Approach(VecReader::new(prefix).chain(file)))
}

fn compact_header(json: &mut [u8]) {
    let Some((packed, before, after)) =
        share_textures(json).filter(|(bytes, _, _)| bytes.len() <= json.len())
    else {
        debug!(target: "walk_memory", "Weigh House approach: retaining original texture table");
        return;
    };
    // Whitespace padding keeps all GLB lengths and binary offsets unchanged.
    json[..packed.len()].copy_from_slice(&packed);
    json[packed.len()..].fill(b' ');
    debug!(target: "walk_memory", "Weigh House approach: {before} texture entries share {after} images");
}

struct Approach<R>(R);

impl<R: AsyncRead + Unpin> AsyncRead for Approach<R> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut [u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.0).poll_read(cx, buf)
    }
}

impl<R: AsyncRead + Unpin + Send + Sync> Reader for Approach<R> {
    fn seekable(&mut self) -> Result<&mut dyn SeekableReader, ReaderNotSeekableError> {
        Err(ReaderNotSeekableError)
    }
}

// Bevy treats normals, occlusion and metallic/roughness as linear data.
// The other two slots are sRGB. Leave unknown extensions to the loader.
const SLOTS: [(&str, bool); 5] = [
    ("/normalTexture", true),
    ("/occlusionTexture", true),
    ("/pbrMetallicRoughness/metallicRoughnessTexture", true),
    ("/pbrMetallicRoughness/baseColorTexture", false),
    ("/emissiveTexture", false),
];

fn share_textures(json: &[u8]) -> Option<(Vec<u8>, usize, usize)> {
    // Keep all non-material data as raw JSON, including transforms and accessors.
    let mut root: BTreeMap<&str, &RawValue> = serde_json::from_slice(json).ok()?;
    if let Some(used) = root.get("extensionsUsed") {
        let names: Vec<&str> = serde_json::from_str(used.get()).ok()?;
        if names
            .iter()
            .any(|name| *name != "KHR_materials_emissive_strength")
        {
            return None;
        }
    }
    let textures: Vec<Value> = serde_json::from_str(root.get("textures")?.get()).ok()?;
    let mut materials: Vec<Value> = serde_json::from_str(root.get("materials")?.get()).ok()?;
    let linear = linear_slots(&materials, textures.len())?;
    let (shared, remap) = shared_table(&textures, linear)?;
    if shared.len() == textures.len() {
        return None;
    }
    for material in &mut materials {
        for (slot, _) in SLOTS {
            if let Some(binding) = material.pointer_mut(slot) {
                let index = binding.get_mut("index")?;
                *index = Value::from(*remap.get(usize::try_from(index.as_u64()?).ok()?)?);
            }
        }
    }
    let new_materials = to_raw_value(&materials).ok()?;
    let new_textures = to_raw_value(&shared).ok()?;
    root.insert("materials", &new_materials);
    root.insert("textures", &new_textures);
    Some((
        serde_json::to_vec(&root).ok()?,
        textures.len(),
        shared.len(),
    ))
}

fn linear_slots(materials: &[Value], count: usize) -> Option<Vec<bool>> {
    let mut linear = vec![false; count];
    for material in materials {
        if let Some(extensions) = material.get("extensions")
            && extensions
                .as_object()?
                .keys()
                .any(|key| key != "KHR_materials_emissive_strength")
        {
            return None;
        }
        for (slot, is_linear) in SLOTS {
            if let Some(binding) = material.pointer(slot) {
                let index = usize::try_from(binding.get("index")?.as_u64()?).ok()?;
                *linear.get_mut(index)? |= is_linear;
            }
        }
    }
    Some(linear)
}

fn shared_table(textures: &[Value], linear: Vec<bool>) -> Option<(Vec<&Value>, Vec<usize>)> {
    let mut shared = Vec::new();
    let mut indices = BTreeMap::new();
    let mut remap = Vec::new();
    for (texture, linear) in textures.iter().zip(linear) {
        if texture
            .as_object()?
            .keys()
            .any(|k| k != "source" && k != "sampler")
        {
            return None;
        }
        let source = texture.get("source")?.as_u64()?;
        let sampler = match texture.get("sampler") {
            Some(sampler) => Some(sampler.as_u64()?),
            None => None,
        };
        let index = indices.entry((source, sampler, linear)).or_insert_with(|| {
            shared.push(texture);
            shared.len() - 1
        });
        remap.push(*index);
    }
    Some((shared, remap))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::tasks::block_on;
    use serde_json::json;

    fn processed(bytes: Vec<u8>) -> Vec<u8> {
        block_on(async {
            let mut reader = approach(VecReader::new(bytes)).await.unwrap();
            let mut out = Vec::new();
            Reader::read_to_end(&mut reader, &mut out).await.unwrap();
            out
        })
    }

    fn fixture() -> Value {
        json!({
            "textures": [
                {"source":0,"sampler":0},
                {"source":0,"sampler":0},
                {"source":0,"sampler":0},
                {"source":0,"sampler":1},
                {"source":1,"sampler":0}
            ],
            "materials":[
                {"emissiveTexture":{"index":0},"normalTexture":{"index":2,"scale":0.5},
                 "pbrMetallicRoughness":{"baseColorTexture":{"index":1,"texCoord":1}}},
                {"emissiveTexture":{"index":3},"occlusionTexture":{"index":4}}
            ]
        })
    }

    #[test]
    fn only_equivalent_colour_bindings_share_a_texture() {
        let bytes = serde_json::to_vec(&fixture()).unwrap();
        let (output, old, new) = share_textures(&bytes).unwrap();
        assert_eq!((old, new), (5, 4));
        let result: Value = serde_json::from_slice(&output).unwrap();
        let mut expected = fixture();
        expected["textures"].as_array_mut().unwrap().remove(1);
        expected["materials"][0]["pbrMetallicRoughness"]["baseColorTexture"]["index"] = json!(0);
        expected["materials"][0]["normalTexture"]["index"] = json!(1);
        expected["materials"][1]["emissiveTexture"]["index"] = json!(2);
        expected["materials"][1]["occlusionTexture"]["index"] = json!(3);
        assert_eq!(result, expected);
        assert!(share_textures(&output).is_none());
    }

    #[test]
    fn unfamiliar_or_invalid_references_leave_the_model_alone() {
        let mut extra = fixture();
        extra["extensionsUsed"] = json!(["KHR_materials_transmission"]);
        let mut invalid = fixture();
        invalid["materials"][0]["normalTexture"]["index"] = json!(99);
        let mut named = fixture();
        named["textures"][0]["name"] = json!("independent");
        for doc in [extra, invalid, named] {
            assert!(share_textures(&serde_json::to_vec(&doc).unwrap()).is_none());
        }
        for bytes in [
            vec![],
            b"not a GLB".to_vec(),
            b"glTF\x02\0\0\0\0\0\0\0\x80\0\0\0JSON{}".to_vec(),
        ] {
            assert_eq!(processed(bytes.clone()), bytes);
        }
    }

    #[test]
    fn stream_returns_the_same_header_and_binary_after_rebinding() {
        let mut json = serde_json::to_vec(&fixture()).unwrap();
        json.resize(json.len().next_multiple_of(4), b' ');
        let mut file = b"glTF\x02\0\0\0".to_vec();
        file.extend(((32 + json.len()) as u32).to_le_bytes());
        file.extend((json.len() as u32).to_le_bytes());
        file.extend(b"JSON");
        file.extend(&json);
        file.extend(b"\x04\0\0\0BIN\0test");
        let result = processed(file.clone());
        assert_eq!(&result[..20], &file[..20]);
        assert_eq!(&result[20 + json.len()..], &file[20 + json.len()..]);
        let compact: Value = serde_json::from_slice(&result[20..20 + json.len()]).unwrap();
        assert_eq!(compact["textures"].as_array().unwrap().len(), 4);
    }

    #[test]
    #[ignore = "reads the installed Weigh House"]
    fn installed_approach_keeps_all_material_bindings_and_binary_data() {
        let path = crate::home::art::city::walk_folder()
            .unwrap()
            .join("house/Approach.glb");
        let input = std::fs::read(path).unwrap();
        let original = bevy::gltf::gltf::Glb::from_slice(&input).unwrap();
        let output = processed(input.clone());
        let compact = bevy::gltf::gltf::Glb::from_slice(&output).unwrap();
        assert_eq!(original.bin.as_deref(), compact.bin.as_deref());
        let normalized = |json: &[u8], expected| {
            let mut root: Value = serde_json::from_slice(json).unwrap();
            let textures = root.as_object_mut().unwrap().remove("textures").unwrap();
            assert_eq!(textures.as_array().unwrap().len(), expected);
            for mat in root["materials"].as_array_mut().unwrap() {
                for (slot, _) in SLOTS {
                    if let Some(binding) = mat.pointer_mut(slot) {
                        let index = binding["index"].as_u64().unwrap() as usize;
                        binding["index"] = textures[index].clone();
                    }
                }
            }
            root
        };
        assert_eq!(
            normalized(&original.json, 40),
            normalized(&compact.json, 18)
        );
    }
}
