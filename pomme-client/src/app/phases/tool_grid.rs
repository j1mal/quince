//! What GregTech draws on the block its tools point at
//! (`BlockHighlightRenderer`): lines that part the face into nine, and in each
//! part a picture of what a click there does. Which side a part stands for,
//! which tool goes with which pipe and the pictures' names are the mod's; what
//! a machine can do is read from the fields it sends.

use std::sync::LazyLock;

use glam::{DVec3, Vec3};
use serde::Deserialize;
use simdnbt::owned::NbtCompound;

use crate::app::input::{Action, InputState};
use crate::app::phases::in_game::GameState;
use crate::entity::recorded::texture_index;
use crate::player::interaction::{BlockHitResult, HitResult};
use crate::player::inventory::item_resource_name;
use crate::renderer::Renderer;
use crate::renderer::chunk::block_lighter::LightLevels;
use crate::renderer::pipelines::custom_geometry::{
    CustomQuad, CustomRender, CustomTexture, CustomVertex,
};
use crate::world::block::BlockStateData;
use crate::world::block::model::Direction;
use crate::world::block::synced::{self, Placed};

/// How far the pictures lie above the face.
const LIFT: f32 = 0.01;
/// The lines' width in pixels of the screen.
const LINE: f32 = 3.;
/// The pictures of the sides the cursor isn't on.
const FAINT: [u8; 4] = [255, 255, 255, 0x44];
const CLEAR: [u8; 4] = [255; 4];

#[derive(Deserialize)]
struct Data {
    /// How the names of blocks end that leave each click to the item, though
    /// their class has a use of its own.
    clicks_pass: Vec<String>,
    /// What the name of each picture follows.
    folder: String,
}

static DATA: LazyLock<Option<Data>> = LazyLock::new(|| {
    if !pomme_modpack::active()?.has_mod("gtceu") {
        return None;
    }
    let read = serde_json::from_str(include_str!("../../../../modded/compat/gtceu_tools.json"));
    read.inspect_err(|error| tracing::error!("gtceu_tools.json: {error}"))
        .ok()
});

/// Whether a click on `block` is the held item's, whatever the export says.
pub fn lets_pass(block: &str) -> bool {
    let Some(data) = DATA.as_ref().filter(|_| block.starts_with("gtceu:")) else {
        return false;
    };
    let ends = |end: &String| block.ends_with(end.as_str());
    data.clicks_pass.iter().any(ends) && !synced::is_synced(block)
}

/// Every picture but those of the pipes.
const PICTURES: [&str; 10] = [
    "front_facing_rotation",
    "io_facing_rotation",
    "pause",
    "start",
    "mute",
    "sound",
    "allow_input",
    "attach_cover",
    "remove_cover",
    "cover_settings",
];

pub fn textures() -> impl Iterator<Item = String> {
    DATA.as_ref().into_iter().flat_map(|data| {
        let pipes = synced::pipe_icons().into_iter();
        PICTURES
            .into_iter()
            .chain(pipes)
            .map(|name| data.image(name))
    })
}

impl Data {
    /// A picture by its name here, or by the one an atlas would have for it.
    fn image(&self, name: &str) -> String {
        match name.split_once(':') {
            Some((space, path)) => format!("{space}:textures/{path}.png"),
            None => format!("{}{name}.png", self.folder),
        }
    }
}

/// The block pointed at, and who points.
struct Pointed<'a> {
    block: &'a BlockStateData,
    nbt: Option<&'a NbtCompound>,
    hit: BlockHitResult,
    held: &'a str,
    sneaking: bool,
    /// Whether the neighbour on that side is air.
    open: &'a dyn Fn(Direction) -> bool,
    /// Whether the block can face that way.
    faces: &'a dyn Fn(Direction) -> bool,
}

impl Pointed<'_> {
    fn holds(&self, tool: &str) -> bool {
        synced::is_tool(self.held, tool)
    }

    fn placed(&self) -> Placed {
        self.nbt
            .and_then(|nbt| synced::placed(self.block.id(), nbt))
            .unwrap_or_default()
    }

    fn has(&self, field: &str) -> bool {
        synced::has_field(self.block.id(), field)
    }

    fn is_on(&self, field: &str) -> Option<bool> {
        synced::field(self.block.id(), self.nbt?, field).map(synced::is_on)
    }

    fn side(&self, field: &str) -> Option<Direction> {
        synced::side_of(synced::field(self.block.id(), self.nbt?, field)?)
    }

    fn front(&self) -> Option<Direction> {
        Direction::from_str(self.block.properties().get("facing")?)
    }
}

