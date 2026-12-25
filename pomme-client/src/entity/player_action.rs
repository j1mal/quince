//! What a mod's own animations do to a player's body and hands. The server says
//! when one starts; `player_animations` of `modded/compat` says which it is and
//! the pack export has the keyframes, which GeckoLib plays on the mod's rig in
//! place of the game's own pose.

use std::collections::HashMap;
use std::f32::consts::PI;
use std::sync::{Arc, LazyLock, RwLock};

use glam::{EulerRot, Mat4, Vec3, vec3};
use pomme_protocol::codec::Reader;
use serde_json::Value as Json;

use crate::compat;
use crate::net::NetworkEvent;
use crate::physics::movement::mth_cos;
use crate::resources::{ResourceId, ResourceManager};

const MAX_CHANNEL: usize = 256;
const MAX_BONES: usize = 256;
const MAX_KEYS: usize = 1024;
/// How deep bones and formulas may nest.
const MAX_DEPTH: usize = 32;
/// The rig stands on its feet with Y up, a player's model hangs from its neck
/// with Y down, in pixels.
const NECK: f32 = 24.0;
/// The bones a player's parts follow, in the order [`Playing::limbs`] has them.
const LIMBS: [&str; 6] = ["Head", "Body", "RightArm", "LeftArm", "RightLeg", "LeftLeg"];

/// A mod's section of `player_animations`, by channel.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Section {
    /// The numbers of the messages that start and stop one, each naming the
    /// player and the animation.
    start: u8,
    stop: u8,
    third_person: String,
    first_person: String,
    animations: HashMap<u32, Action>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Action {
    ticks: u32,
    /// By main arm.
    right: String,
    left: String,
    /// Drawn for the right arm, mirrored for the left.
    first_person: String,
}

static SECTIONS: LazyLock<Vec<(String, Section)>> = LazyLock::new(|| {
    #[derive(serde::Deserialize)]
    struct File {
        #[serde(default)]
        player_animations: HashMap<String, Section>,
    }
    compat::FILES
        .iter()
        .filter_map(|(_, json)| serde_json::from_str::<File>(json).ok())
        .flat_map(|file| file.player_animations)
        .collect()
});

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Message {
    player: i32,
    id: (usize, u32),
    starts: bool,
}

/// The event for a `custom_payload`, if it starts or stops an animation.
pub fn event(payload: &[u8]) -> Option<Result<NetworkEvent, String>> {
    let mut data = Reader::new(payload);
    let channel = data.utf(MAX_CHANNEL).ok()?;
    let section = SECTIONS.iter().position(|(name, _)| name == channel)?;
    let known = &SECTIONS[section].1;
    let number = data.u8().ok()?;
    let starts = number == known.start;
    if !starts && number != known.stop {
        return None;
    }
    let player = data.var_i32().ok()?;
    let animation = data.varint().ok()?;
    known.animations.get(&animation)?;
    let id = (section, animation);
    let message = Message { player, id, starts };
    Some(Ok(NetworkEvent::PlayerAction(message)))
}

/// The animations players are in, and since when.
#[derive(Debug, Default)]
pub struct Actions(HashMap<i32, ((usize, u32), u64)>);

impl Actions {
    pub fn apply(&mut self, message: Message, now: u64) {
        self.0
            .retain(|_, (id, since)| now.wrapping_sub(*since) < length(*id));
        if message.starts {
            self.0.insert(message.player, (message.id, now));
        } else if let Some((id, _)) = self.0.get(&message.player)
            && *id == message.id
        {
            self.0.remove(&message.player);
        }
    }

    pub fn playing(&self, player: i32, now: u64, partial_tick: f32) -> Option<Playing> {
        let &(id, since) = self.0.get(&player)?;
        let age = now.wrapping_sub(since);
        (age < length(id) && RIGS.read().ok()?.contains_key(&id.0)).then_some(Playing {
            id,
            seconds: (age as f32 + partial_tick) / 20.0,
        })
    }
}

