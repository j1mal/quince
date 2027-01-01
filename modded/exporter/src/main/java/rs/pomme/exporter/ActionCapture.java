package rs.pomme.exporter;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import java.lang.reflect.Array;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.function.Consumer;
import net.minecraft.client.Minecraft;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.entity.AnimationState;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.phys.Vec3;
import rs.pomme.exporter.EntityCapture.Key;
import rs.pomme.exporter.EntityCapture.Part;

/**
 * What an entity does once when the server says so, such as its attacks. Each way a server can
 * say it is tried on a new entity, and what then moves is recorded:
 * the arm swing and death every living entity has, the numbered animations of the libraries
 * that have an {@code IAnimatedEntity}, entity data that starts an {@link AnimationState}, and
 * entity events. Flying, which a mob may decide without being told, counts as one too.
 */
final class ActionCapture {
    private static final int SWING_TICKS = 6;
    private static final int DEATH_TICKS = 20;
    /** Ticks between two frames, and the most an action without a known end is followed. */
    private static final int STEP = 2;
    private static final int LONGEST = 240;
    private static final int LONGEST_EVENT = 60;
    private static final int MOST_FRAMES = 120;
    private static final int MOST_ACTIONS = 64;
    private static final int MAX_BYTES = 40 << 20;
    /** In blocks: less than this is no movement. */
    private static final float MOVED = 1 / 32F;
    /** Events of vanilla's own classes: particles, sounds, hurting, dying, using an item. */
    private static final Set<Integer> VANILLA_EVENTS = Set.of(
            2, 3, 9, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 33, 35, 36, 37, 43, 44, 46, 47, 48, 49,
            50, 51, 52, 53, 54, 55, 57, 60, 65, 67);

    private interface Pose {
        void at(Entity entity, int tick) throws Exception;
    }

    private final EntityCapture capture;
    private final Minecraft game;
    private final EntityType<?> type;
    private final EntityCapture.Blobs data;
    private final Consumer<String> warn;
    private final int limit;
    private final JsonArray rows = new JsonArray();
    /** A new entity that is left alone, by its age. */
    private final Map<Integer, Map<Key, Part>> still = new HashMap<>();
    private final Entity idle;
    private float noise;

    ActionCapture(EntityCapture capture, Minecraft game, EntityType<?> type, EntityCapture.Blobs data,
            Consumer<String> warn) {
        this.capture = capture;
        this.game = game;
        this.type = type;
        this.data = data;
        this.warn = warn;
        this.limit = data.out.size() + MAX_BYTES;
        this.idle = make(List.of());
    }

    JsonArray run() {
        Entity other = make(List.of());
        for (int tick : new int[] {0, 6, 14}) {
            noise = Math.max(noise, distance(still(tick), frame(other, tick)));
        }
        if (noise > 1) {
            return rows; // Never the same twice.
        }
        attempt("swing", this::swing);
        attempt("death", this::death);
        attempt("animations", this::animations);
        attempt("data", this::data);
        attempt("events", this::events);
        attempt("flying", this::flying);
        return rows;
    }

    private interface Attempt {
        void run() throws Exception;
    }

    private void attempt(String what, Attempt attempt) {
        try {
            attempt.run();
        } catch (Throwable e) {
            warn.accept(what + " of " + EntityType.getKey(type) + ": " + e);
        }
    }

    private Entity make(List<Looks.Value> values) {
        return EntityCapture.create(game, type, values);
    }

    private Map<Key, Part> frame(Entity entity, int tick) {
        return capture.frame(game, entity, tick, 0, 0);
    }

    private Map<Key, Part> still(int tick) {
        return still.computeIfAbsent(tick, t -> frame(idle, t));
    }

    private void swing() throws Exception {
        if (make(List.of()) instanceof LivingEntity living) {
            living.swingingArm = InteractionHand.MAIN_HAND;
            Pose pose = (entity, tick) -> living.attackAnim = living.oAttackAnim = (float) tick / SWING_TICKS;
            keep("swing", 0, null, SWING_TICKS, 1, false, frames(living, pose, SWING_TICKS, 1));
        }
    }

    private void death() throws Exception {
        if (make(List.of()) instanceof LivingEntity living) {
            Pose pose = (entity, tick) -> living.deathTime = tick;
            keep("death", 0, null, DEATH_TICKS, STEP, false, frames(living, pose, DEATH_TICKS, STEP));
        }
    }

