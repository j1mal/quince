package rs.pomme.exporter;

import com.google.gson.Gson;
import java.io.BufferedWriter;
import java.io.IOException;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import java.util.function.Consumer;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.world.level.BlockGetter;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockBehaviour;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.Vec3;
import net.minecraft.world.phys.shapes.VoxelShape;
import net.minecraftforge.fml.util.ObfuscationReflectionHelper;

/**
 * {@code state.json}: what tools/stategen/StateDump.java and `blockgen state` make for a
 * vanilla version, computed here in one step. Values are asked of each state as those tools
 * do, but a value a mod can't give is replaced and reported instead of ending the export.
 */
final class StateTable {
    private static final Gson JSON = new Gson();
    private static final BlockGetter LEVEL = EmptyBlockGetter.INSTANCE;
    private static final BlockPos ZERO = BlockPos.ZERO;
    /** A second position, to see whether a shape follows the state's offset. */
    private static final BlockPos PROBE = new BlockPos(5, 0, -7);
    private static final double[] CUBE = {0, 0, 0, 1, 1, 1};
    private static final double[] EMPTY = {};
    private static final String EMPTY_MASK = "0".repeat(64);
    /** {@code BlockBehaviour.hasCollision}, by its runtime (SRG) name. */
    private static final java.lang.reflect.Field HAS_COLLISION =
            ObfuscationReflectionHelper.findField(BlockBehaviour.class, "f_60443_");

    private final Consumer<String> warn;
    private final Set<String> warned = new HashSet<>();
    private final Map<List<Double>, Integer> shapes = new LinkedHashMap<>();
    private final Map<String, Integer> masks = new LinkedHashMap<>();
    private String block;

    StateTable(Consumer<String> warn) {
        this.warn = warn;
    }

    private interface Value<T> {
        T get() throws Throwable;
    }

    private <T> T value(String what, T fallback, Value<T> value) {
        try {
            return value.get();
        } catch (Throwable e) {
            warnOnce(what, e.toString());
            return fallback;
        }
    }

    /** Once per block and kind: a broken block has the same problem in every state. */
    private void warnOnce(String what, String problem) {
        if (warned.add(block + '\n' + what)) {
            warn.accept(block + ": " + what + ": " + problem);
        }
    }

    void write(BufferedWriter w, String version, List<Export.BlockEntry> blocks, int count) throws IOException {
        List<String> rows = new ArrayList<>();
        for (Export.BlockEntry entry : blocks) {
            rows.add(row(entry));
        }
        w.write("{\n  \"version\": " + JSON.toJson(version) + ",\n  \"state_count\": " + count
                + ",\n  \"masks\": " + JSON.toJson(masks.keySet())
                + ",\n  \"shapes\": " + JSON.toJson(shapes.keySet()) + ",\n  \"blocks\": [\n    ");
        w.write(String.join(",\n    ", rows));
        w.write("\n  ]\n}\n");
    }

    private static final String[] FIELDS =
            {"e", "d", "p", "o", "u", "c", "m", "l", "v", "t", "co", "oo", "q", "h", "y", "s", "r"};

    private String row(Export.BlockEntry entry) {
        block = entry.name();
        Map<String, List<Object>> columns = new LinkedHashMap<>();
        for (String field : FIELDS) {
            columns.put(field, new ArrayList<>());
        }
        List<Object> faces = new ArrayList<>();
        boolean collides = value("collision flag", true, () -> HAS_COLLISION.getBoolean(entry.block()));
        for (BlockState state : entry.states()) {
            Object[] row = state(entry.block(), state, collides);
            for (int i = 0; i < FIELDS.length; i++) {
                columns.get(FIELDS[i]).add(row[i]);
            }
            faces.add(row[FIELDS.length]);
        }
        StringBuilder out = new StringBuilder("{\"name\": " + JSON.toJson(entry.name()));
        columns.forEach((field, values) ->
                out.append(", \"").append(field).append("\": ").append(uniform(values)));
        if (faces.stream().anyMatch(Objects::nonNull)) {
            out.append(", \"f\": ").append(uniform(faces));
        }
        return out.append('}').toString();
    }

    /** A single value when every state has the same, else one per state. */
    private static String uniform(List<Object> values) {
        String first = JSON.toJson(values.get(0));
        return values.stream().allMatch(v -> JSON.toJson(v).equals(first)) ? first : JSON.toJson(values);
    }