fn action((section, animation): (usize, u32)) -> Option<&'static Action> {
    SECTIONS.get(section)?.1.animations.get(&animation)
}

fn length(id: (usize, u32)) -> u64 {
    action(id).map_or(0, |action| action.ticks.into())
}

/// One moment of a player's animation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Playing {
    id: (usize, u32),
    seconds: f32,
}

/// What the player does besides, which the animation may let through.
pub struct Body {
    pub head_x_rot: f32,
    pub local_head_y_rot: f32,
    pub walk_pos: f32,
    pub walk_speed: f32,
    pub age_in_ticks: f32,
    pub is_crouching: bool,
    pub is_passenger: bool,
    pub left_handed: bool,
    /// How far a held item lifts the right and left arm.
    pub lift: [f32; 2],
}

impl Playing {
    fn third_person<T>(&self, left_handed: bool, read: impl FnOnce(Pose) -> T) -> Option<T> {
        let rigs = RIGS.read().ok()?;
        let action = action(self.id)?;
        let name = match left_handed {
            true => &action.left,
            false => &action.right,
        };
        Some(read(rigs.get(&self.id.0)?[0].pose(name, self.seconds)?))
    }

    /// `GeckoRenderPlayer`'s turn of the body towards where the head looks.
    pub fn turn_body(&self, left_handed: bool, body: f32, head: f32) -> f32 {
        let turned = |pose: Pose| pose.control("BodyRotateController").x;
        let turned = self.third_person(left_handed, turned).unwrap_or(0.0);
        super::lerp_angle(body, head, turned)
    }

    /// What moves the head, body, right and left arm, and right and left leg
    /// from where they rest, in the player model's pixels
    /// (`ModelGeckoBiped.setRotationAngles`).
    // TODO: swimming and gliding.
    pub fn limbs(&self, body: &Body) -> Option<[Mat4; 6]> {
        self.third_person(body.left_handed, |mut pose| {
            pose.follow(body);
            LIMBS.map(|name| flip() * pose.world(name) * flip())
        })
    }

    /// How the item in a hand moves in it, in blocks.
    pub fn grip(&self, left_handed: bool, right: bool) -> Mat4 {
        let (name, x) = match right {
            true => ("RightHeldItem", -5.0),
            false => ("LeftHeldItem", 5.0),
        };
        let shoulder = vec3(x, 2.0, 0.0);
        let held = self.third_person(left_handed, |pose| {
            let moved = flip() * pose.local(name) * flip();
            blocks(Mat4::from_translation(-shoulder) * moved * Mat4::from_translation(shoulder))
        });
        held.unwrap_or(Mat4::IDENTITY)
    }

    /// Where first person holds the main hand, before the place it rests in
    /// (`GeckoFirstPersonRenderer`). `pitch` is in degrees.
    pub fn first_person(&self, left_handed: bool, pitch: f32) -> Option<Mat4> {
        let rigs = RIGS.read().ok()?;
        let pose = rigs.get(&self.id.0)?[1].pose(&action(self.id)?.first_person, self.seconds)?;
        let fixed = pose.control("FixedPitchControllerRight").x;
        let arm = blocks(pose.world_at_pivot("RightArm"));
        let held = Mat4::from_rotation_x((pitch * fixed).to_radians())
            * Mat4::from_translation(vec3(0.0, -2.0, -1.0))
            * arm
            * Mat4::from_translation(vec3(-0.547, 0.7655, 0.625));
        let mirror = Mat4::from_scale(vec3(-1.0, 1.0, 1.0));
        Some(if left_handed {
            mirror * held * mirror
        } else {
            held
        })
    }
}

/// Between the rig's space and the player model's, either way.
fn flip() -> Mat4 {
    Mat4::from_translation(vec3(0.0, NECK, 0.0)) * Mat4::from_scale(vec3(-1.0, -1.0, 1.0))
}

/// A matrix in pixels, in blocks.
fn blocks(pixels: Mat4) -> Mat4 {
    Mat4::from_scale(Vec3::splat(1.0 / 16.0)) * pixels * Mat4::from_scale(Vec3::splat(16.0))
}

