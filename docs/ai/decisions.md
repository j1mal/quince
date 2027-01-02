# Decisions

Newest first. Each says what was chosen and why; add to it rather than rewriting it.

- **2027-01-02: carried light is added in the terrain's shader, not meshed in.** Sodium Dynamic Lights rebuilds the
  chunks around every light that moved. Ours passes up to 32 lights to the shader, so walking with a torch builds
  nothing, and the light follows between ticks. The cost: the falloff is worked out per pixel instead of per corner,
  which looked the same side by side.
- **2026-12-28: maps follow the season.** Supplementaries keeps the first colour it met for a block, biome and shade until the
  game closes, so the real client's maps show the season of the first look at them. Ours change with the biomes.
- **2026-12-28: tooltips in a pack have 1.20.1's box, never a picture** (`ui/old_tooltip.rs`). Resource packs for several versions
  bring tooltip pictures that 1.20.1 doesn't read; the export copies them along.
- **2026-12-28: how mods change digging speed is written down per mod** (`dig_speeds`). The rules are Java code on the server, which
  no exporter can read out as data, and there are only a few. Better MC's settings are assumed: a server that switches off
  the Redux's "Vanilla-Consistent Mining Speeds" or Galosphere's slow budding amethyst digs faster than we show.
- **2026-12-28: what a recording misses is added from the mods' data files** (`recorded_screens`), such as which number a
  text follows. The exporter only finds a block's filter list when its first place is the list's first item, and it can't tell
  a counter from a fixed text. Teaching it both would mean recording every pack again; a line per screen works with any export.
- **2026-12-28: Inmis' panel of upgrades is described, not recorded** (`upgrade_panel`). It opens only once its button
  is pressed, is laid out by the window's size, and shows what the item itself keeps. So the mod's file says which
  upgrades there are, their fields and rows, and the order of the message; `upgrades.rs` has the mod's measures.
  Seedflow takes any item here while the panel is open; the server drops what can't be planted, as shown on reopening.
- **2026-12-28: Curios' eyes are drawn from what the server says, not from the recording** (`slot_eyes`). Twelve that count
  independently make more looks than a recording can hold, and which kind of slot is where differs between servers. Only the
  first page (48 slots) and the newer of Curios' two screens are done.
- **2026-12-28: with a pack, chunks don't fade in.** The fade is the newest game's option (0.75 s). 1.20.1 has none, and at night
  the sections coming out of the fog colour one by one looked like a bright patch with straight edges on the sea. The option
  stays in the menu but does nothing in a pack.
- **2026-12-28: Chipped's search, preview and "Craft All" are described, not recorded** (`choice_tools`). The preview is made of
  item icons: the mod shows blocks at the same angle and an icon scales to its size, so nothing new is needed in `renderer/`.
  The price: doors, panes and others with a flat icon show that icon, and blocks don't join their textures as they do there.
- **2026-12-27: Bountiful's list of bounties is described, not recorded** (`offer_lists`). The exporter's board is empty, and the
  rows come from the slots' own tags. Bounties to kill something show the creature's spawn egg where the mod draws the creature.
- **2026-12-27: the buttons over a storage network's list are described too, not recorded** (`settings`, `clear` in `item_list`).
  Four that count independently make more looks than a recording can hold, and the server tells nobody what they were set to:
  the client keeps it in its own copy of the block, as the mod's screen does.
- **2027-01-02: the recipe window is drawn from a recording of JEI, not from rules per category.** The exporter notes what JEI
  draws around the slots (frames, arrows, flames, text, tab pictures), so every mod's category looks right without code of ours.
  JEI's own layout (columns, room for its buttons, side panel) is rebuilt from 15.75. Left out: mobs in recipes, the buttons for
  bookmarks and sorting. Items that JEI records in one place are a grid that scrolls if more than one free slot box was drawn.
- **2027-01-01: a screen that takes a filter is exported once with each filter.** The server only says "something new in this
  group" and sends its data. The client tries the forms and takes the one that reads the data to its end; a filter's slots
  then get the numbers that LDLib gives them by when they came.
- **2027-01-01: the item list keeps clear of an LDLib screen.** As LDLib tells JEI, every widget that isn't all in the
  window takes its place, even an empty group. Where no cell is left the list is gone, its search too; that
  is JEI's own rule, as is where the page buttons go (read from 15.75 on 2027-01-02). Other screens give no such places, so their list is as before.
- **2027-01-01: a click on a prospector's map makes no waypoint.** GregTech only makes one with Xaero's Minimap,
  JourneyMap or FTB Chunks in the pack (`WaypointManager.init`), and the GregTech pack tested has none: there the real
  click does nothing either. A pack with both would need it joined to `ui/mod_map/points.rs`.
- **2027-01-01: what a prospector looks for is told from its data, not its mode.** The mode is the server's alone. Ores,
  fluids and bedrock ores are written differently, and only one of them reads to the end.
