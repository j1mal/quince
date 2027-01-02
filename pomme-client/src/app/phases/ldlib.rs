//! Opens the screens of mods built on LDLib, which come without the game's
//! own message for a menu, and carries what is done on them to the server.

use std::time::Instant;

use glam::{Vec2, Vec3, vec2};
use pomme_item::ItemStack;

use crate::app::phases::in_game::{ContainerScreen, GameState, OpenContainer};
use crate::audio::AudioEngine;
use crate::net::sender::PacketSender;
use crate::player::inventory::item_resource_name;
use crate::position::BlockPos;
use crate::renderer::chunk::atlas::AtlasRegion;
use crate::renderer::chunk::block_lighter::LightLevels;
use crate::renderer::chunk::mesh_source::MeshSource;
use crate::renderer::entity_model::pack_normal;
use crate::renderer::pipelines::custom_geometry::{
    CustomQuad, CustomRender, CustomTexture, CustomVertex,
};
use crate::renderer::pipelines::menu_overlay::MenuElement;
use crate::renderer::{EntityPreview, Renderer};
use crate::ui::container::{ContainerInput, ContainerResult, DragState};
use crate::ui::ldlib_screen::scene::{Eye, Scene};
use crate::ui::ldlib_screen::{self, Message, Screen, State};
use crate::ui::recorded_screen::Around;
use crate::world::block::model::{BakedQuad, Direction};
use crate::world::block::render_assets::{BlockRenderView, ModelSeed};
use crate::world::block::synced;
use crate::world::chunk::ChunkStore;

pub enum Taken {
    Opened(Box<OpenContainer>),
    /// The menu of a screen the pack doesn't have, which the server should
    /// close again.
    Unknown(i32),
    Changed,
}

/// Takes in what the server says about a screen.
pub fn take(game: &mut GameState, selected: u8, message: Message) -> Taken {
    match message {
        Message::Update { menu, data } => {
            let Some(open) = game.open_container.as_mut().filter(|open| open.id == menu) else {
                return Taken::Changed;
            };
            if let (ContainerScreen::Ldlib(screen), Some(state)) = (open.screen, &mut open.ldlib) {
                state.update(screen, &data);
                if let Some(next) = state.next.take() {
                    reform(&mut open.screen, &mut open.slots, next);
                }
                if let (Some(count), ItemStack::Present(held)) =
                    (state.cursor_count.take(), &mut game.cursor_item)
                {
                    held.count = count;
                    if count <= 0 {
                        game.cursor_item = ItemStack::Empty;
                    }
                }
            }
            Taken::Changed
        }
        Message::Open {
            menu,
            block,
            side,
            hand,
            data,
        } => {
            let cover = block.zip(side).and_then(|(at, side)| {
                let entity = game.chunk_store.block_entities.get(&at)?;
                let state = game.chunk_store.get_block_state(at.x, at.y, at.z);
                let block = game.block_registry.block_state_data(state).id();
                synced::cover(block, &entity.nbt, side)
            });
            let name = block.map(|at| {
                let state = game.chunk_store.get_block_state(at.x, at.y, at.z);
                game.block_registry.block_state_data(state).id()
            });
            let held = hand.and_then(|hand| {
                let [main, off] = game.player.inventory.hand_stacks(selected);
                let held = if hand == 0 { main } else { off }?;
                Some(item_resource_name(held.kind))
            });
            let screen = match (side, &cover) {
                _ if hand.is_some() => held.as_deref().and_then(ldlib_screen::of_item),
                (None, _) => name.and_then(ldlib_screen::of_block),
                (Some(_), cover) => cover.as_deref().and_then(ldlib_screen::of_cover),
            };
            let Some(screen) = screen else {
                tracing::warn!("The pack has no LDLib screen for {name:?}, {cover:?}, {held:?}");
                return Taken::Unknown(menu);
            };
            tracing::info!("The server opened LDLib menu {menu}");
            let mut open = open(menu, screen, &data);
            if let Some(state) = &mut open.ldlib {
                let look = game.player.look_dir;
                state.scene = Scene::seen(look.y_rot_deg(), look.x_rot_deg());
                state.yaw = look.y_rot_deg();
                state.block = block;
                state.side = side;
            }
            Taken::Opened(Box::new(open))
        }
    }
}