/// Each section's third- and first-person rig.
static RIGS: LazyLock<RwLock<HashMap<usize, [Arc<Rig>; 2]>>> = LazyLock::new(RwLock::default);

/// Reads the rigs out of the loaded packs.
pub fn load(resources: &dyn ResourceManager) {
    let rig = |name: &str| {
        Rig::load(resources, name)
            .inspect_err(|error| {
                if pomme_modpack::active().is_some() {
                    tracing::debug!("No player animations from {name}: {error}");
                }
            })
            .ok()
            .map(Arc::new)
    };
    let rigs = SECTIONS.iter().enumerate().filter_map(|(i, (_, section))| {
        Some((
            i,
            [rig(&section.third_person)?, rig(&section.first_person)?],
        ))
    });
    let rigs = rigs.collect();
    if let Ok(mut loaded) = RIGS.write() {
        *loaded = rigs;
    }
}

/// Bones and the animations made for them, as Bedrock's format has them.
#[derive(Debug, Default)]
struct Rig {
    bones: Vec<Bone>,
    /// Each animation's moving bones.
    animations: HashMap<String, Vec<(usize, Tracks)>>,
}

#[derive(Debug)]
struct Bone {
    name: String,
    parent: Option<usize>,
    pivot: Vec3,
    rotation: Vec3,
}

#[derive(Debug, Default)]
struct Tracks {
    rotation: Vec<Key>,
    position: Vec<Key>,
    scale: Vec<Key>,
}

#[derive(Debug)]
struct Key {
    at: f32,
    value: [Value; 3],
    easing: Easing,
}

#[derive(Debug, Clone)]
enum Value {
    Number(f32),
    Formula(String),
}

impl Rig {
    fn load(resources: &dyn ResourceManager, name: &str) -> Result<Self, String> {
        let read = |folder: &str, end: &str| {
            let (namespace, path) = name.split_once(':').ok_or("no namespace")?;
            let id = ResourceId::from_parts(namespace, &format!("{folder}/{path}{end}"))
                .map_err(|error| error.to_string())?;
            let content = crate::assets::resource_content(resources, &id);
            let content = content.map_err(|error| error.to_string())?;
            let content = content.read_all().map_err(|error| error.to_string())?;
            serde_json::from_slice::<Json>(&content).map_err(|error| error.to_string())
        };
        let geo = read("geo", ".geo.json")?;
        let animations = read("animations", ".animation.json")?;
        Self::new(&geo, &animations).ok_or_else(|| "not a rig".to_owned())
    }

    fn new(geo: &Json, animations: &Json) -> Option<Self> {
        let listed = geo["minecraft:geometry"][0]["bones"].as_array()?;
        let listed = &listed[..listed.len().min(MAX_BONES)];
        let find = |name: &str| listed.iter().position(|b| b["name"].as_str() == Some(name));
        let bones: Vec<Bone> = listed
            .iter()
            .map(|bone| Bone {
                name: bone["name"].as_str().unwrap_or_default().to_owned(),
                parent: bone["parent"].as_str().and_then(find),
                pivot: numbers(&bone["pivot"]) * vec3(-1.0, 1.0, 1.0),
                rotation: turn(numbers(&bone["rotation"])),
            })
            .collect();
        let animations = animations["animations"]
            .as_object()?
            .iter()
            .map(|(name, animation)| {
                let moving = animation["bones"].as_object().into_iter().flatten();
                let moving = moving.filter_map(|(bone, tracks)| {
                    let tracks = Tracks {
                        rotation: keys(&tracks["rotation"]),
                        position: keys(&tracks["position"]),
                        scale: keys(&tracks["scale"]),
                    };
                    Some((find(bone)?, tracks))
                });
                (name.clone(), moving.collect())
            })
            .collect();
        Some(Self { bones, animations })
    }