/// What a tool shows: a picture for each side, or the one of the face alone.
enum Shown<'a> {
    Grid(Box<dyn Fn(Direction) -> Option<&'a str> + 'a>),
    One(&'a str),
}

fn shown<'a>(at: &'a Pointed) -> Option<Shown<'a>> {
    let block = at.block.id();
    if !synced::is_synced(block) {
        return None;
    }
    if let Some(pipe) = synced::pipe(block) {
        let picture = |joined| match joined {
            true => pipe.joined_icon.as_str(),
            false => pipe.free_icon.as_str(),
        };
        let placed = at.placed();
        if at.holds(&pipe.tool) {
            let shuts = at.sneaking && pipe.blocks;
            return Some(Shown::Grid(Box::new(move |side| {
                Some(picture(match shuts {
                    true => placed.is_blocked(side),
                    false => placed.is_joined(side),
                }))
            })));
        }
        // Another pipe of its kind shows where it can go.
        if synced::pipe(at.held).is_some_and(|held| held.kind == pipe.kind) {
            let open = at.open;
            return Some(Shown::Grid(Box::new(move |side| {
                open(side).then(|| picture(true))
            })));
        }
        return on_covers(at);
    }
    let front = at.front();
    let outputs = at.has("outputFacingItems") || at.has("outputFacingFluids");
    if at.holds("wrench") {
        return Some(Shown::Grid(Box::new(move |side| {
            if !at.sneaking {
                // Where it puts what it makes.
                let turns = outputs || at.has("outputFacing");
                return (turns && front != Some(side)).then_some("io_facing_rotation");
            }
            let extended = at.block.properties().get("upwards_facing").is_some();
            let known = (at.faces)(side);
            (known && (front != Some(side) || extended)).then_some("front_facing_rotation")
        })));
    }
    if at.holds("screwdriver") && outputs {
        let sides = ["outputFacingItems", "outputFacingFluids"].map(|field| at.side(field));
        let placed = at.placed();
        return Some(Shown::Grid(Box::new(move |side| {
            if placed.is_covered(side) {
                return Some("cover_settings");
            }
            sides.contains(&Some(side)).then_some("allow_input")
        })));
    }
    if at.holds("mallet") {
        let own = ["workingEnabled", "isWorkingEnabled"];
        let own = own.iter().find_map(|field| at.is_on(field));
        let works = match own {
            Some(works) => works,
            None if at.has("recipeLogic") => {
                at.placed().look("recipe_logic_status") != Some("suspend")
            }
            None => return None,
        };
        return Some(Shown::One(if works { "pause" } else { "start" }));
    }
    if at.holds("hammer") && at.has("isMuffled") {
        let muffled = at.is_on("isMuffled") == Some(true);
        return Some(Shown::One(if muffled { "sound" } else { "mute" }));
    }
    on_covers(at)
}

/// What a tool does to covers, or where a cover can go.
fn on_covers<'a>(at: &'a Pointed) -> Option<Shown<'a>> {
    let placed = at.placed();
    let any = Direction::VALUES
        .into_iter()
        .any(|side| placed.is_covered(side));
    let picture = if at.holds("crowbar") {
        "remove_cover"
    } else if at.holds("screwdriver") {
        "cover_settings"
    } else if synced::is_cover(at.held) {
        return Some(Shown::Grid(Box::new(move |side| {
            (!placed.is_covered(side)).then_some("attach_cover")
        })));
    } else {
        return None;
    };
    any.then(|| {
        Shown::Grid(Box::new(move |side| {
            placed.is_covered(side).then_some(picture)
        }))
    })
}

/// `GTUtil.determineWrenchingSide`: the side a click at `at` on `face` means.
/// The middle is the face's own, the corners the one behind.
fn side_at(face: Direction, at: Vec3) -> Direction {
    use Direction::{Down, East, North, South, Up, West};
    let third = |v: f32| match v {
        v if v < 0.25 => -1,
        v if v > 0.75 => 1,
        _ => 0,
    };
    let [x, y, z] = at.to_array().map(third);
    let ((a, less, more), (b, below, above)) = match face {
        Down | Up => ((x, West, East), (z, North, South)),
        North | South => ((x, West, East), (y, Down, Up)),
        West | East => ((z, North, South), (y, Down, Up)),
    };
    match (a, b) {
        (0, 0) => face,
        (-1, 0) => less,
        (_, 0) => more,
        (0, -1) => below,
        (0, _) => above,
        _ => face.opposite(),
    }
}

