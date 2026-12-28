//! Model files with a Forge `loader`: Wavefront meshes, and models assembled
//! from other models. Loaders whose result depends on the block entity show
//! the parts that are always there.

use std::collections::{BTreeMap, HashMap};

use glam::Mat3;
use serde::Deserialize;
use serde_json::Value;

use super::{
    BakedQuad, DisplayTransform, LightLevels, MAX_LAYERS, ModelFile, ModelInputs, ModelLoader,
    ResolvedModel, TextureId, Tint, bake_turned_model, direction_from_positions, forge_light,
    model_turn, read_model_json, resolve_model, resolve_ref, rotate_positions, texture_to_name,
};
use crate::assets::AssetId;
use crate::world::block::condition::Condition;
use crate::world::block::model::Direction;
use crate::world::block::synced::{States, When};

/// How deep models may nest inside each other.
const MAX_DEPTH: u32 = 8;
/// The `model_parts` drawn whatever the block entity holds, in order.
const FIXED_PARTS: [&str; 2] = ["base", "tier"];

/// The fields of a model file its `loader` reads.
#[derive(Deserialize, Default, Clone)]
pub(super) struct CustomGeometry {
    loader: Option<String>,
    /// A mesh's path, or another loader's inner model.
    model: Option<Value>,
    #[serde(default)]
    flip_v: bool,
    #[serde(alias = "parts")]
    children: Option<Value>,
    #[serde(
        alias = "support",
        alias = "box",
        alias = "frame",
        alias = "knot",
        alias = "carpet"
    )]
    base: Option<Value>,
    overlay: Option<Value>,
    /// Amendments' two, the fluid without a texture if only the block entity
    /// knows it.
    cauldron: Option<Value>,
    fluid: Option<Value>,
    model_parts: Option<Value>,
    /// GregTech's machines, by look as in a blockstate file.
    machine: Option<String>,
    variants: Option<Value>,
    multipart: Option<Value>,
    /// Its pipes' covers of blocked sides, as `children` are their arms.
    restrictors: Option<Value>,
    /// Forge's own fields: `forge:item_layers` has the layers' light there.
    forge_data: Option<Value>,
}

impl CustomGeometry {
    /// The least light each of a flat item's layers shows, if the loader is
    /// the one that says so (`ItemLayerModel`).
    pub(super) fn layer_lights(&self) -> Option<Vec<LightLevels>> {
        if self.loader.as_deref() != Some("forge:item_layers") {
            return None;
        }
        let layers = self.forge_data.as_ref().and_then(|data| data.get("layers"));
        let light = |layer: usize| forge_light(layers.and_then(|all| all.get(layer.to_string())));
        Some((0..MAX_LAYERS).map(light).collect())
    }
}

/// A model drawn only when its block entity says so.
pub(super) struct StatePart {
    when: When,
    model: ResolvedModel,
    turn: Option<Mat3>,
    uvlock: bool,
}

/// A mesh face as up to four corners, in blocks.
pub(super) struct MeshFace {
    positions: [[f32; 3]; 4],
    uvs: [[f32; 2]; 4],
    /// A texture id, or `#slot` in the model's textures.
    texture: String,
    /// Lit evenly, as what a block entity's renderer draws is.
    even: bool,
}

/// What a custom loader adds to a [`ResolvedModel`].
#[derive(Default)]
pub(super) struct CustomParts {
    pub models: Vec<ResolvedModel>,
    pub mesh: Vec<MeshFace>,
    /// The block it is for, if the block entity chooses the parts.
    states: Option<(String, Vec<StatePart>)>,
}

impl CustomParts {
    pub fn is_empty(&self) -> bool {
        self.mesh.is_empty() && self.states.is_none() && self.models.iter().all(|m| !m.has_shape())
    }
}

/// The geometry of a parent chain, nearest model first.
#[derive(Default)]
pub(super) struct Chain {
    nearest: Option<(String, CustomGeometry)>,
    /// `model_parts` merged over the chain, as Sophisticated Storage does.
    parts: BTreeMap<String, ModelFile>,
}