    fn pose(&self, animation: &str, seconds: f32) -> Option<Pose<'_>> {
        let mut moves: Vec<_> = self
            .bones
            .iter()
            .map(|bone| Move {
                rotation: bone.rotation,
                position: Vec3::ZERO,
                scale: Vec3::ONE,
            })
            .collect();
        for (bone, tracks) in self.animations.get(animation)? {
            let to = moves.get_mut(*bone)?;
            if let Some(rotation) = sample(&tracks.rotation, seconds) {
                to.rotation += turn(rotation);
            }
            to.position = sample(&tracks.position, seconds).unwrap_or(to.position);
            to.scale = sample(&tracks.scale, seconds).unwrap_or(to.scale);
        }
        Some(Pose { rig: self, moves })
    }
}

/// GeckoLib's radians for a file's degrees.
fn turn(degrees: Vec3) -> Vec3 {
    degrees * (PI / 180.0) * vec3(-1.0, -1.0, 1.0)
}

fn numbers(json: &Json) -> Vec3 {
    let number = |i: usize| json[i].as_f64().unwrap_or(0.0) as f32;
    vec3(number(0), number(1), number(2))
}

/// One track: a lone vector, or vectors by their second.
fn keys(json: &Json) -> Vec<Key> {
    let key = |at: f32, json: &Json| {
        let vector = json.get("vector").unwrap_or(json);
        let value = |i: usize| match vector.get(i).unwrap_or(vector) {
            Json::String(formula) => Value::Formula(formula.clone()),
            number => Value::Number(number.as_f64().unwrap_or(0.0) as f32),
        };
        Key {
            at,
            value: [value(0), value(1), value(2)],
            easing: Easing::new(json["easing"].as_str().unwrap_or_default()),
        }
    };
    let mut keys: Vec<Key> = match json {
        Json::Null => Vec::new(),
        Json::Object(all) if !all.contains_key("vector") => all
            .iter()
            .take(MAX_KEYS)
            .filter_map(|(at, json)| {
                let at = at.parse::<f32>().ok().filter(|at| at.is_finite())?;
                Some(key(at, json))
            })
            .collect(),
        lone => vec![key(0.0, lone)],
    };
    keys.sort_by(|a, b| a.at.total_cmp(&b.at));
    keys
}

/// A track at `seconds`; each key eases in from the one before.
fn sample(keys: &[Key], seconds: f32) -> Option<Vec3> {
    let value = |key: &Key| {
        let [x, y, z] = &key.value;
        vec3(x.at(seconds), y.at(seconds), z.at(seconds))
    };
    let next = keys.iter().position(|key| key.at > seconds);
    let next = match next {
        Some(0) => return keys.first().map(value),
        None => return keys.last().map(value),
        Some(next) => next,
    };
    let (from, to) = (&keys[next - 1], &keys[next]);
    let along = (seconds - from.at) / (to.at - from.at);
    Some(value(from).lerp(value(to), to.easing.at(along)))
}

#[derive(Clone, Copy)]
struct Move {
    rotation: Vec3,
    position: Vec3,
    scale: Vec3,
}

struct Pose<'a> {
    rig: &'a Rig,
    moves: Vec<Move>,
}