    /** The animations of an {@code IAnimatedEntity}, which several libraries have a copy of. */
    private void animations() throws Exception {
        Class<?> animated = named(idle.getClass(), "IAnimatedEntity");
        if (animated == null) {
            return;
        }
        Object all = animated.getMethod("getAnimations").invoke(idle);
        Method tickOf = animated.getMethod("setAnimationTick", int.class);
        for (int i = 0; all != null && i < Array.getLength(all); i++) {
            Object animation = Array.get(all, i);
            if (animation == null) {
                continue;
            }
            int ticks = (int) animation.getClass().getMethod("getDuration").invoke(animation);
            if (ticks < 1) {
                continue;
            }
            int step = Math.max(STEP, (ticks + MOST_FRAMES - 1) / MOST_FRAMES);
            ticks = (ticks + step - 1) / step * step;
            int number = i;
            int length = ticks;
            attempt("animation " + i, () -> {
                Entity entity = make(List.of());
                for (Method method : animated.getMethods()) {
                    if (method.getName().equals("setAnimation")) {
                        method.invoke(entity, animation);
                    }
                }
                Pose pose = (self, tick) -> tickOf.invoke(self, tick);
                keep("animation", number, null, length, step, false, frames(entity, pose, length, step));
            });
        }
    }

    private static Class<?> named(Class<?> owner, String name) {
        for (Class<?> at = owner; at != null; at = at.getSuperclass()) {
            for (Class<?> known : at.getInterfaces()) {
                Class<?> found = known.getSimpleName().equals(name) ? known : named(known, name);
                if (found != null) {
                    return found;
                }
            }
        }
        return null;
    }

    /** Hovering, of a mob told to fly by a method of its class that isn't entity data, which would give it a look. */
    private void flying() throws Exception {
        Method set;
        try {
            set = idle.getClass().getMethod("setFlying", boolean.class);
        } catch (NoSuchMethodException e) {
            return;
        }
        if (!(make(List.of()) instanceof LivingEntity flier)) {
            return;
        }
        flier.getEntityData().packDirty();
        set.invoke(flier, true);
        if (flier.getEntityData().isDirty()) {
            return;
        }
        Vec3 place = flier.position();
        Pose pose = (entity, tick) -> {
            for (int i = 0; i < STEP; i++) {
                entity.noPhysics = true;
                entity.setNoGravity(true);
                entity.setOnGround(false);
                set.invoke(entity, true);
                entity.tick();
                entity.setDeltaMovement(Vec3.ZERO);
                entity.setPos(place);
                entity.setOldPosAndRot();
            }
        };
        // Until it has spread its wings and nothing trails behind any more.
        for (int tick = 0; tick < LONGEST; tick += STEP) {
            pose.at(flier, tick);
        }
        List<Map<Key, Part>> frames = frames(flier, pose, LONGEST, STEP);
        int last = period(frames);
        keep("fly", 0, null, last * STEP, STEP, true, frames.subList(0, last + 1));
    }

    /** Entity data that starts an {@link AnimationState}, which then runs by the entity's age. */
    private void data() throws Exception {
        if (states(idle).isEmpty()) {
            return;
        }
        List<List<Looks.Value>> fields = new ArrayList<>(Looks.fields(game, idle));
        fields.add(Looks.poses(idle));
        for (List<Looks.Value> values : fields) {
            for (Looks.Value value : values) {
                Entity entity;
                try {
                    entity = make(List.of(value));
                } catch (Throwable e) {
                    continue; // Not a value the mod allows.
                }
                if (started(entity)) {
                    follow("data", value.field().getId(), value.wire(), entity);
                }
            }
        }
    }

    private boolean started(Entity entity) throws IllegalAccessException {
        List<AnimationState> before = states(idle);
        List<AnimationState> after = states(entity);
        for (int i = 0; i < after.size() && i < before.size(); i++) {
            if (after.get(i).isStarted() && !before.get(i).isStarted()) {
                return true;
            }
        }
        return false;
    }

    private static List<AnimationState> states(Entity entity) throws IllegalAccessException {
        List<AnimationState> states = new ArrayList<>();
        for (Field field : fields(entity)) {
            if (field.getType() == AnimationState.class && field.get(entity) instanceof AnimationState state) {
                states.add(state);
            }
        }
        return states;
    }

    /** Records an animation that tells neither its length nor whether it repeats. */
    private void follow(String kind, int number, String value, Entity entity) throws Exception {
        List<Map<Key, Part>> frames = frames(entity, (self, tick) -> {}, LONGEST, STEP);
        int last = frames.size() - 1;
        while (last > 0 && distance(frames.get(last), frames.get(last - 1)) <= noise + MOVED / 8) {
            last--;
        }
        boolean loop = last > (LONGEST - LONGEST / 6) / STEP;
        if (loop) {
            last = period(frames);
        }
        if (last > 0) {
            keep(kind, number, value, last * STEP, STEP, loop, frames.subList(0, last + 1));
        }
    }

    /** After how many frames they repeat; all of them if they don't. */
    private int period(List<Map<Key, Part>> frames) {
        for (int length = 3; length <= frames.size() / 2; length++) {
            boolean same = true;
            for (int i = 0; same && i + length < frames.size(); i++) {
                same = distance(frames.get(i), frames.get(i + length)) <= noise + 2 * MOVED;
            }
            if (same) {
                return length;
            }
        }
        return frames.size() - 1;
    }

