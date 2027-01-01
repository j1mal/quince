package rs.pomme.exporter;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import java.io.BufferedWriter;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Collection;
import java.util.Collections;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.TreeMap;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.Registry;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.FenceBlock;
import net.minecraft.world.level.block.LiquidBlock;
import net.minecraft.world.level.block.StairBlock;
import net.minecraft.world.level.block.state.BlockBehaviour;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.BlockStateProperties;
import net.minecraft.world.level.block.state.properties.Property;
import net.minecraft.world.level.material.Fluids;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraftforge.coremod.api.ASMAPI;
import net.minecraftforge.fml.ModList;
import net.minecraftforge.fml.loading.FMLLoader;
import net.minecraftforge.server.ServerLifecycleHooks;

/** One run of the export: every file in docs/modded/pack-format.md. */
final class Export {
    private static final Gson JSON = new GsonBuilder().disableHtmlEscaping().create();

    private final Path out;
    private final List<String> warnings = Collections.synchronizedList(new ArrayList<>());

    Export(Path out) {
        this.out = out;
    }

    /** Everything that asks the game's own objects; call it on the server thread. */
    void tables() throws IOException {
        Files.createDirectories(out);
        // Written last, so a folder with a pack.json is a finished export.
        Files.deleteIfExists(out.resolve("pack.json"));

        List<BlockEntry> blocks = blocks();
        int states = blocks.stream().mapToInt(b -> b.states().size()).sum();
        writeBlocks(blocks, states);
        try (BufferedWriter w = Files.newBufferedWriter(out.resolve("state.json"))) {
            new StateTable(this::warn).write(w, version(), blocks, states);
        }
        writePiston(blocks);
        writeBehavior(blocks);
        PropertyTables properties = new PropertyTables(this::warn);
        Files.writeString(out.resolve("block_sounds.json"), JSON.toJson(properties.blockSounds(blocks)));
        writeRows("movement.json", properties.movement(blocks));
        writeWater(blocks);
        writeUses(blocks);
        writeCulls(blocks);
        writeRows("items.json", properties.items());
        writeRows("particles.json", properties.particles());
        Files.writeString(out.resolve("fluids.json"), JSON.toJson(new FluidTable(this::warn).write()));
        JsonObject synced = new SyncTable(this::warn).write(blocks);
        if (synced != null) {
            Files.writeString(out.resolve("synced.json"), JSON.toJson(synced));
        }
        JsonObject widgets = new WidgetTable(ServerLifecycleHooks.getCurrentServer().overworld(), this::warn).write(blocks);
        if (widgets != null) {
            Files.writeString(out.resolve("widgets.json"), JSON.toJson(widgets));
        }
        writeRegistries();
        ExporterMod.LOG.info("Exported {} blocks, {} states", blocks.size(), states);
    }

    /** The mods' files, which take much longer; no game thread is needed. Call it last. */
    void resources() throws IOException {
        // An older run's archive would hide what is written now.
        Files.deleteIfExists(ResourceZip.of(out));
        new ResourceCollector(out.resolve("resources"), this::warn).collect();
        manifest();
        ExporterMod.LOG.info("Exported the assets, {} warnings in all", warnings.size());
    }

    /** Ends the export: a folder with a {@code pack.json} is a finished one. */
    void manifest() throws IOException {
        Files.write(out.resolve("warnings.txt"), warnings);
        writeManifest();
    }

    record BlockEntry(String name, Block block, int firstId, List<BlockState> states) {}

    private void warn(String warning) {
        warnings.add(warning);
    }

    private static String version() {
        return SharedConstants.getCurrentVersion().getName();
    }

    /** {@code minecraft} entries go without their namespace. */
    static String name(ResourceLocation id) {
        return id.getNamespace().equals("minecraft") ? id.getPath() : id.toString();
    }

    /** Blocks in state id order. A state id is what the server sends for a state. */
    private List<BlockEntry> blocks() {
        List<BlockEntry> blocks = new ArrayList<>();
        int size = Block.BLOCK_STATE_REGISTRY.size();
        for (int id = 0; id < size;) {
            BlockState first = Block.BLOCK_STATE_REGISTRY.byId(id);
            if (first == null) {
                throw new IllegalStateException("state ids aren't dense: nothing at " + id);
            }
            Block block = first.getBlock();
            List<BlockState> states = block.getStateDefinition().getPossibleStates();
            for (int i = 0; i < states.size(); i++) {
                if (Block.BLOCK_STATE_REGISTRY.byId(id + i) != states.get(i)) {
                    throw new IllegalStateException(block + ": states aren't contiguous from " + id);
                }
            }
            String name = name(BuiltInRegistries.BLOCK.getKey(block));
            checkPropertyOrder(name, block, states);
            blocks.add(new BlockEntry(name, block, id, states));
            id += states.size();
        }
        return blocks;
    }

