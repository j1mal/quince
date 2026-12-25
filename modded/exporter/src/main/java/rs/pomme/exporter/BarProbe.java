package rs.pomme.exporter;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import java.lang.reflect.Field;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.function.Supplier;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.inventory.DataSlot;

/**
 * Finds the images of a screen that follow its menu's numbers, like a furnace's flame and
 * arrow: the numbers are set to a few values, and an image that grows evenly with one of them
 * is a bar. One that shrinks when another number doubles has that one for its maximum.
 */
final class BarProbe {
    /** What every number is while one of them is tried. */
    private static final int FULL = 100;
    /** What a number is tried up to: the second for one that counts to 20 or so. */
    private static final int[] SCALES = {FULL, 16};
    /** The most a bar with a fixed maximum is tried with. */
    private static final int LARGEST = 6400;
    /** A client keeps no more numbers than this. */
    static final int MAX_NUMBERS = 10;
    /** Bars are drawn in whole pixels, and some a pixel larger. */
    private static final float SLACK = 1.6f;

    private final List<DataSlot> numbers;
    private final Supplier<JsonArray> draw;
    /** The images to draw always, without the bars; null if there are no bars. */
    JsonArray still;
    final JsonArray bars = new JsonArray();
    /** Bars as they are drawn at 0. */
    private final List<Shape> idle = new ArrayList<>();

    BarProbe(AbstractContainerMenu menu, Supplier<JsonArray> draw) {
        this.numbers = numbers(menu);
        this.draw = draw;
    }

    /** An image's place, then its part of the texture. */
    private record Shape(String texture, float[] at) {
        static Shape of(JsonElement image) {
            JsonObject row = image.getAsJsonObject();
            float[] at = new float[8];
            JsonArray rect = row.getAsJsonArray("rect");
            JsonArray uv = row.getAsJsonArray("uv");
            for (int i = 0; i < 4; i++) {
                at[i] = rect.get(i).getAsFloat();
                at[i + 4] = uv.get(i).getAsFloat();
            }
            at[2] += at[0];
            at[3] += at[1];
            return new Shape(row.get("texture").getAsString(), at);
        }

        boolean same(Shape other) {
            return texture.equals(other.texture) && Arrays.equals(at, other.at);
        }

        boolean empty() {
            return at[2] <= at[0] || at[3] <= at[1];
        }

        /** Whether {@code other} can be this image longer or shorter: it keeps three edges. */
        boolean grownFrom(Shape other) {
            int moved = 0;
            for (int i = 0; i < 4; i++) {
                moved += at[i] != other.at[i] ? 1 : 0;
            }
            return texture.equals(other.texture) && moved == 1;
        }

        float size() {
            return at[2] - at[0] + at[3] - at[1];
        }
    }

    static List<DataSlot> numbers(AbstractContainerMenu menu) {
        for (Field field : AbstractContainerMenu.class.getDeclaredFields()) {
            if (!List.class.isAssignableFrom(field.getType())) {
                continue;
            }
            List<?> list;
            try {
                field.setAccessible(true);
                list = (List<?>) field.get(menu);
            } catch (ReflectiveOperationException e) {
                return List.of();
            }
            if (list != null && !list.isEmpty() && list.get(0) instanceof DataSlot) {
                return list.stream().map(DataSlot.class::cast).toList();
            }
        }
        return List.of();
    }

    void run() {
        int count = Math.min(numbers.size(), MAX_NUMBERS);
        int[] before = numbers.stream().mapToInt(DataSlot::get).toArray();
        try {
            List<Shape> full = drawn(-1, 0);
            if (count == 0 || full == null) {
                return;
            }
            List<Integer> counting = new ArrayList<>();
            for (int number = 0; number < count; number++) {
                if (follow(number, count, full) || switches(number)) {
                    counting.add(number);
                }
            }
            if (counting.isEmpty()) {
                return;
            }
            // The rest as the menu had them.
            for (int i = 0; i < numbers.size(); i++) {
                numbers.get(i).set(counting.contains(i) ? 0 : before[i]);
            }
            still = new JsonArray();
            for (JsonElement image : draw.get()) {
                if (!has(idle, Shape.of(image))) {
                    still.add(image);
                }
            }
        } finally {
            for (int i = 0; i < before.length; i++) {
                numbers.get(i).set(before[i]);
            }
        }
    }