    private Object[] state(Block owner, BlockState state, boolean collides) {
        boolean occludes = value("occludes", true, state::canOcclude);
        boolean shaped = value("shaped occlusion", false, state::useShapeForLightOcclusion);
        int sturdy = 0;
        for (Direction side : Direction.values()) {
            if (value("sturdy faces", false, () -> state.isFaceSturdy(LEVEL, ZERO, side))) {
                sturdy |= 1 << side.ordinal();
            }
        }

        double[] zero = value("offset", new double[3], () -> offset(state, ZERO));
        double[] probe = value("offset", new double[3], () -> offset(state, PROBE));
        double[] fallback = collides ? CUBE : EMPTY;
        double[] collision = value("collision shape", fallback, () -> boxes(state.getCollisionShape(LEVEL, ZERO)));
        double[] collisionProbe =
                value("collision shape", collision, () -> boxes(state.getCollisionShape(LEVEL, PROBE)));
        double[] outline = value("outline shape", CUBE, () -> boxes(state.getShape(LEVEL, ZERO)));
        double[] outlineProbe = value("outline shape", outline, () -> boxes(state.getShape(LEVEL, PROBE)));

        int offsetType = 0;
        float horizontal = 0;
        float vertical = 0;
        if (value("offset", false, state::hasOffsetFunction)) {
            offsetType = zero[1] == 0 ? 1 : 2;
            horizontal = value("offset bounds", 0.25f, owner::getMaxHorizontalOffset);
            if (offsetType == 2) {
                vertical = value("offset bounds", 0.2f, owner::getMaxVerticalOffset);
            }
        }
        boolean collisionMoves = followsOffset("collision shape", collision, collisionProbe, zero, probe);
        boolean outlineMoves = followsOffset("outline shape", outline, outlineProbe, zero, probe);
        return new Object[] {
            light("light emission", 0, () -> state.getLightEmission(LEVEL, ZERO)),
            light("light dampening", occludes ? 15 : 0, () -> state.getLightBlock(LEVEL, ZERO)),
            bit(value("skylight", !occludes, () -> state.propagatesSkylightDown(LEVEL, ZERO))),
            bit(occludes),
            bit(shaped),
            bit(collides),
            bit(value("blocks motion", collides, state::blocksMotion)),
            bit(value("solid", collides, state::isSolid)),
            bit(value("replaceable", false, state::canBeReplaced)),
            sturdy,
            bit(offsetType != 0 && collisionMoves),
            bit(offsetType != 0 && outlineMoves),
            offsetType,
            horizontal,
            vertical,
            shape(collision),
            shape(outline),
            occludes && shaped ? faceMasks(state) : null,
        };
    }

    private static int bit(boolean value) {
        return value ? 1 : 0;
    }

    private int light(String what, int fallback, Value<Integer> read) {
        int level = value(what, fallback, read);
        if (level < 0 || level > 15) {
            warnOnce(what, level + " is out of range");
        }
        return Math.max(0, Math.min(15, level));
    }

    private static double[] offset(BlockState state, BlockPos pos) {
        Vec3 offset = state.getOffset(LEVEL, pos);
        return new double[] {offset.x, offset.y, offset.z};
    }

    private boolean followsOffset(String what, double[] atZero, double[] atProbe, double[] zero, double[] probe) {
        if (Arrays.equals(atZero, atProbe)) {
            return false;
        }
        boolean follows = atZero.length == atProbe.length;
        for (int i = 0; follows && i < atZero.length; i++) {
            double expected = atZero[i] + probe[i % 3] - zero[i % 3];
            follows = Math.abs(expected - atProbe[i]) <= 1.0e-12;
        }
        if (!follows) {
            warnOnce(what, "changes with position in an unexpected way");
        }
        return follows;
    }

    private static double[] boxes(VoxelShape shape) {
        if (shape.isEmpty()) {
            return EMPTY;
        }
        List<AABB> boxes = shape.toAabbs();
        double[] out = new double[boxes.size() * 6];
        int i = 0;
        for (AABB box : boxes) {
            for (double coord : new double[] {box.minX, box.minY, box.minZ, box.maxX, box.maxY, box.maxZ}) {
                if (!Double.isFinite(coord)) {
                    throw new IllegalStateException("coordinate " + coord);
                }
                out[i++] = coord;
            }
        }
        return out;
    }

    private int shape(double[] boxes) {
        List<Double> key = Arrays.stream(boxes).boxed().toList();
        Integer known = shapes.putIfAbsent(key, shapes.size());
        return known == null ? shapes.size() - 1 : known;
    }

    private int[] faceMasks(BlockState state) {
        int[] faces = new int[6];
        for (Direction side : Direction.values()) {
            String mask = value("face occlusion", EMPTY_MASK,
                    () -> mask(state.getFaceOcclusionShape(LEVEL, ZERO, side), side.getAxis()));
            Integer known = masks.putIfAbsent(mask, masks.size());
            faces[side.ordinal()] = known == null ? masks.size() - 1 : known;
        }
        return faces;
    }

    /** A face shape's boxes on the face plane, as 16 rows of 16 bits. */
    private static String mask(VoxelShape shape, Direction.Axis axis) {
        int[] rows = new int[16];
        double[] b = boxes(shape);
        for (int i = 0; i < b.length; i += 6) {
            int u = axis == Direction.Axis.X ? i + 2 : i;
            int v = axis == Direction.Axis.Y ? i + 2 : i + 1;
            for (int row = sixteenth(b[v]); row < sixteenth(b[v + 3]); row++) {
                for (int column = sixteenth(b[u]); column < sixteenth(b[u + 3]); column++) {
                    rows[row] |= 1 << column;
                }
            }
        }
        StringBuilder hex = new StringBuilder(64);
        for (int row : rows) {
            hex.append(String.format("%04x", row));
        }
        return hex.toString();
    }

    private static int sixteenth(double coord) {
        double scaled = coord * 16;
        long rounded = Math.round(scaled);
        if (Math.abs(scaled - rounded) > 1e-5) {
            throw new IllegalStateException("coordinate " + coord + " isn't on the 1/16 grid");
        }
        return (int) Math.max(0, Math.min(16, rounded));
    }
}