impl Pose<'_> {
    fn bone(&self, name: &str) -> Option<usize> {
        self.rig.bones.iter().position(|bone| bone.name == name)
    }

    /// A bone that is only there to carry numbers.
    fn control(&self, name: &str) -> Vec3 {
        self.bone(name)
            .map_or(Vec3::ZERO, |i| self.moves[i].position)
    }

    fn turn(&mut self, name: &str, by: Vec3) {
        if let Some(i) = self.bone(name) {
            self.moves[i].rotation += by;
        }
    }

    fn shift(&mut self, name: &str, by: Vec3) {
        if let Some(i) = self.bone(name) {
            self.moves[i].position += by;
        }
    }

    /// `prepMatrixForBone` up to the step back from the pivot.
    fn at_pivot(&self, i: usize) -> Mat4 {
        let Move {
            rotation: r,
            position,
            scale,
        } = self.moves[i];
        Mat4::from_translation(position * vec3(-1.0, 1.0, 1.0) + self.rig.bones[i].pivot)
            * Mat4::from_euler(EulerRot::ZYX, r.z, r.y, r.x)
            * Mat4::from_scale(scale)
    }

    fn matrix(&self, i: usize) -> Mat4 {
        self.at_pivot(i) * Mat4::from_translation(-self.rig.bones[i].pivot)
    }

    fn local(&self, name: &str) -> Mat4 {
        self.bone(name).map_or(Mat4::IDENTITY, |i| self.matrix(i))
    }

    fn parents(&self, bone: usize) -> Mat4 {
        let parent = |i: &usize| self.rig.bones[*i].parent;
        std::iter::successors(parent(&bone), parent)
            .take(MAX_DEPTH)
            .fold(Mat4::IDENTITY, |below, i| self.matrix(i) * below)
    }

    fn world(&self, name: &str) -> Mat4 {
        let world = |i| self.parents(i) * self.matrix(i);
        self.bone(name).map_or(Mat4::IDENTITY, world)
    }

    fn world_at_pivot(&self, name: &str) -> Mat4 {
        let world = |i| self.parents(i) * self.at_pivot(i);
        self.bone(name).map_or(Mat4::IDENTITY, world)
    }

    /// Walking, looking, crouching, sitting and breathing, as far as the
    /// animation's controllers let them.
    fn follow(&mut self, body: &Body) {
        let let_through = |pose: &Self, name: &str| 1.0 - pose.control(name).x;
        let look = let_through(self, "HeadLookController");
        let looking = vec3(-body.head_x_rot, -body.local_head_y_rot, 0.0);
        self.turn("Head", looking * look);
        let aim = self.control("ArmPitchController");
        for (name, own) in [("RightClavicle", aim.y), ("LeftClavicle", aim.z)] {
            self.turn(name, looking * (aim.x + own).min(1.0));
        }

        let legs = let_through(self, "LegWalkController");
        let swing = let_through(self, "ArmSwingController");
        let own = self.control("ArmSwingController");
        let (walk, speed) = (body.walk_pos * 0.6662, body.walk_speed);
        let arms = [
            ("RightArm", mth_cos(walk + PI), 1.0 - own.y, body.lift[0]),
            ("LeftArm", mth_cos(walk), 1.0 - own.z, body.lift[1]),
        ];
        for (name, step, own, lift) in arms {
            self.turn(name, Vec3::X * swing * (own * step * speed + lift));
        }
        for (name, step) in [("RightLeg", mth_cos(walk)), ("LeftLeg", mth_cos(walk + PI))] {
            self.turn(name, Vec3::X * legs * step * 1.4 * speed);
        }

        if body.is_passenger {
            for (arm, leg, side) in [("RightArm", "RightLeg", 1.0), ("LeftArm", "LeftLeg", -1.0)] {
                self.turn(arm, Vec3::X * -0.62831855);
                if let Some(i) = self.bone(leg) {
                    self.moves[i].rotation = vec3(-1.4137167, 0.31415927 * side, 0.07853982 * side);
                }
            }
            for name in ["Waist", "Root"] {
                if let Some(i) = self.bone(name) {
                    self.moves[i].rotation = Vec3::ZERO;
                }
            }
        }

        if body.is_crouching {
            let crouch = let_through(self, "CrouchController");
            self.turn("Body", Vec3::X * -0.5 * crouch);
            self.turn("Neck", Vec3::X * 0.5 * crouch);
            self.shift("Head", Vec3::Y * -crouch);
            self.shift("Body", vec3(0.0, -1.5, 1.7) * crouch);
            self.shift("Waist", vec3(0.0, -0.2, 4.0) * crouch);
            self.shift("Waist", Vec3::Y * 2.0 * (1.0 - crouch));
            for name in ["RightArm", "LeftArm"] {
                self.shift(name, vec3(0.0, 0.2, -1.0) * crouch);
            }
        }

        let breath = let_through(self, "ArmBreathController");
        let age = body.age_in_ticks;
        let sway = vec3(
            breath * mth_cos(age * 0.067 - PI / 2.0) * 0.05,
            0.0,
            breath * mth_cos(age * 0.09) * 0.05 + 0.05,
        );
        self.turn("RightArm", sway);
        self.turn("LeftArm", -sway);
    }
}