- **2026-12-27: LDLib's numbers are named by the exporter.** Its messages carry field, value kind and render state
  numbers that follow from the order the mods' Java registered them in. Reading them from the running game (`synced.json`)
  works for every version and add-on; a table in the client would break with each. A value of a kind the client can't
  read ends that message, since its length is unknown.
- **2026-12-26: PrismLauncher installs packs; Set Up only guides, checks and records.** The owner's choice. Prism covers every
  site and homemade packs, and its window already handles mods that must be downloaded by hand; its command line can't install
  silently. An installer of ours would need a CurseForge API key.
- **2026-12-26: a pack is recognised by its mods, before it is recorded.** Better Compatibility Checker has code to put the
  pack's name in the ping, but version 4.0.8 for Forge doesn't switch it on (seen in a real ping and in its mixin list). Reading
  ids and versions from the jars works for any pack, and names skipped mods before a recording of 10 minutes or more.
- **2026-12-26: Quince waits, windowless, while a pack is recorded.** It can then start itself again with its own arguments; the
  helper gets the instance's and folder's names only, nothing a server sent.

- **2026-12-25: the creative search is JEI's, with JEI's own texts from the export.** ModernFix hands the search box to JEI in
  this pack, so its rules and order are what players see there. JEI's texts are exported rather than rebuilt from tooltips,
  because mods and JEI's settings change them. Without `jei` in the export the search stays vanilla's.

- **2026-12-25: a mod's animation of the player is played from its own files, not recorded.** It has to mix with walking,
  looking and both arms, and the files are data the export can carry. The rig, the messages and the names are a row in the
  mod's compat file.
- **2026-12-25: a pack belongs to a server's entry, and another pack takes a restart the player agrees to.** The owner's
  choice. The tables are built once per process, so there is no switching in place. The game starts without a pack; the
  first modded join of a run asks.
- **2026-12-25: `Auto` compares the ping's mod list with the packs'.** Forge names every mod there. A pack needs 90% of the
  server's mods: Better MC's two builds share 96%, and the closest wins. Equal packs count as no match rather than a guess.
  A proxy that hides the list looks like a vanilla server, so there the pack has to be chosen by hand.
- **2026-12-25: a new pack is exported from a singleplayer world.** Its built-in server knows what a dedicated one does,
  so nobody has to set one up. The price: the export also lists client-only mods, which the match has to allow for.
- **2026-12-25: particles are recorded, not described.** The pack has hundreds of kinds with code of their own. The exporter
  lets a few of each live in an empty level and notes every tick, so one player handles them all. The price: a particle
  can't react to the world beyond being stopped by it, and only a few lives of each kind repeat.
- **2026-12-25: a pack's block sheet has no padding between its pictures.** Forge keeps four mip levels whatever the
  sizes, and the padding Pomme uses for that would make BMC4's sheet 16384 pixels wide (over a gigabyte). 1.20.1 has
  none either; like it, we take a hundredth of a texel off each picture's edges.
- **2026-12-25: mods' skies are described in data files, not recorded.** They are a few textured shapes that turn, so
  numbers looked up in the mod give the same picture; a recording would lose the movement and the sharp stars.
- **2026-12-25: packs are lit the way 1.20.1 does it.** Pomme's light mix is the newest game's, which is bluer at night and in
  rain. With a pack we use the old formula; without one nothing changes.
- **2026-12-25: our own map instead of playing back Xaero's.** It is drawn from what the client knows, so nothing can be
  recorded. Colours come from the distant terrain's block models, the layout and weights were measured off screenshots of
  the real one. The picture is a square of the sprite atlas that wraps around, so walking uploads only the new chunks.
- **2026-12-25: attacks are recorded like walking is.** The exporter tries what can start one (swings, deaths, numbered
  animations, synced data, entity events) on every mod's mob. Only the animation libraries' message is in `modded/compat`,
  as no export shows it. An action replaces the pose, with walking added on top; GeckoLib's own triggers and head turning
  aren't covered.
- **2026-12-25: buttons of mods' screens are pressed and overheard, not described.** Vanilla's button message helps only two of
  80 menus; the others send messages of their own. The exporter opens every menu on the test server, presses all there is and
  notes the message, with gaps where it had a block, an entity, a menu number or an item. It also keeps each picture that
  followed and what the server said by then, so that the client can show the right one. That serves many mods without naming any. It misses
  text fields, sliders, and lists the server fills.
- **2026-12-25: a storage network's list is described in the mod's compat file** (`item_list`): the server sends it, so no
  recording can show it. The drawing and searching is ours. Keys that open menus are described there too (`menu_keys`).
- **2026-12-25: What Carry On carries is read and drawn in the client's code.** It is drawn from the mod's own tag in the
  player's entity data, in a place its code fixes, which no export shows. Its key is data, like vein mining's.
