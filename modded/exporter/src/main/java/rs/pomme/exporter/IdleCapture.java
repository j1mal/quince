package rs.pomme.exporter;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import java.util.function.Consumer;
import net.minecraft.client.Minecraft;
import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.core.particles.ParticleOptions;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.sounds.SoundSource;
import net.minecraft.world.Difficulty;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.level.BlockGetter;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.LightLayer;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.Biomes;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.block.LiquidBlock;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.entity.BlockEntityTicker;
import net.minecraft.world.level.block.entity.BlockEntityType;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.Property;
import net.minecraft.world.level.material.FluidState;
import net.minecraft.world.level.material.Fluids;
import org.jetbrains.annotations.Nullable;

/**
 * What blocks give off by themselves: runs the level's own tick for each state and its block
 * entity's client tick in a level that holds nothing else, and keeps some of the particles and
 * sounds. The client plays a random one of them back. docs/modded/pack-format.md has the format.
 */
final class IdleCapture {
    static final BlockPos AT = new BlockPos(8, 100, 8);
    private static final int TICKS = 600;
    private static final int TICKS_OF_MANY = 150;
    private static final int MANY_STATES = 100;
    /** The ticks kept of a recording, and what one may give off. */
    private static final int KEPT = 32;
    private static final int KEPT_OF_MANY = 6;
    private static final int MOST = 32;
    /** States of a block, and ticks of each, that show whether mods add something. */
    private static final int TRIED = 8;
    private static final int TRIED_TICKS = 100;
    private static final int MOST_RECORDINGS = 1500;
    private static final long BLOCK_NANOS = 6_000_000_000L;

    private final Consumer<String> warn;
    private final JsonArray recordings = new JsonArray();
    private final Map<String, Integer> known = new HashMap<>();
    private ParticleCapture kinds;
    private boolean added;

    IdleCapture(Consumer<String> warn) {
        this.warn = warn;
    }

    void write(Minecraft game, Path file, Path particles) throws IOException, IllegalAccessException {
        Alone level = new Alone(game);
        kinds = new ParticleCapture(game, level, warn);
        JsonObject blocks = new JsonObject();
        int done = 0;
        for (Block block : BuiltInRegistries.BLOCK) {
            if (done++ % 500 == 0) {
                System.out.println("[pomme] idle particles: block " + done + " of " + BuiltInRegistries.BLOCK.size());
            }
            String name = Export.name(BuiltInRegistries.BLOCK.getKey(block));
            try {
                JsonArray rows = rows(level, name, block);
                if (!rows.isEmpty()) {
                    blocks.add(name, rows);
                }
            } catch (Throwable e) {
                warn.accept(name + ": idle particles: " + e);
            }
        }
        JsonObject all = new JsonObject();
        all.add("recordings", recordings);
        all.add("blocks", blocks);
        Files.writeString(file, ClientExport.JSON.toJson(all));
        kinds.write(particles);
    }

    /** The block's recordings by the properties that make a difference. */
    private JsonArray rows(Alone level, String name, Block block) {
        List<BlockState> states = block.getStateDefinition().getPossibleStates();
        int ticks = states.size() > MANY_STATES ? TICKS_OF_MANY : TICKS;
        int before = recordings.size();
        Map<BlockState, List<Integer>> found = new LinkedHashMap<>();
        boolean any = false;
        added = added(level, name, states);
        long end = System.nanoTime() + (added ? 4 : 1) * BLOCK_NANOS;
        for (BlockState state : states) {
            // Idle particles on the ground and in the air, then the block entity's.
            List<Integer> row = new ArrayList<>();
            for (boolean entity : new boolean[] {false, true}) {
                for (boolean ground : new boolean[] {true, false}) {
                    row.add(record(level, name, state, ground, entity, ticks));
                }
            }
            any |= row.stream().anyMatch(Objects::nonNull);
            found.put(state, row);
            if (System.nanoTime() > end || recordings.size() - before > MOST_RECORDINGS) {
                warn.accept(name + ": idle particles: only " + found.size() + " of " + states.size() + " states");
                break;
            }
        }
        JsonArray rows = new JsonArray();
        if (!any) {
            return rows;
        }
        List<Property<?>> telling = new ArrayList<>();
        for (Property<?> property : block.getStateDefinition().getProperties()) {
            if (found.keySet().stream().anyMatch(state -> tells(found, state, property))) {
                telling.add(property);
            }
        }
        Map<String, JsonObject> unique = new LinkedHashMap<>();
        found.forEach((state, row) -> {
            if (row.stream().allMatch(Objects::isNull)) {
                return;
            }
            JsonObject when = new JsonObject();
            telling.forEach(property -> when.addProperty(property.getName(), value(state, property)));
            JsonObject entry = new JsonObject();
            entry.add("when", when);
            String[] names = {"ground", "air", "entity_ground", "entity_air"};
            for (int i = 0; i < names.length; i++) {
                if (row.get(i) != null) {
                    entry.addProperty(names[i], row.get(i));
                }
            }
            unique.putIfAbsent(when.toString(), entry);
        });
        unique.values().forEach(rows::add);
        return rows;
    }

