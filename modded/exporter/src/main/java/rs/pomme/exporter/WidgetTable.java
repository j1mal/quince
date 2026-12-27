package rs.pomme.exporter;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.mojang.authlib.GameProfile;
import java.lang.reflect.Array;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.util.Collections;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import java.util.UUID;
import java.util.function.Consumer;
import java.util.function.Supplier;
import net.minecraft.core.BlockPos;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.inventory.Slot;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraftforge.common.util.FakePlayerFactory;

/**
 * The screens of LDLib's machines (GregTech). Both sides build such a screen's widgets in Java and the
 * server only ever sends what is in them, by their places in the tree. So the tree is written here:
 * each widget with its class, place, size, pictures and children in order. Everything is read by
 * reflection, field by field; a field of a kind that isn't known is left out.
 */
final class WidgetTable {
    private static final String GUI = "com.lowdragmc.lowdraglib.gui.";
    /** Screens are shallower than this. */
    private static final int DEPTH = 24;
    /** For recipe viewers and layout, or what the server sends anyway. */
    private static final Set<String> UNUSED = Set.of("ingredientIO", "XEIChance", "allowXEIIngredientOverMouse", "lastItem", "layout");
    /** What every widget row says for itself. */
    private static final Set<String> OWN = Set.of("class", "rect", "children");

    private final Consumer<String> warn;
    private final ServerLevel level;
    /** Pictures are shared by many widgets. */
    private final Map<JsonElement, Integer> pictures = new LinkedHashMap<>();
    private final Map<JsonElement, Integer> trees = new LinkedHashMap<>();
    /** Groups of widgets that appear more than once, such as the player's inventory. */
    private final Map<JsonElement, Integer> groups = new HashMap<>();
    private final JsonArray groupRows = new JsonArray();
    private final JsonObject parents = new JsonObject();
    private Class<?> widget;
    private Class<?> group;
    private Class<?> picture;

    WidgetTable(ServerLevel level, Consumer<String> warn) {
        this.level = level;
        this.warn = warn;
    }

    /** The table, or null in a pack without such machines. */
    JsonObject write(List<Export.BlockEntry> blocks) {
        Class<?> holder;
        Class<?> screened;
        Class<?> menu;
        try {
            holder = Class.forName("com.gregtechceu.gtceu.api.machine.IMachineBlockEntity");
            screened = Class.forName("com.gregtechceu.gtceu.api.machine.feature.IUIMachine");
            menu = Class.forName(GUI + "modular.ModularUIContainer");
            widget = Class.forName(GUI + "widget.Widget");
            group = Class.forName(GUI + "widget.WidgetGroup");
            picture = Class.forName(GUI + "texture.IGuiTexture");
        } catch (ClassNotFoundException e) {
            return null;
        }
        Player player = FakePlayerFactory.get(level, new GameProfile(new UUID(0, 1), "[Export]"));
        JsonObject names = new JsonObject();
        for (Export.BlockEntry entry : blocks) {
            if (!(entry.block() instanceof EntityBlock maker)) {
                continue;
            }
            try {
                BlockEntity made = maker.newBlockEntity(new BlockPos(0, level.getMaxBuildHeight() - 2, 0), entry.states().get(0));
                if (!holder.isInstance(made)) {
                    continue;
                }
                made.setLevel(level);
                Object machine = holder.getMethod("getMetaMachine").invoke(made);
                if (!screened.isInstance(machine)) {
                    continue;
                }
                Object screen = screened.getMethod("createUI", Player.class).invoke(machine, player);
                if (screen == null) {
                    continue;
                }
                screen.getClass().getMethod("initWidgets").invoke(screen);
                // The menu numbers the slots, in the order the widgets added them.
                menu.getConstructor(screen.getClass(), int.class).newInstance(screen, 1);
                JsonObject row = new JsonObject();
                row.addProperty("width", (int) screen.getClass().getMethod("getWidth").invoke(screen));
                row.addProperty("height", (int) screen.getClass().getMethod("getHeight").invoke(screen));
                row.add("root", widget(screen.getClass().getField("mainGroup").get(screen), 0));
                names.addProperty(entry.name(), trees.computeIfAbsent(row, tree -> trees.size()));
            } catch (Throwable e) {
                Throwable cause = e.getCause() == null ? e : e.getCause();
                warn.accept(entry.name() + ": screen: " + cause + at(cause));
            }
        }
        JsonObject table = new JsonObject();
        table.add("blocks", names);
        JsonObject usual = usual(trees.keySet());
        Map<JsonElement, Integer> times = new HashMap<>();
        trees.keySet().forEach(tree -> count(tree.getAsJsonObject().get("root"), times));
        JsonArray screens = new JsonArray();
        for (JsonElement tree : trees.keySet()) {
            JsonObject row = tree.getAsJsonObject().deepCopy();
            row.add("root", shorter(tree.getAsJsonObject().get("root"), usual, times));
            screens.add(row);
        }
        table.add("classes", parents);
        table.add("usual", usual);
        table.add("groups", groupRows);
        table.add("screens", screens);
        table.add("pictures", list(pictures));
        return table;
    }