/// The directions across and up `face`, as one who looks at it sees them.
/// Seen from above and below, up is north.
fn axes(face: Direction) -> (Vec3, Vec3) {
    let out = Vec3::from(face.offset().map(|v| v as f32));
    let up = match face {
        Direction::Up | Direction::Down => Vec3::NEG_Z,
        _ => Vec3::Y,
    };
    (up.cross(out), up)
}

/// Whether a picture on `face` is upside down: the mod turns those of a grid
/// half round on every face but the lower one, a single one on top alone.
fn turned(face: Direction, grid: bool) -> bool {
    face == Direction::Up || grid && face != Direction::Down
}

/// Where the block is seen from.
pub struct View {
    anchor: DVec3,
    eye: DVec3,
    /// How much of the world a pixel covers, at a distance of one block.
    pixel: f32,
}

impl View {
    pub fn new(renderer: &Renderer, partial_tick: f32, anchor: DVec3, eye: DVec3) -> Self {
        let high = 2. * (renderer.view_height(partial_tick) / 2.).tan();
        Self {
            anchor,
            eye,
            pixel: high / renderer.screen_height().max(1) as f32,
        }
    }

    /// Half the width of a line at `middle`, from the anchor, that is wide
    /// along `wide`: as many pixels however slanted it is seen.
    fn half_line(&self, middle: Vec3, wide: Vec3) -> f32 {
        let to = middle - (self.eye - self.anchor).as_vec3();
        let slant = to.normalize_or_zero().cross(wide).length().max(0.2);
        LINE / 2. * self.pixel * to.length().max(0.5) / slant
    }
}

/// Adds what the player's tool shows on the block they point at.
pub fn draw(
    quads: &mut Vec<CustomQuad>,
    game: &GameState,
    input: &InputState,
    view: &View,
    millis: i64,
) {
    let Some(HitResult::Block(hit)) = game.interaction.target.filter(|_| DATA.is_some()) else {
        return;
    };
    let [Some(held), _] = game.player.inventory.hand_stacks(input.selected_slot()) else {
        return;
    };
    let pos = hit.block_pos;
    let state = game.chunk_store.get_block_state(pos.x, pos.y, pos.z);
    let table = game.block_registry.block_state_table();
    let entity = game.chunk_store.block_entities.get(&pos);
    let held = item_resource_name(held.kind);
    let pointed = Pointed {
        block: table.block_state_data(state),
        nbt: entity.map(|entity| &entity.nbt),
        hit,
        held: &held,
        sneaking: input.performing_action(Action::Sneak),
        open: &|side| {
            let [x, y, z] = side.offset();
            let state = (game.chunk_store).get_block_state(pos.x + x, pos.y + y, pos.z + z);
            table.block_state_data(state).is_air()
        },
        faces: &|side| table.with_property(state, "facing", side.name()).is_some(),
    };
    push(quads, &pointed, texture_index, view, millis);
}

/// Adds the grid, or the picture, of what `at` points at.
fn push(
    quads: &mut Vec<CustomQuad>,
    at: &Pointed,
    texture: impl Fn(&str) -> Option<u16>,
    view: &View,
    millis: i64,
) {
    let Some(data) = DATA.as_ref() else {
        return;
    };
    let Some(shown) = shown(at) else {
        return;
    };
    let face = at.hit.face;
    let (across, up) = axes(face);
    let out = Vec3::from(face.offset().map(|v| v as f32));
    let corner = at.hit.block_pos.corner();
    let middle = (corner - view.anchor).as_vec3() + 0.5 + out * (0.5 + LIFT);
    let spot = |x: f32, y: f32, lift: f32| middle + across * x + up * y + out * lift;
    let way = match turned(face, matches!(shown, Shown::Grid(_))) {
        true => -1.,
        false => 1.,
    };
    let mut picture = |name: &str, x: f32, y: f32, half: f32, color| {
        let Some(texture) = texture(&data.image(name)) else {
            return;
        };
        let ends = [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)];
        quads.push(quad(
            CustomTexture::Recorded(texture),
            ends.map(|(a, b)| spot(x + a * half, y + b * half, 0.001)),
            ends.map(|(a, b)| [(1. + a * way) / 2., (1. - b * way) / 2.]),
            color,
        ));
    };
    let of_side = match shown {
        Shown::One(name) => return picture(name, 0., 0., 0.25, CLEAR),
        Shown::Grid(of_side) => of_side,
    };
    let aimed = side_at(face, (at.hit.hit_point - corner).as_vec3());
    for (x, y) in (-1..=1).flat_map(|x| (-1..=1).map(move |y| (x as f32, y as f32))) {
        let part = across * x * 0.375 + up * y * 0.375 + 0.5 + out * 0.5;
        let side = side_at(face, part);
        if let Some(name) = of_side(side) {
            let color = if side == aimed { CLEAR } else { FAINT };
            // A quarter of the block, less a fifth of a pixel on each side.
            picture(name, x * 0.375, y * 0.375, 0.125 - 0.2 / 16., color);
        }
    }
    let [thin, flat] = [across, up].map(|wide| view.half_line(middle, wide));
    let color = line_color(millis);
    let ends = [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)];
    for (x, y, wide, high) in [
        (-0.25, 0., thin, 0.5),
        (0.25, 0., thin, 0.5),
        (0., -0.25, 0.5, flat),
        (0., 0.25, 0.5, flat),
    ] {
        quads.push(quad(
            CustomTexture::White,
            ends.map(|(a, b)| spot(x + a * wide, y + b * high, 0.)),
            [[0.; 2]; 4],
            color,
        ));
    }
}