    /** What is drawn with {@code number} at {@code value} and the others full; null if the screen can't. */
    private List<Shape> drawn(int number, int value) {
        for (int i = 0; i < numbers.size(); i++) {
            numbers.get(i).set(i == number ? value : FULL);
        }
        try {
            List<Shape> shapes = new ArrayList<>();
            for (JsonElement image : draw.get()) {
                Shape shape = Shape.of(image);
                if (!shape.empty()) {
                    shapes.add(shape);
                }
            }
            return shapes;
        } catch (RuntimeException e) {
            return null; // a division by it, say
        }
    }

    /** Whether some image follows {@code number}, each of which is noted. */
    private boolean follow(int number, int count, List<Shape> full) {
        List<Shape> none = drawn(number, 0);
        List<Shape> one = drawn(number, 1);
        if (none == null || one == null) {
            return false;
        }
        for (int scale : SCALES) {
            List<Shape> quarter = drawn(number, scale / 4);
            List<Shape> half = drawn(number, scale / 2);
            List<Shape> most = drawn(number, scale);
            if (quarter == null || half == null || most == null) {
                continue;
            }
            boolean found = false;
            for (Shape shape : half) {
                if (has(none, shape)) {
                    continue; // always there
                }
                JsonObject bar = new JsonObject();
                bar.addProperty("texture", shape.texture());
                bar.addProperty("value", number);
                if (has(one, shape) && has(quarter, shape) && has(most, shape)) {
                    bar.add("full", edges(shape.at()));
                } else {
                    float[][] ends = ends(shape, quarter, most);
                    if (ends == null || !steady(number, scale, shape, ends)) {
                        continue;
                    }
                    int max = scale == FULL ? maximum(shape, number, count) : -1;
                    int of = scale;
                    if (max < 0) {
                        for (int value = 2 * scale; value <= LARGEST; value *= 2) {
                            Shape larger = at(number, value, shape, value(ends, (float) value / of));
                            if (larger == null) {
                                break;
                            }
                            ends = line(shape, scale / 2, larger, value);
                            of = value;
                        }
                    }
                    bar.add("empty", edges(ends[0]));
                    bar.add("full", edges(ends[1]));
                    bar.addProperty(max >= 0 ? "max" : "of", max >= 0 ? max : of);
                    for (Shape start : none) {
                        if (start.grownFrom(shape)) {
                            bar.addProperty("idle", true);
                            idle.add(start);
                        }
                    }
                }
                bars.add(bar);
                found = true;
            }
            if (found) {
                return true;
            }
        }
        return false;
    }

    /** Whether single bits of {@code number} each have an image of their own, which are noted. */
    private boolean switches(int number) {
        List<Shape> none = drawn(number, 0);
        if (none == null) {
            return false;
        }
        List<List<Shape>> lit = new ArrayList<>();
        for (int bit = 0; bit < 15; bit++) {
            List<Shape> shapes = drawn(number, 1 << bit);
            lit.add(shapes == null ? List.of() : shapes.stream().filter(shape -> !has(none, shape)).toList());
        }
        boolean found = false;
        for (int bit = 0; bit < lit.size(); bit++) {
            for (Shape shape : lit.get(bit)) {
                if (lit.stream().filter(other -> has(other, shape)).count() != 1) {
                    continue;
                }
                JsonObject bar = new JsonObject();
                bar.addProperty("texture", shape.texture());
                bar.addProperty("value", number);
                bar.addProperty("bit", bit);
                bar.add("full", edges(shape.at()));
                bars.add(bar);
                found = true;
            }
        }
        return found;
    }

