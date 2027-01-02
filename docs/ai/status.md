# Status

Updated 2027-01-02. Keep this short and true: it is what the next session starts from.
What the owner is to try by hand is in [OWNER-TODO.md](../OWNER-TODO.md); `tools/launcher` is their program to pick a pack and play.
Unfinished, not merged: `feat/jei-history` (JEI's last lookups; compiles, never seen in the game), only on the owner's PC.

**Goal 1, main priority (owner, 2026-12-27):** finish the Better MC [FORGE] BMC4 pack (v66.1, 379 mods, Forge 47.4.20) on a server:
completable first, then comfort and looks.
**Goal 2, on the side (owner, 2026-12-27):** GregTech Modern on Forge 1.20.1. Start with a small test (join, place a few machines and
pipes, open their screens, compare with the real client), report to the owner how big the job is, then keep going (now winding down, see the section). BMC4 goes
first for usage, the reference client and pack recording, and GregTech changes must not break it. See [GregTech Modern](#gregtech-modern).
**Now:** it joins, looks right beside the real client, and the basics of survival work in scripted tests: crafting,
sleeping, fighting, modded tools and armour, structures and their loot. All 144 quests were completed on the pack's
official server files by test players using commands to skip travel and grinding ([quest list](../modded/bmc4-quests.md)).
The owner has started playing it (2026-12-25), on a hosted server with a friend: joining, the quest book's key and a fight
with the Ferrous Wroughtnaut worked. It hasn't been a whole evening without commands yet.
**Priority (owner):** the pack must be completable, even if rough. Then comfort and looks.

**Joining without flags:** packs live in `modpacks/`, each server has a Modpack setting
(`Auto`, `None` or a pack), and joining with another pack asks, restarts and joins. Seen working: detection on the
official BMC4 server and the BoP one, Direct Connection, adding, editing, cancelling, a missing pack, a restart without a
pack, and one followed by a renumbering. Only tested in code: a singleplayer world with a pack loaded, two equal packs, a
server that hides its mods. `tools/make_portable.py` made `../Quince`; the owner signed in
with its exe and joined an online-mode server with it.
**Set Up** (2026-12-26): joining a modded server without its pack offers it. It lists PrismLauncher's Forge 1.20.1 packs, the
closest to the server's mods first, names missing mods, tells how to install a new one, then records it and joins by itself.
Seen working from the menu to standing in the world with Biomes O' Plenty (38 s). Also with Better MC on its
official server: all of its 278 needed mods recognised, 24 minutes to record, then in the world after the usual restart. Also seen: a pack put
into PrismLauncher meanwhile being picked up, and Quince back at its menu after the helper's window was closed. Not tried:
PrismLauncher missing or signed out, a real install with mods to download by hand. Windows only, in a folder made by
`tools/make_portable.py`.
**`Add Modpack`** does the recording and works by itself too. It used to stop every recording after 2 minutes, blaming the
sign-in, because it couldn't see the running game. The first full
Better MC recordings (2026-12-26) have what `export-bmc4-official` has, with 61 recorded screens instead of 47. They lack two of
the old ones, which "didn't stay open": `bountiful:board` and `crabbersdelight:crab_trap_menu`. Next: find out why, look at the
new screens in game, then give the owner that recording.

## BMC4

Uses a server export plus the [client export](../modded/pack-format.md#the-client-export).

| Area | State |
|---|---|
| Joining | Works on a local server in offline mode, and on a hosted one in online mode with a Microsoft account (the owner, once). About 25 s from start to in game, terrain a second after joining. The first join of a new world restarts the game by itself for that world's numbering, about 20 s more |
| Blocks | Of about 32,900, 153 have no usable model (listed in the client's log) and 9 no blockstate. About 30 were seen in game, among them recorded chests, beds and BetterEnd blocks |
| Joined blocks | Needs an export with `connected_textures.json` and `connected_models.json`. Seen beside the real client: Continuity's glass, panes, bookshelves, logs, planks and ground edges; Athena's (Chipped) blocks, glass, pillars, carpets, panes and large patterns. The exporter writes both files but that part was never run; BMC4's were made by a script |
| Fast Paintings | Its hung pictures draw as in the real client, of any size |
| Blocks that show others | Seen beside the real client: carpets on stairs and slabs, wall lanterns, tool hooks, flower boxes, sign posts with their arrows, rope knots, Twilight Forest's moss and clover patches. Left out: writing on arrows, chalk on blackboards, the tool on a hook, signs beside anything but a fence sit as at a fence |
| Twilight Forest's castle doors and giant blocks | Match the real client side by side |
| Head inside a block | The block's dark picture covers the view, in Pomme too; matches the real client in stone, a log and a mod's block |
| Under water | The fog turns from navy to bright blue as the eyes get used to the water (half a minute), in Pomme too; seen beside the real client at 1, 5 and 30 seconds, by day and night. Night vision brightens the fog the same way (from vanilla's code, not seen). Players, villagers, witches and illagers breathe out bubbles, and bubbles pop, as with Subtle Effects (the own player's seen beside the real client; no sound yet, and a bubble column's don't pop). Swamps' and, in Better MC, deep oceans' nearer fog was seen beside the real client (2027-01-02) |
| Bells | The body and its swing when rung, in Pomme too. The body seen beside the real client in every position; the swing seen only here |
| Blocks still wrong | BetterEnd's flower pots until the models are exported again; Twilight Forest's aurora blocks keep one colour and its force fields lack their arms; `minecraft:grass` under Stay True; My Nether's Delight's double magma cake |
| Mobs | 775 recorded with an idle and a walk loop, 430 of them with variants (colour, breed, state). About 20 seen in game; a line-up of variants beside the real client had the same colours. They turn red when hurt, and 491 types have recorded actions: falling over, arm swings, attacks |
| Players | Held items, vanilla's arm poses and swing, modded armour and Curios items, on others and on your own model. Seen on a second player beside the real client: sword, backpack, trophy, gloves |
| Vanilla's mobs as in 1.20.1 | Seen beside the real client: about 90 mobs in line-ups, babies among them. Babies are shrunk parents, cows and pigs have the old model, rabbits come from a recording, Quark's colours are the same on the same animal, blazes smoke, endermen shed dust. Needs an export with the old mob textures and those recordings |
| Owner's list of 2026-12-25 | Seen working, not compared with the real client: diagonal fences and walls in their own wood or stone, coloured terrapins, name tags on mods' mobs, dye cauldrons, the runes of an activated waystone, both swings of the Axe of a Thousand Metals in first and third person. Its left-handed swings are only written. Sneaking wasn't told to any server older than 1.21.6; now it is. A command sent after a chat message no longer gets the player kicked (servers before 1.20.5), and mods' texts with `%d` or `%f` show their numbers |
| Using items | Modded bows draw and modded shields block, in the hand and on the arms |
| Carried light | Torches, lanterns and the like light the way in the hand, worn, dropped or held by mobs, as do burning and glowing mobs, blazes, magma cubes and fireballs; a lantern in the hotbar or on the belt does too (Immersive Lanterns), and hangs at the hip, seen on another player beside the real client, with and without armour; its swing while walking and the inventory's figure are only from the mod's code. Seen beside the real client in a dark room, also under water, where torches go out (2027-01-02). Not under a shader pack, where only mobs and the like take it. With many lights around, the nearest 32 count for the ground |
| Players' skins | Near ones have a raised outer layer as with 3D Skin Layers, seen beside the real client on a default skin, front, back and side (2027-01-02). Only tested in code: a raised sleeve on the arm in first person. Player heads as blocks have it too, seen beside the real client with two skins (2027-01-02). Missing: player heads as items, which stay flat |
| Faces in chat (Chat Heads) | The sender's face before their name, and before players in the command suggestions; both matched the real client (2027-01-02), as did the indent of wrapped lines, which 1.20.1 has. Our guess: players out of sight keep their hat (the mod leaves it off). The mod's settings are the pack's, in our code |
| New items (Highlighter) | A star on slots that items were picked up into, in the hotbar and every screen, until one points at or holds them or closes the inventory. Matched the real client in the hotbar and inventory (2027-01-02); other screens only in code. An item that joins the offhand's stack gets none |
| Zoom (Just Zoom) | Z held enlarges as much as in the real client, with the key alone and after two steps of the wheel (2027-01-02). The spyglass zooms the same way; that, and the view from behind, were only seen in ours. No options screen, the chosen level isn't saved. In the real pack Z also lies the player down (Crawl on Demand) and opens Quark's hotbar changer; we have neither |
| Lying down (Crawl on Demand) | Z held lies down, the left Alt key does so until it is pressed again. Swimmers and crawlers lie flat, others and your own in third person, with Not Enough Animations' crawling legs in a pack that has it (2027-01-02, seen in ours only). Missing: a drowned's own swimming pose |
| Hotbar changer (Quark) | Z raises the inventory's three rows over the hotbar; the keys of slots 1 to 3 swap one with it (2027-01-02). The rows' place was compared with the real client, the bars that make room weren't |
| Moving items (Mouse Tweaks) | Dragging with either button and the wheel move items in containers, not in the creative inventory (2027-01-02, seen in ours only). The wheel does nothing on screens that use it themselves. No options |
| News and tips | Trader Bell: bell, box and blue outline for a wandering trader nearby. Immersive Tips: on the pause and death screens, not while loading. Their boxes compared with the real client (2027-01-02); the bell wasn't heard |
| Quests | Waybound's journal (J, or using the item) as the mod draws it: chapters, map, details, rewards, search, requests, pinning and claiming, seen in game beside the real client (2027-01-02). Choosing between rewards and claiming with shift and a click were only tested in code there. Missing: its settings, the progress page, a request's own page, village standing, "new" marks, handing in items |
| Quest Boards (Waybound) | Taking on, cancelling, rerolling, tracking and delivering requests work, seen beside the real client (2027-01-02). Parties work between two of our clients (2027-01-02), not yet beside the real client. Guild and Community screens, "Deliver All" and the HUD's tracked request are missing. A villager waiting for what they asked for has a mark over them, built from the mod's code and seen only in a test build: the request we took was "board only", which shows none. Right button pictures need an export newer than 2027-01-02 |
| Creative menu | The pack's 86 tabs on Forge's nine pages, with their icons, titles and contents in order, from the export; the search follows JEI's rules, as in the real client of this pack (`@mod`, `-not`, `a \| b`; tested in code, not seen in game yet), or vanilla's without ModernFix; tab names in the tooltips; taking potions, tomes, pouches and other items with data. The pick key works on mods' blocks and mobs, in survival too |
| Recipes | JEI's own window (2027-01-02, compared side by side for iron ingots, oak logs and the brewing stand): tabs, frames, arrows, flames, makers at the side, all from a recording, so mods' categories too; tag lists and Chipped's tables scroll. Filling works at the pack's own crafting table and with any wood (seen in game). Missing: mobs in villager and mob recipes, trades narrowed to the one asked for, the buttons for bookmarks and sorting, damage bars on worn tools in anvil recipes. Needs a `recipes.json` recorded since; with an older one the slots have plain frames and no arrows, and lists cut at 64 items are completed from the server's tags |
| Bosses | Every boss a quest asks for was killed, most with their health lowered by command. Their attacks are animated: Ignis, Frostmaw and Maledictus seen in game, not compared side by side with the real client |
| Held keys | Vein mining (hold Z) and Carry On (sneak and right-click, empty hands) seen working; carried blocks show in both views, carried animals don't yet (not compared with the real client). Grown trees fall whole |
| Server settings | The configs a server sends are kept and read by our screens: the anvil's level limit and Easy Magic's reroll button, both seen working |
| Waystones | Naming, travelling, searching, sorting and renaming seen working. Sharestones use the same list but weren't tried; warp plates keep their recording |
| What you look at | Jade's corner box: name, tool needed, growth, redstone, contents of chests and furnaces (asked of the server), health and armour, the mod. Matched the real client side by side on about 20 blocks and mobs, a mod's bear among them; levers and repeaters were only seen in ours. It appears at once instead of fading, shows no breaking progress, and lacks the details key, a spawner's mob and the enchantments of what is in a chest |
| Bars and effects | Overflowing Bars' hearts, armour and toughness (two colours past one row, `2x` before it) and Stylish Effects' list on the left and beside the inventory; both matched the real client side by side. The hotbar and icons are cut from 1.20.1's own sheets, as that client does. Settings are the pack's, in our code. Mods' effects (120) are listed too: four matched the real client; of what they do on screen only Nourishment's golden food is drawn. The row of worn armour (Immersive Armor HUD), hunger's green food and the food's shaking matched too. VanillaBackport's locator bar shows where other players are; markers, arrows and picture matched. The chat stands above the armour. Hearts don't flash on damage or ripple while regenerating (nor do Pomme's) |
| Light and weather | 1.20.1's own light colours, corner darkening and stopped clocks; Subtle Effects' rain in the biome's water colour (without blending between biomes). Light matched the real client in seven dimensions, day, night and rain. The Nether's haze is the pack's own setting (Jaden's Nether Expansion). Dusk, dawn and distance fog follow 1.20.1's curves; with Farsight the fog keeps to the player's own render distance. The End's flashes (Vanilla Backport) light the land as in the real client; their sound wasn't listened to |
| Farther land (Farsight) | Land the server takes back stays in view until it is 10 chunks past your render distance, and the server's view distance no longer limits yours. Flown beside the real client at 16 chunks: the same land behind, ahead and after coming back (2027-01-02) |
| Better End's look | Crystals, lanterns, flowers and leaves in the mod's changing colours (crystals seen equal to the real client, the others from the mod's code); its own chorus plants; textures with a glowing twin glow in all mods (Continuity, 265 textures). Not done for the glow: flat items, joined textures' twins |
| Textures far away | Smaller texture sizes made by 1.20.1's rules or Embeddium's, and always four of them as in Forge: distant forests are solid and the ground is calm, as in the real client side by side |
| Blocks and items of the vanilla kind | Enchanting tables and lecterns show their book; chests, shulker boxes and banners have icons; plants, crops and ladders are as bright as they should be (they were too dark). Matched the real client side by side |
| Particles by themselves | What blocks give off (torches, furnaces, campfires, honey, obsidian tears; 875 blocks, with their sounds) and about 1,760 kinds of particle, played back from recordings of the mods' own code. A row of 20 vanilla blocks looked like the real client side by side; mods' blocks and most kinds of particle are only tested in code, and the sounds weren't listened to. Subtle Effects' sparks from torches, lanterns, furnaces, campfires and candles are there and look like the real client's (2027-01-02); they need the new `idle.json` and `particles.json`. Blocks with a ticking block entity give things off in every loaded chunk, and Better End's vents steam as in the real client (2027-01-02, seen side by side). Water and lava drip through ceilings, Subtle Effects' sparks fly over lava and letters fly to an enchanting table (2027-01-02, same kinds and about as many lava sparks as the real client; flowing water's sound wasn't listened to). Missing: the mark a geyser leaves on the ground, letters from Easy Magic's chiseled bookshelves, Twilight Forest's wandering firefly. Ash, spores, pollen and the like drift in the biomes' air and Subtle Effects' geysers blow in the Nether, from the same blocks as in the real client (2027-01-02; the drifting bits only seen in Quince). What the game fixes by a seed follows the pack's Faster Random: the stars look like the real client's; ghasts' tentacles, lightning, dropped stacks, rain's speed and enchanting names only in code, snow's drift not done |
| Mods' skies | BetterEnd's nebula, the Twilight Forest's stars and Blue Skies' two skies, from data files; compared with the real client side by side. The Twilight Forest's thick fog in its dark and spooky forests is only tested in code. The Aether has daylight (it was always night: its day is 72,000 ticks) and its clouds under the islands, and the Twilight Forest's clouds are at the mod's height, both beside the real client; Everbright's clouds only tested in code. Missing: warm clouds at sunset, Blue Skies' own rain and snow |
| Clouds | In a pack with Embeddium they end where its clouds do, by the render distance, with some of the fog's colour; looked at from the side, below and above beside the real client (2027-01-02). They are drawn from under water too, but where we looked up neither client showed any through the surface |
| Colours by place | The Twilight Forest's rainbow leaves, its magic trees' leaves, towerwood and aurora blocks change from block to block as in the mod, and its enchanted, dark, spooky and swamp forests have the mod's grass and leaves. Blue Skies' grass has each biome's colour. Seen beside the real client (2027-01-02) in the enchanted forest, the swamp, the dark tower, the aurora palace and the sunset maple forest; the spooky forest and the magic trees only tested in code. Missing: the map's ground there is one green; Blue Skies' grass outside its worlds takes the biome's colour instead of one of its own |
| Biome borders | Ragged as in vanilla, by the seed the server sends, for colours, the biome's name and all else that asks for a block's biome. 144 blocks along a border in the Aether had the biome the server names (2027-01-02). The minimap and the world map follow since 2027-01-02, also swamps and mods' biomes with two greens. Missing: the distant terrain's colours still go by squares of four blocks and one colour per biome. `--cpu-bench` stops with a panic in `chunk_decode.rs:54`, after the meshing; it did before too |
| Biome Music | Which song plays goes by the biome, caves, the night, water and the dimension, sooner than in vanilla, fading in and out. Seen by the songs' names in the log, not compared. The mod's settings aren't in the export, so its defaults count; the jukebox ending a song wasn't tried |
| The Adventurers' Guild (Waybound) | Joining, rank, points, badges, the trial notice and choosing a speciality, from the Quest Board and the party window. Only the page before joining was compared, with a picture. "Show me" leads to the nearest board seen, which wasn't compared. Missing: the sparkles round a promoted player |
| Community jobs (Waybound) | Posting a job, with the item picker or by typing, taking it on, delivering, collecting, cancelling and the refund, from the Quest Board. Seen with two of our clients on a Better MC server, not compared with the real client. Not seen: jobs for guild members only, more than one page, a moderator ending a job. Missing: `#tag` in the picker's search; "Recent" is forgotten when the window closes; its slot and pencil pictures are drawn by guess |
| Advancements | Toasts on 1.20.1 servers, and Better Advancements' window (L, or the pause menu), compared with the real client (2027-01-02). The count of one with several criteria and dragging weren't seen. Missing: telling the server which tab is open, and 1.20.1's own window in packs without the mod |
| Maps | In place of Xaero's: a minimap top right, a world map (M: drag, scroll, right-click for a waypoint), waypoints (B sets one, U lists them), the place of the last death, and a yellow "!" where open quests lead and on the mobs they ask for (a warden's seen beside the real client on the minimap and in the world, 2027-01-02; fixed places, grouped ones and the world map only tested in code; a click on one doesn't open the quest). Marks in the world say their names and distances as Xaero's do. Kept on disk per server and dimension. Seen in the overworld at noon and at night, a cave, the Nether and the End; size, zoom and brightness were matched to the real client in one spot |
| Items | Durability bars, enchantments, custom names, lore, dyes, trims and potions from the 1.20.1 tag. Tooltips add what mods write there: a plain stack's own lines from the export, Quark's icon rows, enchantment descriptions, the mod's name. Enchanted books have the picture of their enchantment (CIT Resewn). About 25 kinds of item matched the real client but for the order of icons, among them filled shulker boxes (Quark's picture), banners, books, horns, fireworks, mining speed and "Right-Click to Equip"; banner patterns, armour trims and dragon eggs also matched as pictures |
| Seasons | Serene Seasons' grass, leaf and birch colours, and snow instead of rain in winter; early spring, mid autumn and mid winter matched the real client side by side. The colours are the pack's own settings, in our compat file; a server that changed them isn't followed. The calendar shows the time of year (seen in four seasons); one on the ground, in a frame or in another's hand shows the year where you stand |
| Trading post | All nearby villagers' trades in one list; selling, buying, searching and a villager dying meanwhile seen working (not compared with the real client) |
| Screens | 68 of 80 menu types recorded in the newest recording (2026-12-27, `../lanes/a/export-bmc4-official`: `screens.json`, `resources.zip`), 47 in the owner's pack until it gets those files; the others open as a plain window. Anvil, enchanting, smithing and trading work. Moving items into Supplementaries' safe was seen to last. Pictures that depend on the machine's state follow it for the cooking pot, the imbuing and food prep tables |
| Inventory tabs | The pack's buttons on the inventory open their screens and lead back: Curios' accessories, the Aether's accessories (cloud), Blue Skies' arcs, the quest book. Equipping and taking off seen in game with an elytra, a ring and an arc. Looks compared with the real client for the inventory and Curios' screen only. Missing: the sort button beside the inventory |
| Elytra in the back slot | Seen in game: using one over a chestplate puts it there, it shows on your own back and in the figure, comes off again, and jumping in the air starts a glide without fireworks. Not looked at: on another player, other mods' elytras, a nearly broken one |
| Shulkers | Seen in game: all 17 colours, opening, carrying up who stands on the lid (4 of 4), pushing sideways, shooting, the levitation. Only tested in code: the slide after a teleport. The lid's height comes from the game's own table of sines, as the server's does; an exact sine let players fall in |
| Camels | Seen beside the real client: standing, sitting, babies, saddles. Seen in game: riding, walking, the dash. Our client closed once, without an error, while mounting one; seven more mounts were fine, cause unknown |
| Frogs, cats | Seen in game: a frog in each of its three colours, jumping, eating a slime, floating; all eleven cats in their colours (an old server never sends the list, so each was the default). The croak is only tested in code. Frogs not compared with the real client |
| Dragons (Dragon Mounts) | Ridden in game on 2027-01-01: walking, taking off with jump, flying with beating wings, sinking with Z, getting off; the camera behind, the note on the keys, and young dragons at their size. Not compared with the real client side by side; its rules were read from the mod. The wings need a new export (`entities/`). Missing: gliding, folding the wings smoothly, the head turning, flying by camera pitch (F6, off by default) |
| Blocks that hold you back | Cobwebs, berry bushes, powder snow and 20 blocks of mods slow you (2027-01-01; before, you walked through them at full speed). Measured in game: cobweb, berry bush, powder snow and four of mods'. Powder snow throws up flakes (2027-01-02, seen in game). Not done: for a mount. The animal you ride feels its jump boost, slow falling and levitation (2027-01-02, measured on a horse, the same numbers as the real client); a camel's dash and mods' mounts only from their code |
| Lava, bubble columns, honey walls | Done and measured in game (2027-01-01; before, you fell through lava and columns did nothing): sinking and swimming up in lava, being carried up by soul sand and down by magma, sliding down honey, climbing powder snow in leather boots, dolphin's grace. Rules read from both games. Not done: boats and mounts in them, honey's particles and sound |
| Compasses and clocks | The needles turn (2027-01-01; before, they stood still): to the world's spawn, a lodestone, the biome Nature's Compass found, and with Quark's rules the portal in the Nether and the middle of the End; they spin where there is nothing to point at. All seen in game, the rules read from the game and the mods; not compared side by side. Not done: in item frames, on the ground and for other players, the recovery compass (always spins), Deep Aether's and NetherExp's compasses and the sun clock |
| Crossbows, tridents, spyglasses, horns | Work (2027-01-01; before, the client never started using them, so nothing was drawn or loaded on screen and riptide did nothing): loading and shooting a crossbow, drawing and throwing a trident, riptide out of water (not on dry land), the spyglass' zoom and tube, blowing a horn. Seen in game; rules read from 1.20.1, not compared side by side, sounds not listened to. Not done: riptide's spin, riptide in rain is only tested in code, other players' Quick Charge. Mods' crossbows (Aether Redux's and the dragon one) load, show what is loaded and shoot, seen in game 2027-01-02, not compared; they need an `items.json` exported since. Missing: Galosphere's flares in them |
| Views closing in | Done (2027-01-01; before, all missing): the fog in lava (thinner with fire resistance), in powder snow, under Blindness and Darkness, and the frost at the screen's edge. Seen in game, not compared side by side. The view bends in portals and under Nausea. Not done: Darkness' pulse and fading in. Spectators now pass through walls |
| The game's own screens that Pomme lacks | Done (2027-01-01; before, they opened as plain boxes without buttons, and books not at all): beacons, looms, grindstones, cartography tables, lecterns, reading books, writing and signing them. All used in game on a 1.20.1 server, laid out by the real screens' numbers, not compared side by side. Only with a pack on. Not done: the map's picture in a cartography table, links in books, patterns that mods add to the loom's list |
| Fireworks | Burst (2027-01-01; before, rockets vanished without a sound): every shape, colours, fading, trails, twinkling, the flash and the sounds, and the sparks behind a rocket, also one that pulls a glider. Seen in game, the numbers read from the game; not compared side by side, sounds not listened to. Not done: which hand another player holds the rocket in |
| What mobs give off when something happens | Done (2027-01-01; before, all missing): the puff when a mob dies or a spawner makes one, hearts on breeding and taming, smoke when taming fails, villagers' moods, a tool or armour piece breaking, the totem's glitter, a shield's sounds, endermen's teleports. Seen in game: a dying pig, a cow in love, a wolf refusing, an angry villager, a breaking hoe, a totem; the rest is only tested in code. Mods' animals have the puff and the hearts of love. Not done: the totem flying across the screen |
| What places give off when something happens | Done (2027-01-01; before, silent and unseen): broken splash potions, bone meal, composters, dispensers, waxing and scraping copper, lava going out, anvils, doors a zombie hammers on, portals, the sounds of a wither or dragon heard everywhere. Seen in game: two potions, bone meal, a composter, a dispenser, copper, lava on water; the rest is only tested in code. Not done: the shriek and the sculk charge's own particles, drips from a stalactite into a cauldron |
| Using tools, buckets and bottles | The player's own swing, sound and sparks for axes, shovels, honeycomb, bone meal, flint and steel, buckets and glass bottles (2027-01-01; before, the block changed without any). A bucket emptied into a cauldron no longer also pours on the floor, and a composter or campfire ends the click, as do ripe berries, signs, a playing jukebox and a potted plant (bells, cakes and chiseled bookshelves too, 2027-01-02: bell, bookshelf and a cake with a full stomach seen in game, eating cake only tested in code). Seen in game, with the sounds from the log. Mods' logs and copper go by their names; mods' own recipes for tools aren't known. Bone meal did nothing to wheat on the test server, which refused it itself: probably the pack's seasons, not looked into |
| What only the player hears | Diving in and out with the sounds of the deep between, milking, shearing a hive, a comparator's click: heard in the game's own log (2027-01-01; before, silent). An arrow that hits another player, a pufferfish's sting and the elder guardian's curse are only tested in code. The guardian's ghost looks as in the real client (2027-01-02, seen with `/particle`), where only one who looks down sees it |
| Blocks' seldom sounds | Nether portals, bubble columns, charged respawn anchors, lava (with its pop and spark) and fire (2027-01-02; before, missing, as the recording is too short for them; `rare_sounds` in `modded/compat/minecraft.json`). Seen in the game's own log, the chances read from 1.20.1. Not looked for: mods' blocks with such sounds |
| Splashes, landings and trails | Drops and bubbles of what falls into water, the Wither's smoke and swirls, a casting evoker's swirls, trails of tipped and spectral arrows, and what the server sends: crumbs of the block one lands on, coloured dust, effect puffs. Seen in the game 2027-01-01, not next to the real client. Before, a particle with options from a 1.20.1 server was dropped; one with an item (`item`) or a way to go (`vibration`) still is. Falling dust and the marks of barriers and lights show (2027-01-02, sand and a barrier like the real client); dust of blocks without a recording or tint is white, not their map colour |
| Sort buttons (ClientSort) | Sorting, filling and moving everything, in chests, ender chests, shulker boxes and the inventory. Same places and result as the real client for one chest; ten random inventories lost nothing and sorted once. Missing: its orders with Shift, Ctrl and Alt, its keys, hoppers, horses and mods' chests |
| Recipe book and item search | The book has every recipe as Recipe Essentials does, and lays them out (a lever crafted in game). Needs a `recipes.json` with `book` for the right tabs; else they are guessed. The item list beside the inventory shows only for a search, as Distraction Free Recipes does. It lies where JEI 15.75 has it and finds what JEI finds (2027-01-02: `table` 7 pages, `@quark` 15, the same as the real client; all items 580 pages against 579). Its settings, bookmark and history buttons are missing, and the search text has no colours. Items whose mod makes their model while running look like their block; 8 Better End flower pots still have no picture |
| Screen extras | Flames, arrows and gauges move in the 12 recorded screens whose menus count for them; the Aether's altar and End stone smelter seen working (not compared with the real client). Buttons and lists work with the newest recording. Pressed in game and checked on the server: Storage Network's request table and import cable, the elevator's "Directional", the sawmill, Chipped's mason table, carpenter's table and glassblower with their search, preview and "Craft All" (the first two compared with the real client; doors and panes are flat in the preview). Only opened and looked at: Storage Network's remotes, the bounty board. Inmis' backpacks: the wrench opens the panel of upgrades; three backpacks match the real client, and what is set is saved on the server (Hopper Bridge's settings and filters of more than one page not tried in game). Curios: eye buttons, slot pictures and window size match the real client side by side, presses checked on the server; the second page of slots (over 48) and the button back to the inventory are missing. Used in game on 2026-12-28 and fine: all of Chipped's workbenches, Quark's crafter, the filter cable, the crab trap with its bait. Quark's crate counts (its maximum, 640, is the recording's, so another size in Quark's settings would show wrong), and the export and filtered import cables show their saved filters again. Recorded texts have their shadows (19 of 68 screens; few were looked at). Machines' arrows and fuel fill properly with the newest recording, which had stray bands across 12 screens: altar, freezer, horizonite forge and warp plate seen in game, the other eight only by the rule. Recorded but not tried: the ships, argonauts, red merchant, painting selector |
| Block menus side by side | All but one (the crab trap) of the pack's 56 block menus were put beside the real client, empty, and most differences fixed: pictures in empty slots, ClientSort's buttons on every menu, the elevator's compass, Friends and Foes' beacon power (2027-01-02). The recipe viewer has bookmarks and JEI's order buttons, and mobs stand in mob, trade and profession recipes. Missing: JEI's history and settings buttons, professions' clothes for mods' villagers; taking the beacon's new power is only tested in code |
| Bounties (Bountiful) | Tooltips say what is asked, how much you have, the reward and the time left; bounties and decrees have their icons. A bounty of items handed in for its reward was seen in game. Only unit tested: expired ones. From the mod's code, never seen: criteria, command and mystery entries; a legendary bounty gets the common icon. The decree's name was corrected and not looked at again. The board's list on the left shows its bounties and a click chooses one, compared with the real client; reputation above 0 is only tested in code, and creatures to kill show as spawn eggs where the mod draws the creature |
| Survival | Seen to work: mining a modded block and its drop, hunger, eating a modded food, crafting (2x2, the pack's table, a modded recipe), sleeping through a night, being hit, killed and respawned, killing a zombie, a grizzly bear and a basher, putting on modded armour, a village, an ocean ruin, a loot chest, visiting the Nether and the End, getting everything back from the grave after a death. Played without commands (2026-12-27, a scripted player, ten days in a fresh world): the quest book and its first claims, wood to iron tools, smelting, a shield, a village with its bounty board and waystone, chests, a night in a bed, graves, reconnecting; no client bug stopped it. After a respawn the first hotbar slot is selected, as on the server (before, blocks and tools didn't work until another slot was chosen); the same on a change of dimension wasn't tried in game |
| Clicking blocks | A lever, gates and a trapdoor switch once per click. Not told apart: a mod that passes a click on to the held item |

The pack protects a player for 30 seconds after joining, during which their hits do nothing: wait it out in tests.

Seen beside the real client in a normally generated world: terrain, trees, a village, the sea and code-drawn furniture
match. Falling leaves have their tree's colour. Leaves hide the faces between them as Sodium Leaf Culling does (a forest needs 31% fewer triangles), and the Twilight Forest's are solid inside (only its oak looked at). Names dim by the sneak key (only tested in code). Players in third person eat, drink, read maps, hold torches, lanterns, lit candle holders (seen beside the real client in first and third person, 2027-01-02) and compasses up and climb ladders as with Not Enough Animations (trapdoors over ladders not tried). They also row, hold reins, pet, burn, freeze, glide and swap hands so (gliding and swapping not compared with the real client; camels and second riders only tested in code), and other players' swapped hands show. Crawling and swimming are missing. Saddles and horse armour show on horses, donkeys, mules, undead horses, pigs and striders. Horses, donkeys, mules, undead horses, pigs, striders and the Aether's moas, phygs and flying cows can be ridden, as fast and jumping as high as in 1.20.1 (horse, pig, strider, blue moa and phyg measured beside the real client; orange moa and flying cow for ground speed). Not yet: camels (only tested in code), swets, other mods' mounts (Alex's Mobs, dragons, Blue Skies), the moa's jump icons and wing beats; a jump boost, slow falling or levitation on the mount, and cobwebs, powder snow or slime under it, do nothing. A moa in deep water drops its rider (not compared). Fishing works: the bobber, its line, bites, the cast rod and Hybrid Aquatic's five lures; being hooked and reeled in. Camels and frogs aren't drawn at all, and a shulker never opens. Torches and lanterns are solid in the hand as with Amendments, in first and third person and for left-handed players; candle holders aren't. The player in the inventory shows poses, held maps, torches and lanterns, and modded gear and Curios items as in third person (no flames when burning, nor what Carry On carries; mods' own screens not looked at). Others drop crumbs while eating. Coloured swirls show round whoever has an effect, faint near your own eyes with Subtle Effects (none without a pack or on 1.20.5 and later). Scripted tests draw no clouds or
particles on purpose (`deterministic`).

Known problems:

- Seen once (2026-12-27, a test build on a PC at full load): the client closed by itself 1.4 s after connecting to the Better MC server, with no error
  in its log and no Windows crash record. Cause unknown; five later starts were fine.
- An export from before 2026-12-25 lacks the text shown while Shift is held and the axe's animation files (`animations`,
  `geo`). BMC4's was made again: 1,829 items have a Shift text. Holding Shift was seen working with a made-up entry, and
  with four of the real ones on 2026-12-25.
- **The Ferrous Wroughtnaut gets lighter during its attacks** (owner; low priority): not reproduced. Filmed beside the real client at noon, in a dark room and in
  its own chamber, its body was as bright as there. What did differ is fixed: its red eyes went out in its attacks, and young, sheared, saddled or coloured mobs of
  134 kinds turned into the plain adult while attacking or dying. Seen in game for the Wroughtnaut and four others. Recorded mobs are now lit at their eyes, not their feet.
- Chunks of a modded world appear at once, as in 1.20.1 (2026-12-28). Before, they faded in, seen as a bright patch with straight edges on the sea at night.
- Filled maps show their picture and markers in both hands, one hand and frames, also without a pack (2026-12-28; compared with the real client on Better MC, not tried on a
  26.3 server). They are coloured by biome and season as Supplementaries does (99.5% of 16,375 points
  within 1 of 255); after a season change ours follow at once, the real client's keep old colours until a restart. **Open:** mods' own markers, names under banner markers, a treasure map's icon colour, the open map another player holds.
- Items in item frames show in Better MC, whose Fast Item Frames makes frames blocks (2026-12-28; compared with the real client). **Open:** the name of a named item
  over its frame. Block states with an empty model draw nothing, as they should (open boss doorways, chairs' upper halves).
- Mobs, held and dropped items and block entities are lit as in the real client with Moonlight Lib, whose setting lights them as blocks (2026-12-28; before, their sides were too
  dark). Held paper, iron golem and white sheep identical, shulker box and the Nether within 1 of 255; other mobs, chests, boats and armour not measured. The setting comes from our data
  file, not the pack's config. White sheep have their tint, also without a pack.
- Glowing parts of mods' blocks (Forge's `forge_data`, 106 blocks): 30 of 8 mods compared with the real client at night, alike (2026-12-28). Glowing parts of
  items (88 models) do too: three in the hand and five on the ground compared, alike; 3D item models only tested in code. GregTech's machines still glow as before (looked at 2026-12-28); one placed by command
  already running looks idle until its chunk is sent again.
- Biome colours of mods' own (50 blocks of the Aether, its Redux and Deep Aether; the Aether's grass was blue): compared with the real client in the
  Aether, the same greens (2026-12-28). Needs a new export (`tints.json`, `biome_colours.json`); with an older one it stays blue. Far terrain has one
  colour for all biomes.
- Mods' glass, ice and clouds (1,272 blocks) hide the sides between two of a kind (2026-12-28): the Aether's clouds compared with the real client, other glass
  seen before and after in ours. Needs a new export (`culls_same.json`). The exporter only asks about two blocks in the same state, so a side could be missing
  between two in different states; none was seen. See-through sections blend from far to near, with or without a pack (glass walls looked at in game);
  faces inside a section are sorted for the nearest sections. Signs and name tags show through glass, ice and water, tinted. Not looked at with a shader pack. Over an ocean at 16 chunks it costs 0.3 ms a frame in the debug build, the frame rate stayed the same.
- Sleepers are lit just above the bed, as in vanilla (2026-12-28). A villager under a low ceiling was almost black; seen before and after in ours only.
- Digging speed follows the mods that change it (2026-12-28; before, such blocks broke early and came back, aether grass with an iron shovel every time): the Aether's rules for
  normal, zanite and skyjade tools, its Redux's harder blocks, Galosphere's budding amethyst. 11 pairs of tool and block tried in game; the times come from reading the
  mods, not from a stopwatch in the real client, and assume Better MC's settings. No digging beyond the
  crab claw's limit, nor while carrying with Carry On (chest seen in game; the claw's limit is read from the mod). Slower than it should be, so nothing comes back: zanite
  rings and pendants, leaf piles with shears, Illager Invasion's platinum trim, Quark's deepslate, two weapons of Delightful and Extra Compat.
- Reach and step height from mods count (2026-12-28; before, nothing that lengthens the reach did: spears, valkyrie tools, giant tools, the crab claw). Tried: the claw,
  a longer hit and a higher step set by command; not each weapon. Slow falling and levitation move the player as in vanilla
  (2026-12-28; before, neither did anything): heights equal to the real client's on the same server to 0.1 block; in water and gliding only read.
- Portstones and sharestones have their runes and warp stones, and the warp plate's screen its own name (2026-12-28; compared with the real client: portstones, lime and red
  sharestones, one plate; the plate's arrows filling not watched). Food and other items lie on
  campfires, stoves, skillets and cutting boards (compared with the real client, except the stoves of My Nether's, Twilight and Ender's Delight). Cooking food smokes, and
  Supplementaries' pedestals, item shelves and jars show their items (compared too). Open: a globe or end crystal on a pedestal, the floating name of a renamed item there or on a
  shelf; fish and liquids in jars weren't looked at.
- **Blocks that show something only in the real client** (2026-12-28: about 110 blocks placed in both; claude-2 is working through them in this order). Done and the same in both: items on
  crafting tables, enchanting tables, anvils, trading posts, shelves, tool hooks, pedestals, altars and capsids (the Altar of Abyss and Better End's infusion pedestal only from code);
  still missing there: crystals and beams on Better End's pedestals, the altars' beam and sigil. Also the same now: book piles, candles on
  skulls, enderman heads, copper golem statues, and the Aether's and Blue Skies' chests (Christmas paper only on 24-26 December; that date only tested in code). An enderman head's mouth
  stays shut, a pile without items is empty. Supplementaries' flags wave
  with their patterns, its globes show the world's own map and spin (the spin only watched in ours), its statues show their figure with what it holds. Blocks that a mod's own
  renderer draws (about 370: chests, trophies, signs) are lit without corner shadows (five compared in the open, in a corner and in the dark). Blocks that glow by themselves (Cataclysm's altars and
  egg, ender residue, the transmutation table, fiery blocks and more) are drawn at full light; Blue Skies' ores stay dark, as they mostly do in the real client, where their glow comes and goes.
  The record lies on a jukebox and turns while it plays.
  Clock hands, blackboards' drawings,
  banners under ceilings, and jars and cages (liquids, fish, vanilla's mobs) show too; most of the 82 liquids and clocks outside the overworld were only tested in code. Notice boards, hourglasses, bubble
  blocks, wind vanes, hanging pots and mods' mobs in cages and jars show too (a vane in strong wind and most dusts only tested in code). Open: caught mobs' hopping and floating, their held items
  and armour, saved looks of mods' mobs in cages, a caught fly's wings, a rabbit is too big. Behind a spectator's see-through body these extra pieces vanish.
- The Aether's sky in rain and thunder, its pink sunset and its fading sun and moon are as in the mod (compared with the real client). The moon's own fade and the clouds' colour in rain are only tested in code.
- Text on signs stands right on Amendments' boards, in Fabrication's colours. Open: the sign's edit screen shows the game's board, not Amendments'. Later: Twilight Forest's skull candles, red thread and insects, the oceanographer table, the netherite bell, Cataclysm's altar of
  fire and heads. The foot end of Comforts' sleeping bags is missing. Not judged: skull piles, Handcrafted's plates, the grave, buoys, text on sign posts and doormats, magnetised blocks.
- The boss bars of Mowzie's Mobs and Cataclysm show in their own frames (nine compared with the real client). Not seen yet: The Harbinger, Ancient Remnant and second phases.
- A cauldron with mixed potions
  has one colour, and one with a fluid we don't list looks empty. Only dyes and water were seen in cauldrons.
- The ground thrown up by the axe's slam always looks like dirt.
- Jade's box names invisible helpers of a mod's attack ("Axe Attack", "Camera Shake") for a moment.
- An export without `creative_tabs.json` still has only vanilla's items in the creative menu, and one without `picks.json` picks
  the item of the block's own name.
- Names that mods make while the game runs (16,812 texts, mostly Every Compat's) are right with a pack recorded since 2027-01-02 (`assets/pommeexport/lang`, seen in game);
  with an older one they are made from the id. Tooltips also named every mod's item from its id, whatever its mod calls it; fixed the same day.
- The creative menu lacks the saved hotbars and their tab (Pomme has none), and Ctrl with the pick key doesn't copy a chest's contents.
- Worn armour shimmers when enchanted, mods' too (2027-01-02: Ignitium, zanite, warden and iron beside the real client, worn and in the inventory), but not with a shader pack, nor Curios items.
- The tendon whip's and the tidal claws' lashes reach from mob to mob, and a murmur's neck stretches to its head, as in the real client (seen beside it, 2027-01-02). Left out: the lash's shimmer when the whip is enchanted.
- Armour trims show on icons and worn, on mods' armour and with mods' materials too (four mods' sets on stands beside the real client, 2027-01-02; not the icons). Armour stands have arms when placed, as Quark gives them (one with and one without beside the real client); they lack the round shadow they have in the real client (some mod's doing, not traced). Mods' armour shows them where its texture is named like the game's layers (`.../armor/<name>_1`); a material's own darker colours on armour of the same material go by the names, not by `override_armor_materials`.
- Tooltips and the light on the slot under the mouse are 1.20.1's in a pack (2026-12-28; sword, empty bundle and golden apple compared; before, an ornate frame and orange brackets
  from pictures 1.20.1 doesn't read). Icons and food rows in tooltips look like Quark's, green or red with an arrow beside what is worn or held, and an enchanted book shows the items each enchantment fits (seven more beside the real client, 2027-01-02, all alike; the book needs a new `tooltips.json`) (six items compared; a potion's row not), but a mod's own food with a bad effect looks like good food: the export has no food effects. Waybound's "Used in quests" line is missing. Vanilla's own items stack, wear and feed as the pack has them (potions and stews to 16, pumpkin pie no food, a shulker shell worn on the head: placing a pie, drinking from a stack: seen in ours). Bundles in the creative inventory lack their count.
- Tooltips lack what a mod reads from a stack's own data, Quark's "bad meal" words, and how many items a fuel smelts (Quark, in furnaces only). The creative menu lacks the shulker box picture and "Right-Click to Equip".
- A shield's icon differs with patterns: Fabrication draws the banner's own full-size pictures on it in the real client.
- A pack's animated ender chest shows its first picture only.
- Swamps have their two greens, the tropics a dry and a wet month, and biomes the server changes show at once (all three compared with the real client).
- The minimap shows mobs' heads, players' heads and names, and dropped items beside the real client (2027-01-02). Heads need a new
  export (`radar.json`); mobs are dots without. Each kind of mob has one picture, so a brown cow's may be a white one's. Known waystones are marked; sharestones, portstones and those of others are not. Its slopes and
  water are close to Xaero's, not equal. How it decides that you're in a cave is a guess.
- A brand-new player's first reward claim can end as "pending review": the pack's Fast Async World Save writes their file late.
  The server decides this, not the client. The two claims it hit stayed stuck.
- Right-clicking with a name tag doesn't open Easy Anvils' editor for it; an anvil names it.
- Mowzie's trade buttons do nothing. The trading post's search box lacks its magnifying glass picture.
- A placed dragon egg has its breed's looks, but Jade's box calls it "Dragon Egg" with the black picture, and breaking one shows no cracks.

Smaller differences still there:

- Vanilla's mobs beside the real client: the drowned lacks its outer layer there (some mod's doing, not traced), the wandering trader has an outline and magma cubes keep the newer texture.
  Quark's rare bees and the sparkle of its rare animals are missing, and so are blazes' flames; blazes don't light themselves less as they are hurt.
- Mods' mobs burn like others (five seen beside the real client, 2027-01-02, with Subtle Effects' smoke, little flames and sparks round them; their sound wasn't listened to), and show what they hold and wear, which needs a new export; 15 kinds seen beside the real client (2027-01-02). Not: left-handed ones,
  an arm lifted by a torch, drawn bows and other fighting poses, a loyal zombie's green armour. Young ones in armour weren't looked at.
  Their glowing eyes need the export too: with an older one a black eye picture covers the face. Dragons flap only with a new export.
- Code-drawn items don't move. A code-drawn shield doesn't change its angle in first person when raised.
- A mob's looks are capped at 160, and a value the exporter didn't try shows the usual look.
- Blue Skies' shadow armour and two trinkets draw nothing. Llama carpets aren't shown.
- Gear is recorded on the wide player model and used on slim ones too; its size on babies is a guess.
- Item models that change with something other than use (a clock's time, a flask's
  level) keep one picture.
- Whether a modded weapon may start being used is the mod's own rule; ours always starts, except a bow without arrows.
- In the real pack zombies and husks don't show the item they hold (some mod's doing, not traced). Ours do, as in vanilla.
- Night vision brightens blocks but not the sky's fog.

Known gaps: menus of changing size show only the recorded slots; canvas sign textures
(Farmer's Delight); `caxton` fonts; `zeta:main`'s login message is only acknowledged.

## Biomes O' Plenty

Compared side by side with real Forge 47.4.10 in six biomes, same spots: terrain, plants, tints, water and fog match.
Ours is slightly brighter (about 3%), not explained yet; the lightmap is the first suspect.

Seen in game: all 345 blocks, the blood fluid with fog, signs and hanging signs with editing, all boats and chest boats,
block sounds, biome music, the music disc, most particles.

Not done or not checked:

- Blood's faint screen overlay. Underwater music goes by biome name, not tag.
- The boat seat is 0.0375 too high. Turning a boat and second passengers weren't tried.
- Emissive blocks at night, slowdown in flesh and webbing, the huge lily pad and cattail.
- `/fillbiome` on an old server needs a chunk reload to show.

## GregTech Modern

**Winding down (owner, told 2027-01-02):** finish what is already started, then the LDLib and UI work, then stop GregTech.
Don't start other GregTech tasks. This replaces goal 2's "then keep going". Better MC stays first.

**Screens (2027-01-01):** the machines' and covers' screens open and work (slots, tanks, progress, buttons, lists, side tabs), as does the red icon that says why a machine waits.
Seen in game: 35 of 38 common machines; the transformer, energy hatch and drum have none. Eight compared with the real client. Only tested in code: the other
about 690 machines. Needs `widgets.json`, `synced.json` and `fluids.json` of the same export.
Also there since the evening: screens of held items (filters, circuit, magnet, prospector), filters inside covers, selectors, text boxes, the prospector's map with list and
search, ender links' channels. Tried in game against a local server; most kinds were compared with the real client, also the fluid regulator, detectors, creative and
super tanks and the ender fluid link. The bedrock ore map was seen in ours and checked against the mod's code only. Open: the coloured outline of machines. Long titles roll; the covers' modes and number fields (typing, wheel) work as in the mod.
The computer monitor's two pages work, and the item list keeps clear of these screens. The real client didn't open the monitor, so it was never compared. A click
on a prospector's map does nothing, as in the real game without a map mod.
Later still: the voiding button shows its mode; the blast furnace's buttons, the electric drill and chainsaw, item and fluid pipes were tried by hand. GregTech tools show the
mod's durability and charge bars; batteries don't yet.

**Play (2027-01-01):** placing, cables, power, recipes, covers and hand tools work, seen in game. Of the multiblocks only the blast furnace was tried. The tool
grids match the real client side by side.

Goal 2, worked on by a second Claude session in the worktree `../lanes/d/pomme` (gtceu 7.5.3 alone on Forge 1.20.1, port 25614, reference instance
`Quince-GTM-reference`). The lead session merges its branches; `../lanes/mail/MERGING.md` says when the second session may.

**Works:** joining; ores, metal blocks and frames; machines and pipes with their real models, colours, glow, working state and connections, changing live.
Ten machines and five pipes were compared with the real client's pictures; painting, a machine starting to work and pipe ends were seen in Quince
only. It needs an export with `synced.json`, which only a pack with LDLib gets; without it nothing changes (Better MC was tested after the merge).

**The job is about eight tasks, by that session's rough guess 12 to 18 hours of its work:** 1. models with live changes (done); 2. screens, the biggest: the server never
sends a layout, so the exporter writes down each machine's widgets (works, see above); 3. covers, output overlays, frames round pipes, formed
multiblocks; 4. contents of chests and tanks, boiler fire, fusion ring; 5. 829 machine items drawn by code, bars, tooltips; 6. wrench grid and
connecting pipes by hand; 7. recipe pages of 58 types; 8. multiblock preview, ore veins, hazards.

A pipe as an item (two ends) is a guess.

## Other mods, tried alone

**Create** (2027-01-02, seen in game on a flat test server, not next to the real client): what turns now turns. Shafts, cogwheels, gearboxes,
clutches, gearshifts, encased parts, chain drives, fans, flywheels, crushing wheels, water wheels, drills, millstones, turntables and saws; belts lying,
going up and down, with their pulleys; the dials of both gauges; press, mixer and deployers at rest. Not seen: a press or mixer at work, a clutch or
gearshift with a signal, sideways and standing belts, pumps, windmill and clockwork bearings. Guessed: how long a mixer's head stays down. What a bearing, a
piston or a rope pulley moves shows too, and turns with its bearing; items ride on belts. Seen: two bearings, a piston, a pulley at rest, three belts. Guessed: items stop
at the very end of a belt that is blocked there (the mod stops them a little sooner). Missing: which way contraptions on carts and trains turn, touching or clicking a
contraption, the rope pulley's coil, dyed belts, mechanical arms, crafters, a deployer's moving arm.

Only a row of placed blocks was looked at (`look.toml`), before the client export existed: Farmer's Delight, Macaw's Furniture, Supplementaries, Chipped (textures don't connect),
Sophisticated Storage (barrels only).

## Next

Next: a mount in cobwebs, powder snow and slime, then quest boards (claude-2); more mod screens beside the real client (lead).

0. The bugs the owner found, at the top of the known problems.
1. A real evening of play by the owner, without commands, and whatever that turns up. A scripted player got to iron tools without them in one world (2026-12-27).
   In another world **with a kit of items** it played on (2026-12-28), and no client bug stopped it: a Nether portal built and used, diamond armour, enchanting, a backpack, buying from
   a villager, waystone travel, the stronghold, the End and its dragon, graves there, the way home. Not a clean run: the dragon fell on the third try, after its last 3 crystals were
   removed by command. The held slot was right after every change of dimension. Memory stayed between 6.7 and 7.0 GB for 83 minutes.
   The Aether on foot: its portal both ways, a death and its grave, logs and holystone. It also dug dirt,
   logs, holystone, ambrosium and zanite there without commands, and made and used an altar. Falling off the Aether's edge works. **With a golden parachute
   the player ends up hanging in the air with an empty inventory; the real client does exactly the same**, as the server changes the dimension twice in one tick and
   then fails by itself. Leaving and joining again brings everything back.
   The Twilight Forest: its portal, the Naga beaten without commands in the fight (second attempt, a fresh
   kit) and its loot, 310 blocks back on foot and home; not compared with the real client.
   **Still unplayed: the Aether's dungeons, the Twilight Forest past the Naga, the other dimensions.**
2. Quest boards and parties.
3. **Mods' screens**, what is left (a second session has these tasks): the recorded but untried screens above. Not recorded: `mowziesmobs` Umvuthi's trade, `aether:accessories_backpack`, `quark:backpack`,
   `blue_skies:mount_inventory`, `amendments:lectern_edit`. The exporter's last fix (messages name their menu) is built, never run.
4. The owner's request, that client-side features follow each pack, is done for those we have (2027-01-02): `pack_features.rs` lists which mod each
   stands for, on the server or only in the client. Another mod of the kind (JourneyMap) has nothing yet; that is work per mod.
5. Read compat files from a folder on disk too, so a mod can be fixed without a new build.

## Never tried

- Mods whose own login messages need a real answer.
- Performance against a real modded client. Don't claim it is faster.
- Chunk sections without a palette on 1.20.2 to 1.21.11: 1.20.1 pads them by a byte more, and only it was checked.
