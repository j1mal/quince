//! What only a modpack draws over the game: its map, minimap and looked-at
//! panel, the item list and the screens of its mods.

use super::Gfx;
use super::in_game::{ContainerScreen, GameState, send_container_clicks};
use crate::app::core::AppCore;
use crate::net::connection::ConnectionHandle;
use crate::pack_features::Feature;
use crate::renderer::pipelines::menu_overlay::MenuElement;
use crate::ui::hud;

/// Waybound's `completion_volume` as Better MC sets it, over its 250.
const QUEST_VOLUME: f32 = 60.0 / 250.0;

/// The quest book or recipe viewer, over the game.
pub(super) fn build_mod_screens(
    elements: &mut Vec<MenuElement>,
    (sw, sh, gs): (f32, f32, f32),
    core: &mut AppCore,
    gfx: &Gfx,
    connection: &ConnectionHandle,
    game: &mut GameState,
    typed: &[crate::ui::text_edit::TextInputEvent],
) {
    use crate::ui::mod_screens::{Action, Frame};
    tell_of_requests(game);
    if !game.mod_screens.is_open() {
        return;
    }
    // A step smaller than other screens, for the room these need.
    let own = game.mod_screens.board.is_some() || game.mod_screens.party.is_some();
    let own = own || game.mod_screens.guild.is_some() || game.mod_screens.jobs.is_some();
    let own = own || game.mod_screens.advancements.open;
    let own = own || game.mod_screens.quests_open;
    let full = game.mod_screens.recipes.is_open() || own;
    if game.mod_screens.quests_open {
        let tags = game.recipe_book.item_tags();
        let quests = &mut game.mod_screens.quests;
        quests.refresh(&game.quests, tags, core.resources());
    }
    let screens = &mut game.mod_screens;
    let inner = screens.guild.as_mut().and_then(|guild| guild.party());
    if let Some(party) = inner.or(screens.party.as_mut()) {
        let online = game.tab_list.players.keys();
        party.see(online.map(|id| id.to_string()).collect());
    }
    if let Some(jobs) = &mut game.mod_screens.jobs {
        let slots = game.player.inventory.slots().iter();
        jobs.see(|| {
            slots
                .filter_map(|slot| slot.as_present().cloned())
                .collect()
        });
    }
    let small = gs > 2.0 && !full;
    let mut size = (sw, sh, if small { gs - 1.0 } else { gs });
    if let Some(book) = &mut game.mod_screens.book {
        size.2 = gs;
        let container = game.open_container.as_ref();
        if let Some(container) = container.filter(|menu| book.menu() == Some(menu.id)) {
            let stack = container.slots.first().and_then(|stack| stack.as_present());
            book.hear(stack, container.data[0]);
        }
        if std::mem::take(&mut book.new) {
            core.apply_cursor_grab(&gfx.window, Some(game));
        }
    }
    let keys = !game.mod_screens.recipes.typing();
    if keys
        && core
            .input
            .key_just_pressed(winit::keyboard::KeyCode::Backspace)
    {
        game.mod_screens.recipes.back();
    }
    let pointer = mod_screen_pointer(core, keys);
    core.input.consume_menu_scroll();
    let width = |spans: &[crate::ui::text::TextSpan], scale: f32| {
        gfx.renderer.menu_spans_width(spans, scale)
    };
    let advanced = core.menu.advanced_item_tooltips;
    let registries = game.registries.clone();
    let mut frame = Frame::new(elements, size, pointer, &registries, advanced, &width);
    frame.typed = typed;
    let here = crate::ui::waystones::Here {
        dimension: &game.dimension,
        at: *game.player.position,
        creative: crate::player::is_creative(game.player.game_mode),
    };
    let mut screens = std::mem::take(&mut game.mod_screens);
    let mut quests = std::mem::take(&mut game.quests);
    let shown = map_shown(game);
    let actions = screens.build(
        &mut frame,
        &here,
        &shown,
        &mut quests,
        game.bench().as_ref(),
    );
    game.quests = quests;
    game.mod_screens = screens;
    if !game.mod_screens.is_open() {
        core.apply_cursor_grab(&gfx.window, Some(game));
    }
    if frame.pressed {
        core.audio.play_ui_click();
    }
    for action in actions {
        match action {
            Action::Send(packet) => connection.packet_tx.send(packet),
            Action::Fill(grid) => fill_crafting_grid(&grid, game, connection, &core.audio),
            Action::Sound(sound) => core.audio.play_ui_sound(sound, 1.0, 1.0),
            Action::Waystones(change) => game.waystones.apply(change),
            Action::Say(words) => {
                let spans = vec![crate::ui::text::TextSpan::new(words, [1.0; 4])];
                game.action_bar = Some((spans, game.tick_count));
            }
            Action::CloseMenu => {
                game.close_menu();
                core.apply_cursor_grab(&gfx.window, Some(game));
            }
        }
    }
    core.input.clear_just_pressed_actions();
}

