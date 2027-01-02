use std::collections::{BTreeMap, HashMap, HashSet};
use std::f32::consts::{FRAC_PI_2, PI};
use std::io::{self, Read};
use std::sync::{Arc, LazyLock, RwLock};

use glam::{Mat3, Mat4, Quat, Vec3};
use pomme_item::components::PotDecorations;
use pomme_registry::DataRegistryKey;
use pomme_registry::data::DecoratedPotPatternKey;
use serde::Deserialize;

mod custom;
mod diagonal;
mod glowing;

use custom::{Chain, CustomGeometry, CustomParts};

use super::json_bundle::JsonBundle;
use super::render_assets::{FaceTextures, LoadProgress, Tint};
use crate::assets::AssetId;
use crate::renderer::block_entity_model::{
    BANNER_FLAG, POT_BASE_PARTS, SkullKind, bake_banner_models, bake_conduit_models,
    bake_decorated_pot_model, bake_shield_model, bake_shulker_box_model, bake_skull_model,
};
use crate::renderer::chunk::block_lighter::LightLevels;
use crate::renderer::chunk::mesher::Colormap;
use crate::renderer::entity_model::{
    ModelConvention, PartAnim, cube_face_positions, cube_face_uvs,
};
use crate::renderer::pipelines::block_entity::is_christmas;
use crate::renderer::pipelines::entity_renderer::dye_color_tint;
use crate::resources::managers::ResourceManager;
use crate::resources::{ResourceContent, ResourceId};
use crate::world::block_entity::{DYE_COLOR_NAMES, pottery_pattern};

/// Source-pinned selections prepared before the model worker starts. Only
/// content suppliers cross the thread boundary; parsing and baking stay there.
pub(crate) struct ModelInputs {
    pub(super) blockstates: BTreeMap<ResourceId, Vec<ResourceContent>>,
    pub(crate) models: BTreeMap<ResourceId, ResourceContent>,
    /// The Wavefront meshes and materials mods keep beside their models.
    meshes: BTreeMap<ResourceId, ResourceContent>,
    pub(crate) items: BTreeMap<ResourceId, ResourceContent>,
    grass_colormap: Option<ResourceContent>,
    glowing: glowing::Glowing,
}

impl ModelInputs {
    pub(crate) fn prepare(resources: &dyn ResourceManager) -> io::Result<Self> {
        // COMPAT: retain the existing shallow Minecraft blockstate scope;
        // item definitions and models may use any namespace and folder.
        // A mod's block may be named with folders.
        let shallow_minecraft_json = |id: &ResourceId| {
            if id.namespace() != "minecraft" && pomme_modpack::active().is_some() {
                return id.path().ends_with(".json");
            }
            id.namespace() == "minecraft"
                && id.path().ends_with(".json")
                && id
                    .path()
                    .split_once('/')
                    .is_some_and(|(_, path)| !path.contains('/'))
        };
        let blockstates = resources
            .list_resource_stacks("blockstates", &shallow_minecraft_json)?
            .into_iter()
            .map(|(id, stack)| (id, stack.into_iter().map(|r| r.content().clone()).collect()))
            .collect();
        let models = resources
            .list_resources("models", &|id| id.path().ends_with(".json"))?
            .into_iter()
            .map(|(id, resource)| (id, resource.content().clone()))
            .collect();
        let meshes = resources
            .list_resources("models", &|id| {
                id.path().ends_with(".obj") || id.path().ends_with(".mtl")
            })?
            .into_iter()
            .map(|(id, resource)| (id, resource.content().clone()))
            .collect();
        let items = resources
            .list_resources("items", &|id| id.path().ends_with(".json"))?
            .into_iter()
            .map(|(id, resource)| (id, resource.content().clone()))
            .collect();
        let grass_colormap = resources
            .get_resource(&crate::resources::resource_id!(
                "minecraft:textures/colormap/grass.png"
            ))?
            .map(|resource| resource.content().clone());
        let mut inputs = Self {
            blockstates,
            models,
            meshes,
            items,
            grass_colormap,
            glowing: glowing::Glowing::read(resources)?,
        };
        inputs.stand_in();
        Ok(inputs)
    }
}

impl ModelInputs {
    /// Puts the files a mod has the game load in place of others' there.
    fn stand_in(&mut self) {
        let sections =
            crate::ui::pack_tooltips::sections::<HashMap<String, String>>("model_stand_ins");
        for (theirs, own) in sections.flatten() {
            let id = |name: &str| {
                let (namespace, path) = name.split_once(':')?;
                ResourceId::from_parts(namespace, &format!("{path}.json")).ok()
            };
            let (Some(theirs), Some(own)) = (id(&theirs), id(&own)) else {
                continue;
            };
            if let Some(stack) = self.blockstates.get(&own).cloned() {
                self.blockstates.insert(theirs, stack);
            } else if let Some(model) = self.models.get(&own).cloned() {
                self.models.insert(theirs, model);
            }
        }
    }
}

pub(crate) fn read_model_json(content: &ResourceContent) -> Option<String> {
    let mut text = String::new();
    content.open().ok()?.read_to_string(&mut text).ok()?;
    Some(text)
}

#[derive(Deserialize)]
struct BlockstateFile {
    variants: Option<HashMap<String, ModelRefs>>,
    multipart: Option<Vec<MultipartCase>>,
}

/// A variant's or multipart case's model: one, or a weighted list.
#[derive(Deserialize)]
#[serde(untagged)]
enum ModelRefs {
    Single(ModelRef),
    Array(Vec<ModelRef>),
}

impl ModelRefs {
    fn refs(&self) -> &[ModelRef] {
        match self {
            ModelRefs::Single(r) => std::slice::from_ref(r),
            ModelRefs::Array(arr) => arr,
        }
    }
}

#[derive(Deserialize)]
struct MultipartCase {
    apply: ModelRefs,
    #[allow(dead_code)]
    when: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct ModelRef {
    model: String,
    #[serde(default)]
    x: i32,
    #[serde(default)]
    y: i32,
    /// GregTech's third turn, for machines that look up or down.
    #[serde(default, rename = "gtceu:z")]
    z: i32,
    #[serde(default, deserialize_with = "gson_bool")]
    uvlock: bool,
    #[serde(default = "default_weight")]
    weight: u32,
}

fn default_weight() -> u32 {
    1
}

/// Vanilla `GsonHelper.getAsBoolean`, which takes `"false"` in quotes too, as
/// some mods write it.
fn gson_bool<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Value {
        Bool(bool),
        Text(String),
    }
    Ok(match Value::deserialize(deserializer)? {
        Value::Bool(value) => value,
        Value::Text(text) => text.eq_ignore_ascii_case("true"),
    })
}

fn optional_gson_bool<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<bool>, D::Error> {
    gson_bool(deserializer).map(Some)
}

#[derive(Deserialize, Default, Clone)]
struct ModelFile {
    parent: Option<String>,
    #[serde(default, deserialize_with = "deserialize_texture_map")]
    textures: HashMap<String, String>,
    #[serde(default)]
    elements: Vec<ElementDef>,
    #[serde(default)]
    display: HashMap<String, serde_json::Value>,
    gui_light: Option<GuiLight>,
    #[serde(default, deserialize_with = "optional_gson_bool")]
    ambientocclusion: Option<bool>,
    #[serde(flatten)]
    custom: CustomGeometry,
}

/// Model files parsed so far, and the bundle they're read from when there's
/// one. A model that's missing or doesn't parse is remembered too, so it's
/// read and reported once.
struct ModelLoader<'a> {
    models: HashMap<String, Option<ModelFile>>,
    bundle: Option<&'a JsonBundle>,
    /// How many custom models the one being resolved is nested in.
    depth: u32,
}

impl<'a> ModelLoader<'a> {
    fn new(bundle: Option<&'a JsonBundle>) -> Self {
        Self {
            models: HashMap::new(),
            bundle,
            depth: 0,
        }
    }
}

#[derive(Deserialize, Default, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum GuiLight {
    Front,
    #[default]
    Side,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct DisplayTransform {
    pub(crate) rotation: Vec3,
    pub(crate) translation: Vec3,
    pub(crate) scale: Vec3,
}

impl DisplayTransform {
    pub(crate) const IDENTITY: Self = Self {
        rotation: Vec3::ZERO,
        translation: Vec3::ZERO,
        scale: Vec3::ONE,
    };

    /// Vanilla `ItemTransform.apply`'s left-hand fix: X translation and the
    /// Y and Z rotations mirrored.
    pub(crate) fn mirrored(self) -> Self {
        Self {
            rotation: self.rotation * Vec3::new(1.0, -1.0, -1.0),
            translation: self.translation * Vec3::new(-1.0, 1.0, 1.0),
            scale: self.scale,
        }
    }

    pub(crate) fn to_matrix(self) -> Mat4 {
        Mat4::from_translation(self.translation)
            * Mat4::from_rotation_x(self.rotation.x.to_radians())
            * Mat4::from_rotation_y(self.rotation.y.to_radians())
            * Mat4::from_rotation_z(self.rotation.z.to_radians())
            * Mat4::from_scale(self.scale)
    }
}

pub(crate) fn parse_display_transform(json: &serde_json::Value) -> Option<DisplayTransform> {
    let obj = json.as_object()?;
    let rotation = obj
        .get("rotation")
        .map(|value| parse_vec3(value, Vec3::ZERO))
        .unwrap_or(Vec3::ZERO);
    let translation = obj
        .get("translation")
        .map(|value| parse_vec3(value, Vec3::ZERO))
        .unwrap_or(Vec3::ZERO)
        * (1.0 / 16.0);
    let scale = obj
        .get("scale")
        .map(|value| parse_vec3(value, Vec3::ONE))
        .unwrap_or(Vec3::ONE);
    Some(DisplayTransform {
        rotation,
        translation: translation.clamp(Vec3::splat(-5.0), Vec3::splat(5.0)),
        scale: scale.clamp(Vec3::splat(-4.0), Vec3::splat(4.0)),
    })
}

/// The shape vanilla's `display.gui` entries share, which differ only in yaw:
/// `block/block` is 225, `item/template_chest` 45.
#[cfg(test)]
fn gui_transform(y_rot_deg: f32) -> DisplayTransform {
    DisplayTransform {
        rotation: Vec3::new(30.0, y_rot_deg, 0.0),
        translation: Vec3::ZERO,
        scale: Vec3::splat(0.625),
    }
}

pub(crate) fn default_block_ground_transform() -> Mat4 {
    DisplayTransform {
        rotation: Vec3::ZERO,
        translation: Vec3::new(0.0, 3.0 / 16.0, 0.0),
        scale: Vec3::splat(0.25),
    }
    .to_matrix()
}

fn deserialize_texture_map<'de, D>(de: D) -> Result<HashMap<String, String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::Deserialize;
    let raw: HashMap<String, serde_json::Value> = HashMap::deserialize(de)?;
    let mut out = HashMap::new();
    for (k, v) in raw {
        if let Some(s) = v.as_str() {
            out.insert(k, s.to_string());
        } else if let Some(sprite) = v.get("sprite").and_then(serde_json::Value::as_str) {
            out.insert(k, sprite.to_string());
        }
    }
    Ok(out)
}

#[derive(Deserialize, Clone)]
struct ElementDef {
    from: [f32; 3],
    to: [f32; 3],
    #[serde(default)]
    rotation: Option<ElementRotation>,
    #[serde(default)]
    faces: HashMap<String, FaceDef>,
    #[serde(default = "default_true", deserialize_with = "gson_bool")]
    shade: bool,
    /// The face it is shaded as, which took the place of `shade: false`.
    #[serde(default)]
    shade_direction_override: Option<String>,
    #[serde(default)]
    light_emission: u8,
    /// Forge's own fields, among them the light an element shows at least.
    #[serde(default)]
    forge_data: Option<serde_json::Value>,
}

impl ElementDef {
    /// The least light a face shows: `light_emission` for both kinds, or
    /// Forge's `block_light` and `sky_light`, the face's own before the
    /// element's.
    fn light(&self, face: &FaceDef) -> LightLevels {
        let own = LightLevels::new(self.light_emission.min(15), self.light_emission.min(15));
        own.max(forge_light(
            face.forge_data.as_ref().or(self.forge_data.as_ref()),
        ))
    }
}

/// `block_light` and `sky_light` of Forge's data.
fn forge_light(data: Option<&serde_json::Value>) -> LightLevels {
    let level = |name| {
        let level = data.and_then(|data| data.get(name));
        let level = level.and_then(serde_json::Value::as_u64);
        level.map_or(0, |level| level.min(15) as u8)
    };
    LightLevels::new(level("sky_light"), level("block_light"))
}

/// `ItemModelGenerator.LAYERS`.
const MAX_LAYERS: usize = 5;

fn default_true() -> bool {
    true
}

#[derive(Deserialize, Clone)]
struct ElementRotation {
    origin: [f32; 3],
    axis: String,
    angle: f32,
    #[serde(default, deserialize_with = "gson_bool")]
    rescale: bool,
}

#[derive(Deserialize, Clone)]
struct FaceDef {
    uv: Option<[f32; 4]>,
    texture: String,
    cullface: Option<String>,
    #[serde(default)]
    rotation: Option<i32>,
    #[serde(rename = "tintindex")]
    tint_index: Option<i32>,
    /// Forge's own fields; the element's count without them.
    #[serde(default)]
    forge_data: Option<serde_json::Value>,
}

#[derive(Clone, Debug, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Direction {
    Down,
    Up,
    North,
    South,
    West,
    East,
}

impl Direction {
    /// Vanilla `Direction.values()`, indexed by the 3D data value.
    pub const VALUES: [Direction; 6] = [
        Direction::Down,
        Direction::Up,
        Direction::North,
        Direction::South,
        Direction::West,
        Direction::East,
    ];

    pub fn opposite(self) -> Self {
        match self {
            Direction::Down => Direction::Up,
            Direction::Up => Direction::Down,
            Direction::North => Direction::South,
            Direction::South => Direction::North,
            Direction::West => Direction::East,
            Direction::East => Direction::West,
        }
    }

    pub fn offset(&self) -> [i32; 3] {
        match self {
            Direction::Down => [0, -1, 0],
            Direction::Up => [0, 1, 0],
            Direction::North => [0, 0, -1],
            Direction::South => [0, 0, 1],
            Direction::West => [-1, 0, 0],
            Direction::East => [1, 0, 0],
        }
    }

    /// Vanilla `Direction.from3DDataValue`: `abs(id % 6)`, Java's remainder.
    pub fn from_3d(id: i32) -> Self {
        Self::VALUES[(id % 6).unsigned_abs() as usize]
    }

    pub fn is_horizontal(self) -> bool {
        self.axis() != 1
    }

    /// Vanilla `Direction.get2DDataValue`; -1 for up and down.
    pub fn data_2d(self) -> i32 {
        match self {
            Direction::South => 0,
            Direction::West => 1,
            Direction::North => 2,
            Direction::East => 3,
            Direction::Down | Direction::Up => -1,
        }
    }

    /// Vanilla `Direction.getCounterClockWise` about Y; up and down stay.
    pub fn counter_clockwise(self) -> Self {
        match self {
            Direction::North => Direction::West,
            Direction::West => Direction::South,
            Direction::South => Direction::East,
            Direction::East => Direction::North,
            vertical => vertical,
        }
    }

    /// The index of the direction's axis: 0 for X, 1 for Y, 2 for Z.
    pub fn axis(self) -> usize {
        match self {
            Direction::West | Direction::East => 0,
            Direction::Down | Direction::Up => 1,
            Direction::North | Direction::South => 2,
        }
    }

    /// The unit step along the direction.
    pub fn step(self) -> glam::DVec3 {
        let [x, y, z] = self.offset();
        glam::dvec3(x.into(), y.into(), z.into())
    }

    /// The block-state property value, vanilla `getSerializedName`.
    pub fn name(self) -> &'static str {
        match self {
            Direction::Down => "down",
            Direction::Up => "up",
            Direction::North => "north",
            Direction::South => "south",
            Direction::West => "west",
            Direction::East => "east",
        }
    }

    pub(crate) fn from_str(s: &str) -> Option<Self> {
        match s {
            "down" => Some(Direction::Down),
            "up" => Some(Direction::Up),
            "north" => Some(Direction::North),
            "south" => Some(Direction::South),
            "west" => Some(Direction::West),
            "east" => Some(Direction::East),
            _ => None,
        }
    }

    /// The default table's shade, for the item paths that bake it in; terrain
    /// looks its dimension's table up at mesh time instead.
    pub(crate) fn shade_light(&self) -> f32 {
        CardinalLighting::DEFAULT.by_face(*self)
    }

    /// Vanilla `Direction.getApproximateNearest`: the direction whose normal
    /// has the largest positive dot with `v`, in float precision; `North`
    /// when none is positive.
    pub fn approximate_nearest(v: glam::DVec3) -> Self {
        let (x, y, z) = (v.x as f32, v.y as f32, v.z as f32);
        let mut result = Direction::North;
        // Java's `Float.MIN_VALUE`: the smallest subnormal.
        let mut highest = f32::from_bits(1);
        for direction in [
            Direction::Down,
            Direction::Up,
            Direction::North,
            Direction::South,
            Direction::West,
            Direction::East,
        ] {
            let [nx, ny, nz] = direction.offset();
            let dot = x * nx as f32 + y * ny as f32 + z * nz as f32;
            if dot > highest {
                highest = dot;
                result = direction;
            }
        }
        result
    }
}

impl From<Direction> for pomme_protocol::serverbound::Direction {
    fn from(direction: Direction) -> Self {
        match direction {
            Direction::Down => Self::Down,
            Direction::Up => Self::Up,
            Direction::North => Self::North,
            Direction::South => Self::South,
            Direction::West => Self::West,
            Direction::East => Self::East,
        }
    }
}

/// Vanilla `CardinalLighting`: the per-face brightness a dimension shades
/// block faces with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CardinalLighting {
    pub down: f32,
    pub up: f32,
    pub north: f32,
    pub south: f32,
    pub west: f32,
    pub east: f32,
}

impl CardinalLighting {
    pub const DEFAULT: Self = Self {
        down: 0.5,
        up: 1.0,
        north: 0.8,
        south: 0.8,
        west: 0.6,
        east: 0.6,
    };
    pub const NETHER: Self = Self {
        down: 0.9,
        up: 0.9,
        north: 0.8,
        south: 0.8,
        west: 0.6,
        east: 0.6,
    };

    pub fn by_face(&self, dir: Direction) -> f32 {
        match dir {
            Direction::Down => self.down,
            Direction::Up => self.up,
            Direction::North => self.north,
            Direction::South => self.south,
            Direction::West => self.west,
            Direction::East => self.east,
        }
    }
}

/// A dimension type's `cardinal_light`, vanilla `CardinalLighting.Type`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CardinalLightType {
    #[default]
    Default,
    Nether,
}

impl CardinalLightType {
    pub fn table(self) -> CardinalLighting {
        match self {
            Self::Default => CardinalLighting::DEFAULT,
            Self::Nether => CardinalLighting::NETHER,
        }
    }
}

/// A texture name interned once per process, so a quad holds two bytes
/// instead of its own `String` and a mesh finds its atlas region by index
/// (`AtlasUVMap::region`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextureId(u16);

#[derive(Default)]
struct TextureNames {
    names: Vec<&'static str>,
    ids: HashMap<&'static str, u16>,
}

/// Names are leaked: a few thousand distinct textures, for the whole run.
static TEXTURE_NAMES: LazyLock<RwLock<TextureNames>> = LazyLock::new(Default::default);

