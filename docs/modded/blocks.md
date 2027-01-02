# Modded blocks and fluids

Shapes, light, occlusion and plant offsets come from the pack export
([pack-format.md](pack-format.md)). What a mod registers only in client code is
not in the export, so it lives in `modded/compat/<mod>.json`, read by
`pomme-client/src/world/block/compat.rs`. Names in the file have no namespace.

| Section | Meaning |
|---|---|
| `tints` | `color` is `grass`, `foliage`, `{constant}`, `{hue_wave}`, `{ripple}` (from one colour to another and back along the axes, each channel with its steps per block), `{noise}` (hue, saturation and brightness by folded simplex noise, in thousandths), `{cycle}` (four colours one after another along x + y + z, or along y from a start of each column's own if `scattered`) or `{stages}` (from one colour to another by the block's `color` number); `blocks` and `items` are listed apart because mods register them apart; `from_index` skips lower tint indexes |
| `biome_tints` | by biome, what the mod does with its `grass` and `foliage`: `climate` (a place of the colour map, mixed evenly with a colour), `patches` and `blend` (by the biomes' noise) or `rings`. Read by `place_colours.rs` |
| `model_stand_ins` | files of the game's the mod has loaded another in place of, both without `.json`: Better End's chorus plants. Read by `ModelInputs::stand_in` |
| `emissive` | drawn at full brightness (the block's `emissiveRendering`, which the export doesn't say). Corners beside such a block get only its share of the light, as Embeddium does it. Not for Blue Skies: its glow depends on how the chunk is built, and beside Embeddium it comes and goes |
| `step_speed` | horizontal speed kept each tick when walking on the block |
| `fluids` | `still` and `flowing` sprites, and the `fog` seen from inside |
| `cauldrons` | `blocks` that hold a fluid of the Moonlight library, with the surface's height in pixels per `level`; `fluids` gives each one's `texture`, `color` and `light`. Read by `world/cauldrons.rs`; an unknown fluid shows no surface |

A mod with no file gets a guess: a face with a tint index and a gray texture is
foliage if the block's name says leaves or vine, else grass. Forge shows
whatever the mod registered, so the guess can be wrong.

## Textures that glow

In a pack with Continuity, a picture with a twin named `<name>_e` beside it
gets the twin over it on every face, in full light and without shade
(`world/block/model/glowing.rs`). Better End, Better Nether, Supplementaries,
Galosphere and Hybrid Aquatic have 265 such pictures in Better MC. The ending
should come from `optifine/emissive.properties`, which the export leaves out;
all four name `_e`. Not done: flat items' pictures, and a joined texture's own
twins.

## Diagonal fences and walls

DiagonalFences and DiagonalWalls copy every fence and wall and build the copies' models while the game loads. Their
blockstate files only point at stone. `world/block/model/diagonal.rs` takes the original block's model instead and turns its
arms by 45 degrees for the diagonal ones. Glass panes' diagonal arms aren't covered.

## Seasons

`seasons` holds a season mod's year: the message that says how far it is, the biome tags it treats apart, and a list of
`looks`, each with the colours laid over grass and leaves, how much of their saturation stays, the birches' colour and
how much colder it gets. `rain` makes a part of the year rainy or dry whatever the biome says: Serene Seasons' tropical
biomes have no rain in the middle of their dry season, and even deserts have it in the middle of the wet one. The numbers are the mod's config as the pack ships it.

## Fluids

A listed fluid is `FluidKind::Modded`: water's movement and flow shape, its own
sprites and fog, drawn solid, and no water sounds, bubbles or boat support.
This is Forge's default `FluidType`. A mod that overrides movement needs more.

## Render layers

Pomme picks the layer from each sprite's alpha. For BoP this agrees with what it
registers.

Sodium Leaf Culling hides the faces against leaves that have leaves or solid
blocks on all four sides (the pack's setting is `SOLID_AGGRESSIVE`, which skips
above and below), so more sky shows through a crown. It also draws such leaves
without holes, but not in a pack with Continuity: that wraps every block's
model, and Embeddium has a path of its own for those. Twilight Forest wraps its
leaves once more, so only its own turn solid; they are listed in
`sodium_leaf_culling.json`.

## Digging speed

Mods may change how fast a block breaks (Forge's `BreakSpeed` event). The server
counts with the changed speed, so a client that breaks the block sooner gets it
back every time. `dig_speeds` in `modded/compat/<mod>.json` lists the rules, in the
order the server runs them; only those of mods in the pack count.

| Rule | Meaning |
|---|---|
| `worn` | `tools` dig at 0.5 to 2.5 times their speed as they wear; with `slower`, divided by that |
| `blunt` | on `blocks` or those in `tag` (not `but_tag`), correct tools other than `tools` dig at speed 1. Only once `message` on `channel` has switched it on |
| `hardness` | the block counts as this hard |
| `fixed` | the block has this speed with any tool |
| `short_reach` | with `item` in either hand, no digging in the last `less` blocks of the reach |
| `not_carrying` | no digging while carrying a block or an entity (Carry On) |

A name ending in `:` or `_` stands for all that start so. Not done: rings and
pendants that dig faster (the server is then ahead of us, so nothing comes back).

## Reach and step height

Forge 1.20.1 had attributes for these before the game did, and items lengthen the
reach through them (spears, valkyrie tools, the crab claw). `modded::forge_attribute`
turns `forge:block_reach`, `forge:entity_reach` and `forge:step_height_addition` into
the game's own. Not done: `forge:entity_gravity`, which no mod in Better MC changes
for a player.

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

## Blocks that hold you back

Cobwebs, berry bushes and powder snow slow whoever is in them, in the client's own movement (`physics/sticky.rs`; Pomme had none of it). Mods' blocks that do the same
are in `sticky_blocks` of `modded/compat/<mod>.json`, by name: the `speed` a move is multiplied by (x, y, z); `when`, the values properties must have; `feet`, only
one whose feet are in it; `touch`, only one that touches its outline. Found by looking for `makeStuckInBlock` in the pack's jars. Left out: the Aether's own bushes (only with a
server setting), Aether Redux' plants, My Nether's Delight's powdery cane, magma cream while burning, Galosphere's membrane, amber vines. Enchantments and entity tags
that free one from a block are not looked at, and only the player is slowed, not their mount.
