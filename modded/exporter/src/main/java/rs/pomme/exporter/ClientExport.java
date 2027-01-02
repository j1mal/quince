package rs.pomme.exporter;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.google.gson.JsonArray;
import com.google.gson.JsonNull;
import com.google.gson.JsonObject;
import java.io.IOException;
import java.io.InputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import java.util.regex.Pattern;
import net.minecraft.client.Minecraft;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.client.gui.screens.inventory.AbstractContainerScreen;
import net.minecraft.client.gui.screens.ConnectScreen;
import net.minecraft.client.gui.screens.TitleScreen;
import net.minecraft.client.multiplayer.ServerData;
import net.minecraft.client.multiplayer.resolver.ServerAddress;
import net.minecraft.client.renderer.BiomeColors;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.BlockAndTintGetter;
import net.minecraft.world.level.ColorResolver;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.lighting.LevelLightEngine;
import net.minecraft.world.level.material.FluidState;
import net.minecraft.world.level.material.Fluids;
import net.minecraftforge.common.MinecraftForge;
import net.minecraftforge.client.event.ClientChatReceivedEvent;
import net.minecraftforge.client.event.ScreenEvent;
import net.minecraftforge.event.TickEvent;
import net.minecraftforge.fml.ModList;

/**
 * The part of an export only a running game client knows: assets mods generate while it
 * loads, colours, and what entities look like. It completes a server's export in the same
 * folder. With {@code -Dpomme.export.client=<folder>} the client joins
 * {@code -Dpomme.export.connect=<host:port>} by itself, writes, and quits. An
 * {@link OwnWorld} needs no server.
 */
final class ClientExport {
    static final Gson JSON = new GsonBuilder().disableHtmlEscaping().create();
    /** Ticks in the world before starting, for the mods' own login work. */
    private static final int SETTLE = 60;
    private static final int TINTS = 4;
    /** The longest to wait for a {@link MenuTour}, in ticks. */
    private static final int TOUR_LIMIT = 1200;

    private final Path out;
    private final List<String> warnings = Collections.synchronizedList(new ArrayList<>());
    private int ticks;
    private boolean connecting;
    private boolean started;
    private boolean toured;
    /** Biome colours of mods' own, by number. */
    private final List<ColorResolver> resolvers = new ArrayList<>();
    private final VanillaTextures vanilla = new VanillaTextures();
    private final ScreenCapture screens = new ScreenCapture(warnings::add, vanilla);

    private ClientExport(Path out) {
        this.out = out;
    }

    static void register() {
        String folder = System.getProperty("pomme.export.client");
        if (folder != null) {
            ClientExport export = new ClientExport(Path.of(folder).toAbsolutePath());
            if ("screens".equals(System.getProperty("pomme.export.only"))) {
                export.screens.save = export::saveScreens;
            }
            MinecraftForge.EVENT_BUS.addListener(export::tick);
            MinecraftForge.EVENT_BUS.addListener(export::chat);
            MinecraftForge.EVENT_BUS.addListener(ClientExport::draw);
            MinecraftForge.EVENT_BUS.addListener(export::laidOut);
        }
    }

    private void saveScreens() {
        try {
            Files.createDirectories(out);
            screens.write(out.resolve("screens.json"));
        } catch (IOException e) {
            ExporterMod.LOG.warn("Saving the screens so far", e);
        }
    }