    /** Entity events, by what they change in the entity: an animation, or a number it counts down. */
    private void events() throws Exception {
        List<Field> numbers = fields(idle).stream()
                .filter(field -> field.getType().isPrimitive() && !Modifier.isFinal(field.getModifiers())).toList();
        Entity entity = make(List.of());
        List<Object> before = values(numbers, entity);
        for (int event = 1; event < 128; event++) {
            if (VANILLA_EVENTS.contains(event)) {
                continue;
            }
            try {
                entity.handleEntityEvent((byte) event);
            } catch (Throwable e) {
                entity = make(List.of());
                continue;
            }
            boolean animated = started(entity);
            if (!animated && values(numbers, entity).equals(before)) {
                continue;
            }
            int number = event;
            attempt("event " + event, () -> {
                Entity acting = make(List.of());
                acting.handleEntityEvent((byte) number);
                if (animated) {
                    follow("event", number, null, acting);
                } else {
                    count(number, acting);
                }
            });
            entity = make(List.of());
        }
    }

    /** Ticks the entity beside one nothing happened to, until both look the same again. */
    private void count(int event, Entity acting) {
        Entity other = make(List.of());
        List<Map<Key, Part>> frames = new ArrayList<>();
        int last = 0;
        for (int tick = 0; tick <= LONGEST_EVENT; tick++) {
            if (tick > 0) {
                for (Entity entity : List.of(acting, other)) {
                    entity.noPhysics = true;
                    entity.setNoGravity(true);
                    entity.tick();
                }
            }
            if (tick % STEP == 0) {
                Map<Key, Part> frame = frame(acting, tick);
                if (distance(frame, frame(other, tick)) > noise + MOVED) {
                    last = frames.size() + 1;
                }
                frames.add(frame);
            }
        }
        // One that never ends isn't an action.
        if (last > 0 && last < frames.size()) {
            keep("event", event, null, last * STEP, STEP, false, frames.subList(0, last + 1));
        }
    }

    private static List<Object> values(List<Field> fields, Entity entity) throws IllegalAccessException {
        List<Object> values = new ArrayList<>();
        for (Field field : fields) {
            values.add(field.get(entity));
        }
        return values;
    }

    /** The fields of the entity's own classes, below {@code LivingEntity}. */
    private static List<Field> fields(Entity entity) {
        List<Field> fields = new ArrayList<>();
        for (Class<?> at = entity.getClass(); at != LivingEntity.class && at != Entity.class; at = at.getSuperclass()) {
            for (Field field : at.getDeclaredFields()) {
                if (!Modifier.isStatic(field.getModifiers())) {
                    field.setAccessible(true);
                    fields.add(field);
                }
            }
        }
        return fields;
    }

    private List<Map<Key, Part>> frames(Entity entity, Pose pose, int ticks, int step) throws Exception {
        List<Map<Key, Part>> frames = new ArrayList<>();
        for (int tick = 0; tick <= ticks; tick += step) {
            pose.at(entity, tick);
            frames.add(frame(entity, tick));
        }
        return frames;
    }

    /** Adds a row unless nothing moved. */
    private void keep(String kind, int number, String value, int ticks, int step, boolean loop,
            List<Map<Key, Part>> frames) {
        boolean moved = kind.equals("event");
        for (int i = 0; !moved && i < frames.size(); i++) {
            moved = distance(frames.get(i), still(i * step)) > noise + MOVED;
        }
        if (!moved || rows.size() >= MOST_ACTIONS || data.out.size() > limit) {
            return;
        }
        Map<Key, Part> first = frames.get(0);
        for (Map<Key, Part> frame : frames) {
            first = count(frame) > count(first) ? frame : first;
        }
        List<Map<Key, Part>> alike = new ArrayList<>();
        for (Map<Key, Part> frame : frames) {
            alike.add(EntityCapture.fit(first, frame));
        }
        JsonObject row = new JsonObject();
        row.addProperty("kind", kind);
        row.addProperty("number", number);
        if (value != null) {
            row.addProperty("value", value);
        }
        if (loop) {
            row.addProperty("loop", true);
        }
        capture.write(row, new EntityCapture.Frames(alike, List.of(), first), data);
        row.addProperty("idle_ticks", ticks);
        rows.add(row);
    }

    private static int count(Map<Key, Part> parts) {
        return parts.values().stream().mapToInt(Part::count).sum();
    }

    /** How far the vertex that moved most did; endless if other quads are drawn. */
    private static float distance(Map<Key, Part> a, Map<Key, Part> b) {
        if (!a.keySet().equals(b.keySet())) {
            return Float.POSITIVE_INFINITY;
        }
        float most = 0;
        for (Map.Entry<Key, Part> entry : a.entrySet()) {
            List<float[]> from = entry.getValue().corners();
            List<float[]> to = b.get(entry.getKey()).corners();
            if (from.size() != to.size()) {
                return Float.POSITIVE_INFINITY;
            }
            for (int i = 0; i < from.size(); i++) {
                for (int axis = 0; axis < 3; axis++) {
                    most = Math.max(most, Math.abs(from.get(i)[axis] - to.get(i)[axis]));
                }
            }
        }
        return most;
    }
}