/// Takes in what the server said about quests; true when a screen came or
/// went with it.
pub(crate) fn hear_quests(
    message: crate::net::waybound::Message,
    game: &mut GameState,
    audio: &crate::audio::AudioEngine,
    quests_key: &str,
) -> bool {
    use crate::net::waybound::Heard;
    use crate::ui::quest_jobs::Told;
    let screens = &mut game.mod_screens;
    let board = &mut screens.board;
    match game.quests.apply(message) {
        Heard::Nothing => false,
        Heard::Sound(sound) => {
            audio.play_ui_sound(sound, QUEST_VOLUME, 1.1);
            false
        }
        Heard::Jobs(jobs) => {
            let told = (screens.jobs.as_mut()).map(|open| open.hear(*jobs));
            let over = told == Some(Told::Over);
            if over {
                (screens.jobs, screens.board) = (None, None);
                say_over(game);
            }
            over
        }
        Heard::Opened(station) => {
            if let Some(from) = station.community_back {
                // Only the window that asked goes back.
                if (screens.jobs.as_ref()).is_none_or(|open| open.session() != from) {
                    return false;
                }
                screens.jobs = None;
            } else if station.refresh_of.is_none() {
                screens.jobs = None;
            }
            match board {
                Some(open) => {
                    open.renew(*station);
                }
                // An answer that comes after the board was left.
                None if station.refresh_of.is_some() => {}
                None => *board = Some(crate::ui::quest_board::Board::new(*station)),
            }
            true
        }
        Heard::Invited(from) => {
            let (title, words) = crate::ui::quest_party::invited(&from, quests_key);
            game.toasts
                .add_notice(title, &words, "minecraft:player_head");
            false
        }
        Heard::Promoted => {
            audio.play_ui_sound("ui.toast.challenge_complete", 0.75, 1.0);
            audio.play_ui_sound("entity.player.levelup", QUEST_VOLUME, 1.0);
            if let Some((title, words, item)) = crate::ui::quest_guild::promoted(&game.quests.guild)
            {
                game.toasts.add_notice(title, &words, &item);
            }
            false
        }
        Heard::Closed(session) => {
            let jobs = screens.jobs.take_if(|open| open.session() == session);
            if jobs.is_some() {
                *board = None;
                say_over(game);
                return true;
            }
            board.take_if(|open| open.session() == session).is_some()
        }
    }
}

/// Tells that the visit to a board ended.
fn say_over(game: &mut GameState) {
    let words = crate::ui::quest_board::t("job.expired_session", &[]);
    let spans = vec![crate::ui::text::TextSpan::new(words, [1.0; 4])];
    game.action_bar = Some((spans, game.tick_count));
}

/// Shows what there is to tell about requests.
fn tell_of_requests(game: &mut GameState) {
    let at_board = game.mod_screens.board.is_some();
    let any_ready = (game.quests.requests.active.iter()).any(|request| request.ready);
    let now = std::time::Instant::now();
    for notice in game.quests.notices.due(now, at_board, any_ready) {
        let (title, words, item) = crate::ui::quest_board::told(notice);
        game.toasts.add_notice(title, &words, item);
    }
}