    private void tick(TickEvent.ClientTickEvent event) {
        if (event.phase != TickEvent.Phase.END || started) {
            return;
        }
        Minecraft game = Minecraft.getInstance();
        if (game.level == null) {
            // A loading overlay still covers the first title screen.
            if (!connecting && game.getOverlay() == null && game.screen != null && ++ticks > SETTLE) {
                connecting = true;
                ticks = 0;
                if (ExporterMod.ownWorld()) {
                    OwnWorld.open(game);
                    return;
                }
                String address = System.getProperty("pomme.export.connect", "127.0.0.1:25565");
                ConnectScreen.startConnecting(new TitleScreen(), game, ServerAddress.parseString(address),
                        new ServerData("export", address, false), false);
            }
            return;
        }
        screens.tick(game);
        if (screens.busy()) {
            ticks = SETTLE;
        }
        // These need no menu opened, only JEI.
        toured |= List.of("recipes", "creative").contains(System.getProperty("pomme.export.only", "")) && RecipeCapture.runtime() != null;
        toured |= List.of("mobs", "particles").contains(System.getProperty("pomme.export.only", ""));
        // Without a tour the server says nothing.
        if (++ticks < SETTLE || !toured && ticks < TOUR_LIMIT) {
            return;
        }
        started = true;
        try {
            if (ExporterMod.ownWorld() && !OwnWorld.ready()) {
                throw new IllegalStateException("the world has no tables");
            }
        } catch (Exception e) {
            ExporterMod.LOG.error("Client export failed", e);
            game.stop();
            return;
        }
        run(game);
    }

    /** A tick would be too late: a busy client handles many menus in one. */
    private void laidOut(ScreenEvent.Init.Post event) {
        if (event.getScreen() instanceof AbstractContainerScreen<?> screen) {
            screens.laidOut(Minecraft.getInstance(), screen);
        }
    }

    /** A menu opened without its block or data may fail to draw, which would end the game. */
    private static void draw(ScreenEvent.Render.Pre event) {
        if (event.getScreen() instanceof AbstractContainerScreen<?>) {
            event.setCanceled(true);
        }
    }

    private void chat(ClientChatReceivedEvent event) {
        toured |= event.getMessage().getString().equals(ExporterMod.MENUS_DONE);
    }

    /** For a partial export: what a whole one puts into its resources. */
    private void writeAssets(Map<String, byte[]> files) throws IOException {
        for (Map.Entry<String, byte[]> asset : files.entrySet()) {
            Path file = out.resolve("assets").resolve(asset.getKey());
            Files.createDirectories(file.getParent());
            Files.write(file, asset.getValue());
        }
    }

    /** The same for the game's own images that recordings draw. */
    private void writeVanilla(Minecraft game) throws IOException {
        for (ResourceLocation texture : vanilla.used) {
            Path file = out.resolve("assets").resolve(VanillaTextures.NAMESPACE).resolve(texture.getPath());
            Files.createDirectories(file.getParent());
            try (InputStream in = game.getResourceManager().open(texture)) {
                Files.write(file, in.readAllBytes());
            }
        }
    }

    private void writeRadar(Minecraft game, Map<String, byte[]> files) {
        try {
            RadarCapture.Sheet sheet = new RadarCapture(warnings::add).run(game);
            if (sheet != null) {
                Files.writeString(out.resolve("radar.json"), JSON.toJson(sheet.json()));
                files.put("pommeexport/textures/radar.png", sheet.image());
            }
        } catch (Throwable e) {
            warnings.add("radar: " + e);
        }
    }