impl TextureId {
    pub fn intern(name: &str) -> Self {
        if let Some(&id) = TEXTURE_NAMES.read().unwrap().ids.get(name) {
            return Self(id);
        }
        let mut table = TEXTURE_NAMES.write().unwrap();
        if let Some(&id) = table.ids.get(name) {
            return Self(id);
        }
        let id = u16::try_from(table.names.len()).expect("over 65536 texture names");
        let name: &'static str = Box::leak(name.into());
        table.names.push(name);
        table.ids.insert(name, id);
        Self(id)
    }

    pub fn name(self) -> &'static str {
        TEXTURE_NAMES.read().unwrap().names[self.index()]
    }

    pub fn index(self) -> usize {
        usize::from(self.0)
    }

    /// Every name interned so far, by id.
    pub fn all_names() -> Vec<&'static str> {
        TEXTURE_NAMES.read().unwrap().names.clone()
    }
}

#[derive(Clone, Debug)]
pub struct BakedQuad {
    pub positions: [[f32; 3]; 4],
    pub uvs: [[f32; 2]; 4],
    pub texture: TextureId,
    pub cullface: Option<Direction>,
    pub tint: super::render_assets::Tint,
    /// Raw vanilla face `tintindex`. Terrain resolves this through `tint`,
    /// while item models use it to index the `ItemTintSource` palette from
    /// their item definition.
    pub tint_index: Option<u32>,
    /// The default table's shade, for GUI and held items.
    pub shade_light: f32,
    /// The face terrain shades this quad as, `None` for `shade: false`.
    pub shade_face: Option<Direction>,
    /// The least light it shows, as `LightLevels` packs sky and block light:
    /// the element's `light_emission`, or what Forge's data says.
    pub emission: u8,
    /// The model's `ambientocclusion`, which smooth lighting needs.
    pub ambient_occlusion: bool,
}

#[derive(Clone, Debug)]
pub struct BakedModel {
    pub quads: Vec<BakedQuad>,
    pub is_full_cube: bool,
    /// Its parts, if a block entity decides which are drawn. `quads` are then
    /// those of one alone.
    pub states: Option<Arc<super::synced::States>>,
}

impl BakedModel {
    /// A state's that shows nothing.
    const EMPTY: Self = Self {
        quads: Vec::new(),
        is_full_cube: false,
        states: None,
    };

    /// Every quad it can show.
    pub fn all_quads(&self) -> impl Iterator<Item = &BakedQuad> {
        let states = self.states.iter().flat_map(|states| &states.parts);
        self.quads.iter().chain(states.flat_map(|(_, quads)| quads))
    }
}

/// Vanilla `WeightedVariants`: a state's models, one picked per block by
/// weight (a single model is vanilla's `SingleVariant`).
pub struct WeightedModels {
    entries: Vec<(Arc<BakedModel>, u32)>,
    total_weight: u32,
}

impl WeightedModels {
    /// `None` for an empty list, as vanilla's codec refuses one.
    fn new(entries: Vec<(Arc<BakedModel>, u32)>) -> Option<Self> {
        let total_weight = entries.iter().map(|(_, weight)| weight).sum();
        (!entries.is_empty()).then_some(Self {
            entries,
            total_weight,
        })
    }

    /// The first model: vanilla's particle source, and what a caller with no
    /// block position draws.
    pub fn first(&self) -> &BakedModel {
        &self.entries[0].0
    }

    /// The model `random` draws, asked for only when there's a choice; the
    /// first without one.
    pub fn pick_with(
        &self,
        random: impl FnOnce() -> Option<crate::util::JavaRandom>,
    ) -> &BakedModel {
        if self.entries.len() > 1
            && let Some(mut random) = random()
        {
            self.pick(&mut random)
        } else {
            self.first()
        }
    }

    /// `WeightedList.getRandomOrThrow` (its `Compact` selector; `Flat` picks
    /// the same entry).
    #[inline]
    pub fn pick(&self, random: &mut crate::util::JavaRandom) -> &BakedModel {
        let mut selection = if crate::world::old_light::applies() {
            // 1.20.1's `WeightedBakedModel`; Java's `abs` leaves the least int
            // negative, which picks the first.
            let drawn = (random.next_long() as i32).wrapping_abs();
            (drawn % self.total_weight as i32).max(0) as u32
        } else {
            random.next_int(self.total_weight as i32) as u32
        };
        for (model, weight) in &self.entries {
            if selection < *weight {
                return model;
            }
            selection -= weight;
        }
        unreachable!("selection is below the total weight")
    }

    pub fn models(&self) -> impl Iterator<Item = &BakedModel> {
        self.entries.iter().map(|(model, _)| &**model)
    }
}

pub struct MultipartEntry {
    pub when: super::condition::Condition,
    pub models: WeightedModels,
}

pub fn load_all_block_textures(
    inputs: &ModelInputs,
    bundle: &JsonBundle,
) -> HashMap<String, FaceTextures> {
    let mut results = HashMap::new();
    let mut model_cache = ModelLoader::new(Some(bundle));

    for_each_blockstate(bundle, |block_name, blockstate| {
        let model_ref = extract_default_model_ref(blockstate)?;
        let resolved = resolve_model(&model_ref.model, inputs, &mut model_cache);
        let face_textures = build_face_textures(block_name, &resolved.textures)?;
        results.insert(block_name.to_string(), face_textures);
        Some(())
    });

    tracing::info!(
        "Loaded {} block texture mappings from vanilla assets",
        results.len()
    );
    results
}

fn is_air_model(id: &str) -> bool {
    matches!(strip_mc_prefix(id), "block/air")
}

pub(crate) struct BakedBlockstate {
    pub(crate) variants: HashMap<String, Arc<WeightedModels>>,
    pub(crate) multipart: Vec<MultipartEntry>,
}

pub(crate) type BakedModelMap = HashMap<String, Vec<BakedBlockstate>>;

pub fn bake_all_models(
    inputs: &ModelInputs,
    bundle: &JsonBundle,
    progress: Option<&LoadProgress>,
) -> BakedModelMap {
    let mut results: BakedModelMap = HashMap::new();
    let mut model_cache = ModelLoader::new(Some(bundle));
    let mut total = 0u32;

    for_each_blockstate(bundle, |block_name, blockstate| {
        total += 1;
        LoadProgress::step(progress);
        let mut variants_map: HashMap<String, Arc<WeightedModels>> = HashMap::new();
        let mut multipart_entries = Vec::new();
        // Variants (and multipart cases) naming the same model, rotation
        // and uvlock share one bake. Per block, since tints are.
        let mut shared: HashMap<(String, [i32; 3], bool), Arc<BakedModel>> = HashMap::new();
        let mut bake = |model_ref: &ModelRef| {
            let key = (
                model_ref.model.clone(),
                [model_ref.x, model_ref.y, model_ref.z],
                model_ref.uvlock,
            );
            if let Some(baked) = shared.get(&key) {
                return Some(Arc::clone(baked));
            }
            let resolved = resolve_model(&model_ref.model, inputs, &mut model_cache);
            let rotation = model_turn(model_ref.x, model_ref.y, model_ref.z);
            let mut baked = bake_turned_model(&resolved, rotation, model_ref.uvlock, Tint::None)?;
            apply_block_tints(&mut baked, block_name);
            inputs.glowing.add(&mut baked.quads);
            super::tag_models::hide(&mut baked, block_name);
            crate::world::kinetics::hide(&mut baked, block_name);
            let baked = Arc::new(baked);
            shared.insert(key, Arc::clone(&baked));
            Some(baked)
        };

        let mut bake_weighted = |refs: &ModelRefs| {
            WeightedModels::new(
                refs.refs()
                    .iter()
                    .filter_map(|model_ref| Some((bake(model_ref)?, model_ref.weight)))
                    .collect(),
            )
        };

        if let Some(variants) = &blockstate.variants {
            let mut undrawn = Vec::new();
            for (variant_key, variant_entry) in variants {
                if let Some(models) = bake_weighted(variant_entry) {
                    variants_map.insert(variant_key.clone(), Arc::new(models));
                } else {
                    undrawn.push((variant_key, variant_entry));
                }
            }
            // A state may have a model with nothing in it, such as a doorway
            // once it is open. It mustn't look like the block's other states.
            for (key, refs) in undrawn {
                let empty =
                    |model: &ModelRef| load_model(&model.model, inputs, &mut model_cache).is_some();
                // Or none of its states has one: mods name the air's model for
                // that.
                let air = !crate::world::block_entity::is_invisible_block(block_name)
                    && refs.refs().iter().all(|model| is_air_model(&model.model));
                let others = !variants_map.is_empty() && !key.is_empty();
                if air || others && refs.refs().iter().all(empty) {
                    let nothing = WeightedModels::new(vec![(Arc::new(BakedModel::EMPTY), 1)]);
                    variants_map.extend(nothing.map(|models| (key.clone(), Arc::new(models))));
                }
            }
        } else if let Some(multipart) = &blockstate.multipart {
            let mut entries = Vec::new();
            for case in multipart {
                if let Some(models) = bake_weighted(&case.apply) {
                    match super::condition::Condition::parse(case.when.as_ref()) {
                        Ok(when) => entries.push(MultipartEntry { when, models }),
                        Err(error) => {
                            tracing::warn!(block_name, %error, "Invalid multipart selector")
                        }
                    }
                }
            }
            multipart_entries = entries;
        }

        if !variants_map.is_empty() || !multipart_entries.is_empty() {
            results
                .entry(block_name.to_string())
                .or_default()
                .push(BakedBlockstate {
                    variants: variants_map,
                    multipart: multipart_entries,
                });
        }
        Some(())
    });
    diagonal::fill_copies(&mut results);

    let mut missing_names: Vec<String> = Vec::new();
    for_each_blockstate(bundle, |block_name, _| {
        if !results.contains_key(block_name)
            && !crate::world::block_entity::is_block_entity_block(block_name)
            && !crate::world::block_entity::is_invisible_block(block_name)
        {
            missing_names.push(block_name.to_string());
        }
        Some(())
    });
    missing_names.sort();
    let baked_count = results.len();
    tracing::info!(
        "Baked models for {}/{} blocks ({} unhandled)",
        baked_count,
        total,
        missing_names.len()
    );
    if !missing_names.is_empty() {
        tracing::warn!("Unhandled baked models: {}", missing_names.join(", "));
    }
    results
}

pub struct BakedItemModels {
    pub models: HashMap<String, BakedModel>,
    pub generated_textures: HashSet<String>,
    pub flat_texture_keys: HashMap<String, Vec<Option<String>>>,
    /// The least light their layers show, of those that glow.
    pub flat_lights: HashMap<String, Vec<LightLevels>>,
    pub(crate) gui_transforms: HashMap<String, DisplayTransform>,
    pub ground_transforms: HashMap<String, Mat4>,
    pub tint_sources: HashMap<String, Vec<ItemTintSource>>,
    /// Each decoded item definition's model tree, by its key.
    pub trees: HashMap<String, super::item_model::ItemModelTree>,
    /// The definitions whose `bundle/has_selected_item` composes the selected
    /// stack, with layers baked under `selected_bundle_layer_key`.
    pub bundle_selections: HashSet<String>,
    /// Vanilla `GrassColor.getDefaultColor`, as ARGB.
    pub default_grass_color: u32,
}

/// Vanilla 26.2 item-model tint sources. Colors keep the codec's full packed
/// ARGB integer because `dye` and `firework` preserve their configured default
/// alpha when no component color is present; sources that Vanilla explicitly
/// opacifies do so during evaluation.
#[derive(Clone, Debug, PartialEq)]
pub enum ItemTintSource {
    Constant(u32),
    Grass { color: u32 },
    Dye { default: u32 },
    Firework { default: u32 },
    Potion { default: u32 },
    CustomModelData { index: usize, default: u32 },
    Team { default: u32 },
}

fn opaque(color: u32) -> u32 {
    color | 0xFF00_0000
}

/// Vanilla `ExtraCodecs.RGB_COLOR_CODEC`: either a signed 32-bit packed color
/// or a three-float vector converted with `ARGB.colorFromFloat(1, r, g, b)`.
fn parse_rgb_color(value: &serde_json::Value) -> Result<u32, String> {
    if let Some(integer) = value.as_i64() {
        // Gson's `LazilyParsedNumber.intValue` keeps the low bits of a larger
        // one, which colours written without a sign are.
        return Ok(integer as u32);
    }
    let components = value
        .as_array()
        .ok_or_else(|| "color must be an integer or three-float array".to_string())?;
    if components.len() != 3 {
        return Err("color vector must contain exactly three floats".to_string());
    }
    let mut channel = [0_u32; 3];
    for (dst, value) in channel.iter_mut().zip(components) {
        let value = value
            .as_f64()
            .ok_or_else(|| "color vector entries must be numbers".to_string())?
            as f32;
        // Mojang's ARGB.as8BitChannel is floor(value * 255). ARGB.color then
        // keeps the low eight bits of each channel.
        *dst = ((value * 255.0).floor() as i32 as u32) & 0xFF;
    }
    Ok(0xFF00_0000 | channel[0] << 16 | channel[1] << 8 | channel[2])
}

fn required_color(value: &serde_json::Value, field: &str) -> Result<u32, String> {
    parse_rgb_color(
        value
            .get(field)
            .ok_or_else(|| format!("missing required `{field}` color"))?,
    )
}

fn required_unit_float(value: &serde_json::Value, field: &str) -> Result<f32, String> {
    let number = value
        .get(field)
        .and_then(serde_json::Value::as_f64)
        .ok_or_else(|| format!("missing or invalid `{field}` float"))? as f32;
    if !(0.0..=1.0).contains(&number) {
        return Err(format!("`{field}` must be in [0, 1]"));
    }
    Ok(number)
}

fn parse_item_tint_sources(
    values: &[serde_json::Value],
    grass_colormap: &Colormap,
) -> Result<Vec<ItemTintSource>, String> {
    values
        .iter()
        .map(|value| {
            let ty = value
                .get("type")
                .and_then(serde_json::Value::as_str)
                .map(strip_mc_prefix)
                .ok_or_else(|| "item tint source is missing a string `type`".to_string())?;
            match ty {
                "constant" => Ok(ItemTintSource::Constant(opaque(required_color(
                    value, "value",
                )?))),
                // Assets through 26.2: the `map_color` component this read left
                // the game in 26.3, so the tint is always its default.
                "map_color" => Ok(ItemTintSource::Constant(opaque(required_color(
                    value, "default",
                )?))),
                "grass" => Ok(ItemTintSource::Grass {
                    color: opaque(grass_colormap.rgb(
                        required_unit_float(value, "temperature")?,
                        required_unit_float(value, "downfall")?,
                    )),
                }),
                "dye" => Ok(ItemTintSource::Dye {
                    default: required_color(value, "default")?,
                }),
                "firework" => Ok(ItemTintSource::Firework {
                    default: required_color(value, "default")?,
                }),
                "potion" => Ok(ItemTintSource::Potion {
                    default: required_color(value, "default")?,
                }),
                "custom_model_data" => {
                    let index = match value.get("index") {
                        None => 0,
                        Some(index) => {
                            let index = index.as_i64().ok_or_else(|| {
                                "`index` must be a non-negative integer".to_string()
                            })?;
                            usize::try_from(index)
                                .map_err(|_| "`index` must be a non-negative integer".to_string())?
                        }
                    };
                    Ok(ItemTintSource::CustomModelData {
                        index,
                        default: required_color(value, "default")?,
                    })
                }
                "team" => Ok(ItemTintSource::Team {
                    default: required_color(value, "default")?,
                }),
                other => Err(format!("unsupported item tint source type `{other}`")),
            }
        })
        .collect()
}

/// The key `blockstates/(glow_)item_frame.json`'s model, with a `map` or
/// without, bakes under: its path behind a `#`, which no item definition's id
/// holds.
pub fn item_frame_model_key(glow: bool, map: bool) -> &'static str {
    match (glow, map) {
        (false, false) => "#block/item_frame",
        (false, true) => "#block/item_frame_map",
        (true, false) => "#block/glow_item_frame",
        (true, true) => "#block/glow_item_frame_map",
    }
}