impl Chain {
    pub fn is_custom(&self) -> bool {
        self.nearest.is_some()
    }

    pub fn visit(&mut self, id: &str, geometry: &CustomGeometry) {
        if geometry.loader.is_none() {
            return;
        }
        for (name, part) in inline_models(geometry.model_parts.as_ref()) {
            // A part names its model as `model` where a file has `parent`.
            let parent = part.custom.model.as_ref().and_then(Value::as_str);
            let merged = self.parts.entry(name).or_default();
            if merged.parent.is_none() {
                merged.parent = parent.map(str::to_owned);
            }
            for (slot, texture) in part.textures {
                merged.textures.entry(slot).or_insert(texture);
            }
        }
        if self.nearest.is_none() {
            self.nearest = Some((id.to_owned(), geometry.clone()));
        }
    }

    pub fn resolve(
        self,
        textures: &HashMap<String, String>,
        inputs: &ModelInputs,
        cache: &mut ModelLoader<'_>,
    ) -> CustomParts {
        let mut result = CustomParts::default();
        let Some((id, geometry)) = self.nearest else {
            return result;
        };
        if geometry.loader.as_deref() == Some("forge:obj") {
            if let Some(path) = geometry.model.as_ref().and_then(Value::as_str) {
                result.mesh = load_mesh(path, geometry.flip_v, inputs).unwrap_or_else(|| {
                    tracing::warn!("{id}: mesh {path} can't be read");
                    Vec::new()
                });
            }
            return result;
        }
        if cache.depth >= MAX_DEPTH {
            tracing::warn!("{id}: models nested too deep");
            return result;
        }
        let by_look = geometry.loader.as_deref() == Some("gtceu:machine");
        if by_look || geometry.loader.as_deref() == Some("gtceu:pipe") {
            let parts = if by_look {
                looks(&geometry)
            } else {
                arms(&geometry)
            };
            cache.depth += 1;
            let parts = parts.into_iter().enumerate();
            let parts = parts.map(|(at, (when, part))| {
                let part_id = format!("{id}|{at}");
                cache.models.insert(part_id.clone(), Some(part.model));
                let model = resolve_model(&part_id, inputs, cache);
                StatePart {
                    when,
                    model,
                    turn: part.turn,
                    uvlock: part.uvlock,
                }
            });
            result.states = Some((geometry.machine.unwrap_or_default(), parts.collect()));
            cache.depth -= 1;
            return result;
        }
        let mut parts: Vec<(String, ModelFile)> = inline_models(geometry.children.as_ref());
        for (name, value) in [
            ("model", geometry.model),
            ("base", geometry.base),
            ("overlay", geometry.overlay),
            ("cauldron", geometry.cauldron),
            ("fluid", geometry.fluid),
        ] {
            parts.extend(inline_model(value.as_ref()).map(|model| (name.to_owned(), model)));
        }
        for name in FIXED_PARTS {
            if let Some(part) = self.parts.get(name).filter(|p| p.parent.is_some()) {
                parts.push((name.to_owned(), part.clone()));
            }
        }
        cache.depth += 1;
        for (name, model) in parts {
            // `resolve_model` works on ids; '|' can't occur in a file's.
            let part_id = format!("{id}|{name}");
            cache.models.insert(part_id.clone(), Some(model));
            let mut part = resolve_model(&part_id, inputs, cache);
            part.inherit_textures(textures);
            result.models.push(part);
        }
        cache.depth -= 1;
        result
    }
}

/// A model and how it is turned, as a blockstate file names one.
struct Turned {
    model: ModelFile,
    turn: Option<Mat3>,
    uvlock: bool,
}

impl Turned {
    /// The first of a random list.
    fn read(value: &Value) -> Option<Self> {
        let value = value.as_array().map_or(Some(value), |list| list.first())?;
        let turn = |axis| value.get(axis).and_then(Value::as_i64).unwrap_or(0) as i32;
        Some(Self {
            model: inline_model(value.get("model"))?,
            turn: model_turn(turn("x"), turn("y"), turn("gtceu:z")),
            uvlock: value.get("uvlock").and_then(Value::as_bool) == Some(true),
        })
    }
}