/// `EasingType`'s curves; the rarer ones play as straight lines.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Easing {
    way: Way,
    curve: Curve,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Way {
    In,
    Out,
    InOut,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Curve {
    Power(i32),
    Sine,
    Expo,
    Circ,
}

impl Easing {
    fn new(name: &str) -> Self {
        let name = name.to_ascii_lowercase();
        let rest = name.strip_prefix("ease").unwrap_or_default();
        let (way, curve) = if let Some(curve) = rest.strip_prefix("inout") {
            (Way::InOut, curve)
        } else if let Some(curve) = rest.strip_prefix("in") {
            (Way::In, curve)
        } else {
            (Way::Out, rest.strip_prefix("out").unwrap_or_default())
        };
        let curve = match curve {
            "quad" => Curve::Power(2),
            "cubic" => Curve::Power(3),
            "quart" => Curve::Power(4),
            "quint" => Curve::Power(5),
            "sine" => Curve::Sine,
            "expo" => Curve::Expo,
            "circ" => Curve::Circ,
            _ => Curve::Power(1),
        };
        Self { way, curve }
    }

    fn at(self, x: f32) -> f32 {
        let ease = |x: f32| match self.curve {
            Curve::Power(power) => x.powi(power),
            Curve::Sine => 1.0 - (x * PI / 2.0).cos(),
            Curve::Expo => (10.0 * (x - 1.0)).exp2(),
            Curve::Circ => 1.0 - (1.0 - x * x).max(0.0).sqrt(),
        };
        match self.way {
            Way::In => ease(x),
            Way::Out => 1.0 - ease(1.0 - x),
            Way::InOut if x < 0.5 => ease(x * 2.0) / 2.0,
            Way::InOut => 1.0 - ease((1.0 - x) * 2.0) / 2.0,
        }
    }
}

impl Value {
    fn at(&self, seconds: f32) -> f32 {
        match self {
            Self::Number(number) => *number,
            Self::Formula(text) => {
                let mut formula = Formula { text, seconds };
                let value = formula.sum(0).filter(|value| value.is_finite());
                value.unwrap_or(0.0)
            }
        }
    }
}

/// The little of Molang these animations use: sums, products, sine and cosine
/// of degrees, and the animation's time.
struct Formula<'a> {
    text: &'a str,
    seconds: f32,
}

