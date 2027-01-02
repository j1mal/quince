# Mod pack export format (format 1)

A *pack export* is a folder describing the content of one modded 1.20.1 server.
The exporter mod (`modded/exporter`) writes it by running the real pack; the
client reads it with `--mod-pack <dir>`. Nothing in it is committed here: it
holds other people's assets.

```
pack.json          format, versions, mods, network channels
blocks.json        same schema as pomme-client/src/world/block/data/blocks-1.20.1.json
state.json         same schema as state-1.20.1.json
piston.json        same schema as piston-1.20.1.json
behavior.json      same schema as block_behavior.json
registries.json    registry key -> entry names, index == network id
block_sounds.json  optional: what each block sounds like
movement.json      optional: blocks with odd friction, speed or jump factors
items.json         optional: what the client predicts of each item
particles.json     optional: every particle type
water.json         optional: blocks always full of water
uses.json          optional: blocks that take a click
culls_same.json    optional: blocks that hide their sides against their own kind
widgets.json       optional: the screens of LDLib's machines
fluids.json        optional: how fluids look in LDLib's tanks
tints.json         client: each block's tint colours
biome_colours.json client: biome colours of mods' own
synced.json        optional: what LDLib's block entities send of themselves
entities/          client: recordings of the modded entities
entity_data.json   client: the synced values mods add to vanilla's entities
radar.json          client: mobs' heads on the minimap
worn.json, .bin    client: modded armour and Curios items as worn
screens.json       client: recordings of the modded container screens
tooltips.json      client: what mods write under an item's name
item_pictures.json client: pictures some stacks of an item have
creative_tabs.json client: the creative inventory's tabs
picks.json         client: the item the pick key gives for a block or entity
idle.json          client: what blocks give off by themselves
particles.json     client: how each kind of particle looks and moves
resources/         a resource pack: pack.mcmeta and assets/<namespace>/...
resources.zip      client: a fuller pack in one file, read instead of resources/ when present
```

The ones marked *client* need the real game, see [the client export](#the-client-export).

Rules:

- **Names**: a `minecraft` entry is written without its namespace (`stone`), as
  in Pomme's own tables. Any other entry keeps it (`create:shaft`).
- **Block state ids** are the server's own `BLOCK_STATE_REGISTRY` ids, dense and
  in order, so `blocks.json` covers vanilla and modded blocks alike.
- `version` in `blocks.json` and `state.json` is `1.20.1`.
- **Property order** matches the id order: the last property varies fastest.
- `registries.json` is `{"registries": {"block": [..], "item": [..],
  "entity_type": [..], "block_entity_type": [..], "menu": [..], ...}}`. An unused
  id is `null`.
- A shape that can't be computed (a mod throws, or a coordinate isn't on the
  1/16 grid for a face mask) falls back to a full cube or empty mask and is
  listed in `warnings.txt`. The exporter never stops at one bad block.

`pack.json`:

```json
{
  "format": 1,
  "minecraft": "1.20.1",
  "protocol": 763,
  "loader": "forge",
  "loader_version": "47.x.y",
  "mods": [{"id": "examplemod", "version": "1.0.0"}]
}
```

Forge numbers content per world, so another server running the same pack uses
other ids. It sends them at login: when they differ the client saves them as
`server-ids.json` in the export and starts itself again, after which its tables
follow that server. A server with content the export lacks is refused.

## Optional tables

An export from before one of these existed still loads, with the client's
defaults (stone's sounds, plain movement, items that stack to 64 and do
nothing). One that doesn't parse is logged and treated as missing.

- `block_sounds.json`: `{"types": [..], "blocks": {name: index into types}}`. A
  type is `{"volume", "pitch", "break_event", "step_event", "place_event",
  "hit_event", "fall_event"}`; an event of `""` is silent.
- `movement.json`: `{name: {"friction", "speed_factor", "jump_factor"}}`. Only
  the fields that differ from 0.6, 1 and 1 are written.