pub fn bake_item_models(
    inputs: &ModelInputs,
    bundle: Option<&JsonBundle>,
    progress: Option<&LoadProgress>,
) -> BakedItemModels {
    let mut item_models: HashMap<String, BakedModel> = HashMap::new();
    let mut flat_item_textures: HashSet<String> = HashSet::new();
    let mut flat_keys: HashMap<String, Vec<Option<String>>> = HashMap::new();
    let mut flat_lights = HashMap::new();
    let mut gui_transforms: HashMap<String, DisplayTransform> = HashMap::new();
    let mut ground_transforms: HashMap<String, Mat4> = HashMap::new();
    let mut tint_sources: HashMap<String, Vec<ItemTintSource>> = HashMap::new();
    let mut trees = HashMap::new();
    let mut bundle_selections = HashSet::new();
    let grass_colormap = Colormap::from_content(inputs.grass_colormap.as_ref());
    let mut model_cache = ModelLoader::new(bundle);
    model_cache.models.insert(
        MISSING_MODEL.to_owned(),
        serde_json::from_str(MISSING_MODEL_JSON).ok(),
    );

    // TODO: a part whose model no pack has bakes nothing; vanilla swaps in
    // the missing model (`ModelDiscovery.getReferencedModel`).
    let mut bake = |name: &str, parts: &[ModelPart]| {
        let mut merged: Option<BakedModel> = None;
        let mut item_tints = Vec::new();
        // Vanilla applies each composite part's own display transforms. Pomme
        // merges the parts into one mesh, so it can apply only one; no vanilla
        // composite disagrees (beds share `block/template_bed`), so the first
        // part's wins and a disagreement is logged rather than modelled.
        let mut ground_transform: Option<Mat4> = None;
        let mut gui_transform: Option<DisplayTransform> = None;
        let mut gui_light: Option<GuiLight> = None;
        for part in parts {
            let resolved = resolve_model(&part.path, inputs, &mut model_cache);
            match ground_transform {
                None => ground_transform = Some(resolved.ground_transform),
                Some(existing) if existing.abs_diff_eq(resolved.ground_transform, 1.0e-6) => {}
                Some(_) => tracing::warn!(
                    "{name}: composite part {} has a different ground transform; using the first part's",
                    part.path
                ),
            }
            match gui_transform {
                None => gui_transform = Some(resolved.gui_transform),
                Some(existing) if existing == resolved.gui_transform => {}
                Some(_) => tracing::warn!(
                    "{name}: composite part {} has a different GUI transform; using the first part's",
                    part.path
                ),
            }
            match gui_light {
                None => gui_light = Some(resolved.gui_light),
                Some(existing) if existing == resolved.gui_light => {}
                Some(_) => tracing::warn!(
                    "{name}: composite part {} has a different GUI light; using the first part's",
                    part.path
                ),
            }
            // Checked when the definition decoded.
            let mut part_tints =
                parse_item_tint_sources(&part.tints, &grass_colormap).unwrap_or_default();
            if part_tints.is_empty() {
                let grass = grass_colormap.rgb(0.5, 1.0);
                part_tints = super::compat::item_tints(name, resolved.textures.values(), grass);
            }
            let tint_base = item_tints.len() as u32;
            // A generated flat item may have several layers. Vanilla assigns
            // tint index N to layerN, so keep every layer in order instead of
            // collapsing the item to layer0.
            if parts.len() == 1 && !resolved.has_shape() {
                let mut keys = Vec::new();
                for layer in 0..MAX_LAYERS {
                    let Some(value) = resolved.textures.get(&format!("layer{layer}")) else {
                        break;
                    };
                    let key = texture_to_name(value);
                    if let Some(key) = &key {
                        flat_item_textures.insert(key.clone());
                    }
                    keys.push(key);
                }
                if keys.iter().any(Option::is_some) {
                    flat_keys.insert(name.to_string(), keys);
                    if !resolved.layer_lights.is_empty() {
                        flat_lights.insert(name.to_string(), resolved.layer_lights);
                    }
                }
                item_tints.extend(part_tints);
                break;
            }
            let Some(mut baked) = bake_resolved_model(&resolved, 0, 0, false, Tint::None) else {
                continue;
            };
            for quad in &mut baked.quads {
                if let Some(index) = quad.tint_index {
                    quad.tint_index =
                        (index < part_tints.len() as u32).then_some(tint_base + index);
                }
            }
            item_tints.extend(part_tints);
            if let Some(m) = part.transform {
                for quad in &mut baked.quads {
                    for p in &mut quad.positions {
                        *p = m.transform_point3(Vec3::from_array(*p)).to_array();
                    }
                }
            }
            merged = Some(match merged.take() {
                None => baked,
                Some(mut model) => {
                    model.quads.extend(baked.quads);
                    model.is_full_cube = false;
                    model
                }
            });
        }
        if let Some(transform) = ground_transform {
            ground_transforms.insert(name.to_string(), transform);
        }
        let gui_transform = gui_transform.unwrap_or(DisplayTransform::IDENTITY);
        gui_transforms.insert(name.to_string(), gui_transform);
        if !item_tints.is_empty() {
            tint_sources.insert(name.to_string(), item_tints);
        }
        if let Some(mut baked) = merged {
            apply_gui_lambert(
                &mut baked.quads,
                gui_transform,
                gui_light.unwrap_or_default(),
            );
            inputs.glowing.add(&mut baked.quads);
            item_models.insert(name.to_string(), baked);
        }
    };

    let made = super::block_items::missing(bundle);
    let items = inputs.items.iter().map(|(id, content)| (id, Ok(content)));
    for (id, content) in items.chain(made.iter().map(|(id, made)| (id, Err(made)))) {
        LoadProgress::step(progress);
        let Some(item_name) = item_definition_key(id) else {
            continue;
        };
        let item_name = item_name.as_str();
        let contents = match content {
            Ok(content) => read_json(bundle, id, || Some(content)),
            Err(made) => Some(made.as_str().into()),
        };
        let Some(contents) = contents else {
            continue;
        };
        let Ok(mut json) = serde_json::from_str::<serde_json::Value>(&contents) else {
            continue;
        };
        let models = inputs.models.keys().filter_map(|id| {
            let path = id.path().strip_prefix("models/")?.strip_suffix(".json")?;
            Some(format!("{}:{path}", id.namespace()))
        });
        super::tag_models::add(&mut json, item_name, models);
        super::trim_models::add(&mut json, |model| {
            let id = AssetId::parse(model).resource_id("models", ".json").ok()?;
            let contents = read_json(bundle, &id, || inputs.models.get(&id))?;
            serde_json::from_str(&contents).ok()
        });
        super::crossbow_models::add(&mut json, |model| {
            let id = AssetId::parse(model).resource_id("models", ".json").ok()?;
            let contents = read_json(bundle, &id, || inputs.models.get(&id))?;
            serde_json::from_str(&contents).ok()
        });
        crate::world::calendar::add(&mut json, |model| {
            let id = AssetId::parse(model).resource_id("models", ".json").ok()?;
            let contents = read_json(bundle, &id, || inputs.models.get(&id))?;
            serde_json::from_str(&contents).ok()
        });
        crate::world::needles::add(&mut json, item_name, |model| {
            let id = AssetId::parse(model).resource_id("models", ".json").ok()?;
            let contents = read_json(bundle, &id, || inputs.models.get(&id))?;
            serde_json::from_str(&contents).ok()
        });

        // `ClientItemInfoLoader` drops a definition that doesn't decode, which
        // then draws the missing model.
        // TODO: its `ClientItem.Properties` (`hand_animation_on_swap`,
        // `swap_animation_scale`, `oversized_in_gui`).
        let tree = super::item_model::ItemModelTree::parse(item_name, &json).and_then(|tree| {
            tree.parts()
                .iter()
                .try_for_each(|part| {
                    parse_item_tint_sources(&part.tints, &grass_colormap).map(drop)
                })
                .map(|()| tree)
        });
        let mut tree = match tree {
            Ok(tree) => tree,
            Err(error) => {
                tracing::error!("Couldn't parse item definition '{item_name}': {error}");
                continue;
            }
        };
        for (key, parts) in tree.meshes() {
            if !parts.is_empty() {
                bake(&key, &parts);
            }
        }
        // The bundle's selected-item model composes these around the
        // selected stack at draw time.
        if let Some(layers) = tree.selected_bundle_layers() {
            for (front, parts) in [false, true].into_iter().zip(&layers) {
                if !parts.is_empty() {
                    bake(&selected_bundle_layer_key(item_name, front), parts);
                }
            }
            bundle_selections.insert(item_name.to_owned());
        }
        trees.insert(item_name.to_string(), tree);
    }

    bake(
        MISSING_ITEM,
        &[ModelPart {
            path: MISSING_MODEL.to_owned(),
            transform: None,
            tints: Vec::new(),
        }],
    );

    // Special renderers' meshes, with their display transforms from the
    // item's `base` model like any other item's.
    let mut register_special = |name: &str, base: &ResolvedModel, model: BakedModel| {
        item_models.insert(name.to_string(), model);
        gui_transforms.insert(name.to_string(), base.gui_transform);
        ground_transforms.insert(name.to_string(), base.ground_transform);
        flat_keys.remove(name);
    };

    let chest = resolve_model("item/template_chest", inputs, &mut model_cache);
    for (item, texture) in chest_items() {
        let model = bake_chest_item_model(texture, chest.gui_transform, chest.gui_light);
        register_special(item, &chest, model);
    }

    for kind in SkullKind::ALL {
        let name = kind.item_name();
        let texture = kind.texture();
        let texture = texture
            .path()
            .strip_prefix("textures/")
            .and_then(|path| path.strip_suffix(".png"))
            .unwrap_or_default();
        // The item's `base` in `items/<name>.json`.
        let base = if kind == SkullKind::Dragon {
            "item/dragon_head"
        } else {
            "item/template_skull"
        };
        let base = resolve_model(base, inputs, &mut model_cache);
        // `SkullSpecialRenderer`'s transformation: translate (0.5, 0, 0.5),
        // then 180 degrees about x.
        let item = Mat4::from_translation(Vec3::new(0.5, 0.0, 0.5)) * Mat4::from_rotation_x(PI);
        let model = bake_entity_item_model(
            &bake_skull_model(kind),
            item,
            texture,
            kind.texture_size(),
            base.gui_transform,
            base.gui_light,
        );
        register_special(name, &base, model);
    }

    // `ShieldSpecialRenderer` with its default transformation, scale
    // (1, -1, -1).
    // `banner_items` gives the stacks with patterns theirs.
    let shield = resolve_model("item/shield", inputs, &mut model_cache);
    let model = bake_entity_item_model(
        &bake_shield_model(),
        Mat4::from_scale(Vec3::new(1.0, -1.0, -1.0)),
        "entity/shield/shield_base_nopattern",
        (64, 64),
        shield.gui_transform,
        shield.gui_light,
    );
    register_special("shield", &shield, model);

    // `ShulkerBoxSpecialRenderer`, closed.
    let base = resolve_model("item/shulker_box", inputs, &mut model_cache);
    let shulker = bake_shulker_box_model().with_convention(ModelConvention::BlockYUp);
    let item = Mat4::from_translation(Vec3::new(0.5, 1.4995, 0.5))
        * Mat4::from_rotation_x(PI)
        * Mat4::from_scale(Vec3::splat(0.9995));
    for color in std::iter::once("").chain(DYE_COLOR_NAMES) {
        let (name, texture) = match color {
            "" => ("shulker_box".to_owned(), "shulker".to_owned()),
            color => (format!("{color}_shulker_box"), format!("shulker_{color}")),
        };
        let model = bake_entity_item_model(
            &shulker,
            item,
            &format!("entity/shulker/{texture}"),
            (64, 64),
            base.gui_transform,
            base.gui_light,
        );
        register_special(&name, &base, model);
    }

    // `BannerSpecialRenderer`: the pole and bar, then the flag in its dye.
    // `banner_items` adds the patterns of the stack.
    let base = resolve_model("item/template_banner", inputs, &mut model_cache);
    let [banner, _] = bake_banner_models();
    let item = Mat4::from_translation(Vec3::new(0.5, 0.0, 0.5))
        * Mat4::from_scale(Vec3::new(1.0, -1.0, -1.0) * (2.0 / 3.0));
    for (index, color) in DYE_COLOR_NAMES.iter().enumerate() {
        let part = |flag: bool, texture| {
            let mut part = banner.clone();
            for each in &mut part.parts {
                if (each.name == BANNER_FLAG) != flag {
                    each.cubes.clear();
                }
            }
            let size = (64, 64);
            bake_entity_item_model(
                &part,
                item,
                texture,
                size,
                base.gui_transform,
                base.gui_light,
            )
        };
        let mut model = part(false, "entity/banner/banner_base");
        let mut flag = part(true, "entity/banner/base");
        let [r, g, b, _] = dye_color_tint(index as u8).map(|c| (c * 255.0).round() as u32);
        for quad in &mut flag.quads {
            quad.tint_index = Some(0);
        }
        model.quads.append(&mut flag.quads);
        let name = format!("{color}_banner");
        register_special(&name, &base, model);
        let dye = ItemTintSource::Constant(opaque(r << 16 | g << 8 | b));
        tint_sources.insert(name, vec![dye]);
    }

    // `ConduitSpecialRenderer`, under the item's own translation.
    let conduit = resolve_model("item/conduit", inputs, &mut model_cache);
    let [shell, ..] = bake_conduit_models();
    let model = bake_entity_item_model(
        &shell,
        Mat4::from_translation(Vec3::splat(0.5)),
        "entity/conduit/base",
        (32, 16),
        conduit.gui_transform,
        conduit.gui_light,
    );
    register_special("conduit", &conduit, model);

    // `DecoratedPotSpecialRenderer` with the blank sides; `pot_item_variant`
    // gives the stacks with sherds theirs.
    let pot = resolve_model("item/decorated_pot", inputs, &mut model_cache);
    register_special(
        "decorated_pot",
        &pot,
        bake_decorated_pot_item_model(pot.gui_transform, pot.gui_light),
    );

    // `BlockStateDefinitions.getItemFrameFakeState`'s models, which
    // `ItemFrameRenderer` draws the frame with.
    for (glow, map) in [(false, false), (false, true), (true, false), (true, true)] {
        let key = item_frame_model_key(glow, map);
        let resolved = resolve_model(key.trim_start_matches('#'), inputs, &mut model_cache);
        if let Some(baked) = bake_resolved_model(&resolved, 0, 0, false, Tint::None) {
            item_models.insert(key.to_string(), baked);
        }
    }

    let files = inputs.models.keys().filter_map(|file| {
        let path = file.path().strip_prefix("models/")?;
        let path = path.strip_suffix(".json")?;
        Some(format!("{}:{path}", file.namespace()))
    });
    let parts = crate::world::kinetics::models();
    for id in crate::world::mimics::loose_models(files)
        .into_iter()
        .chain(parts)
    {
        let resolved = resolve_model(&id, inputs, &mut model_cache);
        if let Some(baked) = bake_resolved_model(&resolved, 0, 0, false, Tint::None) {
            item_models.insert(loose_model_key(&id), baked);
        }
    }

    for (item, picture) in super::pictures::all() {
        let item = item.to_str();
        let item = item.strip_prefix("minecraft:").unwrap_or(item);
        if let Some(transform) = gui_transforms.get(item).copied() {
            gui_transforms.insert(picture.to_owned(), transform);
        }
        if let Some(transform) = ground_transforms.get(item).copied() {
            ground_transforms.insert(picture.to_owned(), transform);
        }
        flat_item_textures.insert(picture.to_owned());
        flat_keys.insert(picture.to_owned(), vec![Some(picture.to_owned())]);
    }

    tracing::info!(
        "Baked {} item models, {} flat items, and registered {} generated-item textures",
        item_models.len(),
        flat_keys.len(),
        flat_item_textures.len()
    );
    BakedItemModels {
        models: item_models,
        generated_textures: flat_item_textures,
        flat_texture_keys: flat_keys,
        flat_lights,
        gui_transforms,
        ground_transforms,
        tint_sources,
        trees,
        bundle_selections,
        default_grass_color: opaque(grass_colormap.rgb(0.5, 1.0)),
    }
}

/// A special renderer's entity model as an item mesh: `model` under the
/// item's `transformation`, each face lit by its own normal as the GUI's item
/// lighting does.
fn bake_entity_item_model(
    model: &crate::renderer::entity_model::BakedEntityModel,
    item: Mat4,
    texture: &str,
    (tex_w, tex_h): (u32, u32),
    gui: DisplayTransform,
    gui_light: GuiLight,
) -> BakedModel {
    let (l0, l1) = gui_lights(gui_light);
    let transforms = model.compute_part_transforms(&PartAnim::default());
    let mut quads = Vec::new();
    for (part, transform) in model.parts.iter().zip(&transforms) {
        let to_item = item * *transform;
        for cube in &part.cubes {
            let center = to_item.transform_point3((cube.origin + cube.size * 0.5) / 16.0);
            for (corners, [u0, v0, u1, v1]) in cube_face_positions(cube, false)
                .iter()
                .zip(cube_face_uvs(cube))
            {
                let mut positions = corners.map(|p| to_item.transform_point3(Vec3::from(p)));
                let mut uvs = [[u1, v0], [u0, v0], [u0, v1], [u1, v1]]
                    .map(|[u, v]| [u / tex_w as f32, v / tex_h as f32]);
                let mut normal = (positions[1] - positions[0]).cross(positions[2] - positions[0]);
                // Item meshes cull back faces, so wind each face outward.
                let face_center = positions.iter().sum::<Vec3>() / 4.0;
                if normal.dot(face_center - center) < 0.0 {
                    positions.reverse();
                    uvs.reverse();
                    normal = -normal;
                }
                let n_gui = transform_gui_normal(normal.normalize().to_array(), gui);
                quads.push(BakedQuad {
                    positions: positions.map(|p| p.to_array()),
                    uvs,
                    texture: TextureId::intern(texture),
                    cullface: None,
                    tint: super::render_assets::Tint::None,
                    tint_index: None,
                    shade_light: lambert_shade(n_gui, l0, l1),
                    shade_face: None,
                    emission: 0,
                    ambient_occlusion: true,
                });
            }
        }
    }
    BakedModel {
        quads,
        is_full_cube: false,
        states: None,
    }
}

/// The mesh key of a decorated pot item with sherds: each side's pattern
/// name, back, left, right then front, or none. A pot with none is the
/// plain item's.
const POT_ITEM_VARIANT: &str = "decorated_pot#";

const POT_SIDE_TEXTURE: &str = "entity/decorated_pot/decorated_pot_side";

/// A side's pattern name, empty for none.
fn side_pattern(item: &pomme_item::ItemStack) -> String {
    item.as_present()
        .and_then(pottery_pattern)
        .map(|pattern| pattern.path().to_owned())
        .unwrap_or_default()
}

/// `DecoratedPotPatterns.registerWithDefaultAsset`'s texture for `pattern`.
fn pattern_texture(pattern: &str) -> String {
    format!("entity/decorated_pot/{pattern}_pottery_pattern")
}

/// `DecoratedPotSpecialRenderer`'s mesh for `decorations`, if it isn't the
/// plain pot's.
// TODO: a server's own patterns and `asset_id`s, which item drawing has no
// registries to read; each side takes its pattern's default asset.
pub fn pot_item_key(decorations: &PotDecorations) -> Option<String> {
    let patterns = decorations.sides.each_ref().map(side_pattern);
    patterns
        .iter()
        .any(|pattern| !pattern.is_empty())
        .then(|| format!("{POT_ITEM_VARIANT}{}", patterns.join(",")))
}

/// The pot item the mesh `name` is of, for what it shares with the plain
/// pot's.
pub fn pot_item_base(name: &str) -> &str {
    if name.starts_with(POT_ITEM_VARIANT) {
        "decorated_pot"
    } else {
        super::banner_items::base(name)
    }
}

/// Every pattern texture a pot item's sides may take.
pub static POT_PATTERN_TEXTURES: LazyLock<Vec<String>> = LazyLock::new(|| {
    DecoratedPotPatternKey::ALL
        .iter()
        .map(|pattern| pattern_texture(pattern.clone().into_ident().path()))
        .collect()
});

/// The plain pot mesh with the sides of the variant `key`: its last four
/// quads are the front, back, left and right sides.
pub fn pot_item_variant(plain: &BakedModel, key: &str) -> Option<BakedModel> {
    let patterns: Vec<_> = key.strip_prefix(POT_ITEM_VARIANT)?.split(',').collect();
    let [back, left, right, front] = patterns[..] else {
        return None;
    };
    let mut model = plain.clone();
    let sides = model.quads.len().checked_sub(4)?;
    for (quad, pattern) in model.quads[sides..]
        .iter_mut()
        .zip([front, back, left, right])
    {
        quad.texture = TextureId::intern(&if pattern.is_empty() {
            POT_SIDE_TEXTURE.to_owned()
        } else {
            pattern_texture(pattern)
        });
    }
    Some(model)
}

/// `DecoratedPotRenderer`'s model as an item mesh, untransformed: the base
/// parts in the base texture, the sides in the blank side's.
fn bake_decorated_pot_item_model(gui: DisplayTransform, gui_light: GuiLight) -> BakedModel {
    const BASE: &str = "entity/decorated_pot/decorated_pot_base";
    const SIDE: &str = POT_SIDE_TEXTURE;
    let (l0, l1) = gui_lights(gui_light);
    let model = bake_decorated_pot_model();
    let transforms = model.compute_part_transforms(&PartAnim::default());
    let mut quads = Vec::new();
    for (part, (&(start, count), transform)) in
        model.part_ranges.iter().zip(&transforms).enumerate()
    {
        let texture = TextureId::intern(if part < POT_BASE_PARTS { BASE } else { SIDE });
        let vertices = &model.vertices[start as usize..(start + count) as usize];
        for face in vertices.as_chunks::<6>().0 {
            // A face's triangles are corners 0, 1, 2 and 0, 2, 3.
            let corners = [face[0], face[1], face[2], face[5]];
            let mut positions =
                corners.map(|vertex| transform.transform_point3(Vec3::from(vertex.position)));
            let mut uvs = corners.map(|vertex| vertex.tex_coords.map(|uv| f32::from(uv) / 65535.0));
            let outward = transform.transform_vector3(Vec3::new(
                f32::from(face[0].normal[0]),
                f32::from(face[0].normal[1]),
                f32::from(face[0].normal[2]),
            ));
            let mut normal = (positions[1] - positions[0]).cross(positions[2] - positions[0]);
            // Item meshes cull back faces, so wind each face outward.
            if normal.dot(outward) < 0.0 {
                positions.reverse();
                uvs.reverse();
                normal = -normal;
            }
            let n_gui = transform_gui_normal(normal.normalize_or_zero().to_array(), gui);
            quads.push(BakedQuad {
                positions: positions.map(|p| p.to_array()),
                uvs,
                texture,
                cullface: None,
                tint: super::render_assets::Tint::None,
                tint_index: None,
                shade_light: lambert_shade(n_gui, l0, l1),
                shade_face: None,
                emission: 0,
                ambient_occlusion: true,
            });
        }
    }
    BakedModel {
        quads,
        is_full_cube: false,
        states: None,
    }
}

