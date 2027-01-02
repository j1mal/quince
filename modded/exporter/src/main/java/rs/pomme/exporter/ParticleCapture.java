package rs.pomme.exporter;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import com.google.gson.JsonPrimitive;
import com.mojang.blaze3d.vertex.VertexConsumer;
import java.io.IOException;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Comparator;
import java.util.Deque;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import java.util.function.Consumer;
import net.minecraft.client.Camera;
import net.minecraft.client.Minecraft;
import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.client.particle.Particle;
import net.minecraft.client.particle.ParticleEngine;
import net.minecraft.client.particle.ParticleRenderType;
import net.minecraft.client.particle.TextureSheetParticle;
import net.minecraft.client.renderer.texture.MissingTextureAtlasSprite;
import net.minecraft.client.renderer.texture.TextureAtlas;
import net.minecraft.client.renderer.texture.TextureAtlasSprite;
import net.minecraft.core.particles.ParticleOptions;
import net.minecraft.core.particles.ParticleType;
import net.minecraft.core.particles.SimpleParticleType;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.phys.Vec3;
import net.minecraftforge.fml.util.ObfuscationReflectionHelper;

/**
 * How particles look and move: lets some of each kind live in an empty level and draw
 * themselves there every tick. docs/modded/pack-format.md has the format.
 */
final class ParticleCapture {
    private static final int RUNS = 8;
    /** For kinds with options: there are many that only differ in colour. */
    private static final int RUNS_WITH_OPTIONS = 3;
    /** For one whose type comes with few different options. */
    private static final int RUNS_OF_FEW = 16;
    private static final int FEW = 8;
    /** Lives tried for each that is kept: chosen by length, the few kept last as long as most do. */
    private static final int TRIES = 9;
    /** The most ticks a particle is followed, and the most of them kept. */
    private static final int LIFE = 400;
    private static final int FRAMES = 50;
    private static final int MOST_KINDS = 6000;
    private static final String[] COLUMNS = {"x", "y", "z", "size", "roll", "r", "g", "b", "a", "light", "sprite"};
    private static final double[][] SPEEDS = {
        {0, 0, 0}, {0, 0.1, 0}, {0.1, 0.05, 0}, {-0.1, 0.05, 0}, {0, 0.05, 0.1}, {0, 0.05, -0.1}, {0, 0.4, 0}, {0, -0.1, 0}};

    private final Consumer<String> warn;
    private final IdleCapture.Alone level;
    private final ParticleEngine engine;
    private final Method make = ObfuscationReflectionHelper.findMethod(ParticleEngine.class, "m_107395_",
            ParticleOptions.class, double.class, double.class, double.class, double.class, double.class, double.class);
    private final Field engineLevel = ObfuscationReflectionHelper.findField(ParticleEngine.class, "f_107287_");
    private final Field sprite = ObfuscationReflectionHelper.findField(TextureSheetParticle.class, "f_108321_");
    private final Field physics = ObfuscationReflectionHelper.findField(Particle.class, "f_107219_");
    private final Field onGround = ObfuscationReflectionHelper.findField(Particle.class, "f_107218_");

    private record Kind(ParticleOptions options, List<double[]> speeds) {
    }

    private final Map<String, Kind> kinds = new TreeMap<>();
    private final Deque<String> waiting = new ArrayDeque<>();
    private boolean full;
    private final Map<Class<?>, Boolean> collides = new HashMap<>();

    ParticleCapture(Minecraft game, IdleCapture.Alone level, Consumer<String> warn) {
        this.level = level;
        this.engine = game.particleEngine;
        this.warn = warn;
    }

    /** Something gave off {@code options} at this speed. */
    void seen(ParticleOptions options, double... speed) {
        String name = options.writeToString();
        Kind kind = kinds.get(name);
        if (kind == null) {
            if (kinds.size() >= MOST_KINDS) {
                if (!full) {
                    full = true;
                    warn.accept("particles: more than " + MOST_KINDS + " kinds, the rest is left out");
                }
                return;
            }
            kind = new Kind(options, new ArrayList<>());
            kinds.put(name, kind);
            waiting.add(name);
        }
        if (kind.speeds.size() < RUNS_OF_FEW) {
            kind.speeds.add(speed);
        }
    }