/// A machine's parts: one for each look, or those of every case that fits.
fn looks(geometry: &CustomGeometry) -> Vec<(When, Turned)> {
    let variants = geometry.variants.as_ref().and_then(Value::as_object);
    let variants = variants.into_iter().flatten().filter_map(|(key, value)| {
        let wanted = key.split(',').filter_map(|pair| pair.split_once('='));
        let wanted: serde_json::Map<_, _> = wanted
            .map(|(name, value)| (name.to_owned(), value.into()))
            .collect();
        let wanted = (!wanted.is_empty()).then_some(Value::Object(wanted));
        let when = Condition::parse(wanted.as_ref()).ok()?;
        Some((When::Look(when), Turned::read(value)?))
    });
    let cases = geometry.multipart.as_ref().and_then(Value::as_array);
    let cases = cases.into_iter().flatten().filter_map(|case| {
        let when = Condition::parse(case.get("when")).ok()?;
        Some((When::Look(when), Turned::read(case.get("apply")?)?))
    });
    variants.chain(cases).collect()
}

/// A pipe's middle, its arms and what covers a blocked one.
fn arms(geometry: &CustomGeometry) -> Vec<(When, Turned)> {
    let all = |value: &Option<Value>, when: fn(Direction) -> When| {
        let parts = value.as_ref().and_then(Value::as_object);
        let parts = parts.into_iter().flatten().filter_map(|(name, value)| {
            let when = match Direction::from_str(name) {
                Some(side) => when(side),
                None => When::Always,
            };
            Some((when, Turned::read(value)?))
        });
        parts.collect::<Vec<_>>()
    };
    let mut parts = all(&geometry.children, When::Joined);
    parts.extend(all(&geometry.restrictors, When::Blocked));
    parts
}

fn inline_model(value: Option<&Value>) -> Option<ModelFile> {
    match value? {
        Value::String(id) => Some(ModelFile {
            parent: Some(id.clone()),
            ..Default::default()
        }),
        object @ Value::Object(_) => ModelFile::deserialize(object).ok(),
        _ => None,
    }
}

fn inline_models(value: Option<&Value>) -> Vec<(String, ModelFile)> {
    let Some(Value::Object(models)) = value else {
        return Vec::new();
    };
    models
        .iter()
        .filter_map(|(name, model)| Some((name.clone(), inline_model(Some(model))?)))
        .collect()
}

impl ResolvedModel {
    pub(super) fn has_shape(&self) -> bool {
        !self.elements.is_empty() || !self.custom.is_empty()
    }

    /// Fills slots this part leaves open from the model it belongs to.
    fn inherit_textures(&mut self, outer: &HashMap<String, String>) {
        for texture in self.textures.values_mut() {
            *texture = resolve_ref(texture, outer, 0);
        }
        for (slot, texture) in outer {
            self.textures
                .entry(slot.clone())
                .or_insert_with(|| texture.clone());
        }
        for part in &mut self.custom.models {
            part.inherit_textures(outer);
        }
    }

    /// The first display transform set by a part, for a model that has none.
    pub(super) fn part_gui_transform(&self) -> Option<DisplayTransform> {
        let transforms = self.custom.models.iter().map(|part| part.gui_transform);
        transforms
            .into_iter()
            .find(|t| *t != DisplayTransform::IDENTITY)
    }
}

/// The parts its block entity chooses from, as terrain quads.
pub(super) fn bake_states(
    resolved: &ResolvedModel,
    rotation: Option<Mat3>,
    tint: Tint,
) -> Option<States> {
    let (block, parts) = resolved.custom.states.as_ref()?;
    let bake = |part: &StatePart| {
        // Turned once, by both: the corners' order carries the soft light.
        let turn = match (rotation, part.turn) {
            (Some(block), Some(part)) => Some(block * part),
            (block, part) => block.or(part),
        };
        let baked = bake_turned_model(&part.model, turn, part.uvlock, tint);
        let mut quads = baked.map(|model| model.quads).unwrap_or_default();
        for quad in &mut quads {
            quad.ambient_occlusion = resolved.ambient_occlusion;
        }
        (part.when.clone(), quads)
    };
    Some(States {
        block: block.clone(),
        parts: parts.iter().map(bake).collect(),
    })
}