/// The chest items and their textures, as `items/<name>.json` has them.
fn chest_items() -> [(&'static str, &'static str); 11] {
    let christmas = "entity/chest/christmas";
    let normal = |texture| if is_christmas() { christmas } else { texture };
    [
        ("chest", normal("entity/chest/normal")),
        ("trapped_chest", normal("entity/chest/trapped")),
        ("ender_chest", "entity/chest/ender"),
        ("copper_chest", "entity/chest/copper"),
        ("exposed_copper_chest", "entity/chest/copper_exposed"),
        ("weathered_copper_chest", "entity/chest/copper_weathered"),
        ("oxidized_copper_chest", "entity/chest/copper_oxidized"),
        ("waxed_copper_chest", "entity/chest/copper"),
        ("waxed_exposed_copper_chest", "entity/chest/copper_exposed"),
        (
            "waxed_weathered_copper_chest",
            "entity/chest/copper_weathered",
        ),
        (
            "waxed_oxidized_copper_chest",
            "entity/chest/copper_oxidized",
        ),
    ]
}

fn bake_chest_item_model(tex: &str, gui: DisplayTransform, gui_light: GuiLight) -> BakedModel {
    let mut quads = Vec::new();
    let shades = vanilla_gui_face_shades(gui, gui_light);
    add_chest_cube(
        &mut quads,
        1.0 / 16.0,
        0.0,
        1.0 / 16.0,
        15.0 / 16.0,
        10.0 / 16.0,
        15.0 / 16.0,
        0.0,
        19.0,
        14.0,
        10.0,
        14.0,
        tex,
        shades,
    );
    add_chest_cube(
        &mut quads,
        1.0 / 16.0,
        9.0 / 16.0,
        1.0 / 16.0,
        15.0 / 16.0,
        14.0 / 16.0,
        15.0 / 16.0,
        0.0,
        0.0,
        14.0,
        5.0,
        14.0,
        tex,
        shades,
    );
    add_chest_cube(
        &mut quads,
        7.0 / 16.0,
        7.0 / 16.0,
        15.0 / 16.0,
        9.0 / 16.0,
        11.0 / 16.0,
        1.0,
        0.0,
        0.0,
        2.0,
        4.0,
        1.0,
        tex,
        shades,
    );
    BakedModel {
        quads,
        is_full_cube: false,
        states: None,
    }
}

fn items_3d_lights() -> ([f32; 3], [f32; 3]) {
    let pose = Mat4::from_scale(Vec3::new(1.0, -1.0, 1.0))
        * Mat4::from_rotation_y(1.0821041)
        * Mat4::from_rotation_x(3.2375858)
        * Mat4::from_rotation_y(-PI / 8.0)
        * Mat4::from_rotation_x(2.3561945);
    let transform = |x: f32, y: f32, z: f32| {
        pose.transform_vector3(Vec3::new(x, y, z).normalize())
            .to_array()
    };
    (transform(0.2, 1.0, -0.7), transform(-0.2, 1.0, 0.7))
}

fn items_flat_lights() -> ([f32; 3], [f32; 3]) {
    let pose = Mat4::from_rotation_y(-PI / 8.0) * Mat4::from_rotation_x(2.3561945);
    let transform = |x: f32, y: f32, z: f32| {
        pose.transform_vector3(Vec3::new(x, y, z).normalize())
            .to_array()
    };
    (transform(0.2, 1.0, -0.7), transform(-0.2, 1.0, 0.7))
}

fn gui_lights(gui_light: GuiLight) -> ([f32; 3], [f32; 3]) {
    match gui_light {
        GuiLight::Front => items_flat_lights(),
        GuiLight::Side => items_3d_lights(),
    }
}

fn lambert_shade(world_normal: [f32; 3], l0: [f32; 3], l1: [f32; 3]) -> f32 {
    let d0 = (l0[0] * world_normal[0] + l0[1] * world_normal[1] + l0[2] * world_normal[2]).max(0.0);
    let d1 = (l1[0] * world_normal[0] + l1[1] * world_normal[1] + l1[2] * world_normal[2]).max(0.0);
    ((d0 + d1) * 0.6 + 0.4).min(1.0)
}

fn transform_gui_normal(n_mesh: [f32; 3], display: DisplayTransform) -> [f32; 3] {
    // GuiItemAtlas applies (slot, -slot, slot) before ItemTransform. Vanilla's
    // PoseStack transforms normals by the inverse-transpose of that composed
    // pose, including each model's actual GUI rotation/scale.
    let pose = Mat4::from_scale(Vec3::new(1.0, -1.0, 1.0)) * display.to_matrix();
    let normal = Mat3::from_mat4(pose).inverse().transpose() * Vec3::from_array(n_mesh);
    normal.normalize_or_zero().to_array()
}

fn vanilla_gui_face_shades(display: DisplayTransform, gui_light: GuiLight) -> [f32; 6] {
    let (l0, l1) = gui_lights(gui_light);
    let normals = [
        [0.0, 1.0, 0.0],
        [0.0, -1.0, 0.0],
        [0.0, 0.0, -1.0],
        [0.0, 0.0, 1.0],
        [-1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
    ];
    let mut shades = [0.0; 6];
    for (i, &n) in normals.iter().enumerate() {
        shades[i] = lambert_shade(transform_gui_normal(n, display), l0, l1);
    }
    shades
}

/// The GUI's lambert, baked for `item_entity.vert`; held and dropped items
/// light by their normals instead (`item_entity_world.vert`).
fn apply_gui_lambert(quads: &mut [BakedQuad], display: DisplayTransform, gui_light: GuiLight) {
    let (l0, l1) = gui_lights(gui_light);
    for quad in quads {
        // ItemFeatureRenderer sends BakedQuad.direction() through the pose's
        // normal matrix. It does not apply BlockModelLighter's cardinal face
        // brightness in GUI rendering, so this replaces (rather than
        // multiplies) the terrain-oriented shade byte from bake_resolved_model.
        //
        // Not `quad.shade_face`: that is `None` for `shade: false` elements,
        // and `putBakedQuad` takes `direction()` regardless of `shade()`.
        let direction = direction_from_positions(&quad.positions).unwrap_or(Direction::Up);
        let n_mesh = direction.offset().map(|component| component as f32);
        let n_gui = transform_gui_normal(n_mesh, display);
        quad.shade_light = lambert_shade(n_gui, l0, l1);
    }
}

#[allow(clippy::too_many_arguments)]
fn add_chest_cube(
    quads: &mut Vec<BakedQuad>,
    x0: f32,
    y0: f32,
    z0: f32,
    x1: f32,
    y1: f32,
    z1: f32,
    u: f32,
    v: f32,
    w: f32,
    h: f32,
    d: f32,
    texture: &str,
    shades: [f32; 6],
) {
    const TEX_SIZE: f32 = 64.0;

    // Vanilla ModelPart.Cube names the z=min vertices `t*` and z=max
    // vertices `l*`, then builds faces in DOWN/UP/WEST/NORTH/EAST/SOUTH
    // order. Keep that layout exactly: chest items use the special entity
    // model rather than a normal block/item JSON mesh.
    let t0 = [x0, y0, z0];
    let t1 = [x1, y0, z0];
    let t2 = [x1, y1, z0];
    let t3 = [x0, y1, z0];
    let l0 = [x0, y0, z1];
    let l1 = [x1, y0, z1];
    let l2 = [x1, y1, z1];
    let l3 = [x0, y1, z1];

    let u0 = u;
    let u1 = u + d;
    let u2 = u + d + w;
    let u22 = u + d + w + w;
    let u3 = u + d + w + d;
    let u4 = u + d + w + d + w;
    let v0 = v;
    let v1 = v + d;
    let v2 = v + d + h;

    let face_specs = [
        FaceSpec {
            positions: [l1, l0, t0, t1],
            uv_pixels: [[u2, v0], [u1, v0], [u1, v1], [u2, v1]],
            shade: shades[1],
        },
        FaceSpec {
            positions: [t2, t3, l3, l2],
            uv_pixels: [[u22, v1], [u2, v1], [u2, v0], [u22, v0]],
            shade: shades[0],
        },
        FaceSpec {
            positions: [t0, l0, l3, t3],
            uv_pixels: [[u1, v1], [u0, v1], [u0, v2], [u1, v2]],
            shade: shades[4],
        },
        FaceSpec {
            positions: [t1, t0, t3, t2],
            uv_pixels: [[u2, v1], [u1, v1], [u1, v2], [u2, v2]],
            shade: shades[2],
        },
        FaceSpec {
            positions: [l1, t1, t2, l2],
            uv_pixels: [[u3, v1], [u2, v1], [u2, v2], [u3, v2]],
            shade: shades[5],
        },
        FaceSpec {
            positions: [l0, l1, l2, l3],
            uv_pixels: [[u4, v1], [u3, v1], [u3, v2], [u4, v2]],
            shade: shades[3],
        },
    ];

    for spec in face_specs {
        quads.push(BakedQuad {
            positions: spec.positions,
            uvs: spec
                .uv_pixels
                .map(|[u_px, v_px]| [u_px / TEX_SIZE, v_px / TEX_SIZE]),
            texture: TextureId::intern(texture),
            cullface: None,
            tint: super::render_assets::Tint::None,
            tint_index: None,
            shade_light: spec.shade,
            shade_face: None,
            emission: 0,
            ambient_occlusion: true,
        });
    }
}

struct FaceSpec {
    positions: [[f32; 3]; 4],
    uv_pixels: [[f32; 2]; 4],
    shade: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct ModelPart {
    pub(super) path: String,
    pub(super) transform: Option<Mat4>,
    pub(super) tints: Vec<serde_json::Value>,
}

/// An item-model node's `type`, without the `minecraft:` prefix.
pub(super) fn node_type(node: &serde_json::Value) -> Option<&str> {
    node.get("type")
        .and_then(|t| t.as_str())
        .map(strip_mc_prefix)
}

/// A select or condition node's `property`, without the `minecraft:` prefix.
pub(super) fn node_property(node: &serde_json::Value) -> Option<&str> {
    node.get("property")
        .and_then(serde_json::Value::as_str)
        .map(strip_mc_prefix)
}

/// The key a model that is no item's bakes under.
pub(crate) fn loose_model_key(id: &str) -> String {
    format!("#loose {id}")
}

/// The key the missing item model bakes under, drawn for an `item_model`
/// no pack defines (`ModelManager.getItemModel`); no item definition's id
/// starts with a `#`.
pub const MISSING_ITEM: &str = "#missing";

/// Vanilla `MissingCuboidModel.LOCATION`.
pub const MISSING_MODEL: &str = "builtin/missing";

/// Vanilla `MissingCuboidModel.missingModel`: a full cube with the missing
/// texture on every face, and no display transforms.
const MISSING_MODEL_JSON: &str = r##"{
    "textures": {"particle": "#missingno", "missingno": "missingno"},
    "elements": [{
        "from": [0, 0, 0],
        "to": [16, 16, 16],
        "faces": {
            "down": {"uv": [0, 0, 16, 16], "texture": "#missingno"},
            "up": {"uv": [0, 0, 16, 16], "texture": "#missingno"},
            "north": {"uv": [0, 0, 16, 16], "texture": "#missingno"},
            "south": {"uv": [0, 0, 16, 16], "texture": "#missingno"},
            "west": {"uv": [0, 0, 16, 16], "texture": "#missingno"},
            "east": {"uv": [0, 0, 16, 16], "texture": "#missingno"}
        }
    }]
}"##;

/// An item definition's key: its id (`assets/<namespace>/items/<path>.json`)
/// as `Identifier.toShortString` writes it, the path alone in `minecraft`.
pub fn item_definition_key(id: &ResourceId) -> Option<String> {
    let path = id.path().strip_prefix("items/")?.strip_suffix(".json")?;
    Some(
        crate::assets::AssetId {
            namespace: id.namespace(),
            path,
        }
        .canonical(),
    )
}

/// The item-model key the bundle's selected layers bake under: behind the
/// selected stack, or in front of it.
pub fn selected_bundle_layer_key(item_name: &str, front: bool) -> String {
    let side = if front { "front" } else { "back" };
    format!("__pomme_{item_name}_selected_{side}")
}

/// Vanilla `Transformation.compose` (Transformation.java:103): `translation ·
/// leftRotation · scale · rightRotation`, translation in block units. Pomme
/// currently supports the stock quaternion-array encoding. Other valid codec
/// forms are rejected by the caller instead of silently becoming identity.
pub(super) fn parse_item_transformation(json: &serde_json::Value) -> Option<Mat4> {
    let object = json.as_object()?;
    let quat = |key: &str| -> Option<Quat> {
        let Some(value) = object.get(key) else {
            return Some(Quat::IDENTITY);
        };
        let arr = value.as_array()?;
        if arr.len() != 4 {
            return None;
        }
        let get = |i: usize| arr.get(i)?.as_f64().map(|v| v as f32);
        Some(Quat::from_xyzw(get(0)?, get(1)?, get(2)?, get(3)?))
    };
    let vec3 = |key: &str, default: Vec3| {
        object.get(key).map_or(Some(default), |v| {
            v.as_array().and_then(|arr| {
                if arr.len() != 3 {
                    return None;
                }
                Some(Vec3::new(
                    arr[0].as_f64()? as f32,
                    arr[1].as_f64()? as f32,
                    arr[2].as_f64()? as f32,
                ))
            })
        })
    };
    Some(
        Mat4::from_translation(vec3("translation", Vec3::ZERO)?)
            * Mat4::from_quat(quat("left_rotation")?)
            * Mat4::from_scale(vec3("scale", Vec3::ONE)?)
            * Mat4::from_quat(quat("right_rotation")?),
    )
}

pub fn parse_vec3(value: &serde_json::Value, default: Vec3) -> Vec3 {
    let Some(arr) = value.as_array() else {
        return default;
    };
    let get = |i: usize| arr.get(i).and_then(|v| v.as_f64()).map(|v| v as f32);
    Vec3::new(
        get(0).unwrap_or(default.x),
        get(1).unwrap_or(default.y),
        get(2).unwrap_or(default.z),
    )
}

pub fn strip_mc_prefix(s: &str) -> &str {
    s.strip_prefix("minecraft:").unwrap_or(s)
}

fn for_each_blockstate(
    bundle: &JsonBundle,
    mut callback: impl FnMut(&str, &BlockstateFile) -> Option<()>,
) {
    // Vanilla BlockStateModelLoader instantiates each definition low-to-high,
    // replacing only states supplied by that layer. No native directory bypass.
    for (name, contents) in bundle.blockstates() {
        if let Ok(blockstate) = serde_json::from_str::<BlockstateFile>(contents) {
            callback(name, &blockstate);
        }
    }
}

fn extract_default_model_ref(blockstate: &BlockstateFile) -> Option<&ModelRef> {
    let refs = if let Some(variants) = &blockstate.variants {
        variants.get("").or_else(|| variants.values().next())?
    } else {
        &blockstate.multipart.as_ref()?.first()?.apply
    };
    refs.refs().first()
}

struct ResolvedModel {
    textures: HashMap<String, String>,
    elements: Vec<ElementDef>,
    /// Vanilla `BlockModel.getAmbientOcclusion`: the nearest model in the
    /// parent chain that sets it, else true.
    ambient_occlusion: bool,
    gui_transform: DisplayTransform,
    gui_light: GuiLight,
    ground_transform: Mat4,
    /// The least light of a flat item's layers; empty for none.
    layer_lights: Vec<LightLevels>,
    custom: CustomParts,
}

fn resolve_model(
    model_id: &str,
    inputs: &ModelInputs,
    cache: &mut ModelLoader<'_>,
) -> ResolvedModel {
    let mut texture_map: HashMap<String, String> = HashMap::new();
    let mut elements: Option<Vec<ElementDef>> = None;
    let mut gui_transform: Option<DisplayTransform> = None;
    let mut gui_light: Option<GuiLight> = None;
    let mut ground_transform: Option<Mat4> = None;
    let mut ambient_occlusion: Option<bool> = None;
    let mut current_id = model_id.to_string();
    let mut layer_lights: Option<Vec<LightLevels>> = None;
    let mut custom = Chain::default();

    for _ in 0..20 {
        let Some(model) = load_model(&current_id, inputs, cache) else {
            break;
        };

        for (key, value) in &model.textures {
            texture_map
                .entry(key.clone())
                .or_insert_with(|| value.clone());
        }

        if elements.is_none() {
            custom.visit(&current_id, &model.custom);
            if !custom.is_custom() && !model.elements.is_empty() {
                elements = Some(model.elements.clone());
            }
        }
        if gui_transform.is_none()
            && let Some(transform) = model.display.get("gui").and_then(parse_display_transform)
        {
            gui_transform = Some(transform);
        }
        if gui_light.is_none() {
            gui_light = model.gui_light;
        }
        if ambient_occlusion.is_none() {
            ambient_occlusion = model.ambientocclusion;
        }
        if layer_lights.is_none() {
            layer_lights = model.custom.layer_lights();
        }
        if ground_transform.is_none()
            && let Some(transform) = model
                .display
                .get("ground")
                .and_then(parse_display_transform)
        {
            ground_transform = Some(transform.to_matrix());
        }

        match &model.parent {
            Some(parent) => current_id = parent.clone(),
            None => break,
        }
    }

    let mut resolved_textures = HashMap::new();
    for (key, value) in &texture_map {
        resolved_textures.insert(key.clone(), resolve_ref(value, &texture_map, 0));
    }

    let custom = custom.resolve(&resolved_textures, inputs, cache);
    let mut resolved = ResolvedModel {
        textures: resolved_textures,
        elements: elements.unwrap_or_default(),
        ambient_occlusion: ambient_occlusion.unwrap_or(true),
        gui_transform: gui_transform.unwrap_or(DisplayTransform::IDENTITY),
        gui_light: gui_light.unwrap_or_default(),
        ground_transform: ground_transform.unwrap_or(Mat4::IDENTITY),
        layer_lights: layer_lights.unwrap_or_default(),
        custom,
    };
    if gui_transform.is_none()
        && let Some(transform) = resolved.part_gui_transform()
    {
        resolved.gui_transform = transform;
    }
    resolved
}

fn resolve_ref(value: &str, map: &HashMap<String, String>, depth: u32) -> String {
    if depth > 10 {
        return value.to_string();
    }
    if let Some(ref_name) = value.strip_prefix('#')
        && let Some(target) = map.get(ref_name)
    {
        return resolve_ref(target, map, depth + 1);
    }
    value.to_string()
}

fn load_model<'a>(
    model_id: &str,
    inputs: &ModelInputs,
    cache: &'a mut ModelLoader<'_>,
) -> Option<&'a ModelFile> {
    if !cache.models.contains_key(model_id) {
        let model = read_model(model_id, inputs, cache.bundle);
        cache.models.insert(model_id.to_string(), model);
    }
    cache.models.get(model_id)?.as_ref()
}