- `items.json`, by item name; everything but `max_stack_size` is optional:

  ```json
  {
    "max_stack_size": 1,
    "name": {"translate": "tagprefix.dust", "with": [{"translate": "material.mod.tin"}]},
    "max_damage": 250,
    "sneak_clicks": true,
    "tool_bars": "electric",
    "rarity": "rare",
    "food": {"nutrition": 4, "saturation_modifier": 0.3, "always_edible": false},
    "consume": {"ticks": 32, "animation": "eat", "sound": "entity.generic.eat"},
    "hold": {"ticks": 72000, "animation": "bow", "needs_ammo": true},
    "tool": {"speeds": {"mineable/pickaxe": 6.0}, "level": 2},
    "equipment": {"slot": "head", "sound": "item.armor.equip_iron"},
    "record": {"sound": "mod:music_disc.name", "ticks": 5780}
  }
  ```

  A sword's `tool` is `{"sword": true}`. `hold` is an item held in use until let go, such
  as a bow or a shield; crossbows are left out. `sneak_clicks` is an item whose click a block takes from one who sneaks.
  `tool_bars` is a GregTech tool, which has the mod's own durability bar (`plain`) and maybe one for its charge (`electric`).
  A tool's `too_hard` are the mods' own `needs_*_tool` tags it isn't good enough for.
- `tooltips.json`: `{"items", "enchantments", "potions", "blocks", "entities", "effects", "armor_hud", "mods"}`, each by name. An item has any of `text` (its own lines),
  `after` (what other mods add at the end), both text components, and `modifiers`: `{"slot", "attribute", "name",
  "amount", "operation", "id"}`, and `foil` if a plain stack shimmers. `held` has the `text` and `after` it shows
  instead while a key is down, by `shift`, `control` or `alt`, only where they differ. An enchantment has `max_level`, `curse` and `fits`, the textures of the items Quark shows under its name on a book. A potion has `name`, `color` and its lines
  as `drink`, `lingering` and `arrow`. A block has `item` where its item has another name and `crop`, the age it is grown
  at. An entity type has its default `max_health` and `armor`. A mod's effect has `color` and `beneficial`. `armor_hud` gives each wearable item
  the picture Immersive Armor HUD has for it. `mods` gives each mod id its display name. `-Dpomme.export.only=tooltips` writes only this
  file and the next, with the next one's pictures in `assets/`, to be added to `resources.zip` by hand.
- `resources.zip` also holds `gui/sprites` cut from the sheets this game draws its HUD and buttons from (`icons.png`, `widgets.png`,
  `bars.png`, VanillaBackport's locator bar and some screens'), in place of a resource pack's own newer files, which this game never reads. Those are
  kept as `pommeexport:textures/gui/sprites`, since a mod may draw them. The tooltips-only export writes them too.
- `creative_tabs.json`: `{"lines", "stacks", "tabs"}`, the tabs in the order of the screen's pages, ten to a page. `lines` are
  text components. A stack has its `item`, its `tag` if it has one (NBT as a file, in hexadecimal) and its creative
  tooltip in `lines`, which the search looks in. A tab has `id`, `type` (`category`, `search`, `inventory` or
  `hotbar`), `title`, its `place` in the registry, `icon` and `items` (places in `stacks`), `search` if the search and tooltips count
  other stacks as in it, and `operator_items` and `operator_search` if an operator with the Operator Items Tab
  option sees others. Only where they aren't the usual: `every_page`, `aligned_right`, `no_title`, `no_scroll`, `search_bar`
  (its width), `background`, `image`, `label_color`, `slot_color`. With `jei` the creative inventory searches as JEI does
  (ModernFix): `stacks` are JEI's in its order, `strings` for each of them the places in `words` of the texts it looks in, by
  the kinds of `prefixes` (`needed` if only a word with the prefix looks there), `tabs` the tabs it knows, `tag_prefix` what
  replaces a leading `#`. `-Dpomme.export.only=creative` writes only this file, `picks.json`, the pictures cut from sheets and
  the texts below (under `assets/`), and, as every client export does, `tooltips.json`.
- `assets/pommeexport/lang/en_us.json` in the resources: the texts that are in no language file, as some mods (Every Compat) name
  their things while the game runs.
- `picks.json`: `{"blocks", "entities"}`, by name. A stack is an item's name, `[name, tag]` or `""` for nothing. A block that
  gives the item of its own name is left out; one whose states differ has `[{"when": {property: value}, "item"}]`. Each block
  entity is a new one.
- `item_pictures.json`: `[{"items", "enchantments", "levels", "texture"}]`, only with CIT Resewn or OptiFine. The first
  row with the stack's item, one of its enchantments and a level within `levels` (`[from, to]`, optional) gives the
  picture. From resource packs' `cit` files that depend on enchantments; others are left out, with a warning.
- `particles.json`: `{name: {"simple", "always_show"}}`. `simple` is a type with
  no options on the wire. The client can't size any other of a mod's, so it
  drops the packet, or the rest of the entity's data, that has one.
