# Modded blocks and fluids

Shapes, light, occlusion and plant offsets come from the pack export
([pack-format.md](pack-format.md)). What a mod registers only in client code is
not in the export, so it lives in `modded/compat/<mod>.json`, read by
`pomme-client/src/world/block/compat.rs`. Names in the file have no namespace.

| Section | Meaning |
|---|---|
| `tints` | `color` is `grass`, `foliage`, `{constant}` or `{hue_wave}`; `blocks` and `items` are listed apart because mods register them apart; `from_index` skips lower tint indexes |
| `emissive` | drawn at full brightness |
| `step_speed` | horizontal speed kept each tick when walking on the block |
| `fluids` | `still` and `flowing` sprites, and the `fog` seen from inside |

A mod with no file gets a guess: a face with a tint index and a gray texture is
foliage if the block's name says leaves or vine, else grass. Forge shows
whatever the mod registered, so the guess can be wrong.

## Seasons

`seasons` holds a season mod's year: the message that says how far it is, the biome tags it treats apart, and a list of
`looks`, each with the colours laid over grass and leaves, how much of their saturation stays, the birches' colour and
how much colder it gets. The numbers are the mod's config as the pack ships it.

## Fluids

A listed fluid is `FluidKind::Modded`: water's movement and flow shape, its own
sprites and fog, drawn solid, and no water sounds, bubbles or boat support.
This is Forge's default `FluidType`. A mod that overrides movement needs more.

## Render layers

Pomme picks the layer from each sprite's alpha. For BoP this agrees with what it
registers.

## Checking by eye

- `node modded/gallery.mjs <export> <mod> <out> [ground block...]` writes server
  console commands that place every block of a mod, and a client script that
  photographs them. `pages.txt` says which block is where. The console prints
  `MISSING` for blocks that did not stay; a strand's end turning into its tip is
  normal.
- `modded/client-tests/biomesoplenty.toml` shows blood, tints and biome colours.
- `Tester` must be an operator. Run `op Tester` after it has joined once, or an
  offline server stores the wrong id.

## Known gaps

- The faint texture BoP lays over the screen inside blood is not drawn.
- A fluid with no compat entry is invisible.
- `chunks_biomes` from old servers is dropped, so `/fillbiome` shows only once
  the chunk is sent again.
- Distant terrain draws the rainbow birch hue wave in one colour.