/// What the pack's maps show besides the ground.
pub(super) fn map_shown(game: &GameState) -> crate::ui::mod_map::screen::Shown {
    use crate::ui::mod_map::day_steps;
    use crate::ui::mod_map::icons::Mark;
    let eye = game.player.position.y;
    let items = game.item_entity_store.items();
    let mut dots: Vec<Mark> = items
        .filter_map(|(_, item)| Mark::item(*item.position, eye, item.stack.as_ref()))
        .collect();
    dots.extend(game.non_living_store.entities().filter_map(|(_, e)| {
        match e.recording.filter(|recording| recording.living) {
            Some(_) if e.is_invisible() => None,
            Some(recording) => Mark::mob(*e.position, eye, recording.name()),
            None => Mark::other(*e.position, eye),
        }
    }));
    let living = game.entity_store.living.values();
    let living = living.filter(|entity| !entity.is_invisible);
    dots.extend(living.filter_map(|entity| {
        let at = *entity.position;
        if let Some(uuid) = entity.player_uuid {
            return Mark::player(at, eye, uuid, entity.profile_name.clone());
        }
        if entity.entity_type == pomme_registry::builtin::EntityKind::ArmorStand {
            return Mark::other(at, eye);
        }
        let name = entity.entity_type.to_str();
        Mark::mob(at, eye, name.strip_prefix("minecraft:").unwrap_or(name))
    }));
    // Players last, over the rest.
    dots.sort_by_key(|dot| dot.kind);
    crate::ui::mod_map::screen::Shown {
        at: *game.player.position,
        yaw: game.player.look_dir.y_rot_deg(),
        day: day_steps(game.sky_darken()),
        dots,
    }
}

/// What the player looks at, asking the server for what only it knows.
pub(super) fn build_jade(
    elements: &mut Vec<MenuElement>,
    gs: f32,
    gfx: &Gfx,
    game: &mut GameState,
    connection: &ConnectionHandle,
    selected_slot: u8,
) {
    use crate::player::interaction::HitResult;
    use crate::ui::jade;
    let covered = game.paused || game.dead || game.full_screen_open() || game.gui_open();
    if covered
        || game.hud_hidden()
        || game.show_debug
        || !game.position_set
        || !Feature::BlockInfo.is_on()
    {
        return;
    }
    let target = game.interaction.target;
    if let Some(target) = &target {
        let state = match target {
            HitResult::Block(hit) => {
                let at = hit.block_pos;
                game.chunk_store.get_block_state(at.x, at.y, at.z)
            }
            HitResult::Entity(_) => pomme_block::BlockState::AIR,
        };
        let block = game.block_registry.block_state_data(state).id();
        if (game.mod_screens.jade).asks(target, Some(block), game.tick_count) {
            connection
                .packet_tx
                .send(crate::net::jade::request(target, state));
        }
    }
    let eye: glam::DVec3 = game.player.eye_pos().into();
    let [held, _] = game.player.inventory.hand_stacks(selected_slot);
    let look = jade::Look {
        chunks: &game.chunk_store,
        blocks: &game.block_registry,
        entities: &game.entity_store,
        others: &game.non_living_store,
        eye,
        creative: game.player.game_mode != 0 && game.player.game_mode != 2,
        held,
    };
    let distance = match &target {
        Some(HitResult::Block(hit)) => hit.hit_point.distance(eye),
        Some(HitResult::Entity(hit)) => hit.location.distance(eye),
        None => game.interaction.block_range(),
    };
    let dir = game.player.look_dir.as_vec().as_dvec3();
    let fluid = jade::fluid_ahead(&look, dir, distance);
    game.mod_screens.jade.build(
        elements,
        gs,
        target.as_ref(),
        &look,
        fluid,
        &|spans, scale| gfx.renderer.menu_spans_width(spans, scale),
    );
}