/// Goes on with the same screen in another form, whose slots may be more.
fn reform(screen: &mut ContainerScreen, slots: &mut Vec<ItemStack>, next: &'static Screen) {
    let count = next.menu().slot_count().max(slots.len());
    slots.resize(count, ItemStack::Empty);
    *screen = ContainerScreen::Ldlib(next);
}

fn open(menu: i32, screen: &'static Screen, data: &[u8]) -> OpenContainer {
    let (screen, state) = State::opened(screen, data);
    OpenContainer {
        id: menu,
        title: String::new(),
        #[cfg(feature = "test-harness")]
        menu: pomme_registry::builtin::MenuKind::Generic9x1,
        screen: ContainerScreen::Ldlib(screen),
        slots: vec![ItemStack::Empty; screen.menu().slot_count()],
        data: [0; 10],
        anvil: None,
        enchant: None,
        smithing: None,
        stonecutter: None,
        merchant: None,
        recorded: Default::default(),
        ldlib: Some(state),
        state_id: 0,
    }
}

/// Puts an opened screen before the player.
pub fn show(game: &mut GameState, open: OpenContainer) {
    game.inventory_open = false;
    game.inv_drag = None;
    game.inv_last_click = None;
    game.open_container = Some(open);
    game.sync_container_from_inventory();
}

/// Reads the machine's fields that the screen shows, and draws the machine
/// where the screen has it.
pub fn scene(
    open: &mut OpenContainer,
    chunks: &ChunkStore,
    view: BlockRenderView<'_>,
    renderer: &Renderer,
) -> Option<EntityPreview> {
    let (ContainerScreen::Ldlib(screen), Some(state)) = (open.screen, &mut open.ldlib) else {
        return None;
    };
    let at = state.block?;
    let block_at = |at: BlockPos| chunks.get_block_state(at.x, at.y, at.z);
    let block = view.block_state_table().block_state_data(block_at(at)).id();
    let nbt = chunks.block_entities.get(&at).map(|entity| &entity.nbt);
    for field in screen.fields() {
        if let Some(number) = nbt.and_then(|nbt| synced::number(block, nbt, field)) {
            state.fields.insert(field.to_owned(), number);
        }
    }

    if let (Some(side), Some(nbt)) = (state.side, nbt) {
        for (widget, field, names) in screen.by_fields() {
            if let Some(value) = synced::cover_choice(block, nbt, side, field, names) {
                state.looks.insert(widget, value);
            }
        }
    }

    if let Some(side) = state.side {
        let by = side.offset();
        let beside = BlockPos::new(at.x + by[0], at.y + by[1], at.z + by[2]);
        state.beside_pipes(screen, |own| {
            let state = block_at(if own { at } else { beside });
            let block = view.block_state_table().block_state_data(state).id();
            ldlib_screen::is_item_pipe(block)
        });
    }

    for (widget, field, names) in screen.chosen() {
        if let Some(value) = nbt.and_then(|nbt| synced::own_choice(block, nbt, field, names)) {
            state.looks.insert(widget, value);
        }
    }

    let waits = screen.waits().zip(nbt);
    let waits = waits.and_then(|(field, nbt)| synced::waits(block, nbt, field));
    state.waits = waits.map(|lines| {
        lines
            .iter()
            .filter_map(|it| ldlib_screen::line(it))
            .collect()
    });

    let eye = state.scene.eye()?;
    let mut quads = Vec::new();
    let mut add = |by: Option<Direction>| {
        let by = by.map_or([0; 3], |side| side.offset());
        let at = BlockPos::new(at.x + by[0], at.y + by[1], at.z + by[2]);
        let state = block_at(at);
        let own = view.get_baked_model(state, ModelSeed::First);
        let id = view.block_state_table().block_state_data(state).id();
        let own = own.and_then(|model| {
            let entity = chunks.block_entities.get(&at);
            let placed = entity.and_then(|entity| synced::placed(id, &entity.nbt));
            synced::quads(model, placed.as_ref())
        });
        let plain = || view.model_quads(state, ModelSeed::First);
        let shown = match &own {
            Some(own) => own.iter().collect(),
            None => plain().unwrap_or_default(),
        };
        let tints = view.display_tints(state, &shown);
        let from = glam::IVec3::from(by).as_vec3() - 0.5;
        for quad in shown {
            let tint = quad.tint_index.and_then(|index| tints.get(index as usize));
            let tint = tint.copied().unwrap_or(0xFF_FFFF);
            let region = renderer.uv_map().region(quad.texture);
            let ghost = by != [0; 3];
            push_block_quad(&mut quads, &eye, quad, region, (from, tint), ghost);
        }
    };
    add(None);
    // What is around it shines through, the farthest first.
    let mut around = Direction::VALUES;
    let far = |side: &Direction| eye.distance(side.step().as_vec3());
    around.sort_by(|a, b| far(b).total_cmp(&far(a)));
    around.into_iter().for_each(|side| add(Some(side)));

    let scene = &state.scene;
    if let Some(side) = scene.selected {
        push_frame(&mut quads, &eye, side, 0.0, [0.0, 1.0, 0.0, 1.0]);
    }
    if let Some(side) = scene.hovered.filter(|_| scene.hovered != scene.selected) {
        push_frame(&mut quads, &eye, side, 0.0, [1.0; 4]);
    }
    for (side, auto, mut color) in screen.outputs() {
        let Some(side) = state.fields.get(side) else {
            continue;
        };
        if state.fields.get(auto) != Some(&1) {
            color[3] = 143.0 / 255.0;
        }
        push_frame(&mut quads, &eye, Direction::from_3d(*side), 1.0, color);
    }
    Some(EntityPreview {
        rect: state.scene.rect?,
        lit_from_below: false,
        infos: Vec::new(),
        blocks: Vec::new(),
        quads,
    })
}