- `water.json`: names of modded blocks with no `waterlogged` property that hold
  a water source in every state, such as sea plants.
- `culls_same.json`: `{name: bits}` for modded blocks whose `skipRendering` says yes to
  the same block in the same state, as glass and ice do; bit 0 is down, then up, north, south, west, east.
  Blocks whose states differ are left out.
- `uses.json`: names of modded blocks whose class overrides `use`. The client
  ends a main-hand click on one there, as it would after the mod's own code; it
  doesn't know when that code would have passed the click on to the held item.
- `synced.json`, only with LDLib (GregTech): what its messages number and never name. `fields`: lists of field names in
  the order of a message's bits. `blocks`: `{name: index into fields}`. `inside`:
  `{name: {field: index into fields}}`, for fields with fields of their own. `payloads`: `{number: class}`, how a value is
  written. With GregTech also `looks` (`[{property: value}]`, a machine's render states by network id), `first_looks`
  (`{name: index into looks}`, a new machine's) and `colors`
  (`{name: {tint index: colour}}`, a new machine's that aren't white), `pipes` (`{name: {"kind", "tool", "blocks",
  "joined_icon", "free_icon", "shape": index into pipe_shapes}}`, `blocks` if a side can be shut), `pipe_shapes` (the boxes
  of a pipe's `middle` and of its arm to each side), `tools` (`{item: [kind of tool]}`) and `cover_items`.
- `fluids.json`, by fluid: its `name` (a text component), `texture`, `color` and, with GregTech, `tips`: what a tank says
  below the name.
- `widgets.json`, only with GregTech: the screens LDLib builds in Java on both sides, of which the server only sends what
  changes, by a widget's place in the tree. Made on the server alone, from a new machine of each kind.
  - `blocks`: `{name: index into screens}`. `screens`: `[{"width", "height", "root": widget}]`.
  - A widget is `{"class", "rect": [x, y, width, height], "children": [widget]}`, `x` and `y` within its parent, and
    `hidden`, `inactive`, `client` (no counterpart on the server) and `tips` (texts) where they apply. All else is the
    Java class's own fields by their names; one that is absent is false, 0 or empty.
  - `classes`: `{class: [its full name, its parent's, ...]}`, which decides how it reads its messages.
  - GregTech's frame also has `button` on a side button (`icon`, `tips`; a switch has the pictures `base` and `pressed`;
    one that goes through the values of the machine's `field` has their `names` and, for each, a row in `choices`),
    `tabs` on the row of tabs, the main one first, and `notes` on the panel of icons beside the window, each
    `{"class", "icon", "tips"}`.
    A note with `waits` only shows while the machine has a reason to do nothing; it names the synced field that says it.
  - `usual`: `{class: {field: value}}`. A widget without one of these fields has the value given there.
  - `groups`: widgets with children that appear more than once. A number in place of a widget is an index into it.
  - A field that holds a picture has an index into `pictures`: `[{"class", ...}]`, again with the Java fields.
  - `covers` and `items` are like `blocks`: the screens of covers, as they are on a side of some machine, and of held items.
  - `with`, on a screen: the same one with each filter that can go into it. `filter` marks the slot the filter goes in,
    `filled` the group its controls come into.
  - `shows`, on an `EnumSelectorWidget`, has a row for each value of its button: `tips`, and the widgets to `show` and
    `hide`, by their path from the screen's root: those that differ between the values, or from how the screen is made. `limits` are the fields that take other numbers then: `[{"field": path,
    "hover": the field's words for them}]`. A field's `hover` is also where the client has its range from.
  - `beside_pipe`, on an `EnumSelectorWidget`: it only shows if there is one of the table's `item_pipes` where the cover puts
    items, or at the cover's own block while the switch at this path is on. `tips_on` are a switch's words while it is on.
  - `turn`, on a `ButtonWidget`, is the page it puts in the place of its own: 0 for `root`, then those in the screen's
    `pages`, which a frame with tabs has for those.
  - `looks` on a `CycleButtonWidget` is the picture of each value, and `lines` on a `TextBoxWidget` what it says.
  - `by`: the picture and name go by a field of the cover. `{"field": its number, "names": [each value's], "looks": [the
    picture of each, and last the one for none]}`.
  - A prospector's map has `resources`, `{name: {"name", "color", "icon", "bedrock_icon"}}` of each ore, and `modes`. An ender link's list
    has `clear`, the picture of the button that takes a channel's description away, `slot`, the one behind what is in a
    channel, and `identifier`, what a channel's
    whole name has before its colour.
  - The picture of a machine without controls is added as the client would: its shadow and its item, both `client`.
  - `slotReference` is `{"index": number in the menu, "place": number in its container, "x", "y"}`.
  - A server's LDLib forgets what a button says and whether a text field has a border. Two mixins in the exporter keep
    `text` (a component) of a `TextTexture` and `isBordered` of a `TextFieldWidget`.

## Everything in one start

With `-Dpomme.export.world=true` and `-Dpomme.export.client=<folder>` a real client opens a new flat world by itself and
writes the whole export: the tables come from the world's built-in server. There is no `resources` folder then, only
`resources.zip`, and `pack.json` also lists client-only mods. `modded/add-pack` does this with a copy of a PrismLauncher
instance; the two steps below are for a pack that can't, or to export from a certain server.

## The client export

Mods do much in client code alone: they generate models and textures while the
game loads, colour blocks and draw their own mobs and screens. The same exporter
in a real client records the results into an existing server export:

1. Start the server with `-Dpomme.export.dir=<folder>`, and
   `-Dpomme.export.menus=<player>` to have it open every menu it can for them;
   `-Dpomme.export.menu=<pattern>` keeps it to some types. The client writes only the screens with `-Dpomme.export.only=screens`.
2. Once it logs "Pack export written", start the game with the same pack, the
   exporter, `-Dpomme.export.client=<folder>` and
   `-Dpomme.export.connect=<host:port>`. It joins, writes its part and quits. The same settings can
   be `name=value` lines in `pomme-export.properties` in the game folder instead.

A server export deletes `resources.zip`, so the client's part has to be written
again after each one. `-Dpomme.export.dir=none` starts a server without exporting. What couldn't be recorded is in `client-warnings.txt`.

- `resources.zip` is what the client really uses: the assets mods generate and
  the resource packs that were on, vanilla's own left out. It includes GeckoLib's `animations` and `geo` folders. Recordings that draw
  one of vanilla's images name it `vanilla-1.20.1:...`, since newer versions
  moved or redrew some. All of the game's own `models/block`, `textures/block`, `textures/entity` and `textures/item` are there too, and
  the client uses them in place of its newer ones, under the mods' and resource packs' files. An export without them
  shows the newer looks.
- `entities/` also holds the vanilla mobs a newer game gave another model (bat, camel, frog, rabbit, shulker);
  `-Dpomme.export.only=mobs` records just these. A mob in it is drawn from its recording, vanilla or not.
- `assets/pomme/connected_textures.json` in it: the resource packs' OptiFine connected texture rules that Continuity
  would use, first match first, each `{"path", "properties"}`. `assets/pomme/connected_models.json`: the blocks Athena
  shapes, `{block: {"loader", "textures", "width", "height"}}`.
- Blocks without a model that a block entity renderer draws, like chests, get a
  blockstate file and `forge:obj` meshes in `models/block/pomme_export/`, as they
  look when just placed. Blocks whose model a mod builds in code get theirs too. One with more than 512 states, such as a
  pot by plant, soil and light, is written as `multipart`: the plain block and what each value adds.
  `-Dpomme.export.only=models` writes just these, into `assets/`, to be added to `resources.zip` by hand.
- Blocks and items whose models a mod builds in memory, as BetterEnd does, have
  no files either. Their finished models are written back as ordinary model
  files, a face to an element, or as a mesh if a face isn't an upright
  rectangle, which loses its tint. A random model keeps one of its choices.
- `tints.json`: `{name: [four tints]}` by tint index, each `"grass"`,
  `"foliage"`, `"water"`, `"#rrggbb"`, `"foliage*50+#rrggbb"` for a share (percent) of a biome colour
  plus a fixed one, `"biomes:0"` for a mod's own biome colour, or `null` for none. Items' colours are
  `minecraft:constant` tints of their item definitions.
- `biome_colours.json`: the mods' own biome colours by number, each `{biome: "#rrggbb"}`, taken at one place of each biome.
- `recipes.json`, for the recipe viewer: every recipe category the pack's own viewer shows, with each
  recipe's size and its inputs and outputs in place. Read by `recipe_table.rs`. `book` has the ones a
  recipe book can show, by name: `[tab, group]`, the tab a number of 26's `recipe_book_category`.
  Without it the tabs are guessed.
  A drawing's `images` are what JEI draws around the slots: `texture`, `rect` (`x, y, w, h`) and `uv`.
  `edges` is `[left, right, top, bottom, w, h]` of a picture whose edges keep their size and whose middle
  repeats; `fill` is `[side, milliseconds, whether it fills]` of one that fills or empties from a side;
  `over` marks one on top of an item. A category's `icon` is its tab's picture, a drawing of that kind or
  an `item`. Without any of these (an older export) the slots get plain frames.
- `recipe_pictures.json`: the names of all those pictures, for the screen atlas.
- `entities/entities.json`, by type: `width`, `height`, `category`, `living`,
  `eye_height`, and for one that draws something `file`, `idle_frames`,
  `idle_ticks`, `walk_frames`, `walk_length` and `parts`, each `{"texture",
  "blend", "vertices", "offset"}` with `blend` one of `cutout`, `translucent`,
  `emissive` (at full light) and `additive` (light added to what is behind, as glowing eyes). The file is little-endian. At a part's `offset` each vertex has its
  look, `u` and `v` as `f32` and four colour bytes; then every idle frame and
  every walking frame has each vertex's position as three `i16`, 512 to a block.
  Four vertices make a quad. The entity faces yaw 0. The idle frames spread over
  `idle_ticks`; the walking ones over `walk_length` of vanilla's walk animation
  position, at full speed. A quad a frame doesn't draw is
  shrunk to a point there. A part with `positions` has them there instead,
  as looks share what is equal.
- `body`, for an entity made of separate pieces (Forge's `PartEntity`) that the mod draws on
  their own: a row per piece, in the mod's order, with the same keys. A piece's idle frames are
  its pitch instead, 25 of them from -90 to 90 degrees. Where the pieces are comes from the
  server. `pickable` is then false if only the pieces can be aimed at.
- An entity's `looks` are the ways it is drawn when its synced data differs from a
  new one's: its variant, being a baby. Each has the keys above and `when`:
  `{"<data index>": ["<value as a server writes it, in hexadecimal>", ...]}`, all of
  which must match. The exporter finds them by trying values: both of a boolean,
  each bit and 0 to 15 of a byte, 0 to 47 of a number, every constant of an enum
  and every entry of the registry a value is from. A text that is unset gets the
  names in the mod's own registries. Then it tries the field with the most images
  together with each other one. At most 160 looks are kept.
- `marks` of an entity or a look: where its `right_hand` and `left_hand` are before a held item's own display
  turn, and, if it has the game's armour layer, its `head`, `body`, `right_arm`, `left_arm`, `right_leg` and
  `left_leg`. Each is the place in the file of a quad nobody sees, with a position per frame like any other: the
  place's origin, then one block along its x, y and z. The exporter finds them by giving the mob a sword that draws
  nothing, displayed as in a hand unless `held_as` says another display context. One whose arms stand differently then has a further look with `holds` and the `when` of the look it is for.
- An entity's `actions` are what it does once when the server says so. Each has the keys of a
  look, with its frames in `idle_frames` spread over `idle_ticks`, the last at the end, and
  `kind` and `number`: `swing`, `death`, `animation` (its place in an `IAnimatedEntity`'s list),
  `event` (an entity event), `fly` (hovering, of a mob whose class has `setFlying` but tells no one; the client finds out when it flies) or `data` (the index of synced data, which has to become `value`).
  `loop` ones repeat. The exporter tries each on a new entity and keeps those that move it:
  data and events if they start an `AnimationState`, events also if they change one of the
  entity's numbers, which is then ticked beside one left alone. An action draws the most quads
  any of its frames does; one missing in a frame shrinks to a point there.
- `entity_data.json`: `{type: [indices]}` of the synced values mods add to vanilla's
  classes. One added to `LivingEntity` moves up every later value of every mob, so
  the client takes these out first.
- `radar.json`: the head of each living thing on Xaero's minimap. `icons` has each type's place, counted by rows, in
  `assets/pommeexport/textures/radar.png`, which has `columns` by `rows` squares of `side` pixels.
- `worn.json`: by item, `worn` (in its armour `slot`) and `curio` (drawn by a Curios
  renderer), lists of `{"texture", "blend", "vertices", "offset", "dye"}`. At
  `offset` in `worn.bin` each vertex has `x y z u v` as `f32`, in blocks with Y down
  on a wide player standing straight, four colour bytes, the limb it follows (head,
  body, right arm, left arm, right leg, left leg) and three unused bytes. The limb
  is found by moving each in turn. `dye` is the colour when undyed.
  The game's own armour is there too, as `minecraft:iron_helmet`, only for mobs that are recordings.
- Items a renderer draws, and those with another model in the hand than in the
  inventory, become `forge:obj` meshes in `models/item/pomme_export/` and an item
  definition that selects by `minecraft:display_context`. They don't move.
- `screens.json`, by menu type: `width`, `height`, `title`, `slots` (`[x, y, the
  player inventory index or -1, active]`), `images` (`{"texture", "rect": [x, y,
  w, h], "uv": [u0, v0, u1, v1]}`) and `texts`, all from the panel's corner.
  `bars` are the images that follow one of the menu's numbers: `value` is which,
  `empty` and `full` the edges (left, top, right, bottom, then the same in the
  texture) with none and all of it shown, `max` the number that fills it or `of` a
  fixed one; `idle` ones show at 0 too. Without `empty` it is a light, on while the number isn't 0, or
  with `bit` while that bit of it is set. All that follows may be missing, as in older exports:
  - `buttons`: `rect`, `tips` (its tooltip), `hover` (images drawn while pointed at), `send` (the messages a press sends),
    `put` (those sent with an item on the cursor; with `ghost` the item then shows there, `one` or the `whole` stack), `slot` (it is this slot, while
    empty), `closes`, and `to`, the look it leads to: 0 is the recording itself, 1 its first `looks`.
  - A message is `{"button": n}`, vanilla's, or `{"channel", "data": [parts]}`. A part is bytes in hexadecimal or
    `{"is", "as"}`: a `block`, `entity`, `menu` (its number), `player`, the stack on the `cursor`, `choice` (the stack chosen),
    as a `long`, three `ints`, `int`, `varint`, `byte`, `uuid`, `name`, `tag`, `item` or `kind` (the item's number).
  - `looks`: how else the screen can look, each a whole recording (without `slots` if they are the same). `when` in all of
    them tells them apart, by `number.N` (the menu's numbers), `block.<property>`, `tag.<path>` (what the server sent of the
    block entity), `held.<path>` (the tag of the item in hand) and `filled` (something is in one of the `filled` slots).
  - A text with a `fact` is the value of that fact, named as in `when`; `centred` keeps its middle.
  - `ghosts`: where in the block entity's tag the list of those items is, each with its number as `Slot`.
  - `sizes`: whole recordings of the same menu with other numbers of slots.
  - `scroll`: the wheel's messages `down` and `up`, how far a step moves the slots (`shift`), how many `steps` there are or
    how much of a `number` makes one (`per`), and the scroll bar's `handle` with its lowest place (`end`).
  - `choices`: a list to choose from. `lists` has what each item can become, `slot` where that item goes (-1 for one clicked
    in the inventory), `layouts` how a list from so many entries (`from`) is drawn: its `cells`, `images`, `texts`, and what
    differs with the second cell pointed at (`hover`) or `chosen`. Choosing sends `send`; `number` is the menu's number
    that says which is chosen; `take` are buttons that take the choice. An item with a number in `lists` becomes the
    others of that one of the `families`. A menu whose blocks each offer something else (Chipped's workbenches) has
    `lists` and `families` for each block, in `blocks`.
- `idle.json`: `{"recordings": [{"chance", "ticks"}], "blocks": {name: [states]}}`. The exporter lets every block tick in
  an empty level. A recording has the share of ticks on which something came of it and some of those ticks, each a list of
  particles `[options as in a command, x, y, z, vx, vy, vz]` and sounds `[id, source, x, y, z, volume, pitch]`, from the
  block's corner. A block's `states` are `when` (the properties that matter) and numbers of recordings: `ground` and `air`
  for the level's own random tick of it (`ClientLevel.doAnimateTick`, which mods add to; in the void's biome, by day)
  with a full block below and without, `entity_ground` and `entity_air` for its block
  entity's tick, run every tick.
- `particles.json`, by the particle's name with its options: `sprites`, `always` (seen from any distance), `translucent`,
  `physics` (blocks stop it), `gone_on_ground`, `lands` (what it leaves there) and `runs`, up to sixteen recorded lives, each
  one of nine tried, so that short and long ones come up as often as in the game. A run
  has the `speed` it set out with, its `life` in ticks and, for every `step`th tick or once if it never changes, `x y z`
  from where it began, `size`, `roll`, `r g b a`, its own block `light` and the number of its `sprite`; `part` is the piece
  of the sprite it shows, `leaves` the particles and sounds it gives off, each with its tick first. The client plays the
  run whose speed is nearest. `-Dpomme.export.only=particles` records `idle.json` and `particles.json`, besides the tooltips and the
  creative inventory.