- **2026-12-25: progress bars are found by trying numbers.** The exporter sets a menu's numbers to a few values and keeps an
  image that grows evenly with one of them, so no mod is named. Animations (bubbles) and bars read from a block instead of the
  menu's numbers are missed.
- **2026-12-25: Waystones is named in the client's code.** Its screens are lists of places, which a recording shows empty,
  and villages are full of waystones. The level cost of a trip isn't shown: this pack's is always 0, and the server decides.

- **2026-12-24: CI's Apple job may take 60 minutes, not 30.** With no saved cache its Mac runner needs longer than 30, and
  a job that is cut off never saves one.
- **2026-12-24: Waybound (quests) is spoken by the client itself.** The server sends the whole journal and does all the
  counting, but no screen of the mod can be recorded: it is drawn from that data. Its message format is therefore named in
  `net/waybound.rs`, as are the Twilight Forest's messages for bosses made of pieces.
- **2026-12-24: reward claims wait in a line.** The server pays one at a time and answers the others "busy".
- **2026-12-24: a menu nobody recorded still opens, as a plain chest-like window** sized from its slot count. Closing it, as
  before, made its block useless. Menus that replace one of vanilla's (Easy Anvils, Easy Magic) show vanilla's screen,
  through `menus` in the mod's compat file.
- **2026-12-24: predict that a mod's held item always starts.** Its real rule is in the mod's code. A wrong guess only
  shows a raised arm and slows the player, which the server allows; waiting for the server would make every bow lag.
- **2026-12-24: find limbs and variants by trying, not by knowing.** The exporter moves one limb of a real player and
  sees which corners of a mod's armour follow, and sets a mob's synced values to see which change the drawing. Both work
  for any mod. The cost: a look that needs two unusual values at once, or a value nobody would guess, isn't found, and
  Better MC's mob recordings grew from 207 to about 650 MB.
- **2026-12-24: a new numbering restarts the client by itself, once per server.** Rebuilding every table in place would
  touch much of Pomme. The same server failing the same way twice ends with the message, so it can't loop.
- **2026-12-24: Curios is named in the client's code.** It is a library most trinket and backpack mods build on, and only
  its own messages say what a player wears there. What the items look like still comes from the export.
- **2026-12-24: record client-only content from a real game instead of rebuilding it per mod.** Better MC has 891 modded
  entity types from dozens of mods and several animation libraries; writing each by hand never ends. A recording of the
  drawn quads works for all of them. The cost: a mob shows one look and two motions (idle, walking), not its variants,
  attacks or head turning, and somebody has to run the pack in the real game once. Compat files win over recordings.
- **2026-12-24: clicks in recorded screens aren't predicted.** Only the server knows such a menu's rules, so the client
  waits for its answer. Items move a round trip later, but never wrongly.
- **2026-12-24: a mod's block that handles clicks ends every main-hand click.** On 1.20.1 the server runs a block's
  action for each hand sent, so guessing "passed on" opens a screen twice and switches a lever back. The cost: no
  predicted placement against such a block, and no eating while looking at one that would have let it through.
- **2026-12-24: read a big pack's assets from one zip.** Better MC's export is 336,000 files, and a first start from a
  cold disk took minutes.
- **2026-12-24: mod support is general features plus one small data file per mod** (`modded/compat/<mod>.json`), in this
  repository. A separate, downloadable compat repository can come once three to five mods work and the format is stable.
  Mods needing real code get general building blocks ("spin this model"), and a small module in the client if that isn't
  enough. No downloadable native code: it is unsafe, and needs a build per system and release. Sandboxed WebAssembly
  plugins are the option if others want to add mods.
- **2026-12-24: singleplayer (SteelMC) is off by default** and out of CI, at the owner's wish. The submodule and the
  mobile crates stay, since removing them makes upstream merges harder.
- **2026-12-24: one mod at a time, starting with Biomes O' Plenty.** It has many blocks but almost no custom
  screens or machines, so it exercises the basics every mod needs.
- **2026-12-24: `main` is our branch, `master` mirrors Pomme.** Merges stay easy to reason about.
- **2026-12-24: Pomme's "Release client" and "Steel bump" workflows are disabled on GitHub.** They run on a
  schedule and would publish Pomme releases from this repository. The files are untouched to avoid merge
  conflicts.
- **2026-12-24: renumber the export instead of refusing.** Ids differ per world, and nobody hands a stranger
  their world. The restart it needs comes from the tables being built once per process.
- **2026-12-24: export from a server rather than parse jars.** Registries, block states and shapes only exist
  once the mods' Java has run. The cost: a dedicated server has no client classes, so tints, renderers and
  screens can't be exported this way.
- **2026-12-24: soft fork of Pomme, not a new client.** Pomme already renders and plays vanilla well. The
  owner's earlier client, ferrite, is separate; don't copy code between them (Pomme is GPL-3.0).
- **2026-12-24: Forge 1.20.1 only.** It is where the big modpacks are. NeoForge, Fabric and other versions
  wait until this one is solid.