    static <T extends Comparable<T>, R> boolean tells(Map<BlockState, R> found, BlockState state, Property<T> property) {
        for (T value : property.getPossibleValues()) {
            R other = found.get(state.setValue(property, value));
            if (other != null && !other.equals(found.get(state))) {
                return true;
            }
        }
        return false;
    }

    static <T extends Comparable<T>> String value(BlockState state, Property<T> property) {
        return property.getName(state.getValue(property));
    }

    /** The block's own random tick, or the level's whole one, which mods add to. */
    private static void animate(Alone level, BlockState state, boolean whole) {
        // Not with water in it: the client gives off what water does itself.
        if (whole && (state.getBlock() instanceof LiquidBlock || state.getFluidState().isEmpty())) {
            level.doAnimateTick(AT.getX(), AT.getY(), AT.getZ(), 1, level.random, null, new BlockPos.MutableBlockPos());
            return;
        }
        state.getBlock().animateTick(state, level, AT, level.random);
        if (state.getBlock() instanceof LiquidBlock) {
            state.getFluidState().animateTick(level, AT, level.random);
        }
    }

    /**
     * Whether the level's tick gives off something that the block's own doesn't, in some of its
     * states. The level's takes too long to run it for every state there is.
     */
    private boolean added(Alone level, String name, List<BlockState> states) {
        Set<String> own = new HashSet<>();
        Set<String> whole = new HashSet<>();
        try {
            for (int i = 0; i < Math.min(TRIED, states.size()); i++) {
                BlockState state = states.get((i * states.size() / TRIED + i) % states.size());
                for (boolean all : new boolean[] {false, true}) {
                    level.set(state, i % 2 == 0, null);
                    for (int tick = 0; tick < TRIED_TICKS; tick++) {
                        level.next(tick);
                        animate(level, state, all);
                        // Without the options, which may be random.
                        level.given.forEach(row -> (all ? whole : own).add(row.getAsJsonArray().get(0).getAsString().split(" ", 2)[0]));
                        // Each tick, as a map that once grew large is slow to clear ever after.
                        level.options.clear();
                    }
                }
            }
        } catch (Throwable e) {
            warn.accept(name + ": what mods add to it: " + e);
        }
        return !own.containsAll(whole);
    }

    /** The recording's number, or null for a state that gives off nothing. */
    @SuppressWarnings("unchecked")
    private Integer record(Alone level, String name, BlockState state, boolean ground, boolean entity, int ticks) {
        BlockEntityTicker<BlockEntity> ticker = null;
        level.set(state, ground, null);
        try {
            if (entity) {
                if (!(state.getBlock() instanceof EntityBlock block)) {
                    return null;
                }
                BlockEntity made = block.newBlockEntity(AT, state);
                if (made == null) {
                    return null;
                }
                made.setLevel(level);
                level.set(state, ground, made);
                ticker = (BlockEntityTicker<BlockEntity>) block.getTicker(level, state, (BlockEntityType<BlockEntity>) made.getType());
                if (ticker == null) {
                    return null;
                }
            }
            JsonArray kept = new JsonArray();
            int busy = 0;
            for (int tick = 0; tick < ticks; tick++) {
                level.next(tick);
                if (entity) {
                    ticker.tick(level, AT, state, level.entity);
                } else {
                    animate(level, state, added);
                }
                level.options.forEach((options, speed) -> kinds.seen(options, speed));
                level.options.clear();
                if (!level.given.isEmpty()) {
                    busy++;
                    if (kept.size() < (ticks == TICKS ? KEPT : KEPT_OF_MANY)) {
                        kept.add(level.given);
                    }
                }
            }
            if (busy == 0) {
                return null;
            }
            JsonObject recording = new JsonObject();
            recording.addProperty("chance", (double) busy / ticks);
            recording.add("ticks", kept);
            return known.computeIfAbsent(recording.toString(), key -> {
                recordings.add(recording);
                return recordings.size() - 1;
            });
        } catch (Throwable e) {
            warn.accept(name + ": idle particles: " + e);
            return null;
        }
    }

