# Architecture of the modded support

There is no JVM here, so a mod's Java never runs. What a mod adds reaches the client four ways:

1. **Pack export.** `modded/exporter`, a Forge mod, runs inside the pack's server and writes its blocks,
   states, shapes, registries and assets to a folder ([format](../modded/pack-format.md)).
2. **The server**, over the network, as for vanilla.
3. **The client export.** The same exporter in a real game records what mods do only in client code: generated
   assets, tints, mobs and container screens. The client plays those recordings back.
4. **Our own code and data** for what neither covers.

## A join, step by step

0. From the menu: `mod_packs.rs` finds the exports in `modpacks/` (beside the program, then in the data folder) and picks
   the one a server needs: the entry's own choice (`quince` in `servers.json`), or the closest to the mod list in its
   ping (`pomme-forge/src/status.rs`). `ui/menu/modpack.rs` holds every join back that this run's pack doesn't fit, asks,
   and `restart.rs` starts the client again with `--mod-pack`. Joins from the command line skip this. When no pack
   fits, **Set Up** (`ui/menu/pack_setup.rs`) compares the server's mods with the jars of PrismLauncher's instances
   (`prism.rs`). Its Start closes the window; the process waits for `add-pack.ps1` to record the pack, then starts again with it.
1. `--mod-pack <dir>`: `pomme-client/src/lib.rs` loads the export with `pomme_modpack::Pack::load` and
   `activate`s it, once per run and **before any block or registry table is built**.
2. The export's `resources/` becomes a resource pack (`app/core.rs`, `register_mod_pack_assets`). The
   vanilla block cache is off, since models now depend on the pack.
3. The login goes through `pomme-forge`: FML3 inside vanilla login queries. It answers the mod and channel
   lists and compares every registry's ids with the export.
4. Forge numbers content **per world**. If ids differ, `Pack::save_server_ids` writes `server-ids.json`
   into the export and the client starts itself again, joining the same server (`restart.rs`);
   the next load applies it (`pomme-modpack/src/renumber.rs`). Content the export lacks refuses the login.
5. In game, block state ids stay the server's. Items, entities, menus, sounds and block entities are
   remapped by name to native ids, with modded ones numbered past the native end
   ([registries](../modded/registries.md)).

## Where our code is