/// How often a side is cut in each direction, as its picture is drawn without
/// regard to how far its corners are.
const CUTS: usize = 4;

fn push_block_quad(
    quads: &mut Vec<CustomQuad>,
    eye: &Eye,
    quad: &BakedQuad,
    region: AtlasRegion,
    (from, tint): (Vec3, u32),
    ghost: bool,
) {
    let corners = quad.positions.map(|at| Vec3::from(at) + from);
    let out = (corners[2] - corners[0]).cross(corners[3] - corners[1]);
    if !eye.sees(corners[0], out) {
        return;
    }
    let shade = match quad.shade_face {
        Some(Direction::Down) => 0.5,
        Some(Direction::North | Direction::South) => 0.8,
        Some(Direction::East | Direction::West) => 0.6,
        _ => 1.0,
    };
    let [_, r, g, b] = tint.to_be_bytes();
    let [r, g, b] = [r, g, b].map(|part| (f32::from(part) * shade) as u8);
    let color = [r, g, b, if ghost { 110 } else { 255 }];
    let render = match ghost {
        true => CustomRender::Translucent,
        false => CustomRender::Cutout,
    };
    let uvs = quad.uvs.map(|[u, v]| {
        vec2(
            region.u_min + (region.u_max - region.u_min) * u,
            region.v_min + (region.v_max - region.v_min) * v,
        )
    });
    let corner = |a: usize, b: usize| {
        let (a, b) = (a as f32 / CUTS as f32, b as f32 / CUTS as f32);
        let at = corners[0]
            .lerp(corners[1], a)
            .lerp(corners[3].lerp(corners[2], a), b);
        let uv = uvs[0].lerp(uvs[1], a).lerp(uvs[3].lerp(uvs[2], a), b);
        Some((eye.place(at)?, uv))
    };
    for a in 0..CUTS {
        for b in 0..CUTS {
            let part = [(a, b), (a + 1, b), (a + 1, b + 1), (a, b + 1)];
            let [Some(p), Some(q), Some(r), Some(s)] = part.map(|(a, b)| corner(a, b)) else {
                continue;
            };
            quads.push(CustomQuad {
                texture: CustomTexture::BlockAtlas,
                render,
                corners: [p, q, r, s].map(|(at, uv)| vertex(at, uv, color)),
            });
        }
    }
}

