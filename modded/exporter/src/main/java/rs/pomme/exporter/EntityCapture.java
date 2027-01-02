package rs.pomme.exporter;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import com.mojang.blaze3d.vertex.BufferBuilder;
import com.mojang.blaze3d.vertex.PoseStack;
import com.mojang.blaze3d.vertex.VertexConsumer;
import com.mojang.blaze3d.vertex.VertexFormat;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.lang.reflect.Field;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.Deque;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import java.util.UUID;
import java.util.function.Consumer;
import java.util.function.Predicate;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import net.minecraft.client.Minecraft;
import net.minecraft.client.renderer.LightTexture;
import net.minecraft.client.renderer.MultiBufferSource;
import net.minecraft.client.renderer.RenderBuffers;
import net.minecraft.client.renderer.RenderType;
import net.minecraft.client.renderer.entity.EntityRenderer;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.EquipmentSlot;
import net.minecraft.world.entity.LivingEntity;
import net.minecraftforge.entity.PartEntity;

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
    /** The most looks of one entity, the most a field may have that only moves things, and a file's size for more. */
    private static final int MAX_LOOKS = 160;
    private static final int MAX_POSES = 8;
    private static final int MAX_FILE = 24 << 20;
    /** A piece's frames, one for each pitch from straight up to straight down, and the degrees between two. */
    private static final int PITCHES = 25;
    private static final float PITCH_STEP = 7.5F;
    /** Positions are 16-bit, in this many steps a block. */
    private static final float STEPS = 512;
    private static final Pattern TEXTURE = Pattern.compile("texture\\[Optional\\[([a-z0-9_.-]+:[a-z0-9_./-]+)]");

    /** Vanilla's own that Quince has no model for, or only the one a newer game gave them. */
    private static final Set<String> REDRAWN = Set.of("bat", "camel", "frog", "rabbit", "shulker");

    private final Path out;
    private final Consumer<String> warn;
    private final VanillaTextures vanilla;
    /** Hands and limbs are to be marked. */
    private boolean marking;
    private final Sprites sprites = new Sprites(Minecraft.getInstance());

    EntityCapture(Path out, Consumer<String> warn, VanillaTextures vanilla) {
        this.vanilla = vanilla;
        this.out = out;
        this.warn = warn;
    }

    /** All mobs, or those whose whole name matches {@code only}: vanilla's with an empty one. */
    void run(Minecraft game, Pattern only) throws IOException {
        Files.createDirectories(out);
        Map<String, JsonObject> rows = new TreeMap<>();
        for (EntityType<?> type : BuiltInRegistries.ENTITY_TYPE) {
            String name = Export.name(BuiltInRegistries.ENTITY_TYPE.getKey(type));
            if (!name.contains(":") && !REDRAWN.contains(name)) {
                continue;
            }
            if (only != null && name.contains(":") && !only.matcher(name).matches()) {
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

    private void capture(Minecraft game, EntityType<?> type, String name, JsonObject row) throws Exception {
        Entity entity = create(game, type, List.of());
        if (entity == null) {
            return;
        }
        row.addProperty("living", entity instanceof LivingEntity);
        row.addProperty("eye_height", entity.getEyeHeight());
        Frames plain = frames(game, name, entity);
        if (plain.vertices() > MAX_VERTICES) {
            warn.accept("entity " + name + ": " + plain.vertices() + " vertices are too many");
            return;
        }
        Blobs data = new Blobs();
        if (plain.vertices() > 0) {
            write(row, plain, data);
        }
        JsonArray looks = new JsonArray();
        JsonObject armed = plain.vertices() > 0 ? armed(game, name, entity, plain, row, data) : null;
        if (armed != null) {
            armed.add("when", new JsonObject());
            looks.add(armed);
        }
        try {
            looks(game, type, name, data, looks);
        } catch (Throwable e) {
            warn.accept("looks of " + name + ": " + e);
        }
        JsonArray body = new JsonArray();
        try {
            body(game, entity, data, body);
        } catch (Throwable e) {
            warn.accept("pieces of " + name + ": " + e);
        }
        if (plain.vertices() == 0 && looks.isEmpty() && body.isEmpty()) {
            return;
        }
        JsonArray actions = new JsonArray();
        try {
            actions = new ActionCapture(this, game, type, data, warn).run();
        } catch (Throwable e) {
            warn.accept("actions of " + name + ": " + e);
        }
        if (!actions.isEmpty()) {
            row.add("actions", actions);
        }
        if (!body.isEmpty()) {
            row.add("body", body);
            row.addProperty("pickable", entity.isPickable());
        }
        if (plain.vertices() == 0) {
            write(row, plain, data);
        }
        if (!looks.isEmpty()) {
            row.add("looks", looks);
        }
        String file = name.replace(':', '/') + ".bin";
        Path target = out.resolve(file);
        Files.createDirectories(target.getParent());
        Files.write(target, data.out.toByteArray());
        row.addProperty("file", file);
    }

    /** What the separate pieces of an entity look like, for those a mod draws on their own. */
    private void body(Minecraft game, Entity entity, Blobs data, JsonArray rows) {
        PartEntity<?>[] pieces = entity.getParts();
        if (!entity.isMultipartEntity() || pieces == null) {
            return;
        }
        EntityRenderer<?> whole = game.getEntityRenderDispatcher().getRenderer(entity);
        List<Frames> drawn = new ArrayList<>();
        Map<Class<?>, Frames> alike = new HashMap<>();
        for (PartEntity<?> piece : pieces) {
            List<Map<Key, Part>> pitches = new ArrayList<>();
            // A mod that doesn't draw its pieces gets the whole entity's renderer for them.
            if (game.getEntityRenderDispatcher().getRenderer(piece) != whole) {
                for (int i = 0; i < PITCHES; i++) {
                    piece.setXRot(i * PITCH_STEP - 90);
                    piece.xRotO = piece.getXRot();
                    pitches.add(frame(game, piece, 0, 0, 0));
                }
            }
            Map<Key, Part> first = pitches.isEmpty() ? Map.of() : pitches.get(0);
            Frames frames = new Frames(steady("a piece", pitches, first), List.of(), first);
            drawn.add(frames);
            if (frames.vertices() > 0) {
                alike.putIfAbsent(piece.getClass(), frames);
            }
        }
        if (alike.isEmpty()) {
            return;
        }
        for (int i = 0; i < pieces.length; i++) {
            JsonObject row = new JsonObject();
            // Some aren't there at first, as a hydra's later heads, but look as the others do.
            Frames frames = drawn.get(i).vertices() > 0 ? drawn.get(i) : alike.get(pieces[i].getClass());
            if (frames != null) {
                write(row, frames, data);
                row.addProperty("idle_ticks", PITCHES * PITCH_STEP);
            }
            rows.add(row);
        }
    }

    /** A new entity as a client makes one, with {@code values} arrived from the server. */
    static Entity create(Minecraft game, EntityType<?> type, List<Looks.Value> values) {
        Entity entity = type.create(game.level);
        if (entity == null) {
            return null;
        }
        entity.setPos(game.player.getX(), game.player.getY(), game.player.getZ());
        entity.setOldPosAndRot();
        for (Looks.Value value : values) {
            value.set(entity);
        }
        entity.refreshDimensions();
        return entity;
    }

    /** How an entity moves. */
    record Frames(List<Map<Key, Part>> idle, List<Map<Key, Part>> walk, Map<Key, Part> first) {
        int vertices() {
            return first.values().stream().mapToInt(Part::count).sum();
        }

        Frames only(Predicate<Key> wanted) {
            return new Frames(only(idle, wanted), only(walk, wanted), only(List.of(first), wanted).get(0));
        }

        private static List<Map<Key, Part>> only(List<Map<Key, Part>> frames, Predicate<Key> wanted) {
            return frames.stream().map(frame -> {
                Map<Key, Part> kept = new LinkedHashMap<>(frame);
                kept.keySet().removeIf(key -> !wanted.test(key));
                return kept;
            }).toList();
        }
    }

    private Frames frames(Minecraft game, String name, Entity entity) {
        List<Map<Key, Part>> idle = new ArrayList<>();
        for (int i = 0; i < IDLE_FRAMES; i++) {
            idle.add(frame(game, entity, (double) i * IDLE_TICKS / IDLE_FRAMES, 0, 0));
        }
        Map<Key, Part> first = idle.get(0);
        List<Map<Key, Part>> walk = new ArrayList<>();
        if (entity instanceof LivingEntity) {
            for (int i = 0; i < WALK_FRAMES; i++) {
                double position = i * WALK_LENGTH / WALK_FRAMES;
                walk.add(frame(game, entity, IDLE_TICKS + position, position, 1));
            }
        }
        // A frame drawing other quads than the first can't be blended with it.
        return new Frames(steady(name + " idle", idle, first), steady(name + " walk", walk, first), first);
    }

    /**
     * Gives {@code row}, the entity with empty hands as in {@code bare}, the marks of its hands and limbs.
     * One that stands another way with something in its main hand gets a row for that, which is returned.
     */
    private JsonObject armed(Minecraft game, String name, Entity entity, Frames bare, JsonObject row, Blobs data) {
        if (!(entity instanceof LivingEntity living)) {
            return null;
        }
        try {
            Map<String, Frames> marks = new LinkedHashMap<>();
            Marks.oddContext = null;
            Frames right = holding(game, name, living, EquipmentSlot.MAINHAND, marks);
            if (marks.isEmpty()) {
                return null;
            }
            if (Marks.oddContext != null) {
                row.addProperty("held_as", Marks.oddContext);
            }
            holding(game, name, living, EquipmentSlot.OFFHAND, marks);
            writeMarks(row, marks, data);
            if (!marks.containsKey("right_hand") || same(bare, right) || data.out.size() > MAX_FILE) {
                return null;
            }
            JsonObject armed = new JsonObject();
            armed.addProperty("holds", true);
            armed.addProperty("width", entity.getBbWidth());
            armed.addProperty("height", entity.getBbHeight());
            write(armed, right, data);
            writeMarks(armed, marks, data);
            return armed;
        } catch (Throwable e) {
            warn.accept("hands of " + name + ": " + e);
            return null;
        }
    }

    /** The entity's movement with something in {@code slot}, its marks taken out into {@code marks}. */
    private Frames holding(Minecraft game, String name, LivingEntity entity, EquipmentSlot slot, Map<String, Frames> marks) {
        entity.setItemSlot(slot, Marks.item());
        marking = true;
        Frames all;
        try {
            all = frames(game, name + " holding", entity);
        } finally {
            marking = false;
            entity.setItemSlot(slot, net.minecraft.world.item.ItemStack.EMPTY);
        }
        for (Key key : all.first.keySet()) {
            if (key.texture.startsWith(Marks.PREFIX)) {
                String mark = key.texture.substring(Marks.PREFIX.length());
                mark = !mark.equals("hand") ? mark : slot == EquipmentSlot.MAINHAND ? "right_hand" : "left_hand";
                marks.putIfAbsent(mark, all.only(part -> part.equals(key)));
            }
        }
        return all.only(key -> !key.texture.startsWith(Marks.PREFIX));
    }

    private void writeMarks(JsonObject row, Map<String, Frames> marks, Blobs data) {
        JsonObject rows = new JsonObject();
        marks.forEach((name, frames) -> {
            Key key = frames.first.keySet().iterator().next();
            ByteBuffer positions = buffer(4 * 6 * (frames.idle.size() + frames.walk.size()));
            for (List<Map<Key, Part>> moves : List.of(frames.idle, frames.walk)) {
                moves.forEach(frame -> frame.get(key).writePositions(positions));
            }
            rows.addProperty(name, data.put(positions));
        });
        row.add("marks", rows);
    }

    /** Whether two recordings show the same but for what nobody would see. */
    private static boolean same(Frames a, Frames b) {
        if (!a.first.keySet().equals(b.first.keySet())) {
            return false;
        }
        for (List<List<Map<Key, Part>>> moves : List.of(List.of(a.idle, b.idle), List.of(a.walk, b.walk))) {
            for (int frame = 0; frame < moves.get(0).size(); frame++) {
                for (Key key : a.first.keySet()) {
                    List<float[]> from = moves.get(0).get(frame).get(key).corners();
                    List<float[]> to = moves.get(1).get(frame).get(key).corners();
                    if (from.size() != to.size()) {
                        return false;
                    }
                    for (int i = 0; i < from.size(); i++) {
                        for (int axis = 0; axis < 3; axis++) {
                            if (Math.abs(from.get(i)[axis] - to.get(i)[axis]) > 1 / 64F) {
                                return false;
                            }
                        }
                    }
                }
            }
        }
        return true;
    }

    /** The file, where what was written before is pointed at instead of written again. */
    static final class Blobs {
        final ByteArrayOutputStream out = new ByteArrayOutputStream();
        private final Map<UUID, Integer> known = new HashMap<>();

        int put(ByteBuffer blob) {
            return known.computeIfAbsent(UUID.nameUUIDFromBytes(blob.array()), key -> {
                int at = out.size();
                out.writeBytes(blob.array());
                return at;
            });
        }
    }

    void write(JsonObject row, Frames frames, Blobs data) {
        JsonArray parts = new JsonArray();
        for (Map.Entry<Key, Part> entry : frames.first.entrySet()) {
            Key key = entry.getKey();
            int count = entry.getValue().count();
            JsonObject part = new JsonObject();
            part.addProperty("texture", vanilla.name(new ResourceLocation(key.texture)));
            part.addProperty("blend", key.blend);
            part.addProperty("vertices", count);
            ByteBuffer look = buffer(count * 12);
            entry.getValue().writeLook(look);
            part.addProperty("offset", data.put(look));
            ByteBuffer positions = buffer(count * 6 * (frames.idle.size() + frames.walk.size()));
            for (List<Map<Key, Part>> moves : List.of(frames.idle, frames.walk)) {
                for (Map<Key, Part> frame : moves) {
                    frame.get(key).writePositions(positions);
                }
            }
            part.addProperty("positions", data.put(positions));
            parts.add(part);
        }
        row.addProperty("idle_frames", frames.idle.size());
        row.addProperty("idle_ticks", IDLE_TICKS);
        row.addProperty("walk_frames", frames.walk.size());
        row.addProperty("walk_length", WALK_LENGTH);
        row.add("parts", parts);
    }

    private static ByteBuffer buffer(int size) {
        return ByteBuffer.allocate(size).order(ByteOrder.LITTLE_ENDIAN);
    }

    /** What an entity draws at first, to tell looks apart: its images and colours, and with its shape. */
    private record Signature(UUID images, UUID all) {}

    private Signature signature(Minecraft game, Entity entity) {
        Map<Key, Part> parts = frame(game, entity, 0, 0, 0);
        ByteArrayOutputStream images = new ByteArrayOutputStream();
        ByteArrayOutputStream all = new ByteArrayOutputStream();
        parts.forEach((key, part) -> {
            ByteBuffer look = buffer(part.count() * 12);
            part.writeLook(look);
            images.writeBytes(key.toString().getBytes(StandardCharsets.UTF_8));
            images.writeBytes(look.array());
            ByteBuffer positions = buffer(part.count() * 6);
            part.writePositions(positions);
            all.writeBytes(positions.array());
        });
        all.writeBytes(images.toByteArray());
        return new Signature(UUID.nameUUIDFromBytes(images.toByteArray()), UUID.nameUUIDFromBytes(all.toByteArray()));
    }

    /** A look, and every value of its field that gives it. */
    private record Look(Signature seen, List<Looks.Value> values) {}

    /** Tries each field's values, then the field with the most images together with the others. */
    private void looks(Minecraft game, EntityType<?> type, String name, Blobs data, JsonArray rows) throws Exception {
        Signature plain = signature(game, create(game, type, List.of()));
        boolean random = !plain.equals(signature(game, create(game, type, List.of())));
        Entity sample = create(game, type, List.of());
        for (int field : Looks.unknown(game, sample)) {
            warn.accept("entity " + name + ": field " + field + " is text of no registry");
        }
        List<List<Look>> fields = new ArrayList<>();
        for (List<Looks.Value> values : Looks.fields(game, sample)) {
            Map<UUID, Look> found = new LinkedHashMap<>();
            boolean images = false;
            boolean sizes = false;
            for (Looks.Value value : values) {
                Signature seen;
                Entity entity;
                try {
                    entity = create(game, type, List.of(value));
                    seen = signature(game, entity);
                } catch (Throwable e) {
                    continue; // not a value the mod allows
                }
                if (random ? seen.images.equals(plain.images) : seen.all.equals(plain.all)) {
                    continue;
                }
                images |= !seen.images.equals(plain.images);
                sizes |= entity.getBbWidth() != sample.getBbWidth();
                found.computeIfAbsent(random ? seen.images : seen.all, key -> new Look(seen, new ArrayList<>())).values.add(value);
            }
            // A number that only moves things about is a timer, not a look.
            if (found.isEmpty() || found.size() > MAX_POSES && !images && !sizes) {
                continue;
            }
            fields.add(found.values().stream().limit(MAX_LOOKS).toList());
        }
        fields.sort(Comparator.comparingLong((List<Look> looks) ->
                looks.stream().filter(look -> !look.seen.images.equals(plain.images)).count()).reversed());
        Set<UUID> known = new HashSet<>();
        for (List<Look> looks : fields) {
            for (Look look : looks) {
                known.add(look.seen.all);
                add(game, type, name, List.of(look), data, rows);
            }
        }
        for (int i = 1; i < fields.size(); i++) {
            for (Look main : fields.get(0)) {
                for (Look other : fields.get(i)) {
                    if (fields.get(i).size() <= MAX_POSES) {
                        List<Looks.Value> both = List.of(main.values.get(0), other.values.get(0));
                        Signature seen;
                        try {
                            seen = signature(game, create(game, type, both));
                        } catch (Throwable e) {
                            continue;
                        }
                        if (random || known.add(seen.all)) {
                            add(game, type, name, List.of(main, other), data, rows);
                        }
                    }
                }
            }
        }
    }

    private void add(Minecraft game, EntityType<?> type, String name, List<Look> looks, Blobs data, JsonArray rows) {
        if (rows.size() >= MAX_LOOKS || data.out.size() > MAX_FILE) {
            return;
        }
        try {
            Entity entity = create(game, type, looks.stream().map(look -> look.values.get(0)).toList());
            Frames frames = frames(game, name, entity);
            if (frames.vertices() > MAX_VERTICES) {
                return;
            }
            JsonObject row = new JsonObject();
            JsonObject when = new JsonObject();
            for (Look look : looks) {
                JsonArray values = new JsonArray();
                look.values.forEach(value -> values.add(value.wire()));
                when.add(Integer.toString(look.values.get(0).field().getId()), values);
            }
            row.add("when", when);
            row.addProperty("width", entity.getBbWidth());
            row.addProperty("height", entity.getBbHeight());
            write(row, frames, data);
            JsonObject armed = armed(game, name, entity, frames, row, data);
            rows.add(row);
            if (armed != null) {
                armed.add("when", when);
                rows.add(armed);
            }
        } catch (Throwable e) {
            warn.accept("a look of " + name + ": " + e + " at " + List.of(e.getStackTrace()).stream().limit(6).toList());
        }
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
        return frames.stream().map(frame -> fit(first, frame)).toList();
    }

    /** {@code frame} with exactly the quads of {@code first}: one it doesn't draw shrinks to nothing. */
    static Map<Key, Part> fit(Map<Key, Part> first, Map<Key, Part> frame) {
        Map<Key, Part> fitted = new LinkedHashMap<>();
        List<Key> free = new ArrayList<>(frame.keySet());
        free.removeAll(first.keySet());
        first.forEach((key, part) -> {
            Part own = frame.get(key);
            if (own == null) {
                // An animated texture's next image.
                Key next = free.stream().filter(other -> frame.get(other).count() == part.count()).findFirst().orElse(null);
                free.remove(next);
                own = next == null ? new Part() : frame.get(next);
            }
            fitted.put(key, own.count() == part.count() ? own : part.matching(own));
        });
        return fitted;
    }

    @SuppressWarnings({"unchecked", "rawtypes"})
    Map<Key, Part> frame(Minecraft game, Entity entity, double age, double walk, float speed) {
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
        // Some renderers, GeckoLib's for armour, take the game's buffers instead of those given.
        RenderBuffers buffers = Minecraft.getInstance().renderBuffers();
        MultiBufferSource.BufferSource own = buffers.bufferSource();
        setBuffers(buffers, own, capture);
        if (marking) {
            Marks.begin();
        }
        Map<Key, Part> marks;
        try {
            draw.accept(capture);
        } finally {
            setBuffers(buffers, capture, own);
            marks = marking ? Marks.end() : Map.of();
        }
        Map<Key, Part> parts = new LinkedHashMap<>();
        capture.parts.forEach((key, part) -> {
            if (sprites.isAtlas(key.texture)) {
                unstitch(key, part, parts);
            } else {
                parts.computeIfAbsent(key, k -> new Part()).vertices.addAll(part.vertices.subList(0, part.count()));
            }
        });
        parts.values().removeIf(part -> part.count() < 4);
        parts.putAll(marks);
        return parts;
    }

    private static void setBuffers(RenderBuffers buffers, Object from, Object to) {
        try {
            for (Field field : RenderBuffers.class.getDeclaredFields()) {
                field.setAccessible(true);
                if (field.get(buffers) == from) {
                    field.set(buffers, to);
                }
            }
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException(e);
        }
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
    private static final class Capture extends MultiBufferSource.BufferSource {
        /** Its memory is never freed, so there is one. */
        private static final BufferBuilder UNUSED = new BufferBuilder(256);
        final Map<Key, Part> parts = new LinkedHashMap<>();

        Capture() {
            super(UNUSED, Map.of());
        }

        @Override
        public VertexConsumer getBuffer(RenderType type) {
            String text = type.toString();
            Matcher texture = TEXTURE.matcher(text);
            if (type.mode() != VertexFormat.Mode.QUADS || !texture.find()
                    || text.contains("glint") || text.contains("shadow") || text.startsWith("RenderType[text")) {
                return new Part();
            }
            String blend = text.contains("additive_transparency") ? "additive"
                    : text.contains("eyes") || text.contains("emissive") || text.contains("additive") ? "emissive"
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

        /** This part's quads where {@code other} has them, found by their place on the texture. */
        Part matching(Part other) {
            Map<String, Deque<Integer>> places = new HashMap<>();
            for (int i = 0; i < other.count(); i += 4) {
                places.computeIfAbsent(other.place(i), place -> new ArrayDeque<>()).add(i);
            }
            Part matched = new Part();
            for (int i = 0; i < count(); i += 4) {
                Deque<Integer> found = places.get(place(i));
                Integer at = found == null ? null : found.poll();
                for (int corner = 0; corner < 4; corner++) {
                    matched.vertices.add(at == null ? new float[9] : other.vertices.get(at + corner));
                }
            }
            return matched;
        }

        private String place(int quad) {
            StringBuilder place = new StringBuilder();
            for (float[] vertex : vertices.subList(quad, quad + 4)) {
                place.append(vertex[3]).append(' ').append(vertex[4]).append(' ');
            }
            return place.toString();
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
