# Sounds, items, particles

What the client itself decides about a mod's blocks and items, from the pack
export's optional tables ([pack-format.md](pack-format.md)). Without a pack none
of this is active, except biome sounds and records, which any server from
before those moved to other registries gets.

## Blocks and items

- `world/block/modded.rs` reads `block_sounds.json` and `movement.json`. Sounds
  are asked for by block name before the embedded table.
- `pomme-item/src/modded.rs` turns an `items.json` row into the default
  components 26.3 has for the same behaviour, so prediction has one path. A tool
  is 1.20.1's `DiggerItem`: tag rules, with the `needs_*_tool` tags by level.
  Items that override their speed in code are not covered.
- `hold` in the same file is a modded bow, shield or spear: `interaction/modded.rs` starts
  holding it, slowed as vanilla's are, and other players' arms take its pose. A guess: the
  mod always lets its item start. Only a bow's need for ammo is known, so an item with
  another condition is held here while the server ignores it.
- A model's 1.20.1 `overrides` for an item in use (`pulling`, `pull`, `blocking`, `throwing`)
  become a newer item definition in the export. `pull` is taken to go up by 1 a second, as a
  bow's does. Overrides on other properties are left out: the item keeps its plain model.
- `steady_view` in a compat file lists speed changes that a mod keeps out of the field of
  view, by the modifier's UUID. Shield Expansion triples a blocking player's speed attribute.

## Particles

- `modded/compat/` describes the types: `particles` says which
  vanilla particle each moves like (`like`) and with what numbers,
  `block_particles` which blocks give them off, on their animate tick, when a
  survival player hits them, or when touched. It is embedded in the client.
  Sprites come from the pack's own particle files. `minecraft.json` holds the
  vanilla ones such blocks need that upstream doesn't draw yet: drop an entry
  when upstream gains it (its `from_id` arm wins already).
- Add a mod with a file of the same shape and a line in `FILES`
  (`particle/modded.rs`).
- A described type is drawn, any other is skipped. A type the export doesn't
  call `simple` has options we can't size: its packet, or the rest of the
  entity's data, is dropped (`net/translate/modded.rs`).

- `rising_particles` is for steam that outlives the recording: it goes straight up
  through water and drifts once it is out (`particle/rising.rs`).
- What drifts in a biome's air comes from the biome's synced `effects`
  (`world/air_particles.rs`); `air_particles` adds a mod's own, in dry weather near
  the ground. `geysers` are Subtle Effects' (`world/geysers.rs`): a block's place
  decides whether it has one, drawn from `GameRandom`. Its bubble geysers never show, as the mod's loop
  ends at the first kind meant for the Nether.
- Fluids tick beside their blocks (`world/fluid_ticks.rs`): flowing water's sound,
  motes in still water, drops under a ceiling, and a mod's `lava_sparks`;
  plain water and lava skip their own recordings in `idle.json`, which would do it
  all twice. `trails` swaps what a described particle leaves behind. An
  enchanting table's letters are in `world/block/enchanting_table.rs`; Easy Magic's
  `enchanting_tables` and Subtle Effects' `bright_letters` change them.
- Block entities' own ticks (`idle.json`'s `entity_*`) run in every chunk up to 16 away.
  `world/block/idle.rs` finds them by the chunks' palettes, a few chunks a tick.

- `game_random.rs` is `RandomSource.create(seed)`, for what the game fixes by a seed:
  stars, ghasts' tentacles, lightning, dropped stacks, rain, enchanting names, geysers.
  In a pack with Faster Random it is Java's `L64X128MixRandom`, so all of those differ.

## Biome sounds and records

- `audio/biome.rs` is 1.20.1's `BiomeAmbientSoundsHandler` and `MusicManager`,
  for biomes with sounds in `effects`. Biomes synced as environment attributes
  (1.21.11 on) have no music or ambience yet, and neither does upstream.
- `audio/jukebox.rs` plays level event 1010's record before 1.21.
- Differences from vanilla: whether a biome plays underwater music goes by its
  name, not the tag; the ender dragon's music and the now-playing line's cycling
  colour are missing.

## Checking it

`modded/client-tests/bop-sounds.toml`, with the server's console fed from
`bop-sounds.txt`. The client needs OpenAL beside it (`just openal`) to record
sounds; set the master volume low in `target/modded/game/options.json`.