fn read_model(
    model_id: &str,
    inputs: &ModelInputs,
    bundle: Option<&JsonBundle>,
) -> Option<ModelFile> {
    let model_id = crate::compat::stand_in(model_id).unwrap_or(model_id);
    let id = AssetId::parse(model_id)
        .resource_id("models", ".json")
        .ok()?;
    let Some(contents) = read_json(bundle, &id, || inputs.models.get(&id)) else {
        return renamed_model(model_id);
    };
    match serde_json::from_str(&contents) {
        Ok(model) => Some(model),
        Err(error) => {
            // Vanilla rejects the model too, but it says so rather than going
            // quiet.
            tracing::warn!("{model_id}: model JSON is invalid ({error}); skipping");
            None
        }
    }
}

/// A vanilla model that older mods build on and later versions renamed.
fn renamed_model(model_id: &str) -> Option<ModelFile> {
    let (parent, slots): (&str, &[(&str, &str)]) = match strip_mc_prefix(model_id) {
        "block/chain" => ("block/iron_chain", &[]),
        "block/template_farmland" => (
            "block/template_cube_bottom_top_indented",
            &[("bottom", "#dirt"), ("side", "#dirt")],
        ),
        // Its images are gone too, so the export has them.
        "item/template_spawn_egg" => (
            "item/generated",
            &[
                ("layer0", "vanilla-1.20.1:item/spawn_egg"),
                ("layer1", "vanilla-1.20.1:item/spawn_egg_overlay"),
            ],
        ),
        _ => return None,
    };
    Some(ModelFile {
        parent: Some(parent.to_owned()),
        textures: slots
            .iter()
            .map(|&(slot, texture)| (slot.to_owned(), texture.to_owned()))
            .collect(),
        ..Default::default()
    })
}

/// Contents from the selected bundle, else the same source-pinned input.
fn read_json<'b, 'i>(
    bundle: Option<&'b JsonBundle>,
    id: &ResourceId,
    content: impl FnOnce() -> Option<&'i ResourceContent>,
) -> Option<std::borrow::Cow<'b, str>> {
    let asset_key = format!("{}/{}", id.namespace(), id.path());
    if let Some(contents) = bundle.and_then(|bundle| bundle.get(&asset_key)) {
        return Some(std::borrow::Cow::Borrowed(contents));
    }
    read_model_json(content()?).map(std::borrow::Cow::Owned)
}

fn texture_to_name(texture_ref: &str) -> Option<String> {
    if texture_ref.starts_with('#') {
        return None;
    }
    let id = AssetId::parse(texture_ref);
    if id.namespace == "minecraft" {
        if let Some(block_path) = id.path.strip_prefix("block/") {
            Some(block_path.to_string())
        } else if id.path.starts_with("item/")
            || id.path.starts_with("entity/")
            || id.path.starts_with("particle/")
        {
            Some(id.path.to_string())
        } else {
            Some(format!("minecraft:{}", id.path))
        }
    } else {
        Some(id.canonical())
    }
}

fn resolve_face_texture<'a>(
    reference: &str,
    textures: &'a HashMap<String, String>,
) -> Option<&'a str> {
    let slot = reference.strip_prefix('#').unwrap_or(reference);
    textures.get(slot).map(String::as_str)
}

fn bake_resolved_model(
    resolved: &ResolvedModel,
    rot_x: i32,
    rot_y: i32,
    uvlock: bool,
    tint: super::render_assets::Tint,
) -> Option<BakedModel> {
    bake_turned_model(resolved, model_turn(rot_x, rot_y, 0), uvlock, tint)
}

/// The rotation of a blockstate's angles; the third, a mod's own, turns first.
fn model_turn(rot_x: i32, rot_y: i32, rot_z: i32) -> Option<Mat3> {
    let first = Mat3::from_rotation_z(-FRAC_PI_2 * (rot_z.rem_euclid(360) / 90) as f32);
    let first = Mat3::from_cols_array(&first.to_cols_array().map(f32::round));
    (rot_x != 0 || rot_y != 0 || rot_z != 0).then(|| model_rotation(rot_x, rot_y) * first)
}

fn bake_turned_model(
    resolved: &ResolvedModel,
    rotation: Option<Mat3>,
    uvlock: bool,
    tint: super::render_assets::Tint,
) -> Option<BakedModel> {
    let mut quads = Vec::new();
    let states = custom::bake_states(resolved, rotation, tint).map(Arc::new);
    quads.extend(states.iter().flat_map(|states| states.quads(None)));
    custom::bake_mesh(resolved, rotation, &mut quads);
    for part in &resolved.custom.models {
        if let Some(mut part) = bake_turned_model(part, rotation, uvlock, tint) {
            // The game asks the whole model, not its parts.
            for quad in &mut part.quads {
                quad.ambient_occlusion = resolved.ambient_occlusion;
            }
            quads.extend(part.quads);
        }
    }

    for element in &resolved.elements {
        let from = [
            element.from[0] / 16.0,
            element.from[1] / 16.0,
            element.from[2] / 16.0,
        ];
        let to = [
            element.to[0] / 16.0,
            element.to[1] / 16.0,
            element.to[2] / 16.0,
        ];

        for (face_name, face_def) in &element.faces {
            let Some(dir) = Direction::from_str(face_name) else {
                continue;
            };

            let Some(texture_ref) = resolve_face_texture(&face_def.texture, &resolved.textures)
            else {
                continue;
            };
            let Some(texture_name) = texture_to_name(texture_ref) else {
                continue;
            };

            let positions = face_positions(dir, from, to);
            let mut uvs = face_uvs(dir, from, to, face_def.uv.as_ref(), face_def.rotation);
            if uvlock && let Some(rotation) = rotation {
                lock_uvs(&mut uvs, rotation, dir);
            }

            let mut positions = apply_element_rotation(positions, &element.rotation);

            let mut cullface = face_def.cullface.as_deref().and_then(Direction::from_str);
            let quad_tint = if face_def.tint_index.is_some() {
                tint
            } else {
                super::render_assets::Tint::None
            };

            if let Some(rotation) = rotation {
                positions = rotate_positions(positions, rotation);
                cullface = cullface.map(|d| rotate_direction(d, rotation));
            }
            if element.rotation.is_none()
                && let Some(facing) = direction_from_positions(&positions)
            {
                recalculate_winding(&mut positions, &mut uvs, facing);
            }

            // Vanilla `FaceBakery.bakeQuad`: the shade direction is the
            // rotated quad's nearest cardinal, `UP` for a degenerate quad.
            let shade_face = element.shade.then(|| {
                let name = element.shade_direction_override.as_deref();
                name.and_then(Direction::from_str)
                    .or_else(|| direction_from_positions(&positions))
                    .unwrap_or(Direction::Up)
            });

            quads.push(BakedQuad {
                positions,
                uvs,
                texture: TextureId::intern(&texture_name),
                cullface,
                tint: quad_tint,
                tint_index: face_def
                    .tint_index
                    .and_then(|index| u32::try_from(index).ok()),
                shade_light: shade_face.map_or(1.0, |face| face.shade_light()),
                shade_face,
                emission: element.light(face_def).0,
                ambient_occlusion: resolved.ambient_occlusion,
            });
        }
    }

    if quads.is_empty() && states.is_none() {
        return None;
    }

    Some(BakedModel {
        is_full_cube: check_full_cube(&quads),
        quads,
        states,
    })
}

fn check_full_cube(quads: &[BakedQuad]) -> bool {
    if quads.len() != 6 {
        return false;
    }
    let mut dirs = [false; 6];
    for q in quads {
        match q.cullface {
            Some(Direction::Down) => dirs[0] = true,
            Some(Direction::Up) => dirs[1] = true,
            Some(Direction::North) => dirs[2] = true,
            Some(Direction::South) => dirs[3] = true,
            Some(Direction::West) => dirs[4] = true,
            Some(Direction::East) => dirs[5] = true,
            None => return false,
        }
    }
    dirs.iter().all(|&d| d)
}

/// Vanilla `FaceInfo`: the per-face vertex order all the UV rules are defined
/// against. Every face winds CCW viewed from outside, which the chunk
/// pipeline's backface culling needs.
pub(crate) fn face_positions(dir: Direction, from: [f32; 3], to: [f32; 3]) -> [[f32; 3]; 4] {
    let [x0, y0, z0] = from;
    let [x1, y1, z1] = to;
    match dir {
        Direction::Down => [[x0, y0, z1], [x0, y0, z0], [x1, y0, z0], [x1, y0, z1]],
        Direction::Up => [[x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]],
        Direction::North => [[x1, y1, z0], [x1, y0, z0], [x0, y0, z0], [x0, y1, z0]],
        Direction::South => [[x0, y1, z1], [x0, y0, z1], [x1, y0, z1], [x1, y1, z1]],
        Direction::West => [[x0, y1, z0], [x0, y0, z0], [x0, y0, z1], [x0, y1, z1]],
        Direction::East => [[x1, y1, z1], [x1, y0, z1], [x1, y0, z0], [x1, y1, z0]],
    }
}

pub(crate) fn face_uvs(
    dir: Direction,
    from: [f32; 3],
    to: [f32; 3],
    explicit_uv: Option<&[f32; 4]>,
    rotation: Option<i32>,
) -> [[f32; 2]; 4] {
    // Vanilla `FaceBakery.defaultFaceUV`, normalized to 0..1: some faces
    // sample a window reflected about the texture center.
    let (u1, v1, u2, v2) = if let Some(uv) = explicit_uv {
        (uv[0] / 16.0, uv[1] / 16.0, uv[2] / 16.0, uv[3] / 16.0)
    } else {
        match dir {
            Direction::Down => (from[0], 1.0 - to[2], to[0], 1.0 - from[2]),
            Direction::Up => (from[0], from[2], to[0], to[2]),
            Direction::North => (1.0 - to[0], 1.0 - to[1], 1.0 - from[0], 1.0 - from[1]),
            Direction::South => (from[0], 1.0 - to[1], to[0], 1.0 - from[1]),
            Direction::West => (from[2], 1.0 - to[1], to[2], 1.0 - from[1]),
            Direction::East => (1.0 - to[2], 1.0 - to[1], 1.0 - from[2], 1.0 - from[1]),
        }
    };

    // Vanilla `CuboidFace.UVs` corner cycle, identical for every face (the
    // per-face variation lives in `face_positions`' vertex order).
    // `Quadrant.rotateVertexIndex` shifts each vertex forward through the
    // cycle, spinning the texture clockwise per 90 degrees viewed from
    // outside the block.
    let cycle = [[u1, v1], [u1, v2], [u2, v2], [u2, v1]];
    let shift = rotation.map_or(0, |r| {
        if r % 90 != 0 {
            // Vanilla `Quadrant.parseJson` rejects the whole model instead.
            tracing::warn!("face uv rotation {r} is not a multiple of 90, truncating");
        }
        r.rem_euclid(360) / 90
    }) as usize;
    std::array::from_fn(|i| cycle[(i + shift) % 4])
}

fn apply_element_rotation(
    mut positions: [[f32; 3]; 4],
    rotation: &Option<ElementRotation>,
) -> [[f32; 3]; 4] {
    let Some(rot) = rotation else {
        return positions;
    };

    let origin = [
        rot.origin[0] / 16.0,
        rot.origin[1] / 16.0,
        rot.origin[2] / 16.0,
    ];
    let angle_rad = rot.angle.to_radians();
    let cos = angle_rad.cos();
    let sin = angle_rad.sin();

    // Vanilla `CuboidRotation.computeRescale` uses the reciprocal of each
    // transformed basis vector's largest absolute component. For a single-axis
    // rotation, that leaves the rotation axis unchanged and gives both
    // perpendicular axes the same compensating scale.
    let scale = if rot.rescale {
        1.0 / cos.abs().max(sin.abs())
    } else {
        1.0
    };
    let [sx, sy, sz] = match rot.axis.as_str() {
        "x" => [1.0, scale, scale],
        "y" => [scale, 1.0, scale],
        "z" => [scale, scale, 1.0],
        _ => [1.0; 3],
    };

    for pos in &mut positions {
        let dx = pos[0] - origin[0];
        let dy = pos[1] - origin[1];
        let dz = pos[2] - origin[2];

        let (nx, ny, nz) = match rot.axis.as_str() {
            "x" => (dx, cos * dy - sin * dz, sin * dy + cos * dz),
            "y" => (cos * dx + sin * dz, dy, -sin * dx + cos * dz),
            "z" => (cos * dx - sin * dy, sin * dx + cos * dy, dz),
            _ => (dx, dy, dz),
        };

        pos[0] = origin[0] + nx * sx;
        pos[1] = origin[1] + ny * sy;
        pos[2] = origin[2] + nz * sz;
    }

    positions
}

/// The quad's winding normal, or `None` when it is degenerate.
pub(crate) fn quad_normal(positions: &[[f32; 3]; 4]) -> Option<Vec3> {
    let p0 = Vec3::from_array(positions[0]);
    let p1 = Vec3::from_array(positions[1]);
    let p2 = Vec3::from_array(positions[2]);
    (p1 - p0).cross(p2 - p0).try_normalize()
}

/// Vanilla `FaceBakery.findClosestDirection`: the cardinal with the largest
/// positive dot product, first in `Direction` order on a tie; `None` when the
/// normal points nowhere.
pub(crate) fn nearest_cardinal_direction(normal: Vec3) -> Option<Direction> {
    let mut best = None;
    let mut closest_product = 0.0f32;
    for candidate in [
        Direction::Down,
        Direction::Up,
        Direction::North,
        Direction::South,
        Direction::West,
        Direction::East,
    ] {
        let product = normal.dot(Vec3::from_array(candidate.offset().map(|v| v as f32)));
        if product >= 0.0 && product > closest_product {
            closest_product = product;
            best = Some(candidate);
        }
    }
    best
}

pub(crate) fn direction_from_positions(positions: &[[f32; 3]; 4]) -> Option<Direction> {
    nearest_cardinal_direction(quad_normal(positions)?)
}

/// A quad's smallest and largest corner coordinates, per axis.
pub(crate) fn quad_bounds(positions: &[[f32; 3]; 4]) -> ([f32; 3], [f32; 3]) {
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    for p in positions {
        for i in 0..3 {
            min[i] = min[i].min(p[i]);
            max[i] = max[i].max(p[i]);
        }
    }
    (min, max)
}

/// Vanilla `FaceBakery.recalculateWinding`: a rotated face's corners (and
/// their uvs) back in `facing`'s vertex order, which per-vertex lighting
/// relies on.
fn recalculate_winding(positions: &mut [[f32; 3]; 4], uvs: &mut [[f32; 2]; 4], facing: Direction) {
    let (min, max) = quad_bounds(positions);
    let target = face_positions(facing, min, max);
    for (vertex, &corner) in target.iter().enumerate() {
        let Some(found) = (vertex..4).find(|&i| positions[i] == corner) else {
            return;
        };
        positions.swap(vertex, found);
        uvs.swap(vertex, found);
    }
}

/// Vanilla `Quadrant.fromXYAngles(x, y).transformation()`, X first, each
/// quarter turn -90 degrees. Rounded, as the group's matrices are exact, so
/// corners on the block's edge stay on it.
fn model_rotation(rot_x: i32, rot_y: i32) -> Mat3 {
    let angle = |degrees: i32| -FRAC_PI_2 * (degrees.rem_euclid(360) / 90) as f32;
    let matrix = Mat3::from_rotation_y(angle(rot_y)) * Mat3::from_rotation_x(angle(rot_x));
    Mat3::from_cols_array(&matrix.to_cols_array().map(f32::round))
}

/// Vanilla `Direction.rotate`.
fn rotate_direction(direction: Direction, rotation: Mat3) -> Direction {
    let [x, y, z] = direction.offset().map(|c| c as f32);
    Direction::approximate_nearest((rotation * Vec3::new(x, y, z)).as_dvec3())
}

/// Vanilla `BlockMath.VANILLA_UV_TRANSFORM_LOCAL_TO_GLOBAL`.
fn uv_local_to_global(face: Direction) -> Mat3 {
    match face {
        Direction::South => Mat3::IDENTITY,
        Direction::East => Mat3::from_quat(Quat::from_rotation_y(FRAC_PI_2)),
        Direction::West => Mat3::from_quat(Quat::from_rotation_y(-FRAC_PI_2)),
        Direction::North => Mat3::from_quat(Quat::from_rotation_y(PI)),
        Direction::Up => Mat3::from_quat(Quat::from_rotation_x(-FRAC_PI_2)),
        Direction::Down => Mat3::from_quat(Quat::from_rotation_x(FRAC_PI_2)),
    }
}

/// Vanilla `uvlock`: `FaceBakery.bakeVertex` moves each UV through the
/// inverse of `BlockMath.getFaceTransformation`, keeping the texture aligned
/// to the world as the model turns.
fn lock_uvs(uvs: &mut [[f32; 2]; 4], rotation: Mat3, face: Direction) {
    let face_action = rotation * uv_local_to_global(face);
    let normal = face_action * Vec3::Z;
    let new_side = Direction::approximate_nearest(normal.as_dvec3());
    let uv_transform = (uv_local_to_global(new_side).inverse() * face_action).inverse();
    for uv in uvs {
        let moved = uv_transform * Vec3::new(uv[0] - 0.5, uv[1] - 0.5, 0.0);
        *uv = [moved.x + 0.5, moved.y + 0.5];
    }
}

/// A blockstate's rotation about the block centre.
fn rotate_positions(positions: [[f32; 3]; 4], rotation: Mat3) -> [[f32; 3]; 4] {
    positions.map(|p| (rotation * (Vec3::from(p) - 0.5) + 0.5).to_array())
}

fn build_face_textures(
    block_name: &str,
    textures: &HashMap<String, String>,
) -> Option<FaceTextures> {
    let mut faces = face_textures_base(block_name, textures)?;
    faces.particle = textures.get("particle").and_then(|v| texture_to_name(v));
    Some(faces)
}

fn face_textures_base(
    block_name: &str,
    textures: &HashMap<String, String>,
) -> Option<FaceTextures> {
    let get = |key: &str| -> Option<String> { textures.get(key).and_then(|v| texture_to_name(v)) };

    let (up, down, north, south, east, west) = (
        get("up"),
        get("down"),
        get("north"),
        get("south"),
        get("east"),
        get("west"),
    );

    let tint = determine_tint(block_name, 0, textures.get("particle").map(String::as_str));

    if let (Some(up), Some(down), Some(north), Some(south), Some(east), Some(west)) =
        (up, down, north, south, east, west)
    {
        let (side_overlay, tint) = if block_name == "grass_block" {
            (Some("grass_block_side_overlay"), Tint::Grass)
        } else {
            (None, tint)
        };
        return Some(FaceTextures::new(
            &up,
            &down,
            &north,
            &south,
            &east,
            &west,
            side_overlay,
            tint,
        ));
    }

    if let Some(all) = get("all") {
        return Some(FaceTextures::uniform(&all, tint));
    }

    if let (Some(end), Some(side)) = (get("end"), get("side")) {
        return Some(FaceTextures::new(
            &end,
            &end,
            &side,
            &side,
            &side,
            &side,
            None,
            Tint::None,
        ));
    }

    if let (Some(top), Some(side)) = (get("top"), get("side")) {
        let bottom = get("bottom").unwrap_or_else(|| top.clone());
        return Some(FaceTextures::new(
            &top, &bottom, &side, &side, &side, &side, None, tint,
        ));
    }

    if let Some(cross) = get("cross") {
        return Some(FaceTextures::uniform(&cross, tint));
    }

    if let (Some(front), Some(side)) = (get("front"), get("side")) {
        let top = get("top")
            .or_else(|| get("end"))
            .unwrap_or_else(|| side.clone());
        let bottom = get("bottom").unwrap_or_else(|| top.clone());
        return Some(FaceTextures::new(
            &top,
            &bottom,
            &front,
            &side,
            &side,
            &side,
            None,
            Tint::None,
        ));
    }

    if let Some(p) = get("particle") {
        return Some(FaceTextures::uniform(&p, tint));
    }

    None
}