    /** For each class the fields all its widgets have, where most of them have the same value. */
    private static JsonObject usual(Iterable<JsonElement> trees) {
        Map<String, Integer> widgets = new TreeMap<>();
        Map<String, Map<String, Map<JsonElement, Integer>>> values = new TreeMap<>();
        for (JsonElement tree : trees) {
            tally(tree.getAsJsonObject().getAsJsonObject("root"), widgets, values);
        }
        JsonObject usual = new JsonObject();
        values.forEach((kind, fields) -> {
            JsonObject row = new JsonObject();
            fields.forEach((field, found) -> {
                int all = found.values().stream().mapToInt(Integer::intValue).sum();
                Map.Entry<JsonElement, Integer> most = Collections.max(found.entrySet(), Map.Entry.comparingByValue());
                // A field some widget lacks can't be left out of another.
                if (all == widgets.get(kind) && most.getValue() * 2 > all) {
                    row.add(field, most.getKey());
                }
            });
            if (row.size() > 0) {
                usual.add(kind, row);
            }
        });
        return usual;
    }

    private static void tally(JsonObject row, Map<String, Integer> widgets, Map<String, Map<String, Map<JsonElement, Integer>>> values) {
        String kind = row.get("class").getAsString();
        widgets.merge(kind, 1, Integer::sum);
        for (Map.Entry<String, JsonElement> field : row.entrySet()) {
            if (!OWN.contains(field.getKey())) {
                values.computeIfAbsent(kind, key -> new TreeMap<>()).computeIfAbsent(field.getKey(), key -> new LinkedHashMap<>())
                        .merge(field.getValue(), 1, Integer::sum);
            }
        }
        for (JsonElement child : children(row)) {
            tally(child.getAsJsonObject(), widgets, values);
        }
    }

    private static JsonArray children(JsonObject row) {
        return row.has("children") ? row.getAsJsonArray("children") : new JsonArray();
    }

    /** How often each group of widgets appears. */
    private static void count(JsonElement tree, Map<JsonElement, Integer> times) {
        JsonArray children = children(tree.getAsJsonObject());
        if (!children.isEmpty()) {
            times.merge(tree, 1, Integer::sum);
            children.forEach(child -> count(child, times));
        }
    }

    /** The tree without its classes' usual values, each group that appears again as its number in `groups`. */
    private JsonElement shorter(JsonElement tree, JsonObject usual, Map<JsonElement, Integer> times) {
        boolean again = times.getOrDefault(tree, 0) > 1;
        if (again && groups.containsKey(tree)) {
            return new com.google.gson.JsonPrimitive(groups.get(tree));
        }
        JsonObject from = tree.getAsJsonObject();
        JsonObject known = usual.getAsJsonObject(from.get("class").getAsString());
        JsonObject row = new JsonObject();
        for (Map.Entry<String, JsonElement> field : from.entrySet()) {
            if (known == null || !field.getValue().equals(known.get(field.getKey()))) {
                row.add(field.getKey(), field.getValue());
            }
        }
        if (row.has("children")) {
            JsonArray children = new JsonArray();
            children(from).forEach(child -> children.add(shorter(child, usual, times)));
            row.add("children", children);
        }
        if (!again) {
            return row;
        }
        groups.put(tree, groupRows.size());
        groupRows.add(row);
        return new com.google.gson.JsonPrimitive(groups.get(tree));
    }

    private static String at(Throwable e) {
        return e.getStackTrace().length == 0 ? "" : " at " + e.getStackTrace()[0];
    }

    private static JsonArray list(Map<JsonElement, Integer> numbered) {
        JsonArray all = new JsonArray();
        numbered.keySet().forEach(all::add);
        return all;
    }