/// They breathe between blue and white.
fn line_color(millis: i64) -> [u8; 4] {
    // `% (800 * PI)`, a float's.
    let phase = (millis as f64 % 2513.2742) / 800.;
    let pale = 0.2 + (phase.sin() as f32) / 2.;
    let pale = (pale.clamp(0., 1.) * 255.) as u8;
    [pale, pale, 255, 255]
}

fn quad(
    texture: CustomTexture,
    corners: [Vec3; 4],
    uvs: [[f32; 2]; 4],
    color: [u8; 4],
) -> CustomQuad {
    CustomQuad {
        texture,
        render: CustomRender::Translucent,
        corners: std::array::from_fn(|i| CustomVertex {
            position: corners[i].into(),
            uv: uvs[i],
            color,
            // None: they take no diffuse light.
            normal: [0; 4],
            light: LightLevels::FULL_BRIGHT.lane(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use glam::vec3;

    use super::*;

    #[test]
    fn the_middle_is_the_face_and_the_corners_are_behind() {
        for face in Direction::VALUES {
            let out = Vec3::from(face.offset().map(|v| v as f32));
            let (across, up) = axes(face);
            let at = |x: f32, y: f32| side_at(face, 0.5 + out * 0.5 + across * x + up * y);
            assert_eq!(at(0., 0.), face);
            assert_eq!(at(0.4, 0.4), face.opposite());
            assert_eq!(at(-0.4, 0.4), face.opposite());
            // Each edge means the side it lies at.
            for (x, y) in [(0.4, 0.), (-0.4, 0.), (0., 0.4), (0., -0.4)] {
                let to = (across * x + up * y).normalize().round();
                assert_eq!(Vec3::from(at(x, y).offset().map(|v| v as f32)), to);
            }
        }
    }

    #[test]
    fn the_line_between_the_parts_is_the_middles() {
        let on = |x, y| side_at(Direction::North, vec3(x, y, 0.));
        assert_eq!(on(0.25, 0.75), Direction::North);
        assert_eq!(on(0.249, 0.5), Direction::West);
        assert_eq!(on(0.5, 0.76), Direction::Up);
    }

    #[test]
    fn lines_are_as_many_pixels_wide_from_anywhere() {
        let view = View {
            anchor: DVec3::ZERO,
            eye: DVec3::ZERO,
            pixel: 0.002,
        };
        let straight = view.half_line(Vec3::Z * 3., Vec3::X);
        assert!((straight - 0.009).abs() < 1e-6);
        // Seen at a slant it is wider in the world.
        assert!(view.half_line(vec3(0., -2., 2.), Vec3::Y) > straight);
        assert!(view.half_line(Vec3::Y, Vec3::Y).is_finite());
        assert!(view.half_line(Vec3::ZERO, Vec3::Y).is_finite());
    }

    #[test]
    fn pictures_turn_as_the_mods_do() {
        use Direction::{Down, North, Up};
        let all = |grid| [Up, North, Down].map(|face| turned(face, grid));
        assert_eq!(all(true), [true, true, false]);
        assert_eq!(all(false), [true, false, false]);
    }

    #[test]
    fn the_data_reads() {
        let text = include_str!("../../../../modded/compat/gtceu_tools.json");
        let data: Data = serde_json::from_str(text).unwrap();
        assert_eq!(data.image("gtceu:gui/a"), "gtceu:textures/gui/a.png");
        assert!(data.image("pause").ends_with("/tool_pause.png"));
    }

    #[test]
    fn the_lines_never_leave_their_range() {
        for millis in (0..6000).step_by(7) {
            let [r, g, b, a] = line_color(millis);
            assert_eq!((r, b, a), (g, 255, 255));
        }
    }
}