fn mark_quests(
    quests: &mut crate::ui::mod_map::quests::Quests,
    game: &GameState,
    eye: glam::DVec3,
) {
    use crate::ui::mod_map::quests::Mob;
    let living = game.entity_store.living.iter();
    let living = living
        .filter(|(_, entity)| entity.health > 0.0)
        .map(|(id, entity)| Mob {
            id: *id as u64,
            kind: entity.entity_type.to_str(),
            at: *entity.position,
        });
    let others = game.non_living_store.entities().filter_map(|(id, entity)| {
        let recording = entity.recording.filter(|recording| recording.living)?;
        Some(Mob {
            id: id as u64,
            kind: recording.name(),
            at: *entity.position,
        })
    });
    let mobs = living.chain(others);
    quests.look(&game.quests, game.tick_count, &game.dimension, eye, mobs);
}

/// The minimap, and the look at the world that both maps are made from.
pub(super) fn build_minimap(
    elements: &mut Vec<MenuElement>,
    (sw, sh, gs): (f32, f32, f32),
    gfx: &mut Gfx,
    game: &mut GameState,
) {
    use crate::ui::mod_map;
    if !mod_map::in_pack() || !game.position_set {
        return;
    }
    let mut map = std::mem::take(&mut game.mod_screens.map);
    let eye = *game.player.position + glam::DVec3::new(0.0, game.player.eye_height.into(), 0.0);
    map.tick(
        game.tick_count,
        &mod_map::Level {
            chunks: &game.chunk_store,
            dimension: &game.dimension,
            eye,
            has_sky: game.light_engine.has_sky(),
            dead: game.dead,
        },
        || game.mesh_dispatcher.distant_colors(),
    );
    if map.quests.is_due(game.tick_count) {
        mark_quests(&mut map.quests, game, eye);
        map.points.waystones =
            crate::ui::mod_map::waystones::marks(&game.waystones, &game.dimension);
    }
    let covered = game.paused || game.dead || game.full_screen_open() || game.gui_open();
    if Feature::Minimap.is_on() && !game.hud_hidden() && !game.show_debug && !covered {
        let shown = map_shown(game);
        let at = eye.floor().as_ivec3();
        let biome = game.chunk_store.biome_id(at.x, at.y, at.z);
        let biome = crate::net::connection::biome_registry(&game.registries)
            .and_then(|registry| registry.map.get_index(biome as usize))
            .map(|(id, _)| mod_map::biome_name(&id.to_string()))
            .unwrap_or_default();
        let camera = camera(gfx);
        map.build_hud(
            elements,
            &mod_map::Hud {
                screen: (sw, sh),
                gs,
                top: hud::effect_icons_height(&game.player.effects) * gs,
                biome: &biome,
                shown: &shown,
                camera: &camera,
                width: &|text, size| gfx.renderer.menu_text_width(text, size),
            },
        );
    }
    game.mod_screens.map = map;
    send_map(gfx, game);
}

fn camera(gfx: &Gfx) -> crate::world::waypoints::WaypointCamera {
    let (yaw_deg, pitch_deg) = gfx.renderer.camera_effective_look_deg();
    crate::world::waypoints::WaypointCamera {
        position: gfx.renderer.camera_render_position(),
        yaw_deg,
        pitch_deg,
        view_rot_proj: gfx.renderer.locator_projection(),
        fov_y_deg: gfx.renderer.camera_fov_degrees(),
    }
}