    void write(Path file) throws IOException, IllegalAccessException {
        for (ParticleType<?> type : BuiltInRegistries.PARTICLE_TYPE) {
            if (type instanceof SimpleParticleType simple && !kinds.containsKey(simple.writeToString())) {
                for (double[] speed : SPEEDS) {
                    seen(simple, speed);
                }
            }
        }
        JsonObject all = new JsonObject();
        ClientLevel real = (ClientLevel) engineLevel.get(engine);
        engineLevel.set(engine, level);
        try {
            while (!waiting.isEmpty()) {
                String name = waiting.remove();
                try {
                    JsonObject row = kind(name, kinds.get(name));
                    if (row != null) {
                        all.add(name, row);
                    }
                } catch (Throwable e) {
                    warn.accept("particle " + name + ": " + e);
                }
            }
        } finally {
            engineLevel.set(engine, real);
        }
        Files.writeString(file, ClientExport.JSON.toJson(all));
    }

    private JsonObject kind(String name, Kind kind) throws ReflectiveOperationException {
        List<String> sprites = new ArrayList<>();
        JsonArray runs = new JsonArray();
        JsonObject row = new JsonObject();
        int most = kind.options instanceof SimpleParticleType ? RUNS
                : kinds.values().stream().filter(other -> other.options.getType() == kind.options.getType()).count() <= FEW
                ? RUNS_OF_FEW : RUNS_WITH_OPTIONS;
        for (int i = 0; i < most; i++) {
            double[] speed = kind.speeds.get(i % kind.speeds.size());
            List<JsonObject> tried = new ArrayList<>();
            for (int go = 0; go < TRIES; go++) {
                JsonObject run = run(row, kind.options, speed, sprites);
                if (run != null) {
                    tried.add(run);
                }
            }
            if (!tried.isEmpty()) {
                tried.sort(Comparator.comparingInt(run -> run.get("life").getAsInt()));
                runs.add(tried.get((int) (share(kind.speeds, i, most) * tried.size())));
            }
        }
        if (runs.isEmpty()) {
            return null;
        }
        JsonArray names = new JsonArray();
        sprites.forEach(names::add);
        row.add("sprites", names);
        row.addProperty("always", kind.options.getType().getOverrideLimiter());
        row.add("runs", runs);
        if (row.has("physics")) {
            land(row, kind);
        }
        return row;
    }

    /**
     * Where in the order of lengths life {@code i} of {@code most} is taken from, 0 to 1: spread evenly
     * among those of its speed, and from speed to speed.
     */
    private static double share(List<double[]> speeds, int i, int most) {
        List<double[]> different = new ArrayList<>();
        int before = 0;
        int alike = 0;
        double[] own = speeds.get(i % speeds.size());
        for (int j = 0; j < most; j++) {
            double[] speed = speeds.get(j % speeds.size());
            if (Arrays.equals(speed, own)) {
                alike++;
                before += j < i ? 1 : 0;
            }
            if (different.stream().noneMatch(known -> Arrays.equals(known, speed))) {
                different.add(speed);
            }
        }
        int group = 0;
        while (!Arrays.equals(different.get(group), own)) {
            group++;
        }
        // 1/2, 1/4, 3/4, 1/8...
        double within = Integer.toUnsignedLong(Integer.reverse(group + 1)) / (double) (1L << 32);
        return (before + within) / alike;
    }

    private Particle make(ParticleOptions options, double[] speed) throws ReflectiveOperationException {
        level.set(Blocks.AIR.defaultBlockState(), false, null);
        level.random.setSeed(System.nanoTime());
        level.next(0);
        Vec3 at = Vec3.atCenterOf(IdleCapture.AT);
        return (Particle) make.invoke(engine, options, at.x, at.y, at.z, speed[0], speed[1], speed[2]);
    }

    /** Whether it moves by {@code Particle.move}, which blocks stop; portals' and flames' don't. */
    private static boolean collides(Class<?> kind) {
        String move = ObfuscationReflectionHelper.findMethod(Particle.class, "m_6257_", double.class, double.class, double.class).getName();
        for (Class<?> at = kind; at != Particle.class; at = at.getSuperclass()) {
            try {
                at.getDeclaredMethod(move, double.class, double.class, double.class);
                return false;
            } catch (NoSuchMethodException e) {
                continue;
            }
        }
        return true;
    }