/// `SceneWidget.drawFacingBorder`: a line around a side, `inner` pixels of the
/// block further in than the outermost, seen through all else.
fn push_frame(
    quads: &mut Vec<CustomQuad>,
    eye: &Eye,
    side: Direction,
    inner: f32,
    color: [f32; 4],
) {
    let out = side.step().as_vec3();
    let up = if side.axis() == 1 { Vec3::Z } else { Vec3::Y };
    let across = up.cross(out);
    let color = color.map(|part| (part * 255.0) as u8);
    let (near, far) = (2.0 * inner, 16.0 - 2.0 * inner);
    let lines = [
        [near, near, far, near + 1.0],
        [near, far - 1.0, far, far],
        [near, near + 1.0, near + 1.0, far - 1.0],
        [far - 1.0, near + 1.0, far, far - 1.0],
    ];
    for [x0, y0, x1, y1] in lines {
        let corner = |(x, y): (f32, f32)| {
            let at = out * 0.5 + across * (x / 16.0 - 0.5) + up * (y / 16.0 - 0.5);
            // Before everything, whatever is nearer.
            Some(eye.place(at)?.truncate().extend(FRONT))
        };
        let [Some(p), Some(q), Some(r), Some(s)] =
            [(x0, y0), (x0, y1), (x1, y1), (x1, y0)].map(corner)
        else {
            continue;
        };
        // Both ways round, as it is seen from behind too.
        for corners in [[p, q, r, s], [s, r, q, p]] {
            quads.push(CustomQuad {
                texture: CustomTexture::White,
                render: CustomRender::Translucent,
                corners: corners.map(|at| vertex(at, Vec2::splat(0.5), color)),
            });
        }
    }
}

/// How far to the front a frame is, of the 1000 that `PictureInPicture` has.
const FRONT: f32 = 900.0;

fn vertex(at: Vec3, uv: Vec2, color: [u8; 4]) -> CustomVertex {
    CustomVertex {
        position: at.into(),
        uv: uv.into(),
        color,
        // The shade is in the colour, so this looks to the light: up, which is
        // less on a screen.
        normal: pack_normal(Vec3::NEG_Y),
        light: LightLevels::FULL_BRIGHT.lane(),
    }
}

/// Draws the screen and sends what was pressed.
#[allow(clippy::too_many_arguments)]
pub fn build(
    elements: &mut Vec<MenuElement>,
    size: (f32, f32, f32),
    cursor: (f32, f32),
    input: &ContainerInput,
    screen: &'static Screen,
    around: &Around,
    open: &mut OpenContainer,
    (held, drag, last_click): (
        &ItemStack,
        &mut Option<DragState>,
        &mut Option<(u16, Instant)>,
    ),
    (sender, audio): (&PacketSender, &AudioEngine),
) -> ContainerResult {
    let state = open.ldlib.get_or_insert_with(|| State::new(screen, &[]));
    let slots = &mut open.slots;
    let result = ldlib_screen::build(
        elements, size, cursor, input, screen, state, around, slots, held, drag, last_click,
    );
    state.watch_filter(screen, slots);
    if let Some(next) = state.next.take() {
        reform(&mut open.screen, slots, next);
        *drag = None;
    } else if let Some(next) = state.turned(screen) {
        // The player's own slots stay; the server fills the others anew.
        let (old, new) = (screen.menu(), next.menu());
        slots.resize(new.slot_count(), ItemStack::Empty);
        for (at, slot) in slots.iter_mut().enumerate() {
            let own = new.player_menu_slot(at);
            if own.is_none() || own != old.player_menu_slot(at) {
                *slot = ItemStack::Empty;
            }
        }
        open.screen = ContainerScreen::Ldlib(next);
        *drag = None;
    }
    for packet in state.outbox.drain(..) {
        sender.send(packet);
    }
    if std::mem::take(&mut state.pressed) {
        audio.play_ui_sound("ui.button.click", 1.0, 1.0);
    }
    result
}