/// The marks over villagers who wait for what they asked for.
pub(super) fn mark_villagers(
    elements: &mut Vec<MenuElement>,
    screen: (f32, f32, f32),
    gfx: &Gfx,
    game: &mut GameState,
) {
    point_to_board(elements, screen, game);
    if game.quests.requests.active.is_empty() {
        return;
    }
    let mut ready = std::mem::take(&mut game.mod_screens.ready);
    let feet = *game.player.position;
    let eye = feet + glam::DVec3::new(0.0, game.player.eye_height.into(), 0.0);
    let world = crate::physics::collision::CollisionWorld::new(
        &game.chunk_store,
        game.block_registry.block_state_table(),
    );
    // `LivingEntity.hasLineOfSight`.
    let in_sight = |entity: &crate::entity::LivingEntity| {
        let tall = crate::entity::dimensions::EntityDimensions::eye_height(entity.entity_type);
        let to = *entity.position + glam::DVec3::new(0.0, tall.into(), 0.0);
        world.clip(eye, to).is_none()
    };
    let living = &game.entity_store.living;
    ready.look(
        game.tick_count,
        &game.quests.requests.active,
        feet,
        living.iter().map(|(id, entity)| (*id, entity)),
        in_sight,
    );
    let covered = game.paused || game.dead || game.full_screen_open() || game.gui_open();
    if !game.hud_hidden() && !game.show_debug && !covered {
        let scoping = gfx.renderer.is_first_person() && game.interaction.scoping();
        ready.draw(elements, screen, &camera(gfx), scoping, |id| {
            living.get(&id)
        });
    }
    game.mod_screens.ready = ready;
}

/// The line with the way to a Quest Board, and looking out for boards.
fn point_to_board(elements: &mut Vec<MenuElement>, screen: (f32, f32, f32), game: &mut GameState) {
    use crate::ui::quest_way::{draw, unpack};
    // Only where there is no board any more, not where nothing is loaded.
    let is_board = |at: glam::IVec3| {
        let chunk = crate::position::ChunkPos::new(at.x >> 4, at.z >> 4);
        game.chunk_store.get_chunk(&chunk)?;
        let state = game.chunk_store.get_block_state(at.x, at.y, at.z);
        let table = game.block_registry.block_state_table();
        Some(table.block_state_data(state).id() == "waybound:quest_board")
    };
    let boards = &mut game.mod_screens.boards;
    if game.tick_count.is_multiple_of(10) {
        for board in game.quests.requests.boards.iter().map(|at| unpack(*at)) {
            if is_board(board) == Some(true) {
                boards.remember(&game.dimension, board);
            }
        }
    }
    let gone = |at| is_board(at) == Some(false);
    let feet = *game.player.position;
    let wanted = game.quests.guild.trial_ready;
    if let Some(line) = boards.line(&game.dimension, feet, wanted, gone)
        && !game.hud_hidden()
    {
        draw(elements, screen, line);
    }
}

/// Hands the renderer what changed on the map.
pub(super) fn send_map(gfx: &mut Gfx, game: &mut GameState) {
    let map = &mut game.mod_screens.map;
    let picture = gfx.renderer.update_map(map.take_uploads());
    map.sync_picture(picture);
}