/// `mesh` as terrain quads.
pub(super) fn bake_mesh(
    resolved: &ResolvedModel,
    rotation: Option<Mat3>,
    quads: &mut Vec<BakedQuad>,
) {
    for face in &resolved.custom.mesh {
        let texture = resolve_ref(&face.texture, &resolved.textures, 0);
        let Some(texture) = texture_to_name(&texture) else {
            continue;
        };
        let positions = match rotation {
            Some(rotation) => rotate_positions(face.positions, rotation),
            None => face.positions,
        };
        let facing = direction_from_positions(&positions);
        let (glow, texture) = super::super::recorded::glow(texture);
        let shaded = glow == LightLevels::new(0, 0);
        let shade_face = shaded.then_some(facing.unwrap_or(Direction::Up));
        quads.push(BakedQuad {
            positions,
            uvs: face.uvs,
            texture: TextureId::intern(&texture),
            // Forge's `automatic_culling`.
            cullface: facing.filter(|&facing| !face.even && on_block_face(&positions, facing)),
            tint: Tint::None,
            tint_index: None,
            shade_light: shade_face.map_or(1.0, |face| face.shade_light()),
            shade_face,
            emission: glow.0,
            ambient_occlusion: resolved.ambient_occlusion && !face.even,
        });
    }
}

fn on_block_face(positions: &[[f32; 3]; 4], facing: Direction) -> bool {
    let axis = facing.axis();
    let plane = if facing.offset()[axis] > 0 { 1.0 } else { 0.0 };
    positions.iter().all(|p| (p[axis] - plane).abs() < 1.0e-4)
}

fn load_mesh(path: &str, flip_v: bool, inputs: &ModelInputs) -> Option<Vec<MeshFace>> {
    let id = AssetId::parse(path);
    let read = |path: &str| {
        let content = inputs
            .meshes
            .iter()
            .find(|(key, _)| key.namespace() == id.namespace && key.path() == path)?;
        read_model_json(content.1)
    };
    let mesh = read(id.path)?;
    let folder = id.path.rsplit_once('/').map_or("", |(folder, _)| folder);
    let materials: HashMap<_, _> = mesh
        .lines()
        .filter_map(|line| line.trim().strip_prefix("mtllib "))
        .filter_map(|name| read(&format!("{folder}/{}", name.trim())))
        .flat_map(|text| parse_materials(&text))
        .map(|(name, texture)| (name, super::super::recorded::dated(id.path, texture)))
        .collect();
    let mut faces = parse_mesh(&mesh, &materials, flip_v);
    let even = super::super::recorded::is_renderers(id.path, materials.values());
    faces.iter_mut().for_each(|face| face.even = even);
    Some(faces)
}

/// Each material's texture.
fn parse_materials(text: &str) -> HashMap<String, String> {
    let mut materials = HashMap::new();
    let mut current = String::new();
    for line in text.lines() {
        match line.trim().split_once(char::is_whitespace) {
            Some(("newmtl", name)) => current = name.trim().to_owned(),
            Some(("map_Kd", texture)) => {
                // A comment may follow without a space.
                let texture = texture.trim();
                let end = texture[1.min(texture.len())..]
                    .find('#')
                    .map_or(texture.len(), |at| at + 1);
                materials.insert(current.clone(), texture[..end].trim().to_owned());
            }
            _ => {}
        }
    }
    materials
}

