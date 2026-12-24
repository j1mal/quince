package rs.pomme.exporter;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import com.mojang.blaze3d.vertex.PoseStack;
import com.mojang.blaze3d.vertex.VertexConsumer;
import com.mojang.blaze3d.vertex.VertexFormat;
import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import java.util.function.Consumer;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import net.minecraft.client.Minecraft;
import net.minecraft.client.renderer.LightTexture;
import net.minecraft.client.renderer.MultiBufferSource;
import net.minecraft.client.renderer.RenderType;
import net.minecraft.client.renderer.entity.EntityRenderer;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.LivingEntity;

/**
 * Draws each modded entity through its own renderer and records the quads, standing still
 * and walking. The client plays the recording back, so it needs none of the renderer's code
 * and doesn't care which animation library it uses. docs/modded/pack-format.md has the format.
 */
final class EntityCapture {
    private static final int IDLE_FRAMES = 20;
    private static final int IDLE_TICKS = 60;
    private static final int WALK_FRAMES = 32;
    /** Three periods of vanilla's leg swing, {@code cos(position * 0.6662)}. */
    private static final double WALK_LENGTH = 3 * 2 * Math.PI / 0.6662;
    private static final int MAX_VERTICES = 60_000;
    /** Positions are 16-bit, in this many steps a block. */
    private static final float STEPS = 512;
    private static final Pattern TEXTURE = Pattern.compile("texture\\[Optional\\[([a-z0-9_.-]+:[a-z0-9_./-]+)]");

    private final Path out;
    private final Consumer<String> warn;
    private final VanillaTextures vanilla;
    private final Sprites sprites = new Sprites(Minecraft.getInstance());

    EntityCapture(Path out, Consumer<String> warn, VanillaTextures vanilla) {
        this.vanilla = vanilla;
        this.out = out;
        this.warn = warn;
    }

    void run(Minecraft game) throws IOException {
        Files.createDirectories(out);
        Map<String, JsonObject> rows = new TreeMap<>();
        for (EntityType<?> type : BuiltInRegistries.ENTITY_TYPE) {
            String name = Export.name(BuiltInRegistries.ENTITY_TYPE.getKey(type));
            if (!name.contains(":")) {
                continue;
            }
            JsonObject row = new JsonObject();
            row.addProperty("width", type.getWidth());
            row.addProperty("height", type.getHeight());
            row.addProperty("category", type.getCategory().getName());
            try {
                capture(game, type, name, row);
            } catch (Throwable e) {
                warn.accept("entity " + name + ": " + e);
            }
            rows.put(name, row);
        }
        Files.writeString(out.resolve("entities.json"), ClientExport.JSON.toJson(rows));
        ExporterMod.LOG.info("Captured {} entity types", rows.values().stream().filter(row -> row.has("parts")).count());
    }