/// The recipe viewer's item list beside the open inventory; true when it has
/// the pointer.
pub(super) fn build_item_list(
    elements: &mut Vec<MenuElement>,
    (sw, sh, gs): (f32, f32, f32),
    core: &mut AppCore,
    gfx: &Gfx,
    game: &mut GameState,
    text_events: &[crate::ui::text_edit::TextInputEvent],
) -> bool {
    if pomme_modpack::active().is_none() {
        return false;
    }
    let panel_w = match &game.open_container {
        Some(container) => match container.screen {
            ContainerScreen::Recorded(screen) => screen.width(),
            ContainerScreen::Ldlib(screen) => screen.width(),
            ContainerScreen::Merchant => 276.0,
            _ => 176.0,
        },
        None => 176.0,
    };
    let taken = match &game.open_container {
        Some(open) => match open.screen {
            ContainerScreen::Ldlib(screen) => {
                let waits = open.ldlib.as_ref().is_some_and(|open| open.waits.is_some());
                screen.outside(sw / gs, sh / gs, waits)
            }
            _ => Vec::new(),
        },
        None => Vec::new(),
    };
    // The effects beside it, whose room it takes on both sides here.
    let effects = game.effects_screen_panel(sw, sh, gs).is_some()
        && !game.player.effects.is_empty()
        && crate::ui::pack_hud::lists_effects();
    let panel_w = panel_w + if effects { 60.0 } else { 0.0 };
    // The recipe book moves the inventory to the right.
    let moved = game.inventory_open.then(|| {
        let kind = crate::recipe::RecipeBookType::Crafting;
        crate::ui::recipe_book::main_x_offset(&game.recipe_book, kind, sw, gs)
    });
    let panel_w = panel_w + 2.0 * moved.unwrap_or_default();
    let keys = !game.wants_text_input();
    // The slot under the pointer in the last frame.
    if keys && let Some((_, slot, _)) = game.bundle_hovered {
        let uses = core.input.key_just_pressed(winit::keyboard::KeyCode::KeyU);
        let recipes = core.input.key_just_pressed(winit::keyboard::KeyCode::KeyR);
        let marks = core.input.key_just_pressed(winit::keyboard::KeyCode::KeyA);
        let stack = game.menu_slots().get(usize::from(slot));
        let stack = stack.and_then(|stack| stack.as_present().cloned());
        if let Some(stack) = stack.as_ref().filter(|_| marks) {
            game.mod_screens.recipes.marks.add_item(stack);
        }
        if let Some(stack) = stack
            && (uses || recipes)
        {
            game.mod_screens.recipes.show(stack.kind, uses);
        }
    }
    let pointer = mod_screen_pointer(core, keys);
    let width = |spans: &[crate::ui::text::TextSpan], scale: f32| {
        gfx.renderer.menu_spans_width(spans, scale)
    };
    let registries = game.registries.clone();
    let advanced = core.menu.advanced_item_tooltips;
    let mut frame = crate::ui::mod_screens::Frame::new(
        elements,
        (sw, sh, gs),
        pointer,
        &registries,
        advanced,
        &width,
    );
    let over = game
        .mod_screens
        .build_list(&mut frame, panel_w, &taken, text_events);
    if over && pointer.scroll != 0.0 {
        core.input.consume_menu_scroll();
    }
    over
}

pub(super) fn mod_screen_pointer(core: &AppCore, keys: bool) -> crate::ui::mod_screens::Pointer {
    use winit::keyboard::KeyCode;
    crate::ui::mod_screens::Pointer {
        at: core.input.cursor_pos(),
        clicked: core.input.left_just_pressed(),
        right_clicked: core.input.right_just_pressed(),
        held: core.input.left_held(),
        shift: core.input.shift_held(),
        scroll: core.input.menu_scroll(),
        recipes: keys && core.input.key_just_pressed(KeyCode::KeyR),
        uses: keys && core.input.key_just_pressed(KeyCode::KeyU),
        marks: keys && core.input.key_just_pressed(KeyCode::KeyA),
    }
}

/// Lays `grid` out in the open crafting grid, whose old contents go back to
/// the inventory first.
pub(super) fn fill_crafting_grid(
    grid: &crate::player::recipe_fill::Grid,
    game: &mut GameState,
    connection: &ConnectionHandle,
    audio: &crate::audio::AudioEngine,
) {
    use crate::player::click::{ClickOperation, QuickMoveClick};
    let Some((_, columns)) = game.crafting_bench() else {
        return;
    };
    if game.cursor_item.is_present() {
        return;
    }
    for slot in 1..=columns * columns {
        if game
            .menu_slots()
            .get(slot)
            .is_some_and(|stack| stack.is_present())
        {
            let click = QuickMoveClick::Left { slot: slot as u16 };
            send_container_clicks(
                game,
                connection,
                audio,
                vec![ClickOperation::QuickMove(click)],
            );
        }
    }
    let empty = |slot| {
        game.menu_slots()
            .get(slot)
            .is_none_or(|stack: &pomme_item::ItemStack| !stack.is_present())
    };
    if !(1..=columns * columns).all(empty) {
        return;
    }
    if let Some(clicks) = game
        .bench()
        .and_then(|bench| crate::player::recipe_fill::clicks(&bench, grid))
    {
        send_container_clicks(game, connection, audio, clicks);
        game.mod_screens.close();
    }
}