    /** A level of one block, on stone or in the air, that notes what the block gives off. */
    static final class Alone extends ClientLevel {
        private BlockState state = Blocks.AIR.defaultBlockState();
        private boolean ground;
        private BlockEntity entity;
        private final Holder<Biome> nowhere;
        JsonArray given = new JsonArray();
        /** The kinds of particle given off, each at one of its speeds. */
        final Map<ParticleOptions, double[]> options = new LinkedHashMap<>();

        Alone(Minecraft game) {
            super(game.getConnection(), new ClientLevelData(Difficulty.NORMAL, false, false), Level.OVERWORLD,
                    game.level.dimensionTypeRegistration(), 2, 2, game::getProfiler, game.levelRenderer, false, 0);
            nowhere = registryAccess().registryOrThrow(Registries.BIOME).getHolderOrThrow(Biomes.THE_VOID);
        }

        void set(BlockState state, boolean ground, BlockEntity entity) {
            this.state = state;
            this.ground = ground;
            this.entity = entity;
            // The same for every state, so that those that act alike come out alike.
            random.setSeed(42);
        }

        void next(int tick) {
            given = new JsonArray();
            getLevelData().setGameTime(tick);
        }

        private void particle(ParticleOptions options, double x, double y, double z, double vx, double vy, double vz) {
            if (given.size() < MOST) {
                JsonArray row = new JsonArray();
                row.add(options.writeToString());
                add(row, 1e4, x - AT.getX(), y - AT.getY(), z - AT.getZ());
                add(row, 1e6, vx, vy, vz);
                given.add(row);
                this.options.put(options, new double[] {vx, vy, vz});
            }
        }

        private void sound(@Nullable SoundEvent sound, SoundSource source, double x, double y, double z, float volume, float pitch) {
            if (sound != null && given.size() < MOST) {
                JsonArray row = new JsonArray();
                row.add(sound.getLocation().toString());
                row.add(source.getName());
                add(row, 1e4, x - AT.getX(), y - AT.getY(), z - AT.getZ(), volume, pitch);
                given.add(row);
            }
        }

        static void add(JsonArray row, double steps, double... values) {
            for (double value : values) {
                double rounded = Math.rint(value * steps) / steps;
                row.add(Double.isFinite(rounded) ? rounded : 0);
            }
        }

        @Override
        public BlockState getBlockState(BlockPos pos) {
            return pos.equals(AT) ? state
                    : ground && pos.getY() < AT.getY() ? Blocks.STONE.defaultBlockState() : Blocks.AIR.defaultBlockState();
        }

        @Override
        public BlockGetter getChunkForCollisions(int x, int z) {
            return this;
        }

        /** In the dark, so that what light a particle has is its own. */
        @Override
        public int getBrightness(LightLayer layer, BlockPos pos) {
            return 0;
        }

        @Override
        public FluidState getFluidState(BlockPos pos) {
            BlockState at = getBlockState(pos);
            // The client gives off what water does in other blocks itself.
            return at.getBlock() instanceof LiquidBlock ? at.getFluidState() : Fluids.EMPTY.defaultFluidState();
        }

        /** One without anything of its own in the air. */
        @Override
        public Holder<Biome> getUncachedNoiseBiome(int x, int y, int z) {
            return nowhere;
        }

        @Override
        public BlockEntity getBlockEntity(BlockPos pos) {
            return pos.equals(AT) ? entity : null;
        }

        @Override
        public boolean setBlock(BlockPos pos, BlockState state, int flags, int depth) {
            return false;
        }

        @Override
        public void addParticle(ParticleOptions options, double x, double y, double z, double vx, double vy, double vz) {
            particle(options, x, y, z, vx, vy, vz);
        }

        @Override
        public void addParticle(ParticleOptions options, boolean always, double x, double y, double z, double vx, double vy, double vz) {
            particle(options, x, y, z, vx, vy, vz);
        }

        @Override
        public void addAlwaysVisibleParticle(ParticleOptions options, double x, double y, double z, double vx, double vy, double vz) {
            particle(options, x, y, z, vx, vy, vz);
        }

        @Override
        public void addAlwaysVisibleParticle(ParticleOptions options, boolean always, double x, double y, double z, double vx, double vy, double vz) {
            particle(options, x, y, z, vx, vy, vz);
        }

        @Override
        public void playLocalSound(double x, double y, double z, SoundEvent sound, SoundSource source, float volume, float pitch, boolean delayed) {
            sound(sound, source, x, y, z, volume, pitch);
        }

        @Override
        public void playSeededSound(@Nullable Player player, double x, double y, double z, Holder<SoundEvent> sound, SoundSource source, float volume, float pitch, long seed) {
            sound(sound.value(), source, x, y, z, volume, pitch);
        }
    }
}
