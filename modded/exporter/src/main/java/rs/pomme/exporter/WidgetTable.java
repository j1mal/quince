package rs.pomme.exporter;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.mojang.authlib.GameProfile;
import java.lang.reflect.Array;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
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

    private final Consumer<String> warn;
    private final ServerLevel level;
    /** Pictures are shared by many widgets. */
    private final Map<JsonElement, Integer> pictures = new LinkedHashMap<>();
    private final Map<JsonElement, Integer> trees = new LinkedHashMap<>();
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
        try {
            holder = Class.forName("com.gregtechceu.gtceu.api.machine.IMachineBlockEntity");
            screened = Class.forName("com.gregtechceu.gtceu.api.machine.feature.IUIMachine");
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
        table.add("screens", list(trees));
        table.add("pictures", list(pictures));
        return table;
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
                JsonElement value = value(read(field, from), 0);
                if (value != null && !row.has(field.getName())) {
                    row.add(field.getName(), value);
                }
            }
        }
        if (group.isInstance(from) && depth < DEPTH) {
            JsonArray children = new JsonArray();
            for (Object child : (List<?>) group.getField("widgets").get(from)) {
                children.add(widget(child, depth + 1));
            }
            row.add("children", children);
        }
        return row;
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
            return number.doubleValue() == 0 ? null : new com.google.gson.JsonPrimitive(number);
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