    /** The client rebuilds each state's properties from its offset, last property fastest. */
    private void checkPropertyOrder(String name, Block block, List<BlockState> states) {
        Collection<Property<?>> properties = block.getStateDefinition().getProperties();
        int count = 1;
        for (Property<?> property : properties) {
            count *= property.getPossibleValues().size();
        }
        if (count != states.size()) {
            throw new IllegalStateException(name + ": " + states.size() + " states, expected " + count);
        }
        for (int i = 0; i < count; i++) {
            int stride = count;
            for (Property<?> property : properties) {
                List<?> values = List.copyOf(property.getPossibleValues());
                stride /= values.size();
                if (!values.get(i / stride % values.size()).equals(states.get(i).getValue(property))) {
                    warn(name + ": properties don't follow the id order");
                    return;
                }
            }
        }
    }

    private void writeBlocks(List<BlockEntry> blocks, int states) throws IOException {
        try (BufferedWriter w = Files.newBufferedWriter(out.resolve("blocks.json"))) {
            w.write("{\n  \"version\": " + JSON.toJson(version()) + ",\n  \"state_count\": " + states
                    + ",\n  \"blocks\": [\n");
            for (int i = 0; i < blocks.size(); i++) {
                BlockEntry entry = blocks.get(i);
                JsonObject row = new JsonObject();
                row.addProperty("name", entry.name());
                row.addProperty("first_id", entry.firstId());
                row.addProperty("default_id",
                        Block.BLOCK_STATE_REGISTRY.getId(entry.block().defaultBlockState()));
                JsonArray props = new JsonArray();
                for (Property<?> property : entry.block().getStateDefinition().getProperties()) {
                    JsonArray pair = new JsonArray();
                    pair.add(property.getName());
                    pair.add(valueNames(property));
                    props.add(pair);
                }
                if (!props.isEmpty()) {
                    row.add("props", props);
                }
                w.write("    " + JSON.toJson(row) + (i + 1 < blocks.size() ? ",\n" : "\n"));
            }
            w.write("  ]\n}\n");
        }
    }

    private static <T extends Comparable<T>> JsonArray valueNames(Property<T> property) {
        JsonArray names = new JsonArray();
        for (T value : property.getPossibleValues()) {
            names.add(property.getName(value));
        }
        return names;
    }

    /** Lists only blocks that aren't a plain NORMAL block without a block entity. */
    private void writePiston(List<BlockEntry> blocks) throws IOException {
        Map<String, JsonObject> rows = new TreeMap<>();
        for (BlockEntry entry : blocks) {
            BlockState state = entry.block().defaultBlockState();
            String reaction = "normal";
            try {
                reaction = state.getPistonPushReaction().name().toLowerCase(Locale.ROOT);
            } catch (Throwable e) {
                warn(entry.name() + ": push reaction: " + e);
            }
            if (reaction.equals("normal") && !state.hasBlockEntity()) {
                continue;
            }
            JsonObject row = new JsonObject();
            row.addProperty("push_reaction", reaction);
            row.addProperty("has_block_entity", state.hasBlockEntity());
            rows.put(entry.name(), row);
        }
        writeRows("piston.json", rows);
    }

    private void writeBehavior(List<BlockEntry> blocks) throws IOException {
        Map<String, JsonObject> rows = new TreeMap<>();
        for (BlockEntry entry : blocks) {
            BlockState state = entry.block().defaultBlockState();
            float destroyTime = 0;
            try {
                destroyTime = state.getDestroySpeed(EmptyBlockGetter.INSTANCE, BlockPos.ZERO);
            } catch (Throwable e) {
                warn(entry.name() + ": destroy time: " + e);
            }
            JsonObject row = new JsonObject();
            row.addProperty("destroy_time", destroyTime);
            row.addProperty("requires_correct_tool", state.requiresCorrectToolForDrops());
            rows.put(entry.name(), row);
        }
        writeRows("behavior.json", rows);
    }

    /** Blocks that hold water in every state without saying so in a property, as kelp does. */
    private void writeWater(List<BlockEntry> blocks) throws IOException {
        JsonArray names = new JsonArray();
        for (BlockEntry entry : blocks) {
            try {
                if (entry.name().contains(":") && !(entry.block() instanceof LiquidBlock)
                        && !entry.states().get(0).hasProperty(BlockStateProperties.WATERLOGGED)
                        && entry.states().stream().allMatch(state -> state.getFluidState().is(Fluids.WATER))) {
                    names.add(entry.name());
                }
            } catch (Throwable e) {
                warn(entry.name() + ": fluid: " + e);
            }
        }
        Files.writeString(out.resolve("water.json"), JSON.toJson(names));
    }