    private JsonObject widget(Object from, int depth) throws ReflectiveOperationException {
        JsonObject row = new JsonObject();
        row.addProperty("class", kind(from.getClass()));
        remember(from.getClass());
        Object place = widget.getMethod("getSelfPosition").invoke(from);
        Object size = widget.getMethod("getSize").invoke(from);
        JsonArray rect = new JsonArray();
        rect.add(number(place, "x"));
        rect.add(number(place, "y"));
        rect.add(number(size, "width"));
        rect.add(number(size, "height"));
        row.add("rect", rect);
        flag(row, "hidden", !(boolean) widget.getMethod("isVisible").invoke(from));
        flag(row, "inactive", !(boolean) widget.getMethod("isActive").invoke(from));
        flag(row, "client", (boolean) widget.getMethod("isClientSideWidget").invoke(from));
        JsonArray tips = new JsonArray();
        for (Object line : (List<?>) widget.getMethod("getTooltipTexts").invoke(from)) {
            tips.add(Component.Serializer.toJsonTree((Component) line));
        }
        if (!tips.isEmpty()) {
            row.add("tips", tips);
        }
        // The class's own fields, by their names: pictures, numbers and texts.
        for (Class<?> at = from.getClass(); at != null && at != Object.class; at = at.getSuperclass()) {
            for (Field field : at.getDeclaredFields()) {
                if (Modifier.isStatic(field.getModifiers()) || at == widget && !picture.isAssignableFrom(field.getType())) {
                    continue;
                }
                JsonElement value = UNUSED.contains(field.getName()) ? null : value(read(field, from), 0);
                if (value != null && !row.has(field.getName())) {
                    row.add(field.getName(), value);
                }
            }
        }
        fancy(row, from);
        if (group.isInstance(from) && depth < DEPTH) {
            JsonArray children = new JsonArray();
            for (Object child : (List<?>) group.getField("widgets").get(from)) {
                children.add(widget(child, depth + 1));
            }
            row.add("children", children);
        }
        return row;
    }

    /** What GregTech's own frame draws from things that are no widgets: tabs, side buttons and notes. */
    private void fancy(JsonObject row, Object from) throws ReflectiveOperationException {
        Object button = held(from, "configurator");
        if (button != null) {
            JsonObject side = shown(button, "getIcon", "getTooltips");
            // A switch has a picture for each state.
            for (String picture : List.of("base", "pressed")) {
                JsonElement value = value(held(button, picture), 0);
                if (value != null) {
                    side.add(picture, value);
                }
            }
            row.add("button", side);
        }
        JsonArray tabs = new JsonArray();
        Object main = held(from, "mainTab");
        if (main != null) {
            tabs.add(shown(main, "getTabIcon", "getTabTooltips"));
            for (Object tab : (List<?>) held(from, "subTabs")) {
                tabs.add(shown(tab, "getTabIcon", "getTabTooltips"));
            }
            row.add("tabs", tabs);
        }
        if (held(from, "tooltips") instanceof List<?> notes && !notes.isEmpty() && !group.isInstance(from)) {
            JsonArray all = new JsonArray();
            for (Object note : notes) {
                JsonObject one = shown(note, "getFancyTooltipIcon", "getFancyTooltip");
                flag(one, "hidden", !(boolean) call(note, "showFancyTooltip"));
                all.add(one);
            }
            row.add("notes", all);
        }
    }

    private JsonObject shown(Object of, String icon, String lines) throws ReflectiveOperationException {
        JsonObject row = new JsonObject();
        row.addProperty("class", kind(of.getClass()));
        JsonElement picture = value(call(of, icon), 0);
        if (picture != null) {
            row.add("icon", picture);
        }
        JsonArray tips = new JsonArray();
        for (Object line : (List<?>) call(of, lines)) {
            tips.add(Component.Serializer.toJsonTree((Component) line));
        }
        if (!tips.isEmpty()) {
            row.add("tips", tips);
        }
        return row;
    }

    /** The result of a method without parameters, wherever it is declared. */
    private static Object call(Object of, String name) throws ReflectiveOperationException {
        java.lang.reflect.Method method = of.getClass().getMethod(name);
        // The class itself may be hidden, such as a lambda's.
        method.setAccessible(true);
        return method.invoke(of);
    }