    /** Whether the bar keeps to its line in between, as an animation wouldn't. */
    private boolean steady(int number, int scale, Shape half, float[][] ends) {
        for (int value : new int[] {scale * 3 / 8, scale * 5 / 8, scale * 3 / 4}) {
            if (at(number, value, half, value(ends, (float) value / scale)) == null) {
                return false;
            }
        }
        return true;
    }

    /** The bar with {@code number} at {@code value}, if it is about where it is {@code expected}. */
    private Shape at(int number, int value, Shape bar, float[] expected) {
        List<Shape> shapes = drawn(number, value);
        if (shapes == null) {
            return null;
        }
        for (Shape shape : shapes) {
            boolean near = shape.same(bar) || shape.grownFrom(bar);
            for (int i = 0; i < 4; i++) {
                near &= Math.abs(shape.at()[i] - expected[i]) <= 2 * SLACK;
            }
            if (near) {
                return shape;
            }
        }
        return null;
    }

    private static float[] value(float[][] ends, float part) {
        float[] at = new float[8];
        for (int i = 0; i < 8; i++) {
            at[i] = ends[0][i] + (ends[1][i] - ends[0][i]) * part;
        }
        return at;
    }

    /** The bar at 0 and at {@code late}, from how it is at two values. */
    private static float[][] line(Shape first, int early, Shape second, int late) {
        float[] empty = new float[8];
        for (int i = 0; i < 8; i++) {
            empty[i] = first.at()[i] - (second.at()[i] - first.at()[i]) * early / (late - early);
        }
        return new float[][] {empty, second.at()};
    }

    private static boolean has(List<Shape> shapes, Shape wanted) {
        return shapes.stream().anyMatch(wanted::same);
    }

    /** The edges of the bar that is {@code half} at a half, when empty and when full; null for no bar. */
    private static float[][] ends(Shape half, List<Shape> quarter, List<Shape> full) {
        for (Shape small : quarter) {
            if (!half.grownFrom(small)) {
                continue;
            }
            for (Shape large : full) {
                float early = half.size() - small.size();
                float late = large.size() - half.size();
                if (large.grownFrom(half) && early * late > 0 && Math.abs(2 * early - late) <= 2 * SLACK) {
                    return ends(half, large);
                }
            }
        }
        // One that is used up as the number grows isn't drawn at its end.
        for (Shape small : quarter) {
            float lost = small.size() - half.size();
            float left = half.grownFrom(small) ? Math.min(span(half, small), span(small, half)) : 0;
            if (lost > 0 && Math.abs(2 * lost - left) <= 2 * SLACK && full.stream().noneMatch(half::grownFrom)) {
                float[] empty = new float[8];
                float[] end = new float[8];
                for (int i = 0; i < 8; i++) {
                    float step = half.at()[i] - small.at()[i];
                    empty[i] = small.at()[i] - step;
                    end[i] = half.at()[i] + 2 * step;
                }
                return new float[][] {empty, end};
            }
        }
        return null;
    }

    private static float[][] ends(Shape half, Shape full) {
        return line(half, 1, full, 2);
    }

    /** How long {@code shape} is in the direction in which it differs from {@code other}. */
    private static float span(Shape shape, Shape other) {
        boolean across = shape.at()[0] != other.at()[0] || shape.at()[2] != other.at()[2];
        return across ? shape.at()[2] - shape.at()[0] : shape.at()[3] - shape.at()[1];
    }

    /** The number that halves the bar of {@code number} when doubled, or -1. */
    private int maximum(Shape half, int number, int count) {
        for (int other = 0; other < count; other++) {
            List<Shape> doubled = other == number ? null : drawn(other, 2 * FULL);
            if (doubled == null) {
                continue;
            }
            for (Shape shape : doubled) {
                if (shape.same(half) || shape.grownFrom(half) && Math.abs(shape.size() - half.size()) <= 1) {
                    return other;
                }
            }
        }
        return -1;
    }

    private static JsonArray edges(float[] at) {
        JsonArray out = new JsonArray();
        for (float value : at) {
            out.add(value);
        }
        return out;
    }
}