    private void capture(Minecraft game, EntityType<?> type, String name, JsonObject row) throws IOException {
        Entity entity = type.create(game.level);
        if (entity == null) {
            return;
        }
        entity.setPos(game.player.getX(), game.player.getY(), game.player.getZ());
        entity.setOldPosAndRot();
        row.addProperty("living", entity instanceof LivingEntity);
        row.addProperty("eye_height", entity.getEyeHeight());
        List<Map<Key, Part>> idle = new ArrayList<>();
        for (int i = 0; i < IDLE_FRAMES; i++) {
            idle.add(frame(game, entity, (double) i * IDLE_TICKS / IDLE_FRAMES, 0, 0));
        }
        Map<Key, Part> first = idle.get(0);
        int vertices = first.values().stream().mapToInt(Part::count).sum();
        if (vertices == 0) {
            return;
        }
        if (vertices > MAX_VERTICES) {
            warn.accept("entity " + name + ": " + vertices + " vertices are too many");
            return;
        }
        List<Map<Key, Part>> walk = new ArrayList<>();
        if (entity instanceof LivingEntity) {
            for (int i = 0; i < WALK_FRAMES; i++) {
                double position = i * WALK_LENGTH / WALK_FRAMES;
                walk.add(frame(game, entity, IDLE_TICKS + position, position, 1));
            }
        }
        // A frame drawing other quads than the first can't be blended with it.
        idle = steady(name + " idle", idle, first);
        walk = steady(name + " walk", walk, first);

        ByteBuffer data = ByteBuffer.allocate(vertices * (12 + (idle.size() + walk.size()) * 6)).order(ByteOrder.LITTLE_ENDIAN);
        JsonArray parts = new JsonArray();
        for (Map.Entry<Key, Part> entry : first.entrySet()) {
            JsonObject part = new JsonObject();
            part.addProperty("texture", vanilla.name(new ResourceLocation(entry.getKey().texture)));
            part.addProperty("blend", entry.getKey().blend);
            part.addProperty("vertices", entry.getValue().count());
            part.addProperty("offset", data.position());
            parts.add(part);
            entry.getValue().writeLook(data);
            for (List<Map<Key, Part>> frames : List.of(idle, walk)) {
                for (Map<Key, Part> frame : frames) {
                    frame.get(entry.getKey()).writePositions(data);
                }
            }
        }
        String file = name.replace(':', '/') + ".bin";
        Path target = out.resolve(file);
        Files.createDirectories(target.getParent());
        Files.write(target, java.util.Arrays.copyOf(data.array(), data.position()));
        row.addProperty("file", file);
        row.addProperty("idle_frames", idle.size());
        row.addProperty("idle_ticks", IDLE_TICKS);
        row.addProperty("walk_frames", walk.size());
        row.addProperty("walk_length", WALK_LENGTH);
        row.add("parts", parts);
    }