    private JsonObject run(JsonObject row, ParticleOptions options, double[] speed, List<String> sprites) throws ReflectiveOperationException {
        Particle particle = make(options, speed);
        if (particle == null) {
            return null;
        }
        ParticleRenderType layer = particle.getRenderType();
        boolean drawn = layer != ParticleRenderType.NO_RENDER;
        if (drawn && layer != ParticleRenderType.PARTICLE_SHEET_OPAQUE && layer != ParticleRenderType.PARTICLE_SHEET_LIT) {
            row.addProperty("translucent", true);
        }
        if (physics.getBoolean(particle) && collides.computeIfAbsent(particle.getClass(), ParticleCapture::collides)) {
            row.addProperty("physics", true);
        }
        Quad quad = new Quad();
        Camera camera = new Camera();
        List<double[]> frames = new ArrayList<>();
        JsonArray leaves = new JsonArray();
        boolean visible = false;
        double[] last = new double[COLUMNS.length];
        JsonArray part = null;
        for (int tick = 0; tick < LIFE && particle.isAlive(); tick++) {
            double[] frame = last.clone();
            frame[8] = 0;
            if (drawn) {
                quad.clear();
                particle.render(quad, camera, 1);
                int picture = sprite(particle, sprites);
                if (quad.corners >= 4 && picture >= 0) {
                    frame = quad.frame(picture);
                    visible |= frame[8] > 0;
                    part = part == null ? quad.part((TextureAtlasSprite) sprite.get(particle)) : part;
                }
            }
            frames.add(frame);
            last = frame;
            level.next(tick + 1);
            particle.tick();
            notes(leaves, tick);
        }
        if (!visible && leaves.isEmpty()) {
            return null;
        }
        int step = 1 + (frames.size() - 1) / FRAMES;
        JsonObject run = new JsonObject();
        JsonArray from = new JsonArray();
        IdleCapture.Alone.add(from, 1e4, speed);
        run.add("speed", from);
        run.addProperty("life", frames.size());
        run.addProperty("step", step);
        for (int column = 0; visible && column < COLUMNS.length; column++) {
            JsonArray values = new JsonArray();
            Set<Double> different = new HashSet<>();
            for (int i = 0; i < frames.size(); i += step) {
                double value = Math.rint(frames.get(i)[column] * 1e3) / 1e3;
                value = Double.isFinite(value) ? value : 0;
                different.add(value);
                values.add(number(value));
            }
            run.add(COLUMNS[column], different.size() == 1 ? values.get(0) : values);
        }
        if (part != null && !part.isEmpty()) {
            run.add("part", part);
        }
        if (!leaves.isEmpty()) {
            run.add("leaves", leaves);
        }
        return run;
    }

    private static JsonPrimitive number(double value) {
        return value == Math.rint(value) ? new JsonPrimitive((int) value) : new JsonPrimitive(value);
    }

    /** Notes the particles and sounds the last tick made, by tick, and queues the new kinds. */
    private void notes(JsonArray leaves, int tick) {
        for (var given : level.given) {
            if (leaves.size() < FRAMES) {
                JsonArray note = new JsonArray();
                note.add(tick);
                note.addAll(given.getAsJsonArray());
                leaves.add(note);
            }
        }
        level.options.forEach((options, speed) -> seen(options, speed));
        level.options.clear();
    }

    /** What becomes of it on the ground: whether it goes, and what it leaves there. */
    private void land(JsonObject row, Kind kind) throws ReflectiveOperationException {
        Particle particle = make(kind.options, kind.speeds.get(0));
        if (particle == null) {
            return;
        }
        level.set(Blocks.AIR.defaultBlockState(), true, null);
        level.options.clear();
        int since = 0;
        for (int tick = 0; tick < LIFE && particle.isAlive(); tick++) {
            level.next(tick);
            particle.tick();
            if (onGround.getBoolean(particle)) {
                if (since++ == 0) {
                    JsonArray leaves = new JsonArray();
                    notes(leaves, 0);
                    if (!leaves.isEmpty()) {
                        row.add("lands", leaves);
                    }
                }
                if (since > 2) {
                    return;
                }
            }
        }
        if (since > 0) {
            row.addProperty("gone_on_ground", true);
        }
    }