    private void run(Minecraft game) {
        long start = System.nanoTime();
        try {
            Files.createDirectories(out);
            if ("screens".equals(System.getProperty("pomme.export.only"))) {
                screens.write(out.resolve("screens.json"));
                writeVanilla(game);
                Files.write(out.resolve("client-warnings.txt"), warnings);
                ExporterMod.LOG.info("Client export written to {}, screens only", out);
                game.stop();
                return;
            }
            if ("recipes".equals(System.getProperty("pomme.export.only"))) {
                RecipeCapture.write(game, out.resolve("recipes.json"), warnings::add, vanilla);
                writeVanilla(game);
                Files.write(out.resolve("client-warnings.txt"), warnings);
                ExporterMod.LOG.info("Client export written to {}, recipes only", out);
                game.stop();
                return;
            }
            new TooltipCapture(warnings::add).write(game, out.resolve("tooltips.json"));
            try {
                new CreativeCapture(warnings::add).write(game, out.resolve("creative_tabs.json"));
                new PickCapture(warnings::add).write(game, out.resolve("picks.json"));
            } catch (Throwable e) {
                warnings.add("creative inventory: " + e);
            }
            if ("creative".equals(System.getProperty("pomme.export.only"))) {
                Map<String, byte[]> files = new TreeMap<>();
                SheetCapture.run(game.getResourceManager(), warnings::add, files);
                LangCapture.run(game, warnings::add, files);
                writeAssets(files);
                Files.write(out.resolve("client-warnings.txt"), warnings);
                ExporterMod.LOG.info("Client export written to {}, creative inventory only", out);
                game.stop();
                return;
            }
            try {
                new IdleCapture(warnings::add).write(game, out.resolve("idle.json"), out.resolve("particles.json"));
            } catch (Throwable e) {
                warnings.add("idle particles: " + e);
            }
            if ("particles".equals(System.getProperty("pomme.export.only"))) {
                Files.write(out.resolve("client-warnings.txt"), warnings);
                ExporterMod.LOG.info("Client export written to {}, particles only", out);
                game.stop();
                return;
            }
            if ("models".equals(System.getProperty("pomme.export.only"))) {
                BlockCapture blocks = new BlockCapture(warnings::add, new EntityCapture(out.resolve("entities"), warnings::add, vanilla), vanilla);
                blocks.run(game);
                new ModelCapture(warnings::add, blocks, vanilla).run(game);
                writeAssets(blocks.files);
                ExporterMod.LOG.info("Client export written to {}, block models only", out);
                game.stop();
                return;
            }
            if ("mobs".equals(System.getProperty("pomme.export.only"))) {
                new EntityCapture(out.resolve("entities"), warnings::add, vanilla)
                        .run(game, Pattern.compile(System.getProperty("pomme.export.mobs", "")));
                new WornCapture(game, warnings::add, new EntityCapture(out, warnings::add, vanilla), vanilla)
                        .run(out.resolve("worn.json"), out.resolve("worn.bin"));
                Map<String, byte[]> textures = new TreeMap<>();
                for (ResourceLocation texture : vanilla.used) {
                    try (InputStream in = game.getResourceManager().open(texture)) {
                        textures.put(VanillaTextures.NAMESPACE + "/" + texture.getPath(), in.readAllBytes());
                    }
                }
                writeRadar(game, textures);
                writeAssets(textures);
                Files.write(out.resolve("client-warnings.txt"), warnings);
                ExporterMod.LOG.info("Client export written to {}, mobs and worn items only", out);
                game.stop();
                return;
            }
            if ("tooltips".equals(System.getProperty("pomme.export.only"))) {
                writeTints(game);
                Map<String, byte[]> pictures = new TreeMap<>();
                new PictureCapture(warnings::add, pictures).write(game.getResourceManager(), out.resolve("item_pictures.json"));
                SheetCapture.run(game.getResourceManager(), warnings::add, pictures);
                writeAssets(pictures);
                Files.write(out.resolve("client-warnings.txt"), warnings);
                ExporterMod.LOG.info("Client export written to {}, tooltips and pictures only", out);
                game.stop();
                return;
            }
            writeTints(game);
            screens.write(out.resolve("screens.json"));
            Map<String, JsonArray> items = itemTints(game);
            EntityCapture entities = new EntityCapture(out.resolve("entities"), warnings::add, vanilla);
            BlockCapture blocks = new BlockCapture(warnings::add, entities, vanilla);
            blocks.run(game);
            new ModelCapture(warnings::add, blocks, vanilla).run(game);
            DataLayout.run(game, warnings::add, out.resolve("entity_data.json"));
            new ItemCapture(warnings::add, entities, blocks).run(game);
            try {
                new WornCapture(game, warnings::add, entities, vanilla).run(out.resolve("worn.json"), out.resolve("worn.bin"));
            } catch (Throwable e) {
                warnings.add("worn items: " + e);
            }
            entities.run(game, null);
            writeRadar(game, blocks.files);
            SheetCapture.run(game.getResourceManager(), warnings::add, blocks.files);
            LangCapture.run(game, warnings::add, blocks.files);
            new PictureCapture(warnings::add, blocks.files).write(game.getResourceManager(), out.resolve("item_pictures.json"));
            if (ModList.get().isLoaded("jei")) {
                try {
                    RecipeCapture.write(game, out.resolve("recipes.json"), warnings::add, vanilla);
                } catch (Throwable e) {
                    warnings.add("recipes: " + e);
                }
            }
            Thread files = new Thread(() -> {
                try {
                    ResourceZip.write(out, root -> new ResourceCollector(root, warnings::add)
                            .collect(game.getResourceManager(), items, vanilla.used, blocks.files));
                    Files.write(out.resolve("client-warnings.txt"), warnings);
                    if (ExporterMod.ownWorld()) {
                        OwnWorld.finish();
                    }
                    ExporterMod.LOG.info("Client export written to {} in {} ms", out, (System.nanoTime() - start) / 1_000_000);
                } catch (Throwable e) {
                    ExporterMod.LOG.error("Client export failed", e);
                }
                game.execute(game::stop);
            }, "client-export");
            files.start();
        } catch (Throwable e) {
            ExporterMod.LOG.error("Client export failed", e);
            game.stop();
        }
    }