    private List<Map<Key, Part>> steady(String what, List<Map<Key, Part>> frames, Map<Key, Part> first) {
        List<Map<Key, Part>> kept = frames.stream()
                .filter(frame -> frame.keySet().equals(first.keySet())
                        && frame.entrySet().stream().allMatch(e -> e.getValue().count() == first.get(e.getKey()).count()))
                .toList();
        if (kept.size() == frames.size()) {
            return frames;
        }
        warn.accept("entity " + what + ": " + (frames.size() - kept.size()) + " frames draw other quads");
        // Missing frames would change the timing.
        return kept.isEmpty() || frames.get(0) != first ? List.of() : List.of(first);
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    private Map<Key, Part> frame(Minecraft game, Entity entity, double age, double walk, float speed) {
        entity.tickCount = (int) age;
        float partial = (float) (age - (int) age);
        if (entity instanceof LivingEntity living) {
            // position(partial) is position - speed * (1 - partial).
            float amount = speed;
            living.walkAnimation.setSpeed(0);
            living.walkAnimation.update((float) (walk + (1 - partial) * amount) - living.walkAnimation.position(), 1);
            living.walkAnimation.setSpeed(amount);
            living.walkAnimation.update(amount, 1);
            living.walkAnimation.setSpeed(0);
            living.walkAnimation.update(-amount, 1);
            living.walkAnimation.setSpeed(amount);
            living.yBodyRot = living.yBodyRotO = living.yHeadRot = living.yHeadRotO = 0;
        }
        entity.setYRot(0);
        entity.yRotO = 0;
        EntityRenderer renderer = game.getEntityRenderDispatcher().getRenderer(entity);
        return record(source -> renderer.render(entity, 0, partial, new PoseStack(), source, LightTexture.FULL_BRIGHT));
    }

    /** What {@code draw} draws, by the image file and blending it uses. */
    Map<Key, Part> record(Consumer<MultiBufferSource> draw) {
        Capture capture = new Capture();
        draw.accept(capture);
        Map<Key, Part> parts = new LinkedHashMap<>();
        capture.parts.forEach((key, part) -> {
            if (sprites.isAtlas(key.texture)) {
                unstitch(key, part, parts);
            } else {
                parts.computeIfAbsent(key, k -> new Part()).vertices.addAll(part.vertices.subList(0, part.count()));
            }
        });
        parts.values().removeIf(part -> part.count() < 4);
        return parts;
    }

    /** Splits an atlas's quads by the image each shows, which the client has as a file. */
    private void unstitch(Key key, Part part, Map<Key, Part> parts) {
        for (int i = 0; i < part.count(); i += 4) {
            List<float[]> quad = part.vertices.subList(i, i + 4);
            float u = (quad.get(0)[3] + quad.get(2)[3]) / 2;
            float v = (quad.get(0)[4] + quad.get(2)[4]) / 2;
            sprites.at(key.texture, u, v).ifPresent(source -> {
                Part own = parts.computeIfAbsent(new Key(source.texture(), key.blend), k -> new Part());
                for (float[] vertex : quad) {
                    float[] moved = vertex.clone();
                    moved[3] = source.u(vertex[3]);
                    moved[4] = source.v(vertex[4]);
                    own.vertices.add(moved);
                }
            });
        }
    }

    record Key(String texture, String blend) {}

    /** Hands each textured quad render type a recorder, and everything else one that is dropped. */
    private static final class Capture implements MultiBufferSource {
        final Map<Key, Part> parts = new LinkedHashMap<>();

        @Override
        public VertexConsumer getBuffer(RenderType type) {
            String text = type.toString();
            Matcher texture = TEXTURE.matcher(text);
            if (type.mode() != VertexFormat.Mode.QUADS || !texture.find()
                    || text.contains("glint") || text.contains("shadow") || text.startsWith("RenderType[text")) {
                return new Part();
            }
            String blend = text.contains("eyes") || text.contains("emissive") || text.contains("additive") ? "emissive"
                    : text.contains("translucent") ? "translucent" : "cutout";
            return parts.computeIfAbsent(new Key(texture.group(1), blend), key -> new Part());
        }
    }

    /** One texture's vertices, four to a quad. */
    static final class Part implements VertexConsumer {
        private final List<float[]> vertices = new ArrayList<>();
        private float[] next = {0, 0, 0, 0, 0, 1, 1, 1, 1};

        List<float[]> corners() {
            return vertices.subList(0, count());
        }

        int count() {
            return vertices.size() / 4 * 4;
        }

        void writeLook(ByteBuffer data) {
            for (float[] v : vertices.subList(0, count())) {
                data.putFloat(v[3]).putFloat(v[4]);
                for (int i = 5; i < 9; i++) {
                    data.put((byte) Math.round(Math.max(0, Math.min(1, v[i])) * 255));
                }
            }
        }

        void writePositions(ByteBuffer data) {
            for (float[] v : vertices.subList(0, count())) {
                for (int i = 0; i < 3; i++) {
                    data.putShort((short) Math.max(-32767, Math.min(32767, Math.round(v[i] * STEPS))));
                }
            }
        }

        @Override
        public VertexConsumer vertex(double x, double y, double z) {
            next[0] = (float) x;
            next[1] = (float) y;
            next[2] = (float) z;
            return this;
        }

        @Override
        public VertexConsumer color(int r, int g, int b, int a) {
            next[5] = r / 255f;
            next[6] = g / 255f;
            next[7] = b / 255f;
            next[8] = a / 255f;
            return this;
        }

        @Override
        public VertexConsumer uv(float u, float v) {
            next[3] = u;
            next[4] = v;
            return this;
        }

        @Override
        public VertexConsumer overlayCoords(int u, int v) {
            return this;
        }

        @Override
        public VertexConsumer uv2(int u, int v) {
            return this;
        }

        @Override
        public VertexConsumer normal(float x, float y, float z) {
            return this;
        }

        @Override
        public void endVertex() {
            vertices.add(next);
            next = next.clone();
        }

        @Override
        public void defaultColor(int r, int g, int b, int a) {
            color(r, g, b, a);
        }

        @Override
        public void unsetDefaultColor() {
        }
    }
}