    /** What the field `name` holds; null if there is none. */
    private static Object held(Object of, String name) {
        for (Class<?> at = of.getClass(); at != null && at != Object.class; at = at.getSuperclass()) {
            for (Field field : at.getDeclaredFields()) {
                if (field.getName().equals(name) && !Modifier.isStatic(field.getModifiers())) {
                    return read(field, of);
                }
            }
        }
        return null;
    }

    /** What the class is made from, nearest first: how it reads its messages. */
    private void remember(Class<?> of) {
        String name = kind(of);
        if (!parents.has(name)) {
            JsonArray all = new JsonArray();
            for (Class<?> at = of; at != null && at != widget; at = at.getSuperclass()) {
                if (!at.isAnonymousClass() && !at.isSynthetic()) {
                    all.add(at.getName());
                }
            }
            parents.add(name, all);
        }
    }

    /** The class's name; of one without a name its parent's. */
    private static String kind(Class<?> of) {
        while (of.isAnonymousClass() || of.isSynthetic()) {
            of = of.getSuperclass();
        }
        String name = of.getName();
        return name.substring(name.lastIndexOf('.') + 1);
    }

    private static void flag(JsonObject row, String name, boolean set) {
        if (set) {
            row.addProperty(name, true);
        }
    }

    private static int number(Object of, String name) throws ReflectiveOperationException {
        Field field = of.getClass().getField(name);
        return field.getInt(of);
    }

    private static Object read(Field field, Object from) {
        try {
            field.setAccessible(true);
            return field.get(from);
        } catch (ReflectiveOperationException | RuntimeException e) {
            return null;
        }
    }

    /** What a screen is drawn from: numbers, names, texts, slots and pictures. */
    private JsonElement value(Object of, int depth) {
        if (of instanceof Boolean flag) {
            return flag ? new com.google.gson.JsonPrimitive(true) : null;
        }
        if (of instanceof Number number) {
            // What JSON has no word for is left out too.
            return number.doubleValue() == 0 || !Double.isFinite(number.doubleValue()) ? null : new com.google.gson.JsonPrimitive(number);
        }
        if (of instanceof String || of instanceof ResourceLocation || of instanceof Enum<?>) {
            return new com.google.gson.JsonPrimitive(of.toString());
        }
        if (of instanceof Component text) {
            return Component.Serializer.toJsonTree(text);
        }
        if (of instanceof ItemStack stack) {
            return new com.google.gson.JsonPrimitive(net.minecraft.core.registries.BuiltInRegistries.ITEM.getKey(stack.getItem()).toString());
        }
        if (of instanceof Slot slot) {
            JsonObject row = new JsonObject();
            row.addProperty("index", slot.index);
            row.addProperty("place", slot.getSlotIndex());
            row.addProperty("x", slot.x);
            row.addProperty("y", slot.y);
            return row;
        }
        if (picture.isInstance(of) && depth < DEPTH) {
            JsonObject row = picture(of, depth);
            return row == null ? null : new com.google.gson.JsonPrimitive(pictures.computeIfAbsent(row, known -> pictures.size()));
        }
        if (of != null && of.getClass().getName().equals("com.lowdragmc.lowdraglib.utils.Size")) {
            try {
                JsonArray size = new JsonArray();
                size.add(number(of, "width"));
                size.add(number(of, "height"));
                return size;
            } catch (ReflectiveOperationException e) {
                return null;
            }
        }
        if (of != null && of.getClass().isArray() && !of.getClass().getComponentType().isPrimitive()) {
            JsonArray all = new JsonArray();
            for (int i = 0; i < Array.getLength(of); i++) {
                JsonElement one = value(Array.get(of, i), depth + 1);
                if (one != null) {
                    all.add(one);
                }
            }
            return all;
        }
        return null;
    }

    private JsonObject picture(Object of, int depth) {
        JsonObject row = new JsonObject();
        row.addProperty("class", kind(of.getClass()));
        for (Class<?> at = of.getClass(); at != null && at != Object.class; at = at.getSuperclass()) {
            for (Field field : at.getDeclaredFields()) {
                if (Modifier.isStatic(field.getModifiers())) {
                    continue;
                }
                Object held = read(field, of);
                // A picture chosen while drawing: the one of a new machine.
                if (held instanceof Supplier<?> supplier) {
                    try {
                        held = supplier.get();
                    } catch (RuntimeException | LinkageError e) {
                        continue;
                    }
                }
                JsonElement value = value(held, depth + 1);
                if (value != null && !row.has(field.getName())) {
                    row.add(field.getName(), value);
                }
            }
        }
        return row;
    }
}