    /** Part of an export, to be put into an earlier one by hand. */
    /** Answers a biome's colours with fixed values, to tell which of them a block uses. */
    private record Tinter(int grass, int foliage, int water, BlockState state, List<ColorResolver> own)
            implements BlockAndTintGetter {
        @Override
        public float getShade(Direction direction, boolean shade) {
            return 1;
        }

        @Override
        public LevelLightEngine getLightEngine() {
            return Minecraft.getInstance().level.getLightEngine();
        }

        @Override
        public int getBlockTint(BlockPos pos, ColorResolver resolver) {
            if (resolver == BiomeColors.GRASS_COLOR_RESOLVER) {
                return grass;
            }
            if (resolver == BiomeColors.FOLIAGE_COLOR_RESOLVER) {
                return foliage;
            }
            if (resolver != BiomeColors.WATER_COLOR_RESOLVER) {
                own.add(resolver);
            }
            return water;
        }

        @Override
        public BlockEntity getBlockEntity(BlockPos pos) {
            return null;
        }

        @Override
        public BlockState getBlockState(BlockPos pos) {
            return pos.equals(BlockPos.ZERO) ? state : Blocks.AIR.defaultBlockState();
        }

        @Override
        public FluidState getFluidState(BlockPos pos) {
            return Fluids.EMPTY.defaultFluidState();
        }

        @Override
        public int getHeight() {
            return 384;
        }

        @Override
        public int getMinBuildHeight() {
            return -64;
        }
    }

    /** The biome colour that explains {@code a} and {@code b} as {@code colour * percent + fixed}, or null. */
    private static String mix(int a, int b, Tinter first, Tinter second) {
        int[][] sources = {{first.grass, second.grass}, {first.foliage, second.foliage}};
        for (int s = 0; s < sources.length; s++) {
            double least = Double.MAX_VALUE;
            double most = -Double.MAX_VALUE;
            for (int shift = 0; shift < 24; shift += 8) {
                double from = (sources[s][1] >> shift & 255) - (sources[s][0] >> shift & 255);
                double share = ((b >> shift & 255) - (a >> shift & 255)) / from;
                least = Math.min(least, share);
                most = Math.max(most, share);
            }
            double share = (least + most) / 2;
            if (most - least > 0.04 || share < 0.02 || share > 1) {
                continue;
            }
            int add = 0;
            for (int shift = 0; shift < 24; shift += 8) {
                long rest = Math.round((a >> shift & 255) - share * (sources[s][0] >> shift & 255));
                add |= (int) Math.max(0, Math.min(255, rest)) << shift;
            }
            return String.format("%s*%d+#%06x", s == 0 ? "grass" : "foliage", Math.round(share * 100), add);
        }
        return null;
    }

    private int number(ColorResolver resolver) {
        if (!resolvers.contains(resolver)) {
            resolvers.add(resolver);
        }
        return resolvers.indexOf(resolver);
    }