fn parse_mesh(text: &str, materials: &HashMap<String, String>, flip_v: bool) -> Vec<MeshFace> {
    fn numbers<const N: usize>(rest: &str) -> [f32; N] {
        let mut values = rest.split_whitespace().map(|n| n.parse().unwrap_or(0.0));
        std::array::from_fn(|_| values.next().unwrap_or(0.0))
    }
    /// A one-based index, or one counting back from the latest entry.
    fn at<T: Copy>(list: &[T], index: Option<&str>) -> Option<T> {
        let index: i64 = index?.parse().ok()?;
        let index = if index < 0 {
            list.len() as i64 + index
        } else {
            index - 1
        };
        list.get(usize::try_from(index).ok()?).copied()
    }

    let (mut positions, mut uvs) = (Vec::<[f32; 3]>::new(), Vec::<[f32; 2]>::new());
    let mut faces = Vec::new();
    let mut texture = None;
    for line in text.lines() {
        let Some((kind, rest)) = line.trim().split_once(char::is_whitespace) else {
            continue;
        };
        match kind {
            "v" => positions.push(numbers(rest)),
            "vt" => {
                let [u, v] = numbers(rest);
                uvs.push([u, if flip_v { 1.0 - v } else { v }]);
            }
            "usemtl" => texture = materials.get(rest.trim()),
            "f" => {
                let corners: Option<Vec<_>> = rest
                    .split_whitespace()
                    .map(|corner| {
                        let mut indices = corner.split('/');
                        let position = at(&positions, indices.next())?;
                        Some((position, at(&uvs, indices.next()).unwrap_or_default()))
                    })
                    .collect();
                let (Some(corners), Some(texture)) = (corners, texture) else {
                    continue;
                };
                // A fan of quads; a triangle repeats its last corner.
                let mut next = 1;
                while next + 1 < corners.len() {
                    let last = (next + 2).min(corners.len() - 1);
                    let quad = [0, next, next + 1, last].map(|i| corners[i]);
                    faces.push(MeshFace {
                        positions: quad.map(|(position, _)| position),
                        uvs: quad.map(|(_, uv)| uv),
                        texture: texture.clone(),
                        even: false,
                    });
                    next += 2;
                }
            }
            _ => {}
        }
    }
    faces
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meshes_become_quads() {
        let materials =
            parse_materials("newmtl a\nmap_Kd #0# exported\nnewmtl b\nmap_Kd m:block/x");
        assert_eq!(materials["a"], "#0");
        assert_eq!(materials["b"], "m:block/x");
        let mesh = "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nv 0 2 0\nvt 0.25 0.25\n\
                    usemtl a\nf 1/1/1 2/1/1 3/1/1\nf 1 2 3 4\nusemtl b\nf 1 2 3 4 -1\nf 1 2 99";
        let faces = parse_mesh(mesh, &materials, true);
        let textures: Vec<_> = faces.iter().map(|f| f.texture.as_str()).collect();
        assert_eq!(textures, ["#0", "#0", "m:block/x", "m:block/x"]);
        assert_eq!(faces[0].positions[2], faces[0].positions[3]);
        assert_eq!(faces[0].uvs[0], [0.25, 0.75]);
        assert_eq!(faces[3].positions[2], [0.0, 2.0, 0.0]);
    }

    #[test]
    fn faces_on_the_block_boundary_are_culled() {
        let top = [[0., 1., 0.], [0., 1., 1.], [1., 1., 1.], [1., 1., 0.]];
        assert!(on_block_face(&top, Direction::Up));
        assert!(!on_block_face(&top, Direction::Down));
        assert!(!on_block_face(
            &top.map(|p| [p[0], 0.9, p[2]]),
            Direction::Up
        ));
    }

    #[test]
    fn parts_merge_over_the_parent_chain() {
        let geometry = |json: &str| serde_json::from_str::<CustomGeometry>(json).unwrap();
        let mut chain = Chain::default();
        chain.visit(
            "child",
            &geometry(
                r#"{"loader":"m:barrel","model_parts":{"tier":{"textures":{"top":"copper"}}}}"#,
            ),
        );
        chain.visit(
            "parent",
            &geometry(
                r#"{"loader":"m:barrel","model_parts":{"tier":{"model":"m:part","textures":{"top":"wood","side":"wood"}}}}"#,
            ),
        );
        let tier = &chain.parts["tier"];
        assert_eq!(tier.parent.as_deref(), Some("m:part"));
        assert_eq!(tier.textures["top"], "copper");
        assert_eq!(tier.textures["side"], "wood");
    }
}