| Area | Ours | Hooks in Pomme's files |
|---|---|---|
| Export reading, renumbering | `pomme-modpack/` | `lib.rs`, `args.rs` |
| Forge login | `pomme-forge/` | `net/connection.rs`, `net/resolve.rs`, `pomme-protocol/src/login.rs` |
| Registry ids | `modded.rs` in `pomme-protocol/src/registries`, `pomme-registry/src`, `pomme-item/src` | `registries.rs`, `macros.rs`, `defaults.rs` |
| Packets | `net/translate/modded.rs` | `net/translate/*` |
| Block tables | `world/block/modded.rs` | `world/block/mod.rs`, `block_state_table.rs`, `json_bundle.rs` |
| Forge model loaders (`forge:obj`, `forge:composite`, part lists), and the light `forge_data` gives an element, a face or a flat item's layer | `world/block/model/custom.rs`, `ElementDef::light` in `world/block/model.rs` | `world/block/model.rs` |
| Per-mod data, embedded | `modded/compat/*.json`, listed in `compat.rs` | none |
| Items held in use | `pomme-item/src/modded.rs`, `player/interaction/modded.rs` ([items](../modded/sounds-items-particles.md)) | `interaction/mod.rs`, `entity_model/player.rs`, `core.rs` |
| Tints, emissive blocks, mod fluids | `world/block/compat.rs` ([blocks](../modded/blocks.md)) | `model.rs`, `render_assets.rs`, `mesher.rs`, `fog.rs` |
| Modded entities, signs, boats | `entity/modded.rs` ([entities](../modded/entities.md)) | `entity`, `renderer/pipelines`, `world/block_entity.rs` |
| Choosing a server's pack, setting it up | `mod_packs.rs`, `prism.rs`, `ui/menu/modpack.rs`, `ui/menu/pack_setup.rs`, `modded/add-pack/`, `pomme-forge/src/status.rs` | `build` and the screens in `ui/menu/mod.rs`, `ui/menu/servers.rs`, `ui/server_list.rs`, `pomme-protocol/src/status.rs` |
| Restarting for a new numbering or pack | `restart.rs` | `lib.rs`, `app/mod.rs`, `net/connection.rs` |
| Modded armour and Curios items | `entity/worn.rs`, `app/phases/worn.rs`, `skin_preview/worn.rs`, `net/curios.rs` | `entity_renderer.rs`, `skin_preview.rs`, `net/handler.rs`, `app/core.rs`, `app/phases/in_game.rs` |
| Mods that change digging speed | `player/interaction/dig_speed.rs`, `dig_speeds` in compat files ([blocks](../modded/blocks.md)) | `destroy_progress` in `player/interaction/mod.rs`, `net/handler.rs` for the message that switches a rule on |
| Keys that open mods' menus | `player/menu_keys.rs`, from `menu_keys` in `modded/compat/<mod>.json` | `app/input/mod.rs`, `catalog.rs` |
| Recorded mobs' actions | `net/translate/actions.rs`, `entity/recorded.rs`; `entity/recorded/follow.rs` puts a look picked by entity data (young, sheared, saddled, glowing eyes) into an action, which is recorded in the plain look only | `net/translate/inbound.rs`, `net/connection.rs`, `entity/non_living.rs`, `custom_geometry.vert` and `.frag` |
| Recorded mobs | `entity/recorded.rs` | `entity/non_living.rs`, `app/phases/non_living.rs`, `custom_geometry.rs` |
| Recorded container screens | `ui/recorded_screen.rs` and its folder (`press.rs` messages, `state.rs` looks, `choices.rs`, `scroll.rs`, `stock.rs` storage lists, `offers.rs` lists of orders such as Bountiful's, from `offer_lists`, `tools.rs` search and preview beside a list of choices, from `choice_tools`, `amend.rs` what a recording can't know, from `recorded_screens`, `eyes.rs` the eyes beside Curios' slots, from `slot_eyes` and `net/curios.rs`, `upgrades.rs` the panel of upgrades beside Inmis' backpacks, from `upgrade_panel`), `app/phases/recorded.rs`, `net/old_items.rs` | `net/handler.rs`, `player/interaction/mod.rs`, `app/core.rs`, `app/phases/in_game.rs`, `player/menu_click.rs`, `menu_overlay.rs` |
| Mods' buttons and tabs on the inventory | `ui/recorded_screen/links.rs`, from `inventory_buttons` in `modded/compat/<mod>.json` | `app/phases/recorded.rs`, one call in `in_game.rs` |
| Elytras in a Curios slot | `entity/back_wings.rs`, from `back_wings` in `modded/compat/elytraslot.json`; what is worn comes from `net/curios.rs` | `player/mod.rs` and `app/core.rs` (starting a glide), `entity_renderer.rs` |
| Shulkers | `entity/shulker.rs` (shell, box, slide), `app/shulkers.rs` (the lid pushes the player), `entity_model/shulker.rs` | `entity/mod.rs`, `move_by_shulker` in `physics/movement.rs`, `entity_renderer.rs` |
| Camels | `entity/camel.rs` (pose, dash), `entity_model/camel.rs`, `camel_anim.rs`, `entity_renderer/mount_gear.rs` (saddle); riding is `entity/mount.rs` | the mob lists in `entity/mod.rs`, `entity_renderer.rs`, `in_game.rs` |
| Frogs | `entity/frog.rs` (what it does, since when), `entity_model/frog.rs`, `frog_anim.rs`; an old server's colours are `unsynced_variants` in `net/handler.rs` | the mob lists in `entity/mod.rs`, `entity_renderer.rs`, `in_game.rs` |
| A modpack's own overlays and screens; mobs kept in blocks | `phases/pack_screens.rs`, `phases/kept_mobs.rs` | calls in `in_game.rs`, which has to stay under 400,000 bytes: `push-tasks.sh` refuses more |
| Sort buttons (ClientSort) | `ui/recorded_screen/sorting.rs`, `sort_buttons` in `modded/compat/clientsort.json` | `inventory_buttons` and `chest_buttons` in `phases/recorded.rs`, one call in `in_game.rs` |
| The recipe book on 1.20.1 | `net/old_recipes.rs`, whose recipes come from `recipe_table.rs`; `recipe_book` and `whole_recipe_book` in `modded/compat/<mod>.json` | `translate/modded.rs`, `inbound.rs`, `outbound.rs`, `sender.rs`, `ui/recipe_book.rs` |
| Quests (Waybound) | `net/waybound.rs`, `ui/quest_book.rs` | `net/handler.rs`, `app/core.rs`, `app/phases/in_game.rs`, `app/input` |
| A mod's item that does what one of our keys does | `item_keys` in `modded/compat/<mod>.json`, read with `compat::item_key` | `player/interaction/mod.rs`, `app/core.rs` |
| Creative tabs and their search | `ui/creative_tabs.rs` and `creative_tabs/jei.rs`, from the export's `creative_tabs.json` | `ui/creative_inventory.rs` (`CreativeTab::Pack`), `in_game.rs` |
| Picking before 1.21.4, where the client does it | `player/pick.rs`, from the export's `picks.json` | `app/core.rs`, `translate_pick_item` in `net/translate/v769.rs` |
| Which client features a pack has | `pack_features.rs`: the map, Jade's box, the bars and the effect list, each with the mod it stands for | `ui/`, `app/phases/pack_screens.rs` |
| Recipe viewer | `recipe_table.rs` and its folder (`capped.rs`: long ingredient lists, completed from the server's item tags; `drawn.rs`: what JEI draws around the slots), `ui/recipe_viewer.rs` and its folder (`window.rs`: JEI's layout; `jei.rs`: its frames, tabs and buttons; `list_layout.rs`: the item list), `player/recipe_fill.rs` | the same |
| Item names from the item's tag, models a mod picks in code | `names` and `stand_ins` in `modded/compat/<mod>.json`, read in `compat.rs` | the same |
| Mods' server settings | `pomme-forge/src/config.rs`, named by `settings` in `modded/compat/<mod>.json`, read with `compat::setting` | the same |
| Mods' animations of the player | `entity/player_action.rs`, from `player_animations` in `modded/compat/<mod>.json` and the export's GeckoLib files | `play_action` in `entity_model/player.rs`, `grip` in `entity_renderer.rs`, `UseAnim::Act` in `held_item.rs`, `carried.rs`, `net/handler.rs`, `app/core.rs` |
| What mods' block entities add (waystone runes, cauldron contents) | `app/phases/mod_blocks.rs`, `world/cauldrons.rs` from `cauldrons` in `modded/compat/<mod>.json` | `in_game.rs`, `world/block_entity.rs`, `atlas.rs`, `render_assets.rs` |
| Fences and walls a mod copies | `world/block/model/diagonal.rs` | `model.rs`, `condition.rs` |
| Mobs painted in layers | `entity/recorded/painted.rs`, from `painted` in `modded/compat/<mod>.json` | `non_living.rs`, `translate/modded.rs` |
| Sneaking before 1.21.6 | `Sneak` in `net/translate/v770.rs`, for Pomme too | `session.rs`, `inbound.rs` |
| What players carry | `net/carried.rs`, `app/phases/carried.rs`, from a tag in the player's entity data | the same |
| Keys a mod acts on while held | `player/held_keys.rs`, from `held_keys` in `modded/compat/<mod>.json` | the same |
| Trading post | `net/translate/trading_post.rs` joins its villagers' offers into one `merchant_offers`; `ui/trading_post.rs` adds the search and the seller to `ui/merchant.rs` | the same |
| Waystones | `net/waystones.rs`, `ui/waystones.rs`; the data a mod's menu opens with is `NetworkEvent::MenuData` | the same |
| Jade | `net/jade.rs` (questions and answers), `ui/jade.rs`; health of a mod's mob comes as entity data `HEALTH_INDEX` | `build_jade` in `in_game.rs`; names, attributes and health kept in `non_living.rs` |
| Bars and effects | `ui/pack_hud.rs`; its images are appended to the recorded screens' | `build_hud` in `hud.rs`, `effects_in_inventory.rs`; mods' effects have ids after vanilla's (`mob_effect.rs`); client-only mods are looked up with `pack_tooltips::client_has_mod`, `pack.json` lacks them |
| Locator bar | `net/locator.rs` turns VanillaBackport's message into Pomme's own waypoint event | One claim in `net/handler.rs` |
| The old game's looks | `resources/pack_resources/old_game.rs`: a layer under the mod pack's assets with 1.20.1's own block models and block, item and mob textures | `PhysicalPack::ModPack` in `registered.rs` |
| Mobs as in 1.20.1 | `renderer/pipelines/entity_renderer/old_mobs.rs`: shrunk babies, the old cow and pig, eyes. `entity/modded.rs`: textures by id or health, from `modded/compat/<mod>.json`. Vanilla mobs the export has a recording of are spawned as modded ones (`is_recorded_vanilla` in `net/translate/modded.rs`) | `EntityRenderer::new`, `compute_base_anim` and the two callers of `compute_anim` in `entity_renderer.rs`; `variant_index` and `sheep_extras` in `in_game.rs`; `entity_wire.rs`, `inbound.rs` |
| Particles mobs give off | `app/mob_particles.rs`, vanilla's own | after `panda_eating_particles` in `core.rs` |
| Blocks and items whose models a mod replaces | `blockstates` and `models` in `modded/compat/<mod>.json`: a layer above the packs, in the same file | none |
| Connected textures | `renderer/chunk/connected.rs`: the packs' OptiFine rules (Continuity), from `connected_textures.json`. `renderer/chunk/athena.rs`: the blocks Athena shapes (Chipped), from `connected_models.json` | `emit_quads` and `emit_block_model` in `mesher.rs`, `build_cpu` in `atlas.rs` |
| Blocks that show other blocks | `world/mimics.rs`, from `mimics` in `modded/compat/<mod>.json`: which key of the block entity names the block, and where it goes. Its `form` names those with rules of their own: `world/book_piles.rs` (which book is what colour follows from the place), `world/candle_skulls.rs` (the skull itself is the block entity pipeline's) and heads | `emit_block_model`, `redraw_mimic` in `core.rs`, `loose_models` in `model.rs`, `shaped_by_mod` in `render_props.rs` |
| What recorded meshes leave out | `world/block/recorded.rs`, from `glowing` (layers drawn at full light, added to the picture below, or mixed with it by a given part) and `christmas_chests` (the usual look of chests the exporter saw at Christmas). What a block entity's renderer drew (`is_renderers`: a recorded mesh with pictures outside `block/`) gets no soft corner shadows and no face hidden by a neighbour | `load_mesh` and `bake_mesh` in `model/custom.rs`, `load_source` in `atlas.rs` |
| The hands of a clock block | `world/clocks.rs`, from `clocks` in `modded/compat/supplementaries.json` | `push_figures` in `phases/mod_blocks.rs` |
| Liquid, fish and mobs in jars and cages | `world/jars.rs`, from `jars` in `modded/compat/supplementaries.json` | `push_fillings` and `push_figures` in `phases/mod_blocks.rs`, `caught_renders` in `in_game.rs`, `world/block_entity.rs`, `atlas.rs` |
| Drawings on a blackboard | `world/blackboards.rs`, from `blackboards` in `modded/compat/supplementaries.json` | `push_figures` in `phases/mod_blocks.rs`, `world/block_entity.rs` |
| Banners under a ceiling | `world/ceiling_banners.rs`, from `ceiling_banners` in `modded/compat/amendments.json` | `BannerBlock::of`, `rendered_kind` and `StoredBlockEntity::loaded` in `world/block_entity.rs` |
| What is on a notice board | `world/notice_boards.rs`, from `notice_boards` in `modded/compat/supplementaries.json` | `StoredBlockEntity::loaded`, `Writing::Page` in `renderer/pipelines/sign_text.rs`, `phases/framed.rs`, `push_figures` in `phases/mod_blocks.rs`; `app/core.rs` asks for maps each tick |
| Sand in hourglasses, bubble blocks, wind vanes | `world/hourglasses.rs`, `world/bubbles.rs`, `world/wind_vanes.rs`, from keys of those names in `modded/compat/supplementaries.json` | `push_fillings`, `push_bubble` and `push_figures` in `phases/mod_blocks.rs`; `StoredBlockEntity::since` is when a block's data was first drawn |
| Mods' mobs in jars and cages | `Caught::posed` in `world/jars.rs`, from the mob's recording | `push_figures` in `phases/mod_blocks.rs` |
| Boss bars in a mod's own frame | `ui/boss_frames.rs`, from `boss_bars` in `modded/compat/<mod>.json` | `ui/boss_bar.rs`, `build_boss_bars` in `ui/hud.rs`, `net/handler.rs`, `ui/recorded_screen.rs` (images) |
| The record on a jukebox | `world/records.rs`, from `records` in `modded/compat/amendments.json`. Its pictures are listed from the open resource packs, not from the export's archive, which takes long to open. Such a block hides no face beside it, being lower than a whole one | `reload_textures` in `custom_geometry.rs`, `push_figures` in `phases/mod_blocks.rs`, `face_cover` in `render_props.rs` |
| Flags, globes and statues | `world/flags.rs`, `world/globes.rs` (the world's map comes as `NetworkEvent::Globe`), `world/statues.rs`, from `flags`, `globes` and `statues` in `modded/compat/<mod>.json`; drawn anew each frame by `push_figures` in `phases/mod_blocks.rs`. What a statue holds is in `shown_items` and, for a candle, `mimics` | the loop over block entities in `in_game.rs`, block events in `core.rs`, `reload_textures` in `custom_geometry.rs` |
| Machines and pipes of mods built on LDLib (GregTech) | `world/block/synced.rs`, from the export's `synced.json`: names the numbered fields a block entity sends, and picks the parts of its model by them. Without that file nothing here runs. `model/custom.rs` reads those parts (`gtceu:machine`, `gtceu:pipe`) into `BakedModel::states` | `emit_block_model` and `ChunkStoreSnapshot` in `mesher.rs`, `bake_resolved_model` and `apply_block_tints` in `model.rs`, `redraw_mimic` and `NetworkEvent::SyncedFields` in `core.rs`, `shaped_by_mod` in `render_props.rs`, `is_block_entity_block` in `block_entity.rs`, one claim in `net/handler.rs` |
| Screens of mods built on LDLib (GregTech's machines and covers) | `ui/ldlib_screen.rs` (the widgets, from the export's `widgets.json`), `ldlib_screen/wire.rs` (what the server says and clicks answer), `draw.rs`, `fluids.rs` (tanks, from `fluids.json`), `scene.rs` (the turnable machine), `filled.rs` (a filter put in a cover or machine brings its controls: the same screen in another form), `finds.rs` and `draw/finds.rs` (the prospector's map, an ender link's channels); opened by `app/phases/ldlib.rs`. What shows on the sides of the blocks themselves: `world/block/side_pictures.rs`, from `side_pictures` in `modded/compat/gtceu.json` | `ContainerScreen::Ldlib` in `in_game.rs`, `core.rs`; slots are a `RecordedScreen`'s |
| Playing with GregTech's pipes and tools | `world/block/pipes.rs` (a pipe's boxes by its joints and covers, the whole block to one who holds what works on it), `app/phases/tool_grid.rs` (the grid and pictures on the block a tool points at), both from `synced.json`; `modded/compat/gtceu_tools.json` | `outline_at` in `block_shape.rs`, `special_boxes` in `collision.rs`, one call in `in_game.rs`; `clicks_sneaking` in `interaction/mod.rs` |
| GregTech's bars on tools | `ui/tool_bars.rs`, in place of the game's for items the export gives `tool_bars` (`pomme_item::modded::tool_bars`); hook in `common::push_item_decorations` |
| Machines that turn: shafts, cogwheels, belts, gauges (Create) | `world/kinetics.rs`, from `kinetics` and `belts` in `modded/compat/create.json`: each block's models, where they point and what turns them; the speed is in the block entity's data. Drawn anew each frame, so a block that turns as a whole is taken out of the chunks (`hide`) | the block entity loop in `in_game.rs`, `bake_all_models` and the loose models in `model.rs`, `atlas.rs` |
| Blocks that move together: windmills, pistons, lifts (Create's contraptions) | `world/contraptions.rs`: the blocks are at the end of the entity's spawn message, which `modded.rs` reads (`NetworkEvent::Contraption`). Meshed once, drawn each frame at the entity's place and turned by the block entity it hangs on. Items on belts are `shown_items` with the step `along_belt` (`world/shown_items/belt.rs`) |
| Bells' bodies | `world/bell.rs`, drawn by `mod_blocks::push_bell` | the block entity loop in `in_game.rs`, `BlockEvent` in `core.rs`, `addition_kind` in `block_entity.rs` |
| Giant blocks and castle doors | `renderer/chunk/joined.rs`, from `giant_blocks` and `outlined_blocks` in the same files | `emit_block_model` |
| Moss and clover patches | `renderer/chunk/patches.rs`, from `patches` in the same files | `emit_block_model` |
| Light on entities, held items and block entities as on blocks | `renderer/entity_light.rs`, from `entity_light` in `modded/compat/<mod>.json` | `light.glsl` (mode 3), `with_cardinal_light` in `camera.rs`, `hand.rs` |
| Pictures of filled maps | `net/map_wire.rs`, `world/maps.rs` (what the server told), `world/map_tints.rs` (Supplementaries' colours by biome, from what Moonlight adds to the packet; asked for again when a season changes the biomes), `renderer/pipelines/map_pictures.rs` (one sheet for all), `app/phases/maps.rs` (hands and frames) | `custom_geometry.rs`, `hand.rs`, `non_living.rs`, `framed.rs`; `transcode_map` for 1.20.1 |
| What hangs in item frames made blocks of | `world/framed_items.rs`, from `framed_items` in `modded/compat/<mod>.json`; drawn by `app/phases/framed.rs` | `block_entity.rs`, `in_game.rs`, `framed_item` in `non_living.rs` |
| Items that lie on or float over blocks (campfires, stoves, cutting boards, pedestals, altars, shelves, jars, sharestones, workbenches, enchanting tables, anvils, trading posts) | `world/shown_items.rs`, from `shown_items` in `modded/compat/<mod>.json`: for which block entities, an item or where its tag keeps them, and the renderer's steps to each, which may follow the nearest player (`world/open_book.rs`); drawn by `app/phases/framed.rs`; the smoke over cooking food is in `app/modded_level.rs` | `block_entity.rs`, which reads the items as they arrive |
| Paintings hung as blocks | `world/paintings.rs`, from `paintings` in `modded/compat/<mod>.json`; drawn by `app/phases/mod_blocks.rs` | `mesh_kind` in `render_props.rs`, `in_game.rs` |
| Light | `world/old_light.rs` and `lightmap_1201.glsl`, for any pack | `lightmap_info` and `eye_lightmap_brightness` in `in_game.rs`, one branch in `lightmap.frag`; `Environment::fixed_time` |
| Textures far away | `renderer/chunk/old_mips.rs`: 1.20.1's and Embeddium's smaller sizes, and the alpha under which a texel is left out | `build_mip_chain`, `effective_mip_level` and `sprite_padding` in `atlas.rs`, `fog_env.w` in `camera.rs` |
| See-through blocks, far to near | `renderer/chunk/far_first.rs`, with or without a pack: the sections the camera sees, sorted on the CPU, as the GPU's cull keeps no order; and the faces inside the nearest of them, into an index buffer per frame | `dispatch_cull` and `draw_indirect` in `renderer/chunk/buffer.rs`, `MeshSink::finish` in `mesher.rs`; the see-through pipeline writes depth, as vanilla's does |
| Text on signs | `world/sign_looks.rs`, from `signs`, `sign_inks` and `sign_kinds` in `modded/compat/<mod>.json`: where text stands on a pack's own boards, and its colours | `text_transformation` and `SignFace::of` in `sign_text.rs`, `sign_edit.rs` |
| Mods' skies | `renderer/pipelines/mod_sky.rs`, from `skies` in `modded/compat/<mod>.json`: parts of the game's sky left out, layers of stars and pictures added, fog and brightness, the day's length, the clouds' height, colours in rain and thunder, the sunrise's colour and a sun and moon that fade | `draws` in `sky.rs`, `SkyState::mod_sky`, `CameraUniform::new`, the vignette in `in_game.rs` |
| Maps | `ui/mod_map/` (`ground.rs` a chunk from above, `store.rs` the disk, `points.rs` waypoints, `screen.rs` the world map), `renderer/pipelines/map_patch.rs` | `build_minimap` in `in_game.rs`; a blank square in the sprite atlas, only with a pack that has `xaerominimap` |
| Seasons | `world/seasons.rs`, from `seasons` in `modded/compat/sereneseasons.json`: turns the time of year into colour overrides of the biomes' climates | `net/handler.rs`, `net/connection.rs`, `app/core.rs`; `model.rs` for birch leaves |
| Enchantment glint | `renderer/glint.rs`, `item_glint.glsl`: a mark at the end of a stack's tints, so every drawing path carries it | `item_tint_palette`, `ItemPipelineShared` in `item_entity.rs`, `atlas.rs` (the texture) |
| Pictures by enchantment | `world/block/pictures.rs`, from `item_pictures.json`: flat items of their own | the end of `bake_item_models` in `model.rs`, `resolve_item` in `render_assets.rs` |
| Items' tags | `net/translate/item_nbt.rs` turns a 1.20.1 tag into the components it became, beside the whole tag as `custom_data`; it also numbers the pack's enchantments, which 1.20.1 never sends | `write_item_patch` in `translate/modded.rs`, `split_registry_data` in `translate/shared.rs` |
| Tooltips | `ui/old_tooltip.rs` (the box, and the light over the slot under the mouse), `ui/pack_tooltips.rs`, from the export's `tooltips.json` and `modded/compat/{quark,enchdesc}.json` | `item_tooltip_lines` in `ui/chat.rs`, `ui/common.rs` (potion names), `menu_overlay.rs` (Forge's wrapping), `object_glyph.rs` (loose textures) |
| Items that ask for things (bounties, decrees) | `ui/orders.rs` (and `ui/snbt.rs`, tags written as text), from `orders` and `tag_lists` in `modded/compat/bountiful.json`; icons by `tag_models` there | `ui/tag_tooltips.rs`, `ui/chat.rs` and `ui/common.rs` (names), `in_game.rs` (what is held, the time), `app/core.rs` (item tags) |
| What an item's tag adds to its tooltip | `ui/tag_tooltips.rs` (books, horns, fireworks, crossbows, banners, boxes, lodestones), `ui/shulker_tooltip.rs` (Quark's picture), `ui/slot_hints.rs` ("Right-Click to Equip"), `mining_speed` in `modded/compat/miningspeedtooltips.json` | `ui/chat.rs`, `ui/common.rs`, `glint.rs`, `in_game.rs` where a tooltip is pushed |
| Banner patterns of 1.20.1 | `world/block/banner_items.rs`, from `banner_patterns` in `modded/compat/<mod>.json` (the old codes); a mesh per item, named after its patterns | `render_assets.rs`, `model.rs`, `banner_layers` in `world/block_entity.rs` |
| Armour trims | `renderer/trims.rs` (recoloured textures, worn and on icons), `world/block/trim_models.rs` (1.20.1's `trim_type` overrides as a select) | `atlas.rs`, `entity_renderer.rs`, `skin_preview.rs`, `model.rs` |
| Shimmer on worn armour | `renderer/pipelines/armor_glint.rs`: the armour drawn again where its depth is equal | `entity_renderer.rs`, `skin_preview.rs` |
| Models a mod picks by a name in the tag or block entity | `world/block/tag_models.rs`, from `tag_models` in `modded/compat/<mod>.json` (dragon eggs) | `model.rs`, `item_model.rs`, `in_game.rs` |
| Talking to a mod's character | `ui/dialogue.rs`, `dialogues` in compat files ([entities](../modded/entities.md)) | the same |
| Bosses made of pieces | `entity/body_parts.rs`, `net/body_parts.rs` | `app/phases/non_living.rs`, `player/interaction` |
| Books on tables | `world/open_book.rs`, for Pomme too; Easy Magic's own block entity type counts as vanilla's | `tick_spawners` and the block entity list in `in_game.rs`, `block_entity.rs` |
| Torches and lanterns in the hand as blocks (Amendments), in first and third person | `app/phases/held_blocks.rs`, from `held_blocks` in `modded/compat/amendments.json`; which blocks are torches comes from `picks.json` (`player/pick.rs`) | Two calls in `in_game.rs`, `HandMaps::place_blocks` in `renderer/mod.rs`, two arm poses in `entity_model/player.rs` |
| What players in third person do with their limbs (Not Enough Animations): eating, open maps, things held up, ladders, boats, horses, petting, gliding, fire, powder snow, swapping hands, and gliding from pose to pose | `renderer/entity_model/limb_poses.rs` (the turns), `app/phases/limb_poses.rs` (who does what, the maps), from `limb_poses` in `modded/compat/notenoughanimations.json`; what is kept of each player from tick to tick is in `app/phases/limb_state.rs` | `PlayerArms` and `move_limbs` in `entity_model/player.rs`, `carried.rs`, one call in `in_game.rs`, `arm_frames` in `entity_renderer.rs` |
| The player in the inventory as in third person, with its poses, held maps and blocks and modded gear | `app/phases/figure.rs`; `EntityPreview` in `renderer/mod.rs` holds what goes with it. Without a pack Pomme's `skin_preview.rs` draws it | Two calls in `in_game.rs`, `draw_in_gui` in `custom_geometry.rs`, `draw_preview` in `held_item.rs` |
| Saddles and horse armour, for Pomme too | `entity_renderer/mount_gear.rs`, `entity_model/equine_gear.rs`; 1.20.1's saddle flags and its armour in the chest slot become `Saddle` and `Body` equipment in `entity/mod.rs` | `mounts` in `entity_renderer.rs`'s equipment, `worn_by_mount` in `in_game.rs` |
| Riding horses, donkeys, mules, undead horses, pigs and striders, for Pomme too: the rider's client moves them, as it does boats | `entity/mount.rs` (the movement), `app/mount.rs` (what it needs of the game); `entity/camel.rs` keeps a camel's sitting and dashing for when camels are drawn | `steered_vehicle` in `in_game.rs`, asked wherever `core.rs` asked for the boat; `steered_vehicle` in `tick_living`; the jump charge in `core.rs`; a mount's effects (`MountSim::effects`) at the two effect events in `core.rs` |
| Riding mods' mobs (the Aether's moas, phygs and flying cows, Dragon Mounts' dragons) | `entity/flying_mount.rs` (dragons: growth, flight), `entity/modded_mount.rs` (their numbers from `mounts` in `modded/compat/<mod>.json`, jumps in the air), moved by `entity/mount.rs` on a stand-in; `app/mount.rs` tells the mod of the jump key and the step height, and moves the camera for a flying one (`tick_view`, `third_person`) | `steered_modded` in `in_game.rs`, `mount` of a `NonLivingEntity`; `State` in `translate/modded.rs`'s `Placeholder`; `tick_modded`, `correct` and `move_packet` in `core.rs` |
| Blocks that hold you back (cobwebs, mods' bushes) | `physics/sticky.rs`, mods' from `sticky_blocks` in `modded/compat/<mod>.json` | `apply_collision` in `physics/movement.rs`, `held_back` of `LocalPlayer` |
| Lava, bubble columns, honey walls | `physics/fluids.rs` | `tick_lava`, `travel` and `apply_collision` in `physics/movement.rs`; `lava_height` of `LocalPlayer` |
| Compass needles and clocks | `world/needles.rs`, mods' from `needles` in `modded/compat/<mod>.json` | the `compass` and `time` properties in `world/block/item_model.rs`, `set_default_spawn_position` in `net/handler.rs`, a line in the tick |
| Crossbows, tridents, spyglasses, horns | `player/interaction/held.rs`, riptide in `app/riptide.rs` | `use_item` and the release in `player/interaction/mod.rs`, poses in `renderer/pipelines/held_item.rs`, a line before movement in `app/core.rs` |
| Fog in lava, snow, Blindness; spyglass; frost; the bend in portals and under Nausea | `app/phases/views.rs` | `set_warp` in `renderer/camera.rs`, `tick_portal_effect`; `fluid_fog` and the overlays in `in_game.rs`; `ViewFrame` in `menu_overlay.rs` |
| Beacons, looms, grindstones, cartography tables | `ui/recorded_screen/stations.rs`: rows as an export would have them, and what each does besides | `rows` and `station` in `ui/recorded_screen.rs`; `SetBeacon` in `pomme-protocol` |
| Books and lecterns | `ui/book.rs`, one of the `ModScreens` | `OpenBook` from `net/handler.rs`, `writing` in `player/interaction/held.rs`, opening a menu in `app/core.rs`; `EditBook` in `pomme-protocol` |
| Fireworks | `particle/fireworks.rs` (bursts, sparks, flashes), `app/fireworks.rs` (the rockets) | `FireworkBurst` from `net/entity_wire.rs`, one call in `app/modded_level.rs`, two kinds in `particle.rs` |
| Hearts, puffs, breaking tools, totems | `app/mob_signals.rs` | the list of events in `net/entity_wire.rs`, `MobEvent` in `core.rs`, one call in `app/modded_level.rs` |
| Potions, bone meal, dispensers and other world events | `app/world_events.rs` | one call at `NetworkEvent::LevelEvent` in `core.rs`, one in `app/modded_level.rs` for the player's own; `add_thrown_swirl` in `particle/recorded.rs` |
| The player's own tools, buckets and bottles | `player/interaction/tools.rs`, `player/interaction/buckets.rs` | one call each in `item_use_on`, `use_item_on` and `use_item` of `player/interaction/mod.rs`; `looked_at` in `place_entity.rs` |
| Sounds only the player hears | `app/own_sounds.rs`, `milks` and `clicks` in `player/interaction/buckets.rs` | `ToldAlone` from `net/player_wire.rs`, one call in `app/modded_level.rs`, two in `player/interaction/mod.rs` |
| Splashes | `app/splashes.rs` | one call in `app/modded_level.rs` |
| Particles with options from an old server | `old_particle_options` in `net/translate/metadata.rs`, `particle/options.rs` | one arm in `translate_particles`, one in `particle_kind` of `net/handler.rs`, the `Crumb` kind in `particle.rs` |
| Falling dust and block markers; the elder guardian's ghost | `particle/options.rs`; `particle/ghost.rs`, drawn by `app/phases/elder_ghost.rs` | three kinds in `particle.rs`; one call in `in_game.rs` after the caught mobs; `Visibility::Ghost` in `entity_renderer.rs`, its faces sorted by `entity_renderer/sorted.rs` |
| Fishing lines | `entity/non_living/fishing.rs` (how the bobber moves; mods' bobbers from `bobbers` in `modded/compat/<mod>.json`, by the item held beside the rod), `app/phases/fishing.rs` (bobber, line, whose rod is cast, being reeled in) | `set_owner` and `mob_event` in `core.rs`, `cast` of an `ItemHolder` for the rod's model, `Bobber` in `custom_geometry.rs` |
| Swirls round who has an effect, fainter near the own eyes (Subtle Effects) | `entity/swirls.rs`, 1.20.1's own; looks from `particles.json`; `particle/near_eyes.rs` with `particles_faded_near_eyes` in `modded/compat/subtle_effects.json` | `read` in `EntityStore::apply_entity_data` and `core.rs`, given off in `app/mob_particles.rs` |
| Falling leaves in their tree's colour | `particle/block_colors.rs`, from `block_colored_particles` in `modded/compat/vanillabackport.json` and the pack's `leaf_colors` | `idle.rs`, `particle.rs`, `particle/recorded.rs`, `animate_tick` in `in_game.rs` |
| Faces hidden between leaves | `renderer/chunk/leaf_faces.rs`, from `hidden_leaves` in `modded/compat/sodium_leaf_culling.json` | `face_shown_of` and `emit_quads` in `mesher.rs` |
| What blocks give off | `world/block/idle.rs`, from `idle.json`; `particle/recorded.rs` plays back `particles.json` | `animated` in `world/block/particles.rs`, `LevelContext::sounds`, `particle.rs` (`Kind::Recorded`), `tick_idle` in `app/modded_level.rs` |
| Sounds, items, particles | `particle/modded.rs`, `world/block/particles.rs` ([notes](../modded/sounds-items-particles.md)) | `particle.rs`, `audio/mod.rs`, `world/block/sound.rs` |
| Sky, fog and day cycle before 1.21.11 | `net/legacy_environment.rs` | `net/environment_wire.rs`, `lifecycle_wire.rs` |
| Exporter, test mod, scripts | `modded/` | none |

Paths without a crate are in `pomme-client/src`. For the full list of touched files:
`git diff --stat master...main`.

## Limits worth knowing

- Block state ids are `u32`, up to 2^24. Pomme had `u16`, and real packs pass 65,535.
- The block atlas holds 65,536 textures, the terrain vertex's 16-bit sprite field. The quad's face, which
  shared that field in Pomme, moved to `PackVertex::shade`.
- One pack per process, because the tables are built once.