    /** The colours each of the {@link #resolvers} gives the biomes. */
    private List<Map<String, String>> biomeColours(Minecraft game) {
        List<Map<String, String>> tables = new ArrayList<>();
        for (ColorResolver resolver : resolvers) {
            Map<String, String> table = new TreeMap<>();
            game.level.registryAccess().registryOrThrow(Registries.BIOME).entrySet().forEach(entry -> {
                String name = entry.getKey().location().toString();
                try {
                    int color = resolver.getColor(entry.getValue(), 0, 0);
                    if (color != resolver.getColor(entry.getValue(), 1000, 337)) {
                        warnings.add(name + ": biome colour " + tables.size() + " changes with the place");
                    }
                    table.put(name, String.format("#%06x", color & 0xFFFFFF));
                } catch (Throwable e) {
                    warnings.add(name + ": biome colour " + tables.size() + ": " + e);
                }
            });
            tables.add(table);
        }
        return tables;
    }

    private void writeTints(Minecraft game) throws IOException {
        Files.writeString(out.resolve("tints.json"), JSON.toJson(blockTints(game)));
        Files.writeString(out.resolve("biome_colours.json"), JSON.toJson(biomeColours(game)));
    }

    /**
     * Each modded block's colour per tint index: a biome colour's name, {@code biomes:} and the number of a mod's own
     * one, {@code #rrggbb} or null.
     */
    private Map<String, JsonArray> blockTints(Minecraft game) {
        Map<String, JsonArray> rows = new TreeMap<>();
        for (Block block : BuiltInRegistries.BLOCK) {
            String name = Export.name(BuiltInRegistries.BLOCK.getKey(block));
            if (!name.contains(":")) {
                continue;
            }
            BlockState state = block.defaultBlockState();
            List<ColorResolver> own = new ArrayList<>();
            Tinter first = new Tinter(0x3A7B11, 0x1C5D92, 0x7F2E4B, state, own);
            Tinter second = new Tinter(0x91C23F, 0x54A8E6, 0xC90D77, state, own);
            JsonArray row = new JsonArray();
            boolean any = false;
            for (int i = 0; i < TINTS; i++) {
                own.clear();
                try {
                    int a = game.getBlockColors().getColor(state, first, BlockPos.ZERO, i);
                    int b = game.getBlockColors().getColor(state, second, BlockPos.ZERO, i);
                    String color = null;
                    if (a != -1 || b != -1) {
                        a &= 0xFFFFFF;
                        b &= 0xFFFFFF;
                        if (a == first.grass && b == second.grass) {
                            color = "grass";
                        } else if (a == first.foliage && b == second.foliage) {
                            color = "foliage";
                        } else if (a == first.water && b == second.water) {
                            color = own.isEmpty() ? "water" : "biomes:" + number(own.get(0));
                        } else {
                            color = a == b ? null : mix(a, b, first, second);
                            if (color == null) {
                                if (a != b) {
                                    warnings.add(name + ": tint " + i + " mixes a biome colour");
                                }
                                color = String.format("#%06x", a);
                            }
                        }
                    }
                    any |= color != null;
                    row.add(color);
                } catch (Throwable e) {
                    warnings.add(name + ": tint " + i + ": " + e);
                    row.add(JsonNull.INSTANCE);
                }
            }
            if (any) {
                rows.put(name, row);
            }
        }
        return rows;
    }

    /** Each modded item's colours in the form its definition file takes. */
    private Map<String, JsonArray> itemTints(Minecraft game) {
        Map<String, JsonArray> rows = new TreeMap<>();
        for (Item item : BuiltInRegistries.ITEM) {
            String name = Export.name(BuiltInRegistries.ITEM.getKey(item));
            if (!name.contains(":")) {
                continue;
            }
            JsonArray row = new JsonArray();
            boolean any = false;
            for (int i = 0; i < TINTS; i++) {
                int color = -1;
                try {
                    color = game.getItemColors().getColor(new ItemStack(item), i);
                } catch (Throwable e) {
                    warnings.add(name + ": item tint " + i + ": " + e);
                }
                any |= color != -1;
                JsonObject tint = new JsonObject();
                tint.addProperty("type", "minecraft:constant");
                tint.addProperty("value", color | 0xFF000000);
                row.add(tint);
            }
            if (any) {
                rows.put(name, row);
            }
        }
        return rows;
    }
}