impl Formula<'_> {
    fn eat(&mut self, token: &str) -> bool {
        self.text = self.text.trim_start();
        let rest = self.text.strip_prefix(token);
        self.text = rest.unwrap_or(self.text);
        rest.is_some()
    }

    fn sum(&mut self, depth: usize) -> Option<f32> {
        let mut sum = self.product(depth)?;
        loop {
            if self.eat("+") {
                sum += self.product(depth)?;
            } else if self.eat("-") {
                sum -= self.product(depth)?;
            } else {
                return Some(sum);
            }
        }
    }

    fn product(&mut self, depth: usize) -> Option<f32> {
        let mut product = self.factor(depth)?;
        loop {
            if self.eat("*") {
                product *= self.factor(depth)?;
            } else if self.eat("/") {
                product /= self.factor(depth)?;
            } else {
                return Some(product);
            }
        }
    }

    fn factor(&mut self, depth: usize) -> Option<f32> {
        if depth > MAX_DEPTH {
            return None;
        }
        if self.eat("-") {
            return Some(-self.factor(depth + 1)?);
        }
        if self.eat("query.anim_time") || self.eat("q.anim_time") {
            return Some(self.seconds);
        }
        let of: fn(f32) -> f32 = if self.eat("math.sin") {
            |degrees| degrees.to_radians().sin()
        } else if self.eat("math.cos") {
            |degrees| degrees.to_radians().cos()
        } else {
            |value| value
        };
        if self.eat("(") {
            let inner = self.sum(depth + 1)?;
            return self.eat(")").then(|| of(inner));
        }
        let end = self.text.find(|c: char| !c.is_ascii_digit() && c != '.');
        let (number, rest) = self.text.split_at(end.unwrap_or(self.text.len()));
        self.text = rest;
        number.parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rig() -> Rig {
        let geo = serde_json::json!({ "minecraft:geometry": [{ "bones": [
            { "name": "Body", "pivot": [0, 12, 0] },
            { "name": "RightArm", "parent": "Body", "pivot": [-6, 22, 0] },
            { "name": "Loop", "parent": "Loop" },
        ]}]});
        let animations = serde_json::json!({ "animations": { "swing": { "bones": {
            "RightArm": { "rotation": {
                "0.0": { "vector": [0, 0, 0] },
                "1.0": { "vector": [-90, 0, 0], "easing": "easeInQuad" },
            }},
            "Body": { "position": { "vector": ["1 + math.sin(query.anim_time * 90) * 2", 0, 0] } },
        }}}});
        Rig::new(&geo, &animations).unwrap()
    }

    #[test]
    fn keys_ease_in_from_the_one_before() {
        let keys = &rig().animations["swing"];
        let arm = keys.iter().find(|(bone, _)| *bone == 1).unwrap();
        assert_eq!(sample(&arm.1.rotation, 0.5).unwrap().x, -22.5);
        assert_eq!(sample(&arm.1.rotation, 9.0).unwrap().x, -90.0);
        assert_eq!(Easing::new("").at(0.3), 0.3);
        assert!((Easing::new("easeInOutQuad").at(0.75) - 0.875).abs() < 1e-6);
    }

    #[test]
    fn an_arm_turned_by_its_file_points_forward() {
        let rig = rig();
        let pose = rig.pose("swing", 1.0).unwrap();
        // A player's hand hangs 10 pixels under the shoulder, and forward is
        // -Z.
        let arm = flip() * pose.world("RightArm") * flip();
        let hand = arm.transform_point3(vec3(-6.0, 12.0, 0.0));
        assert!(hand.abs_diff_eq(vec3(-3.0, 2.0, -10.0), 1e-4), "{hand}");
    }

    #[test]
    fn formulas_and_bones_have_limits() {
        let value = |text: &str| Value::Formula(text.to_owned()).at(1.0);
        assert!((value("82.5 + math.sin((query.anim_time + 2) * 30) * 3") - 85.5).abs() < 1e-4);
        assert_eq!(value("-(2 - 3) * 4 / 2"), 2.0);
        assert_eq!(value(&"(".repeat(10_000)), 0.0);
        assert_eq!(value("1 / 0"), 0.0);
        let rig = rig();
        assert!(rig.pose("swing", 0.0).unwrap().world("Loop").is_finite());
    }

    #[test]
    fn messages_start_and_stop_an_animation() {
        let payload = |number: u8, animation: u8| {
            let mut bytes = b"\x0fmowziesmobs:net".to_vec();
            bytes.extend([number, 7, animation]);
            bytes
        };
        let read = |bytes: Vec<u8>| match event(&bytes) {
            Some(Ok(NetworkEvent::PlayerAction(message))) => Some(message),
            _ => None,
        };
        let started = read(payload(9, 4)).unwrap();
        assert_eq!((started.player, started.starts), (7, true));
        assert_eq!(read(payload(9, 0)), None);
        let mut actions = Actions::default();
        actions.apply(started, 100);
        assert_eq!(actions.0.len(), 1);
        actions.apply(read(payload(11, 5)).unwrap(), 101);
        assert_eq!(actions.0.len(), 1);
        actions.apply(read(payload(11, 4)).unwrap(), 101);
        assert!(actions.0.is_empty());
    }
}