    /** Whether the block's class does something of its own when clicked. */
    static boolean usesItself(Block block) throws ReflectiveOperationException {
        // A fence only takes leads, and stairs ask the block they are made of.
        List<Class<?>> passing = List.of(BlockBehaviour.class, FenceBlock.class, StairBlock.class);
        return !passing.contains(block.getClass().getMethod(ASMAPI.mapMethod("m_6227_"), BlockState.class, Level.class,
                BlockPos.class, Player.class, InteractionHand.class, BlockHitResult.class).getDeclaringClass());
    }

    /** Blocks whose class does something of its own when clicked, so the click is theirs. */
    private void writeUses(List<BlockEntry> blocks) throws IOException {
        JsonArray names = new JsonArray();
        for (BlockEntry entry : blocks) {
            try {
                if (entry.name().contains(":") && usesItself(entry.block())) {
                    names.add(entry.name());
                }
            } catch (Throwable e) {
                warn(entry.name() + ": use: " + e);
            }
        }
        Files.writeString(out.resolve("uses.json"), JSON.toJson(names));
    }

    /**
     * Blocks that don't draw their sides against another of their kind, as glass and ice, by a bit for each
     * {@link Direction}. Left out if it depends on the state, as with panes.
     */
    private void writeCulls(List<BlockEntry> blocks) throws IOException {
        JsonObject rows = new JsonObject();
        for (BlockEntry entry : blocks) {
            if (!entry.name().contains(":")) {
                continue;
            }
            try {
                int sides = culls(entry.states().get(0));
                if (sides != 0 && entry.states().stream().allMatch(state -> culls(state) == sides)) {
                    rows.addProperty(entry.name(), sides);
                }
            } catch (Throwable e) {
                warn(entry.name() + ": sides against its own kind: " + e);
            }
        }
        Files.writeString(out.resolve("culls_same.json"), JSON.toJson(rows));
    }

    private static int culls(BlockState state) {
        int sides = 0;
        for (Direction side : Direction.values()) {
            if (state.skipRendering(state, side)) {
                sides |= 1 << side.ordinal();
            }
        }
        return sides;
    }

    private void writeRows(String file, Map<String, JsonObject> rows) throws IOException {
        try (BufferedWriter w = Files.newBufferedWriter(out.resolve(file))) {
            w.write("{\n");
            int i = 0;
            for (Map.Entry<String, JsonObject> row : rows.entrySet()) {
                w.write("  " + JSON.toJson(row.getKey()) + ": " + JSON.toJson(row.getValue())
                        + (++i < rows.size() ? ",\n" : "\n"));
            }
            w.write("}\n");
        }
    }

    private void writeRegistries() throws IOException {
        JsonObject registries = new JsonObject();
        for (Registry<?> registry : BuiltInRegistries.REGISTRY) {
            String key = name(registry.key().location());
            try {
                registries.add(key, entries(registry));
            } catch (Throwable e) {
                warn("registry " + key + ": " + e);
            }
        }
        JsonObject root = new JsonObject();
        root.add("registries", registries);
        // Unused ids are nulls inside arrays, which Gson keeps.
        Files.writeString(out.resolve("registries.json"), JSON.toJson(root));
    }

    private static <T> JsonArray entries(Registry<T> registry) {
        TreeMap<Integer, String> byId = new TreeMap<>();
        for (T value : registry) {
            ResourceLocation key = registry.getKey(value);
            int id = registry.getId(value);
            if (key != null && id >= 0) {
                byId.put(id, name(key));
            }
        }
        JsonArray names = new JsonArray();
        int size = byId.isEmpty() ? 0 : byId.lastKey() + 1;
        for (int id = 0; id < size; id++) {
            names.add(byId.get(id));
        }
        return names;
    }

    private void writeManifest() throws IOException {
        JsonObject pack = new JsonObject();
        pack.addProperty("format", 1);
        pack.addProperty("minecraft", version());
        pack.addProperty("protocol", SharedConstants.getProtocolVersion());
        pack.addProperty("loader", "forge");
        pack.addProperty("loader_version", FMLLoader.versionInfo().forgeVersion());
        JsonArray mods = new JsonArray();
        ModList.get().getMods().forEach(mod -> {
            JsonObject row = new JsonObject();
            row.addProperty("id", mod.getModId());
            row.addProperty("version", mod.getVersion().toString());
            mods.add(row);
        });
        pack.add("mods", mods);
        Files.writeString(out.resolve("pack.json"),
                new GsonBuilder().setPrettyPrinting().create().toJson(pack) + "\n");
    }
}