fn apply_block_tints(model: &mut BakedModel, block_name: &str) {
    let states = model.states.as_mut().and_then(Arc::get_mut);
    let parts = states.map(|states| states.parts.iter_mut());
    let quads = parts.into_iter().flatten().flat_map(|(_, quads)| quads);
    for quad in model.quads.iter_mut().chain(quads) {
        quad.tint = quad.tint_index.map_or(Tint::None, |index| {
            determine_tint(block_name, index, Some(quad.texture.name()))
        });
    }
    // One alone may have a colour of its own.
    if let Some(states) = &model.states {
        model.quads = states.quads(None);
    }
}

/// Vanilla 26.2 `BlockColors.createDefault`, indexed by model `tintindex`.
///
/// Most blocks use layer 0. Pink petals and wildflowers intentionally register
/// a blank layer 0 and grass on layer 1, so tint selection must be per quad.
pub(crate) fn determine_tint(block_name: &str, tint_index: u32, texture: Option<&str>) -> Tint {
    match (block_name, tint_index) {
        ("redstone_wire", 0) => Tint::Redstone,

        ("large_fern" | "tall_grass", 0) => Tint::DoubleGrass,
        ("fern" | "short_grass" | "potted_fern" | "bush" | "grass_block" | "sugar_cane", 0) => {
            Tint::Grass
        }
        ("pink_petals" | "wildflowers", 1) => Tint::Grass,

        ("spruce_leaves", 0) => Tint::Constant(0x619961),
        ("birch_leaves", 0) => crate::world::seasons::birch_tint(),
        (
            "oak_leaves" | "jungle_leaves" | "acacia_leaves" | "dark_oak_leaves" | "vine"
            | "mangrove_leaves",
            0,
        ) => Tint::Foliage,
        ("leaf_litter", 0) => Tint::DryFoliage,

        ("water_cauldron", 0 | 1) => Tint::Water,
        ("attached_melon_stem" | "attached_pumpkin_stem", 0) => Tint::Constant(0xE0C71C),
        ("melon_stem" | "pumpkin_stem", 0) => Tint::Stem,
        ("lily_pad", 0) => Tint::Constant(0x208030),

        _ => super::compat::tint(block_name, tint_index, texture),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn booleans_may_be_quoted() {
        let model: ModelFile = serde_json::from_str(
            r#"{"ambientocclusion":"false","elements":[{"from":[0,0,0],"to":[1,1,1],"shade":"False"}]}"#,
        )
        .unwrap();
        assert_eq!(model.ambientocclusion, Some(false));
        assert!(!model.elements[0].shade);
        let plain: ModelFile = serde_json::from_str(r#"{"ambientocclusion":true}"#).unwrap();
        assert_eq!(plain.ambientocclusion, Some(true));
    }

    fn weighted(weights: &[u32]) -> WeightedModels {
        let model = || {
            Arc::new(BakedModel {
                quads: Vec::new(),
                is_full_cube: true,
                states: None,
            })
        };
        WeightedModels::new(weights.iter().map(|&weight| (model(), weight)).collect()).unwrap()
    }

    fn picked_index(models: &WeightedModels, random: &mut crate::util::JavaRandom) -> usize {
        let picked = models.pick(random);
        models
            .models()
            .position(|model| std::ptr::eq(model, picked))
            .unwrap()
    }

    #[test]
    fn weighted_models_pick_as_java_random_does() {
        // Seeds and draws from `java.util.Random` on the JVM.
        let four = weighted(&[1, 1, 1, 1]);
        assert_eq!(
            picked_index(&four, &mut crate::util::JavaRandom::new(2_402_721)),
            3
        );
        assert_eq!(
            picked_index(
                &four,
                &mut crate::util::JavaRandom::new(133_226_188_124_491)
            ),
            1
        );
        // nextLong reseeds each multipart case: nextInt(7) = 6 lands in the
        // last entry of 1 + 4 + 2.
        let mut random = crate::util::JavaRandom::new(132_190_812_565_532);
        let seed = random.next_long();
        assert_eq!(seed, -8_168_169_770_280_528_905);
        random.set_seed(seed);
        assert_eq!(picked_index(&weighted(&[1, 4, 2]), &mut random), 2);
    }

    fn parse_tints(values: &[serde_json::Value]) -> Result<Vec<ItemTintSource>, String> {
        parse_item_tint_sources(values, &Colormap::fallback())
    }

    const DIRS: [Direction; 6] = [
        Direction::Down,
        Direction::Up,
        Direction::North,
        Direction::South,
        Direction::West,
        Direction::East,
    ];

    /// The (right, up) axes of each face viewed from outside the block:
    /// sky-up for the sides, and vanilla's map orientation for up/down.
    /// `right x up` is the outward normal.
    fn face_axes(dir: Direction) -> (Vec3, Vec3) {
        match dir {
            Direction::Down => (Vec3::X, Vec3::Z),
            Direction::Up => (Vec3::X, Vec3::NEG_Z),
            Direction::North => (Vec3::NEG_X, Vec3::Y),
            Direction::South => (Vec3::X, Vec3::Y),
            Direction::West => (Vec3::Z, Vec3::Y),
            Direction::East => (Vec3::NEG_Z, Vec3::Y),
        }
    }

    /// Quads must stay CCW viewed from outside for backface culling.
    #[test]
    fn face_winding_is_ccw_from_outside() {
        for dir in DIRS {
            let p = face_positions(dir, [0.0; 3], [1.0; 3]).map(Vec3::from_array);
            let normal = (p[1] - p[0]).cross(p[2] - p[0]);
            let outward = Vec3::from_array(dir.offset().map(|c| c as f32));
            assert!(normal.dot(outward) > 0.0, "{dir:?} winds the wrong way");
            assert_eq!(
                direction_from_positions(&p.map(|position| position.to_array())),
                Some(dir)
            );
        }
    }

    #[test]
    fn items_3d_lights_match_vanilla_pose_order() {
        let (light0, light1) = items_3d_lights();
        let expected = [
            (light0, [-0.9334393, -0.26269472, -0.24430019]),
            (light1, [-0.10357136, -0.97660685, 0.18844643]),
        ];
        for (actual, expected) in expected {
            for (actual, expected) in actual.into_iter().zip(expected) {
                assert!(
                    (actual - expected).abs() < 1.0e-6,
                    "expected {expected}, got {actual}"
                );
            }
        }
    }

    #[test]
    fn items_flat_lights_match_vanilla_pose_order() {
        let (light0, light1) = items_flat_lights();
        let expected = [
            (light0, [-0.222519, -0.17149863, 0.9597257]),
            (light1, [-0.21501213, -0.97182524, 0.0965678]),
        ];
        for (actual, expected) in expected {
            for (actual, expected) in actual.into_iter().zip(expected) {
                assert!(
                    (actual - expected).abs() < 1.0e-6,
                    "expected {expected}, got {actual}"
                );
            }
        }
    }

    #[test]
    fn gui_face_shades_include_vanilla_atlas_y_flip() {
        let block = vanilla_gui_face_shades(gui_transform(225.0), GuiLight::Side);
        let chest = vanilla_gui_face_shades(gui_transform(45.0), GuiLight::Side);
        let expected_block = [1.0, 0.4, 0.4, 1.0, 0.49398834, 0.6505372];
        let expected_chest = [1.0, 0.4, 1.0, 0.4, 0.6505372, 0.49398834];
        for (actual, expected) in block.into_iter().zip(expected_block) {
            assert!(
                (actual - expected).abs() < 1.0e-6,
                "expected {expected}, got {actual}"
            );
        }
        for (actual, expected) in chest.into_iter().zip(expected_chest) {
            assert!(
                (actual - expected).abs() < 1.0e-6,
                "expected {expected}, got {actual}"
            );
        }
    }

    #[test]
    fn gui_face_shades_follow_model_display_transform() {
        let fence = vanilla_gui_face_shades(gui_transform(135.0), GuiLight::Side);
        let expected = [1.0, 0.4, 0.65053713, 0.49398836, 0.4, 1.0];
        for (actual, expected) in fence.into_iter().zip(expected) {
            assert!(
                (actual - expected).abs() < 1.0e-6,
                "expected {expected}, got {actual}"
            );
        }
    }

    #[test]
    fn gui_lambert_replaces_terrain_cardinal_shade() {
        let mut quad = BakedQuad {
            positions: face_positions(Direction::Up, [0.0; 3], [1.0; 3]),
            uvs: [[0.0; 2]; 4],
            texture: TextureId::intern("block/stone"),
            cullface: None,
            tint: Tint::None,
            tint_index: None,
            shade_light: 0.25,
            shade_face: Some(Direction::Up),
            emission: 0,
            ambient_occlusion: true,
        };
        apply_gui_lambert(
            std::slice::from_mut(&mut quad),
            gui_transform(225.0),
            GuiLight::Side,
        );
        assert!((quad.shade_light - 1.0).abs() < 1.0e-6);
    }

    #[test]
    fn chest_body_faces_match_vanilla_modelpart_cube() {
        let model =
            bake_chest_item_model("entity/chest/normal", gui_transform(45.0), GuiLight::Side);
        assert_eq!(model.quads.len(), 18);

        let x0 = 1.0 / 16.0;
        let x1 = 15.0 / 16.0;
        let y0 = 0.0;
        let y1 = 10.0 / 16.0;
        let z0 = 1.0 / 16.0;
        let z1 = 15.0 / 16.0;
        let t0 = [x0, y0, z0];
        let t1 = [x1, y0, z0];
        let t2 = [x1, y1, z0];
        let t3 = [x0, y1, z0];
        let l0 = [x0, y0, z1];
        let l1 = [x1, y0, z1];
        let l2 = [x1, y1, z1];
        let l3 = [x0, y1, z1];

        let expected = [
            (
                [l1, l0, t0, t1],
                [[28.0, 19.0], [14.0, 19.0], [14.0, 33.0], [28.0, 33.0]],
            ),
            (
                [t2, t3, l3, l2],
                [[42.0, 33.0], [28.0, 33.0], [28.0, 19.0], [42.0, 19.0]],
            ),
            (
                [t0, l0, l3, t3],
                [[14.0, 33.0], [0.0, 33.0], [0.0, 43.0], [14.0, 43.0]],
            ),
            (
                [t1, t0, t3, t2],
                [[28.0, 33.0], [14.0, 33.0], [14.0, 43.0], [28.0, 43.0]],
            ),
            (
                [l1, t1, t2, l2],
                [[42.0, 33.0], [28.0, 33.0], [28.0, 43.0], [42.0, 43.0]],
            ),
            (
                [l0, l1, l2, l3],
                [[56.0, 33.0], [42.0, 33.0], [42.0, 43.0], [56.0, 43.0]],
            ),
        ];

        for (quad, (positions, uv_pixels)) in model.quads.iter().take(6).zip(expected) {
            assert_eq!(quad.positions, positions);
            assert_eq!(quad.uvs, uv_pixels.map(|[u, v]| [u / 64.0, v / 64.0]));
        }
    }

    #[test]
    fn model_rotation_uses_final_face_direction_for_cardinal_shading() {
        let face = FaceDef {
            uv: Some([0.0, 0.0, 16.0, 16.0]),
            texture: "side".to_string(),
            cullface: None,
            rotation: None,
            tint_index: None,
            forge_data: None,
        };
        let resolved = ResolvedModel {
            textures: HashMap::from([("side".to_string(), "block/piston_side".to_string())]),
            elements: vec![ElementDef {
                from: [6.0, 6.0, 4.0],
                to: [10.0, 10.0, 20.0],
                rotation: None,
                faces: HashMap::from([("west".to_string(), face)]),
                shade: true,
                shade_direction_override: None,
                light_emission: 0,
                forge_data: None,
            }],
            ambient_occlusion: true,
            gui_transform: DisplayTransform::IDENTITY,
            gui_light: GuiLight::Side,
            ground_transform: Mat4::IDENTITY,
            layer_lights: Vec::new(),
            custom: CustomParts::default(),
        };

        let baked = bake_resolved_model(&resolved, 0, 270, false, Tint::None).unwrap();
        assert_eq!(baked.quads.len(), 1);
        assert!((baked.quads[0].shade_light - Direction::South.shade_light()).abs() < 1.0e-6);
    }

    /// A box with every face on default UVs.
    fn uvlock_box(from: [f32; 3], to: [f32; 3]) -> ResolvedModel {
        let face = || FaceDef {
            uv: None,
            texture: "all".to_string(),
            cullface: None,
            rotation: None,
            tint_index: None,
            forge_data: None,
        };
        ResolvedModel {
            textures: HashMap::from([("all".to_string(), "block/birch_planks".to_string())]),
            elements: vec![ElementDef {
                from,
                to,
                rotation: None,
                faces: Direction::VALUES
                    .iter()
                    .map(|d| (d.name().to_string(), face()))
                    .collect(),
                shade: true,
                shade_direction_override: None,
                light_emission: 0,
                forge_data: None,
            }],
            ambient_occlusion: true,
            gui_transform: DisplayTransform::IDENTITY,
            gui_light: GuiLight::default(),
            ground_transform: Mat4::IDENTITY,
            layer_lights: Vec::new(),
            custom: CustomParts::default(),
        }
    }

    /// A quad's facing and its vertices as (position, uv) pairs, rounded so
    /// float noise compares equal.
    type FaceUvs = (Direction, Vec<([i32; 3], [i32; 2])>);

    fn baked_uvs(model: &ResolvedModel, x: i32, y: i32, uvlock: bool) -> Vec<FaceUvs> {
        let round = |v: f32| (v * 1024.0).round() as i32;
        let mut faces: Vec<_> = bake_resolved_model(model, x, y, uvlock, Tint::None)
            .unwrap()
            .quads
            .iter()
            .map(|quad| {
                let mut vertices: Vec<_> = quad
                    .positions
                    .iter()
                    .zip(quad.uvs)
                    .map(|(p, uv)| (p.map(round), uv.map(round)))
                    .collect();
                vertices.sort();
                (direction_from_positions(&quad.positions).unwrap(), vertices)
            })
            .collect();
        faces.sort_by_key(|(d, _)| *d as u8);
        faces
    }

    #[test]
    fn uvlock_keeps_a_turned_cube_textured_as_the_unturned_one() {
        let cube = uvlock_box([0.0; 3], [16.0; 3]);
        let unturned = baked_uvs(&cube, 0, 0, false);
        for x in [0, 90, 180, 270] {
            for y in [0, 90, 180, 270] {
                assert_eq!(baked_uvs(&cube, x, y, true), unturned, "x {x} y {y}");
            }
        }
    }

    #[test]
    fn uvlock_samples_the_texture_under_a_turned_slab_top() {
        // The bottom half of `block/stairs`, as `birch_stairs` facing west.
        let slab = uvlock_box([0.0; 3], [16.0, 8.0, 16.0]);
        let unturned = baked_uvs(&slab, 0, 0, false);
        assert_eq!(baked_uvs(&slab, 0, 180, true), unturned);
        assert_ne!(baked_uvs(&slab, 0, 180, false), unturned);
    }

    #[test]
    fn baked_quad_preserves_raw_tint_index() {
        let face = FaceDef {
            uv: Some([0.0, 0.0, 16.0, 16.0]),
            texture: "all".to_string(),
            cullface: None,
            rotation: None,
            tint_index: Some(1),
            forge_data: None,
        };
        let resolved = ResolvedModel {
            textures: HashMap::from([("all".to_string(), "item/test".to_string())]),
            elements: vec![ElementDef {
                from: [0.0, 0.0, 0.0],
                to: [16.0, 16.0, 16.0],
                rotation: None,
                faces: HashMap::from([("south".to_string(), face)]),
                shade: true,
                shade_direction_override: None,
                light_emission: 0,
                forge_data: None,
            }],
            ambient_occlusion: true,
            gui_transform: DisplayTransform::IDENTITY,
            gui_light: GuiLight::default(),
            ground_transform: Mat4::IDENTITY,
            layer_lights: Vec::new(),
            custom: CustomParts::default(),
        };
        let baked = bake_resolved_model(&resolved, 0, 0, false, Tint::None).unwrap();
        assert_eq!(baked.quads[0].tint_index, Some(1));
    }

    #[test]
    fn element_rescale_preserves_rotation_axis() {
        let positions = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 1.0],
            [0.0, 1.0, 1.0],
        ];
        for (axis, axis_index) in [("x", 0), ("y", 1), ("z", 2)] {
            let rotation = Some(ElementRotation {
                origin: [8.0, 8.0, 8.0],
                axis: axis.to_string(),
                angle: 45.0,
                rescale: true,
            });
            let rotated = apply_element_rotation(positions, &rotation);
            for (before, after) in positions.iter().zip(rotated) {
                assert_eq!(
                    before[axis_index], after[axis_index],
                    "{axis}-axis rescale changed the rotation-axis coordinate"
                );
            }
        }

        let quarter_turn = Some(ElementRotation {
            origin: [8.0, 8.0, 8.0],
            axis: "y".to_string(),
            angle: 90.0,
            rescale: true,
        });
        let rotated = apply_element_rotation([[0.75, 0.5, 0.5]; 4], &quarter_turn);
        assert!((rotated[0][0] - 0.5).abs() < 1.0e-6);
        assert!((rotated[0][1] - 0.5).abs() < 1.0e-6);
        assert!((rotated[0][2] - 0.25).abs() < 1.0e-6);

        let steep_turn = Some(ElementRotation {
            origin: [8.0, 8.0, 8.0],
            axis: "y".to_string(),
            angle: 67.5,
            rescale: true,
        });
        let rotated = apply_element_rotation([[0.75, 0.5, 0.5]; 4], &steep_turn);
        let expected_x = 0.5 + 0.25 * 67.5_f32.to_radians().tan().recip();
        assert!((rotated[0][0] - expected_x).abs() < 1.0e-6);
        assert!((rotated[0][1] - 0.5).abs() < 1.0e-6);
        assert!((rotated[0][2] - 0.25).abs() < 1.0e-6);
    }

    #[test]
    fn rotated_faces_wind_back_to_their_facings_vertex_order() {
        // A full cube's top turned on its side, as a sideways log's is.
        let mut positions = rotate_positions(
            face_positions(Direction::Up, [0.0; 3], [1.0; 3]),
            model_rotation(90, 0),
        );
        let mut uvs = [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]];
        let facing = direction_from_positions(&positions).unwrap();
        let before: Vec<([f32; 3], [f32; 2])> = positions.into_iter().zip(uvs).collect();
        recalculate_winding(&mut positions, &mut uvs, facing);
        let target = face_positions(facing, [0.0; 3], [1.0; 3]);
        assert_eq!(positions, target);
        // Each corner keeps its own uv.
        for (p, uv) in positions.iter().zip(uvs) {
            assert!(before.contains(&(*p, uv)));
        }
    }

    /// Every face must show the full-tile texture upright at rotation 0 and
    /// spin it clockwise per 90 degrees, vanilla's `FaceInfo` +
    /// `CuboidFace.UVs` + `Quadrant` behavior (the piston's side faces use
    /// 90/270 and read 180 degrees off when the direction is inverted).
    #[test]
    fn face_uvs_show_upright_clockwise_rotated_texture() {
        // Image corners in clockwise order; screen corner `s` under a
        // clockwise rotation by `steps` shows image corner `(s - steps) % 4`.
        const IMAGE_CORNERS: [[f32; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        for dir in DIRS {
            let (right, up) = face_axes(dir);
            let positions = face_positions(dir, [0.0; 3], [1.0; 3]).map(Vec3::from_array);
            for (rot, steps) in [
                (None, 0),
                (Some(0), 0),
                (Some(90), 1),
                (Some(180), 2),
                (Some(270), 3),
            ] {
                let uvs = face_uvs(dir, [0.0; 3], [1.0; 3], Some(&[0.0, 0.0, 16.0, 16.0]), rot);
                let mid = |axis: Vec3| {
                    let coords = positions.map(|p| p.dot(axis));
                    (coords.iter().copied().fold(f32::INFINITY, f32::min)
                        + coords.iter().copied().fold(f32::NEG_INFINITY, f32::max))
                        / 2.0
                };
                let (right_mid, up_mid) = (mid(right), mid(up));
                for (p, uv) in positions.iter().zip(uvs) {
                    let screen_corner = match (p.dot(right) > right_mid, p.dot(up) > up_mid) {
                        (false, true) => 0,
                        (true, true) => 1,
                        (true, false) => 2,
                        (false, false) => 3,
                    };
                    let expected = IMAGE_CORNERS[(screen_corner + 4 - steps) % 4];
                    assert_eq!(uv, expected, "{dir:?} rotation {rot:?} vertex {p:?}");
                }
            }
        }
    }

    /// Default UV windows per face, vanilla `FaceBakery.defaultFaceUV`: the
    /// down/north/east windows reflect about the texture center.
    #[test]
    fn default_uv_windows_match_vanilla() {
        let from = [2.0 / 16.0, 3.0 / 16.0, 4.0 / 16.0];
        let to = [8.0 / 16.0, 9.0 / 16.0, 10.0 / 16.0];
        let expected = [
            (Direction::Down, (0.125, 0.375, 0.5, 0.75)),
            (Direction::Up, (0.125, 0.25, 0.5, 0.625)),
            (Direction::North, (0.5, 0.4375, 0.875, 0.8125)),
            (Direction::South, (0.125, 0.4375, 0.5, 0.8125)),
            (Direction::West, (0.25, 0.4375, 0.625, 0.8125)),
            (Direction::East, (0.375, 0.4375, 0.75, 0.8125)),
        ];
        for (dir, (u1, v1, u2, v2)) in expected {
            let uvs = face_uvs(dir, from, to, None, None);
            // The cycle assigns vertex 0 the (u1, v1) corner and vertex 2 the
            // (u2, v2) corner.
            assert_eq!(uvs[0], [u1, v1], "{dir:?} window origin");
            assert_eq!(uvs[2], [u2, v2], "{dir:?} window extent");
        }
    }

    /// The bed shape: a composite item model contributes every child, the
    /// foot carrying its one-block translation.
    #[test]
    fn composite_item_collects_all_parts() {
        let json: serde_json::Value = serde_json::from_str(
            r#"{
                "model": {
                    "type": "minecraft:composite",
                    "models": [
                        {"type": "minecraft:model", "model": "minecraft:block/red_bed_head"},
                        {
                            "type": "minecraft:model",
                            "model": "minecraft:block/red_bed_foot",
                            "transformation": {"translation": [0.0, 0.0, 1.0]}
                        }
                    ]
                }
            }"#,
        )
        .unwrap();
        let parts = default_parts(&json);
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].path, "block/red_bed_head");
        assert!(parts[0].transform.is_none());
        assert_eq!(parts[1].path, "block/red_bed_foot");
        let moved = parts[1].transform.unwrap().transform_point3(Vec3::ZERO);
        assert!((moved - Vec3::new(0.0, 0.0, 1.0)).length() < 1e-6);
    }

    /// A special renderer draws as the item's own mesh, placed by its
    /// branch's `base`: a shield in use by `item/shield_blocking`.
    #[test]
    fn an_item_in_use_takes_its_using_item_model() {
        use super::super::item_model::{
            DisplayContext, ItemContext, ItemHolder, ItemModelTree, ItemUse,
        };
        let json: serde_json::Value = serde_json::from_str(
            r#"{"model":{
                "type":"minecraft:condition",
                "property":"minecraft:using_item",
                "on_false":{"type":"minecraft:special","base":"minecraft:item/shield","model":{"type":"minecraft:shield"}},
                "on_true":{"type":"minecraft:special","base":"minecraft:item/shield_blocking","model":{"type":"minecraft:shield"}}
            }}"#,
        )
        .unwrap();
        let mut tree = ItemModelTree::parse("shield", &json).unwrap();
        tree.meshes();
        let shield = pomme_item::ItemStackData::new(pomme_registry::builtin::ItemKind::Shield, 1);
        let held = |using| {
            let holder = ItemHolder {
                using,
                ..ItemHolder::RIGHT_HANDED
            };
            ItemContext::new(DisplayContext::FirstPersonRightHand, Some(holder))
        };
        let blocking = tree
            .resolve(
                &shield,
                &held(Some(ItemUse {
                    duration: 72000,
                    remaining: 71990,
                })),
            )
            .unwrap();
        assert_eq!(blocking.model, "shield");
        assert_eq!(blocking.display.as_deref(), Some("item/shield_blocking"));
        let lowered = tree.resolve(&shield, &held(None)).unwrap();
        assert_eq!(lowered.display.as_deref(), Some("item/shield"));
    }

    #[test]
    fn special_model_falls_back_to_its_base() {
        let json: serde_json::Value = serde_json::from_str(
            r#"{"model":{
                "type":"minecraft:special",
                "base":"minecraft:item/template_shulker_box",
                "model":{"type":"minecraft:shulker_box"}
            }}"#,
        )
        .unwrap();
        let parts = default_parts(&json);
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].path, "item/template_shulker_box");
        assert!(parts[0].tints.is_empty());
    }

    #[test]
    fn vanilla_block_tint_sources_match_26_2_registration() {
        assert_eq!(determine_tint("fern", 0, None), Tint::Grass);
        assert_eq!(determine_tint("bush", 0, None), Tint::Grass);
        assert_eq!(determine_tint("large_fern", 0, None), Tint::DoubleGrass);
        assert_eq!(determine_tint("tall_grass", 0, None), Tint::DoubleGrass);
        assert_eq!(determine_tint("pink_petals", 0, None), Tint::None);
        assert_eq!(determine_tint("pink_petals", 1, None), Tint::Grass);
        assert_eq!(
            determine_tint("spruce_leaves", 0, None),
            Tint::Constant(0x619961)
        );
        assert_eq!(
            determine_tint("birch_leaves", 0, None),
            Tint::Constant(0x80A755)
        );
        assert_eq!(determine_tint("oak_leaves", 0, None), Tint::Foliage);
        assert_eq!(determine_tint("leaf_litter", 0, None), Tint::DryFoliage);
        assert_eq!(determine_tint("water_cauldron", 0, None), Tint::Water);
        assert_eq!(determine_tint("redstone_wire", 0, None), Tint::Redstone);
        assert_eq!(determine_tint("sugar_cane", 0, None), Tint::Grass);
        assert_eq!(
            determine_tint("attached_melon_stem", 0, None),
            Tint::Constant(0xE0C71C)
        );
        assert_eq!(determine_tint("melon_stem", 0, None), Tint::Stem);
        assert_eq!(
            determine_tint("lily_pad", 0, None),
            Tint::Constant(0x208030)
        );
        assert_eq!(determine_tint("stone", 0, None), Tint::None);
    }

    #[test]
    fn a_machine_turned_by_its_block_keeps_its_corners_in_order() {
        let file = r##"{"loader": "gtceu:machine", "machine": "gtceu:m", "variants": {
            "": {"model": {"textures": {"all": "block/stone"}, "elements": [{
                "from": [0, 0, 0], "to": [16, 16, 16], "faces": {"up": {"texture": "#all"}}
            }]}}}}"##;
        let mut cache = ModelLoader::new(None);
        let file = serde_json::from_str(file).unwrap();
        cache.models.insert("gtceu:block/m".into(), Some(file));
        let inputs = ModelInputs::prepare(&crate::test_util::test_resources(&[])).unwrap();
        let model = resolve_model("gtceu:block/m", &inputs, &mut cache);
        let machine = bake_resolved_model(&model, 90, 0, false, Tint::None).unwrap();
        let quad = &machine.quads[0];
        let facing = direction_from_positions(&quad.positions).unwrap();
        let (from, to) = quad_bounds(&quad.positions);
        assert_eq!(quad.positions, face_positions(facing, from, to));
    }

    #[test]
    fn forges_light_is_the_faces_own_or_the_elements() {
        let element: ElementDef = serde_json::from_str(
            r##"{"from": [0, 0, 0], "to": [16, 16, 16], "forge_data": {"block_light": 10},
            "faces": {"up": {"texture": "#a"}, "down": {"texture": "#a",
            "forge_data": {"block_light": 99, "sky_light": 7, "color": "FFFFFFFF"}}}}"##,
        )
        .unwrap();
        let light = |face| element.light(&element.faces[face]);
        assert_eq!(light("up"), LightLevels::new(0, 10));
        assert_eq!(light("down"), LightLevels::new(7, 15));
    }

    #[test]
    fn a_third_turn_comes_before_the_others() {
        // GregTech's machine that faces up: x 270 and z 180.
        let up = model_turn(270, 0, 180).unwrap();
        assert_eq!(rotate_direction(Direction::North, up), Direction::Up);
        // Not north, where x alone would put it.
        assert_eq!(rotate_direction(Direction::Down, up), Direction::South);
        assert_eq!(model_turn(90, 180, 0), Some(model_rotation(90, 180)));
        assert_eq!(model_turn(0, 0, 0), None);
    }

    #[test]
    fn block_tint_is_applied_only_to_tintindexed_quads() {
        let mut model = BakedModel {
            quads: vec![
                BakedQuad {
                    positions: [[0.0; 3]; 4],
                    uvs: [[0.0; 2]; 4],
                    texture: TextureId::intern("fern"),
                    cullface: None,
                    tint: Tint::None,
                    tint_index: Some(0),
                    shade_light: 1.0,
                    shade_face: None,
                    emission: 0,
                    ambient_occlusion: true,
                },
                BakedQuad {
                    positions: [[0.0; 3]; 4],
                    uvs: [[0.0; 2]; 4],
                    texture: TextureId::intern("fern_overlay"),
                    cullface: None,
                    tint: Tint::None,
                    tint_index: None,
                    shade_light: 1.0,
                    shade_face: None,
                    emission: 0,
                    ambient_occlusion: true,
                },
            ],
            is_full_cube: false,
            states: None,
        };

        apply_block_tints(&mut model, "fern");
        assert_eq!(model.quads[0].tint, Tint::Grass);
        assert_eq!(model.quads[1].tint, Tint::None);
    }

    #[test]
    fn item_model_node_preserves_tint_sources() {
        let json = serde_json::json!({
            "model": {
                "type": "minecraft:model",
                "model": "minecraft:item/tinted",
                "tints": [
                    {"type": "minecraft:constant", "value": 0x123456},
                    {"type": "minecraft:dye", "default": 0x654321}
                ]
            }
        });
        let parts = default_parts(&json);
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].path, "item/tinted");
        let tints = parse_tints(&parts[0].tints).unwrap();
        assert_eq!(
            tints,
            vec![
                ItemTintSource::Constant(0xFF123456),
                ItemTintSource::Dye { default: 0x654321 }
            ]
        );
    }

    #[test]
    fn item_tint_parser_keeps_arbitrary_palette_length_and_all_26_3_codecs() {
        let values = vec![
            serde_json::json!({"type": "minecraft:constant", "value": 0x010203}),
            serde_json::json!({"type": "minecraft:dye", "default": 0x111213}),
            serde_json::json!({"type": "minecraft:firework", "default": 0x212223}),
            serde_json::json!({"type": "minecraft:potion", "default": 0x313233}),
            serde_json::json!({
                "type": "minecraft:custom_model_data",
                "index": 7,
                "default": 0x515253
            }),
            serde_json::json!({"type": "minecraft:team", "default": 0x616263}),
            // 26.2's, which reads as its default.
            serde_json::json!({"type": "minecraft:map_color", "default": 0x414243}),
        ];
        let tints = parse_tints(&values).unwrap();
        assert_eq!(tints.len(), values.len());
        assert_eq!(
            tints[4],
            ItemTintSource::CustomModelData {
                index: 7,
                default: 0x515253
            }
        );
        assert_eq!(tints[5], ItemTintSource::Team { default: 0x616263 });
        assert_eq!(tints[6], ItemTintSource::Constant(0xFF414243));
    }

    #[test]
    fn selected_item_model_keeps_the_selected_nodes_tints() {
        let json = serde_json::json!({
            "model": {
                "type": "minecraft:condition",
                "property": "minecraft:using_item",
                "on_true": {"type": "minecraft:model", "model": "minecraft:item/alternate"},
                "on_false": {
                    "type": "minecraft:model",
                    "model": "minecraft:item/plain",
                    "tints": [{"type": "minecraft:constant", "value": 0xABCDEF}]
                }
            }
        });
        let parts = default_parts(&json);
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].path, "item/plain");
        assert_eq!(
            parse_tints(&parts[0].tints).unwrap(),
            vec![ItemTintSource::Constant(0xFFABCDEF)]
        );
    }

    #[test]
    fn grass_item_tint_uses_vanilla_colormap_coordinates() {
        let mut colormap = vec![[0_u8; 3]; 256 * 256];
        colormap[127 * 256 + 127] = [0x91, 0xBD, 0x59];
        let tint = parse_item_tint_sources(
            &[serde_json::json!({
                "type": "minecraft:grass",
                "temperature": 0.5,
                "downfall": 1.0
            })],
            &Colormap::from_pixels(colormap),
        )
        .unwrap();
        assert_eq!(tint, vec![ItemTintSource::Grass { color: 0xFF91BD59 }]);
    }

    #[test]
    fn item_tint_rgb_codec_accepts_vanilla_vector_form_and_preserves_integer_alpha() {
        assert_eq!(
            parse_rgb_color(&serde_json::json!([1.0, 0.5, 0.0])).unwrap(),
            0xFFFF7F00
        );
        assert_eq!(
            parse_rgb_color(&serde_json::json!(-2146360781_i64)).unwrap(),
            0x80112233
        );
        // Friends&Foes writes its eggs' colours without a sign.
        assert_eq!(
            parse_rgb_color(&serde_json::json!(4283860094_i64)).unwrap(),
            0xFF56847E
        );
    }

    #[test]
    fn item_tint_parser_rejects_missing_required_fields_and_invalid_ranges() {
        assert!(parse_tints(&[serde_json::json!({"type": "minecraft:dye"})]).is_err());
        assert!(
            parse_tints(&[serde_json::json!({
                "type": "minecraft:grass",
                "temperature": 1.1,
                "downfall": 1.0
            })])
            .is_err()
        );
        assert!(
            parse_tints(&[serde_json::json!({
                "type": "minecraft:custom_model_data",
                "index": -1,
                "default": 0xffffff
            })])
            .is_err()
        );
    }

    #[test]
    fn unsupported_item_transformation_encoding_is_rejected() {
        let raw_matrix = serde_json::json!([
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0
        ]);
        let axis_angle = serde_json::json!({
            "left_rotation": {"axis": [0.0, 1.0, 0.0], "angle": 90.0}
        });
        assert!(parse_item_transformation(&raw_matrix).is_none());
        assert!(parse_item_transformation(&axis_angle).is_none());
    }

    /// The mesh an item definition bakes by default is `path`.
    fn assert_resolves_to(json: &serde_json::Value, path: &str) {
        let parts = default_parts(json);
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].path, path);
    }

    /// The leaf model `json` resolves `stack` to, unheld in the GUI.
    fn resolved_model(json: &serde_json::Value, stack: &pomme_item::ItemStackData) -> String {
        use super::super::item_model::{DisplayContext, ItemContext, ItemModelTree};
        let mut tree = ItemModelTree::parse("item", json).unwrap();
        tree.meshes();
        let context = ItemContext::new(DisplayContext::Gui, None);
        tree.resolve(stack, &context).unwrap().display.unwrap()
    }

    /// Parts of the combination a stack with no context reaches.
    fn default_parts(json: &serde_json::Value) -> Vec<ModelPart> {
        let mut tree = super::super::item_model::ItemModelTree::parse("item", json).unwrap();
        tree.meshes()
            .into_iter()
            .find_map(|(key, parts)| (key == "item").then_some(parts))
            .unwrap_or_default()
    }

    #[test]
    fn trim_select_bakes_the_untrimmed_fallback() {
        let json = serde_json::json!({
            "model": {
                "type": "minecraft:select",
                "property": "minecraft:trim_material",
                "cases": [{
                    "when": "minecraft:quartz",
                    "model": {"type": "minecraft:model", "model": "minecraft:item/iron_chestplate_quartz_trim"}
                }],
                "fallback": {"type": "minecraft:model", "model": "minecraft:item/iron_chestplate"}
            }
        });
        assert_resolves_to(&json, "item/iron_chestplate");
    }

    /// The charge fallback is a `condition`, which the heuristic resolves to
    /// its `on_false`.
    #[test]
    fn charge_select_bakes_the_unloaded_crossbow() {
        let json = serde_json::json!({
            "model": {
                "type": "minecraft:select",
                "property": "minecraft:charge_type",
                "cases": [{
                    "when": "arrow",
                    "model": {"type": "minecraft:model", "model": "minecraft:item/crossbow_arrow"}
                }],
                "fallback": {
                    "type": "minecraft:condition",
                    "property": "minecraft:using_item",
                    "on_false": {"type": "minecraft:model", "model": "minecraft:item/crossbow"},
                    "on_true": {"type": "minecraft:model", "model": "minecraft:item/crossbow_pulling_0"}
                }
            }
        });
        assert_resolves_to(&json, "item/crossbow");
    }

    /// A crossbow's `charge_type` select reads its loaded projectiles.
    #[test]
    fn charge_type_selects_the_loaded_model() {
        use pomme_item::components::ChargedProjectiles;
        use pomme_registry::builtin::ItemKind;
        let json = serde_json::json!({"model": {
            "type": "minecraft:select",
            "property": "minecraft:charge_type",
            "cases": [
                {"when": "arrow", "model": {"type": "minecraft:model", "model": "item/a"}},
                {"when": ["rocket"], "model": {"type": "minecraft:model", "model": "item/r"}}
            ],
            "fallback": {"type": "minecraft:model", "model": "item/x"}
        }});
        let crossbow = pomme_item::ItemStackData::new(ItemKind::Crossbow, 1);
        assert_eq!(resolved_model(&json, &crossbow), "item/x");
        let loaded = |item| {
            crossbow.clone().with(&ChargedProjectiles {
                items: vec![pomme_item::ItemStack::from(item)],
            })
        };
        assert_eq!(resolved_model(&json, &loaded(ItemKind::Arrow)), "item/a");
        assert_eq!(
            resolved_model(&json, &loaded(ItemKind::FireworkRocket)),
            "item/r"
        );
    }

    /// A `block_state` select reads the property its definition names.
    #[test]
    fn block_state_selects_by_the_property_it_reads() {
        use pomme_item::components::BlockItemStateProperties;
        use pomme_registry::builtin::ItemKind;
        let json = serde_json::json!({"model": {
            "type": "minecraft:select",
            "property": "minecraft:block_state",
            "block_state_property": "level",
            "cases": [
                {"when": "0", "model": {"type": "minecraft:model", "model": "item/light_00"}},
                {"when": "15", "model": {"type": "minecraft:model", "model": "item/light_15"}},
            ],
            "fallback": {"type": "minecraft:model", "model": "item/light"}
        }});
        // The item's default `block_state` sets level 15.
        let light = pomme_item::ItemStackData::new(ItemKind::Light, 1);
        assert_eq!(resolved_model(&json, &light), "item/light_15");
        let level = light.with(&BlockItemStateProperties {
            properties: vec![("level".into(), "0".into())],
        });
        assert_eq!(resolved_model(&json, &level), "item/light_00");
    }

    #[test]
    fn bundle_selected_layers_split_around_the_selected_item() {
        // Vanilla 26.2 `items/bundle.json`.
        let json = serde_json::json!({"model": {
            "type": "minecraft:select",
            "property": "minecraft:display_context",
            "cases": [{"when": "gui", "model": {
                "type": "minecraft:condition",
                "property": "minecraft:bundle/has_selected_item",
                "on_false": {"type": "minecraft:model", "model": "minecraft:item/bundle"},
                "on_true": {"type": "minecraft:composite", "models": [
                    {"type": "minecraft:model", "model": "minecraft:item/bundle_open_back"},
                    {"type": "minecraft:bundle/selected_item"},
                    {"type": "minecraft:model", "model": "minecraft:item/bundle_open_front"}
                ]}
            }}],
            "fallback": {"type": "minecraft:model", "model": "minecraft:item/bundle"}
        }});
        let tree = |json| super::super::item_model::ItemModelTree::parse("bundle", json).unwrap();
        let [back, front] = tree(&json).selected_bundle_layers().unwrap();
        let paths = |parts: &[ModelPart]| parts.iter().map(|p| p.path.clone()).collect::<Vec<_>>();
        assert_eq!(paths(&back), ["item/bundle_open_back"]);
        assert_eq!(paths(&front), ["item/bundle_open_front"]);
        let plain = serde_json::json!({"model": {"type": "model", "model": "item/bundle"}});
        assert!(tree(&plain).selected_bundle_layers().is_none());
    }

    use crate::test_util::test_temp_dir;

    /// A definition that doesn't decode is dropped, so it draws the missing
    /// model; `minecraft:empty` decodes.
    #[test]
    fn definitions_that_fail_to_decode_are_dropped() {
        let root = test_temp_dir("undecodable_item_definitions");
        let pack = root.join("jar/assets/pack");
        std::fs::create_dir_all(pack.join("items")).unwrap();
        std::fs::create_dir_all(pack.join("models/item")).unwrap();
        let write = |path: &str, json: &str| std::fs::write(pack.join(path), json).unwrap();
        write(
            "models/item/gem.json",
            r#"{"parent":"minecraft:item/generated","textures":{"layer0":"pack:item/gem"}}"#,
        );
        write(
            "items/good.json",
            r#"{"model":{"type":"minecraft:model","model":"pack:item/gem"}}"#,
        );
        write(
            "items/bad_tint.json",
            r#"{"model":{"type":"minecraft:model","model":"pack:item/gem","tints":[{"type":"pack:nope"}]}}"#,
        );
        write(
            "items/nothing.json",
            r#"{"model":{"type":"minecraft:empty"}}"#,
        );

        let resources = crate::test_util::test_resources(&[root.join("jar")]);
        let inputs = ModelInputs::prepare(&resources).unwrap();
        let baked = bake_item_models(&inputs, None, None);
        assert!(baked.trees.contains_key("pack:good"));
        assert!(baked.trees.contains_key("pack:nothing"));
        assert!(!baked.trees.contains_key("pack:bad_tint"));
    }

    /// Forge's `item_layers` tell each layer's light, also to a model whose
    /// parent has the loader; another loader's data isn't theirs.
    #[test]
    fn flat_layers_have_the_light_forges_loader_tells() {
        let root = test_temp_dir("layer_lights");
        let pack = root.join("jar/assets/pack");
        std::fs::create_dir_all(pack.join("items")).unwrap();
        std::fs::create_dir_all(pack.join("models/item")).unwrap();
        let light =
            r#""forge_data":{"layers":{"1":{"block_light":15,"sky_light":7},"x":3,"99":{}}}"#;
        let textures = r#""textures":{"layer0":"pack:item/a","layer1":"pack:item/b"}"#;
        let flat = r#""parent":"minecraft:item/generated""#;
        for (name, model) in [
            (
                "lit",
                format!(r#"{{{flat},"loader":"forge:item_layers",{light},{textures}}}"#),
            ),
            ("child", r#"{"parent":"pack:item/lit"}"#.to_owned()),
            ("plain", format!("{{{flat},{light},{textures}}}")),
        ] {
            std::fs::write(pack.join(format!("models/item/{name}.json")), model).unwrap();
            let item =
                format!(r#"{{"model":{{"type":"minecraft:model","model":"pack:item/{name}"}}}}"#);
            std::fs::write(pack.join(format!("items/{name}.json")), item).unwrap();
        }
        let resources = crate::test_util::test_resources(&[root.join("jar")]);
        let inputs = ModelInputs::prepare(&resources).unwrap();
        let baked = bake_item_models(&inputs, None, None);
        let none = LightLevels::new(0, 0);
        for name in ["pack:lit", "pack:child"] {
            let lights = &baked.flat_lights[name];
            assert_eq!(lights[..3], [none, LightLevels::new(7, 15), none], "{name}");
        }
        assert!(!baked.flat_lights.contains_key("pack:plain"));
        assert!(baked.flat_texture_keys.contains_key("pack:plain"));
    }

    /// Open doorways and the like: a state's empty model is kept, a missing one
    /// and that of a block without any other aren't.
    #[test]
    fn a_state_with_nothing_to_draw_keeps_its_empty_model() {
        let root = test_temp_dir("empty_variants");
        let pack = root.join("jar/assets/minecraft");
        std::fs::create_dir_all(pack.join("blockstates")).unwrap();
        std::fs::create_dir_all(pack.join("models/block")).unwrap();
        let write = |path: &str, json: &str| std::fs::write(pack.join(path), json).unwrap();
        write(
            "models/block/full.json",
            r##"{"textures":{"all":"block/a"},"elements":[{"from":[0,0,0],"to":[16,16,16],
            "faces":{"up":{"texture":"#all"}}}]}"##,
        );
        write(
            "models/block/none.json",
            r#"{"textures":{"particle":"block/a"}}"#,
        );
        let states = |open: &str| {
            format!(
                r#"{{"variants":{{"open=true":{{"model":"block/{open}"}},
                "open=false":{{"model":"block/full"}}}}}}"#
            )
        };
        write("blockstates/door.json", &states("none"));
        write("blockstates/broken.json", &states("missing"));
        write(
            "blockstates/air.json",
            r#"{"variants":{"a=b":{"model":"block/none"}}}"#,
        );

        let resources = crate::test_util::test_resources(&[root.join("jar")]);
        let inputs = ModelInputs::prepare(&resources).unwrap();
        let bundle = JsonBundle::load(&inputs, None, None);
        let baked = bake_all_models(&inputs, &bundle, None);
        let door = &baked["door"][0].variants;
        assert!(door["open=true"].first().quads.is_empty());
        assert_eq!(door["open=false"].first().quads.len(), 1);
        assert!(!baked["broken"][0].variants.contains_key("open=true"));
        assert!(!baked.contains_key("air"));
    }

    /// The missing model bakes as a full cube.
    #[test]
    fn the_missing_item_model_bakes() {
        let root = test_temp_dir("missing_item_model");
        std::fs::create_dir_all(root.join("jar/assets/minecraft")).unwrap();
        let resources = crate::test_util::test_resources(&[root.join("jar")]);
        let inputs = ModelInputs::prepare(&resources).unwrap();
        let baked = bake_item_models(&inputs, None, None);
        assert!(baked.models.contains_key(MISSING_ITEM));
    }

    /// A pack's item definitions load from its own namespace and folders,
    /// keyed by their id without the default namespace.
    #[test]
    fn item_definitions_bake_under_their_namespaced_ids() {
        let root = test_temp_dir("namespaced_item_definitions");
        let pack = root.join("jar/assets/pack");
        std::fs::create_dir_all(pack.join("items/gems")).unwrap();
        std::fs::create_dir_all(pack.join("models/item")).unwrap();
        std::fs::write(
            pack.join("items/gems/ruby.json"),
            r#"{"model":{"type":"minecraft:model","model":"pack:item/ruby"}}"#,
        )
        .unwrap();
        std::fs::write(
            pack.join("models/item/ruby.json"),
            r#"{"parent":"minecraft:item/generated","textures":{"layer0":"pack:item/ruby"}}"#,
        )
        .unwrap();

        let resources = crate::test_util::test_resources(&[root.join("jar")]);
        let inputs = ModelInputs::prepare(&resources).unwrap();
        let baked = bake_item_models(&inputs, None, None);
        assert_eq!(
            baked
                .flat_texture_keys
                .get("pack:gems/ruby")
                .map(Vec::as_slice),
            Some([Some("pack:item/ruby".to_string())].as_slice())
        );
        let id = ResourceId::from_parts("minecraft", "items/stone.json").unwrap();
        assert_eq!(item_definition_key(&id).as_deref(), Some("stone"));
    }

    #[test]
    fn generated_item_layers_keep_their_layer_positions() {
        let root = test_temp_dir("generated_layer_gap");
        let jar = root.join("jar/assets");
        let items = jar.join("minecraft/items");
        let models = jar.join("minecraft/models/item");
        std::fs::create_dir_all(&items).unwrap();
        std::fs::create_dir_all(&models).unwrap();
        std::fs::write(
            items.join("holey.json"),
            r#"{"model":{"type":"minecraft:model","model":"minecraft:item/holey"}}"#,
        )
        .unwrap();
        std::fs::write(
            models.join("holey.json"),
            r#"{
                "parent":"minecraft:item/generated",
                "textures":{
                    "layer0":"minecraft:item/zero",
                    "layer2":"minecraft:item/two"
                }
            }"#,
        )
        .unwrap();
        std::fs::write(
            items.join("unresolved.json"),
            r#"{"model":{"type":"minecraft:model","model":"minecraft:item/unresolved"}}"#,
        )
        .unwrap();
        std::fs::write(
            models.join("unresolved.json"),
            r##"{
                "parent":"minecraft:item/generated",
                "textures":{
                    "layer0":"minecraft:item/zero",
                    "layer1":"#missing",
                    "layer2":"minecraft:item/two"
                }
            }"##,
        )
        .unwrap();
        std::fs::write(models.join("generated.json"), r#"{}"#).unwrap();

        let resources = crate::test_util::test_resources(&[root.join("jar")]);
        let inputs = ModelInputs::prepare(&resources).unwrap();
        let baked = bake_item_models(&inputs, None, None);
        assert_eq!(
            baked.flat_texture_keys.get("holey").map(Vec::as_slice),
            Some([Some("item/zero".to_string())].as_slice())
        );
        // Read through the bundle, the same files bake the same.
        let bundle = JsonBundle::load(&inputs, None, None);
        let from_bundle = bake_item_models(&inputs, Some(&bundle), None);
        assert_eq!(from_bundle.flat_texture_keys, baked.flat_texture_keys);
        assert_eq!(
            baked.flat_texture_keys.get("unresolved").map(Vec::as_slice),
            Some(
                [
                    Some("item/zero".to_string()),
                    None,
                    Some("item/two".to_string()),
                ]
                .as_slice()
            )
        );

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn resolved_model_inherits_gui_transform() {
        let root = test_temp_dir("item_gui_transform");
        let models = root.join("assets/minecraft/models/block");
        std::fs::create_dir_all(&models).unwrap();
        std::fs::write(
            models.join("child.json"),
            r#"{"parent":"minecraft:block/parent"}"#,
        )
        .unwrap();
        std::fs::write(
            models.join("parent.json"),
            r#"{"gui_light":"front","display":{"gui":{"rotation":[30,135,0],"scale":[0.625,0.625,0.625]}}}"#,
        )
        .unwrap();

        let mut cache = ModelLoader::new(None);
        let resources = crate::test_util::test_resources(std::slice::from_ref(&root));
        let inputs = ModelInputs::prepare(&resources).unwrap();
        let resolved = resolve_model("block/child", &inputs, &mut cache);
        assert_eq!(resolved.gui_transform, gui_transform(135.0));
        assert_eq!(resolved.gui_light, GuiLight::Front);

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn item_definition_and_display_transforms_follow_resource_pack_override() {
        let root = test_temp_dir("item_model_pack");
        let jar = root.join("jar/assets");
        let instance = root.join("instance");
        let items = jar.join("minecraft/items");
        let models = jar.join("minecraft/models/item");
        let pack_items = instance.join("resourcepacks/test_pack/assets/minecraft/items");
        let pack_models = instance.join("resourcepacks/test_pack/assets/other/models/item");
        std::fs::create_dir_all(&items).unwrap();
        std::fs::create_dir_all(&models).unwrap();
        std::fs::create_dir_all(&pack_items).unwrap();
        std::fs::create_dir_all(&pack_models).unwrap();
        std::fs::write(
            instance.join("resourcepacks/test_pack/pack.mcmeta"),
            r#"{"pack":{"pack_format":84,"description":"test"}}"#,
        )
        .unwrap();
        std::fs::write(
            items.join("test_item.json"),
            r#"{"model":{"type":"minecraft:model","model":"minecraft:item/base"}}"#,
        )
        .unwrap();
        std::fs::write(
            models.join("base.json"),
            r#"{"parent":"minecraft:item/generated","textures":{"layer0":"minecraft:item/base"}}"#,
        )
        .unwrap();
        std::fs::write(
            models.join("generated.json"),
            r#"{"display":{"ground":{"translation":[0,2,0],"scale":[0.5,0.5,0.5]}}}"#,
        )
        .unwrap();
        std::fs::write(
            pack_items.join("test_item.json"),
            r#"{"model":{"type":"minecraft:model","model":"other:item/replacement"}}"#,
        )
        .unwrap();
        std::fs::write(
            pack_models.join("replacement.json"),
            r#"{"parent":"minecraft:item/generated","textures":{"layer0":"other:item/replacement"},"display":{"gui":{"translation":[32,-96,0],"scale":[8,-8,1]}}}"#,
        )
        .unwrap();
        // An item the jar does not define at all.
        std::fs::write(
            pack_items.join("pack_only.json"),
            r#"{"model":{"type":"minecraft:model","model":"other:item/replacement"}}"#,
        )
        .unwrap();

        let resources = crate::test_util::test_resources(&[
            root.join("jar"),
            instance.join("resourcepacks/test_pack"),
        ]);
        let inputs = ModelInputs::prepare(&resources).unwrap();
        let baked = bake_item_models(&inputs, None, None);
        assert_eq!(
            baked.flat_texture_keys.get("test_item").map(Vec::as_slice),
            Some([Some("other:item/replacement".to_string())].as_slice())
        );
        assert_eq!(
            baked.flat_texture_keys.get("pack_only").map(Vec::as_slice),
            Some([Some("other:item/replacement".to_string())].as_slice())
        );
        assert_eq!(
            baked.gui_transforms["test_item"],
            DisplayTransform {
                rotation: Vec3::ZERO,
                translation: Vec3::new(2.0, -5.0, 0.0),
                scale: Vec3::new(4.0, -4.0, 1.0),
            }
        );
        let transform = baked.ground_transforms["test_item"];
        let origin = transform.transform_point3(Vec3::ZERO);
        assert!((origin - Vec3::new(0.0, 2.0 / 16.0, 0.0)).length() < 1.0e-6);

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn bare_face_texture_slot_matches_vanilla_texture_slots() {
        let root = test_temp_dir("bare_texture_slot");
        let models = root.join("assets/minecraft/models/block");
        std::fs::create_dir_all(&models).unwrap();
        std::fs::write(
            models.join("test_core.json"),
            r#"{
                "textures":{"all":"block/test_core"},
                "elements":[{
                    "from":[4,0,4],"to":[12,8,12],
                    "faces":{
                        "down":{"texture":"all"},"up":{"texture":"all"},
                        "north":{"texture":"all"},"south":{"texture":"all"},
                        "west":{"texture":"all"},"east":{"texture":"all"}
                    }
                }]
            }"#,
        )
        .unwrap();

        let mut cache = ModelLoader::new(None);
        let resources = crate::test_util::test_resources(std::slice::from_ref(&root));
        let inputs = ModelInputs::prepare(&resources).unwrap();
        let resolved = resolve_model("block/test_core", &inputs, &mut cache);
        let baked = bake_resolved_model(&resolved, 0, 0, false, Tint::None).unwrap();
        assert_eq!(baked.quads.len(), 6);
        assert!(
            baked
                .quads
                .iter()
                .all(|quad| quad.texture.name() == "test_core")
        );

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn ground_display_transform_matches_vanilla_centered_mesh() {
        let json = serde_json::json!({
            "rotation": [0.0, 0.0, 0.0],
            "translation": [0.0, 3.0, 0.0],
            "scale": [0.5, 0.5, 0.5]
        });
        let transform = parse_display_transform(&json).unwrap().to_matrix();

        // ItemTransform applies translation/rotation/scale and then recenters
        // vanilla's 0..1 model. Pomme stores its item mesh already centered,
        // so the equivalent matrix leaves out only that final -0.5 step.
        let min = transform.transform_point3(Vec3::splat(-0.5));
        let max = transform.transform_point3(Vec3::splat(0.5));
        assert!((min - Vec3::new(-0.25, -0.0625, -0.25)).length() < 1e-6);
        assert!((max - Vec3::new(0.25, 0.4375, 0.25)).length() < 1e-6);
    }

    #[test]
    fn plain_item_is_a_single_part() {
        let json: serde_json::Value = serde_json::from_str(
            r#"{"model": {"type": "minecraft:model", "model": "minecraft:block/oak_stairs"}}"#,
        )
        .unwrap();
        let parts = default_parts(&json);
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].path, "block/oak_stairs");
        assert!(parts[0].transform.is_none());
    }

    #[test]
    fn a_pot_item_with_sherds_takes_their_patterns_on_its_sides() {
        use pomme_item::{ItemStack, ItemStackData};
        use pomme_registry::builtin::ItemKind;

        let side = |kind| ItemStack::from(ItemStackData::new(kind, 1));
        let decorations = PotDecorations {
            sides: [
                side(ItemKind::AnglerPotterySherd),
                ItemStack::Empty,
                side(ItemKind::Brick),
                side(ItemKind::HeartPotterySherd),
            ],
        };
        assert_eq!(pot_item_key(&PotDecorations::default()), None);
        let key = pot_item_key(&decorations).unwrap();
        assert_eq!(key, "decorated_pot#angler,,,heart");
        assert_eq!(pot_item_base(&key), "decorated_pot");

        let plain = bake_decorated_pot_item_model(DisplayTransform::IDENTITY, GuiLight::Front);
        let variant = pot_item_variant(&plain, &key).unwrap();
        let sides: Vec<_> = variant.quads[variant.quads.len() - 4..]
            .iter()
            .map(|quad| quad.texture.name())
            .collect();
        assert_eq!(
            sides,
            [
                "entity/decorated_pot/heart_pottery_pattern",
                "entity/decorated_pot/angler_pottery_pattern",
                POT_SIDE_TEXTURE,
                POT_SIDE_TEXTURE,
            ]
        );
        assert_eq!(variant.quads.len(), plain.quads.len());
    }
}