    /** The number of the particle's picture among {@code sprites}, or -1 without one of the particles' or blocks' sheet. */
    private int sprite(Particle particle, List<String> sprites) throws IllegalAccessException {
        if (!(particle instanceof TextureSheetParticle) || !(sprite.get(particle) instanceof TextureAtlasSprite shown)
                || shown.contents().name().equals(MissingTextureAtlasSprite.getLocation())) {
            return -1;
        }
        boolean own = shown.atlasLocation().equals(TextureAtlas.LOCATION_PARTICLES);
        if (!own && !shown.atlasLocation().equals(TextureAtlas.LOCATION_BLOCKS)) {
            return -1;
        }
        String name = shown.contents().name().withPrefix(own ? "particle/" : "").toString();
        if (!sprites.contains(name)) {
            sprites.add(name);
        }
        return sprites.indexOf(name);
    }

    /** Takes the first quad drawn, whose camera looks along the axes. */
    private static final class Quad implements VertexConsumer {
        private final double[][] at = new double[4][3];
        private int corners;
        private final float[][] uv = new float[4][2];
        private final double[] color = new double[4];
        private int light;

        void clear() {
            corners = 0;
        }

        /** Which part of the sprite it shows, from 0 to 1; empty for all of it. */
        JsonArray part(TextureAtlasSprite sprite) {
            float width = sprite.getU1() - sprite.getU0();
            float height = sprite.getV1() - sprite.getV0();
            double[] part = {(uv[2][0] - sprite.getU0()) / width, (uv[0][0] - sprite.getU0()) / width,
                (uv[2][1] - sprite.getV0()) / height, (uv[0][1] - sprite.getV0()) / height};
            JsonArray row = new JsonArray();
            double off = Math.abs(part[0]) + Math.abs(part[1] - 1) + Math.abs(part[2]) + Math.abs(part[3] - 1);
            if (off > 0.05) {
                IdleCapture.Alone.add(row, 1e3, part);
            }
            return row;
        }

        double[] frame(int picture) {
            double[] middle = new double[3];
            for (double[] corner : at) {
                for (int i = 0; i < 3; i++) {
                    middle[i] += corner[i] / 4;
                }
            }
            double dx = at[2][0] - middle[0];
            double dy = at[2][1] - middle[1];
            double dz = at[2][2] - middle[2];
            Vec3 start = Vec3.atCenterOf(IdleCapture.AT);
            return new double[] {middle[0] - start.x, middle[1] - start.y, middle[2] - start.z,
                Math.sqrt((dx * dx + dy * dy + dz * dz) / 2), Math.atan2(dy, dx) - Math.PI / 4,
                color[0], color[1], color[2], color[3], (light & 0xFF) / 16.0, picture};
        }

        @Override
        public VertexConsumer vertex(double x, double y, double z) {
            if (corners < 4) {
                at[corners] = new double[] {x, y, z};
            }
            return this;
        }

        @Override
        public VertexConsumer color(int red, int green, int blue, int alpha) {
            if (corners < 4) {
                color[0] = red / 255.0;
                color[1] = green / 255.0;
                color[2] = blue / 255.0;
                color[3] = alpha / 255.0;
            }
            return this;
        }

        @Override
        public VertexConsumer uv(float u, float v) {
            if (corners < 4) {
                uv[corners] = new float[] {u, v};
            }
            return this;
        }

        @Override
        public VertexConsumer overlayCoords(int u, int v) {
            return this;
        }

        @Override
        public VertexConsumer uv2(int block, int sky) {
            if (corners < 4) {
                light = block;
            }
            return this;
        }

        @Override
        public VertexConsumer normal(float x, float y, float z) {
            return this;
        }

        @Override
        public void endVertex() {
            corners++;
        }

        @Override
        public void defaultColor(int red, int green, int blue, int alpha) {
        }

        @Override
        public void unsetDefaultColor() {
        }
    }
}
