package rs.pomme.exporter;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.mojang.authlib.GameProfile;
import java.lang.reflect.Array;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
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
    /** The cover whose screen is being read. */
    private Object owner;
    /** The machine whose screen is being read. */
    private Object machine;
    private JsonObject resources;
    private final ServerLevel level;
    /** Pictures are shared by many widgets. */
    private final Map<JsonElement, Integer> pictures = new LinkedHashMap<>();
    private final Map<JsonElement, Integer> trees = new LinkedHashMap<>();
    /** Groups of widgets that appear more than once, such as the player's inventory. */
    private final Map<JsonElement, Integer> groups = new HashMap<>();
    private final JsonArray groupRows = new JsonArray();
    private final JsonObject parents = new JsonObject();
    /** What the server doesn't know of a picture: the text that is only looked up on a client. */
    private final Map<Object, JsonElement> texts = new java.util.IdentityHashMap<>();
    /** The buttons that lead to the page before. */
    private final Set<Object> backs = Collections.newSetFromMap(new java.util.IdentityHashMap<>());
    /** Buttons and labels for the side a machine puts out at. */
    private final Map<Object, JsonObject> outputs = new java.util.IdentityHashMap<>();
    /** The groups that buttons put in another's place, by their page, and such a button for each; null where none is looked for. */
    private Map<Object, Integer> turns;
    private final Map<Object, java.util.function.Consumer<Object>> turners = new java.util.IdentityHashMap<>();
    private Class<?> widget;
    private Class<?> group;
    private Class<?> picture;
    /** The handler of the filter in what is being read. */
    private Object filters;
    /** The machine that is being read. */
    private ItemStack pictured;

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
        JsonArray itemPipes = new JsonArray();
        // Any machine will do for covers, but one that stores energy is best: a detector's screen asks for it.
        Object coverable = null;
        BlockEntity on = null;
        boolean powered = false;
        for (Export.BlockEntry entry : blocks) {
            if (!(entry.block() instanceof EntityBlock maker)) {
                continue;
            }
            try {
                BlockEntity made = maker.newBlockEntity(new BlockPos(0, level.getMaxBuildHeight() - 2, 0), entry.states().get(0));
                if (made != null && kind(made.getClass()).equals("ItemPipeBlockEntity")) {
                    itemPipes.add(entry.name());
                }
                if (!holder.isInstance(made)) {
                    continue;
                }
                made.setLevel(level);
                Object machine = holder.getMethod("getMetaMachine").invoke(made);
                if (!screened.isInstance(machine)) {
                    continue;
                }
                pictured = new ItemStack(entry.block());
                this.machine = machine;
                Object screen = screened.getMethod("createUI", Player.class).invoke(machine, player);
                if (screen == null) {
                    continue;
                }
                names.addProperty(entry.name(), filtered(machine, screen, player, menu, entry.name(),
                        () -> screened.getMethod("createUI", Player.class).invoke(machine, player)));
                if (coverable == null || !powered) {
                    Object covers = machine.getClass().getMethod("getCoverContainer").invoke(machine);
                    powered = powered(made);
                    if (coverable == null || powered) {
                        coverable = covers;
                        on = made;
                    }
                }
            } catch (Throwable e) {
                Throwable cause = e.getCause() == null ? e : e.getCause();
                warn.accept(entry.name() + ": screen: " + cause + at(cause));
            }
        }
        pictured = null;
        this.machine = null;
        JsonObject table = new JsonObject();
        table.add("blocks", names);
        table.add("item_pipes", itemPipes);
        if (coverable != null) {
            // Some covers look for their machine in the world. It is only written there, high up, for as long as this
            // takes: nothing around it is told and nothing is saved.
            BlockPos at = on.getBlockPos();
            net.minecraft.world.level.chunk.LevelChunk chunk = level.getChunkAt(at);
            net.minecraft.world.level.chunk.LevelChunkSection section = chunk.getSection(chunk.getSectionIndex(at.getY()));
            Map<BlockPos, BlockEntity> placed = chunk.getBlockEntities();
            BlockEntity before = placed.put(at, on);
            net.minecraft.world.level.block.state.BlockState was =
                    section.setBlockState(at.getX() & 15, at.getY() & 15, at.getZ() & 15, on.getBlockState(), false);
            try {
                table.add("covers", covers(coverable, player, menu));
            } finally {
                section.setBlockState(at.getX() & 15, at.getY() & 15, at.getZ() & 15, was, false);
                if (before == null) {
                    placed.remove(on.getBlockPos());
                } else {
                    placed.put(on.getBlockPos(), before);
                }
            }
        }
        table.add("items", items(player, menu));
        JsonObject usual = usual(trees.keySet());
        Map<JsonElement, Integer> times = new HashMap<>();
        trees.keySet().forEach(tree -> roots(tree).forEach(root -> count(root, times)));
        JsonArray screens = new JsonArray();
        for (JsonElement tree : trees.keySet()) {
            JsonObject row = tree.getAsJsonObject().deepCopy();
            row.add("root", shorter(tree.getAsJsonObject().get("root"), usual, times));
            if (row.has("pages")) {
                JsonArray pages = new JsonArray();
                row.getAsJsonArray("pages").forEach(page -> pages.add(shorter(page, usual, times)));
                row.add("pages", pages);
            }
            screens.add(row);
        }
        table.add("classes", parents);
        table.add("usual", usual);
        table.add("groups", groupRows);
        table.add("screens", screens);
        table.add("pictures", list(pictures));
        return table;
    }

    private interface Maker {
        Object make() throws ReflectiveOperationException;
    }

    /**
     * The screen of a machine or cover, and with it the same with each filter that fits in it: a filter brings its own
     * controls.
     */
    private int filtered(Object owner, Object screen, Player player, Class<?> menu, String name, Maker maker)
            throws ReflectiveOperationException {
        Object handler = null;
        for (Class<?> at = owner.getClass(); at != null && handler == null; at = at.getSuperclass()) {
            for (Field field : at.getDeclaredFields()) {
                if (field.getType().getSimpleName().equals("FilterHandler")) {
                    handler = read(field, owner);
                }
            }
        }
        if (handler == null) {
            return screen(screen, player, menu, name, null);
        }
        filters = handler;
        try {
            JsonArray with = new JsonArray();
            Object slot = slotOf(handler);
            java.lang.reflect.Method put = slot.getClass().getMethod("setStackInSlot", int.class, ItemStack.class);
            java.lang.reflect.Method fits = null;
            java.lang.reflect.Method changed = null;
            for (Class<?> at = handler.getClass(); at != null; at = at.getSuperclass()) {
                for (java.lang.reflect.Method method : at.getDeclaredMethods()) {
                    fits = method.getName().equals("canInsertFilterItem") ? method : fits;
                    changed = method.getName().equals("updateFilter") ? method : changed;
                }
            }
            if (fits == null || changed == null) {
                warn.accept(name + ": filters: unknown");
                return screen(screen, player, menu, name, null);
            }
            fits.setAccessible(true);
            changed.setAccessible(true);
            for (net.minecraft.world.item.Item item : net.minecraft.core.registries.BuiltInRegistries.ITEM) {
                ItemStack stack = item.getDefaultInstance();
                if (!(boolean) fits.invoke(handler, stack)) {
                    continue;
                }
                try {
                    put.invoke(slot, 0, stack);
                    changed.invoke(handler);
                    with.add(screen(maker.make(), player, menu, name, null));
                } catch (ReflectiveOperationException | RuntimeException | LinkageError e) {
                    Throwable cause = e.getCause() == null ? e : e.getCause();
                    warn.accept(name + ": with " + item + ": " + cause + at(cause));
                }
            }
            put.invoke(slot, 0, ItemStack.EMPTY);
            changed.invoke(handler);
            int plain = screen(maker.make(), player, menu, name, null);
            // One that isn't on this screen changes nothing.
            return with.contains(new com.google.gson.JsonPrimitive(plain)) ? plain : screen(maker.make(), player, menu, name, with);
        } finally {
            filters = null;
        }
    }

    /** Where a filter goes, as its handler alone knows it. */
    private static Object slotOf(Object handler) throws ReflectiveOperationException {
        for (Class<?> at = handler.getClass(); at != null; at = at.getSuperclass()) {
            for (java.lang.reflect.Method method : at.getDeclaredMethods()) {
                if (method.getName().equals("getFilterSlot") && method.getParameterCount() == 0) {
                    method.setAccessible(true);
                    return method.invoke(handler);
                }
            }
        }
        throw new NoSuchMethodException("getFilterSlot");
    }

    /** What is different while a selector shows each of its values: widgets, by the children that lead to them. */
    private void choices(Object from, JsonObject row, Object main) throws ReflectiveOperationException {
        if (held(from, "values") instanceof List<?> values && held(from, "onChanged") != null && values.size() <= 64
                && held(from, "selected") instanceof Integer now && now >= 0 && now < values.size()) {
            java.lang.reflect.Method choose = null;
            for (java.lang.reflect.Method method : from.getClass().getMethods()) {
                choose = method.getName().equals("setSelected") && method.getParameterCount() == 1 ? method : choose;
            }
            if (choose != null) {
                List<Map<JsonArray, Boolean>> seen = new ArrayList<>();
                List<Map<JsonArray, JsonElement>> limits = new ArrayList<>();
                // What the screen is made with can be otherwise than with any value.
                Map<JsonArray, Boolean> made = new LinkedHashMap<>();
                seen(main, new JsonArray(), made, new LinkedHashMap<>());
                try {
                    for (Object value : values) {
                        choose.invoke(from, value);
                        Map<JsonArray, Boolean> all = new LinkedHashMap<>();
                        Map<JsonArray, JsonElement> hints = new LinkedHashMap<>();
                        seen(main, new JsonArray(), all, hints);
                        seen.add(all);
                        limits.add(hints);
                    }
                } finally {
                    choose.invoke(from, values.get(now));
                }
                JsonArray shows = new JsonArray();
                for (int i = 0; i < seen.size(); i++) {
                    Map<JsonArray, Boolean> all = seen.get(i);
                    JsonObject one = new JsonObject();
                    // Only a client gives its button these tips.
                    if (call(values.get(i), "getTooltip") instanceof String tip) {
                        one.addProperty("tips", tip);
                    }
                    for (String name : List.of("show", "hide")) {
                        JsonArray paths = new JsonArray();
                        all.forEach((path, visible) -> {
                            boolean changes = !visible.equals(made.getOrDefault(path, visible))
                                    || seen.stream().anyMatch(other -> !visible.equals(other.get(path)));
                            if (changes && visible == name.equals("show")) {
                                paths.add(path);
                            }
                        });
                        one.add(name, paths);
                    }
                    // What may be written in a field then.
                    JsonArray fields = new JsonArray();
                    limits.get(i).forEach((path, hint) -> {
                        if (limits.stream().anyMatch(other -> !hint.equals(other.get(path)))) {
                            JsonObject field = new JsonObject();
                            field.add("field", path);
                            field.add("hover", hint);
                            fields.add(field);
                        }
                    });
                    if (!fields.isEmpty()) {
                        one.add("limits", fields);
                    }
                    shows.add(one);
                }
                row.add("shows", shows);
                if (values.get(0).getClass().getSimpleName().equals("DistributionMode")) {
                    beside(main, row);
                }
            }
        }
        if (group.isInstance(from) && row.has("children")) {
            List<?> inside = (List<?>) group.getField("widgets").get(from);
            JsonArray rows = row.getAsJsonArray("children");
            for (int i = 0; i < inside.size() && i < rows.size(); i++) {
                choices(inside.get(i), rows.get(i).getAsJsonObject(), main);
            }
        }
    }

    /**
     * The pictures that a cover changes with one of its synced fields, by each value of it. Only a client does so by
     * itself, in `updateUI`.
     */
    private void fields(Object main, JsonObject root) throws ReflectiveOperationException {
        java.lang.reflect.Method update = null;
        for (Class<?> at = owner.getClass(); at != null && update == null; at = at.getSuperclass()) {
            for (java.lang.reflect.Method method : at.getDeclaredMethods()) {
                update = method.getName().equals("updateUI") && method.getParameterCount() == 0 ? method : update;
            }
        }
        if (update == null) {
            return;
        }
        update.setAccessible(true);
        List<String> synced = SyncTable.fields(call(owner, "getSyncStorage"));
        for (Class<?> at = owner.getClass(); at != null; at = at.getSuperclass()) {
            for (Field field : at.getDeclaredFields()) {
                int number = synced.indexOf(field.getName());
                if (number < 0 || !field.getType().isEnum() || Modifier.isStatic(field.getModifiers())) {
                    continue;
                }
                field.setAccessible(true);
                Object before = field.get(owner);
                Object[] values = java.util.Arrays.copyOf(field.getType().getEnumConstants(), field.getType().getEnumConstants().length + 1);
                List<Map<JsonArray, JsonElement>> seen = new ArrayList<>();
                try {
                    // The last is none.
                    for (Object value : values) {
                        field.set(owner, value);
                        update.invoke(owner);
                        Map<JsonArray, JsonElement> all = new LinkedHashMap<>();
                        backgrounds(main, new JsonArray(), all);
                        seen.add(all);
                    }
                } finally {
                    field.set(owner, before);
                    update.invoke(owner);
                }
                for (JsonArray path : seen.get(0).keySet()) {
                    JsonArray looks = new JsonArray();
                    seen.forEach(all -> looks.add(all.get(path)));
                    if (new HashSet<>(looks.asList()).size() < 2) {
                        continue;
                    }
                    JsonObject row = root;
                    for (JsonElement step : path) {
                        row = row.getAsJsonArray("children").get(step.getAsInt()).getAsJsonObject();
                    }
                    JsonArray names = new JsonArray();
                    for (Object value : field.getType().getEnumConstants()) {
                        names.add(name(value));
                    }
                    JsonObject by = new JsonObject();
                    by.addProperty("field", number);
                    by.add("names", names);
                    by.add("looks", looks);
                    row.add("by", by);
                }
            }
        }
    }

    private void backgrounds(Object from, JsonArray path, Map<JsonArray, JsonElement> all) throws ReflectiveOperationException {
        JsonElement look = value(held(from, "backgroundTexture"), 0);
        all.put(path, look == null ? com.google.gson.JsonNull.INSTANCE : look);
        if (group.isInstance(from) && path.size() < DEPTH) {
            int number = 0;
            for (Object child : (List<?>) group.getField("widgets").get(from)) {
                JsonArray below = path.deepCopy();
                below.add(number++);
                backgrounds(child, below, all);
            }
        }
    }

    /** What a prospector may find in the ground, by the name its messages have: what it is called, its colour and picture. */
    private JsonObject resources() throws ReflectiveOperationException {
        if (resources != null) {
            return resources;
        }
        Class<?> mode = Class.forName("com.gregtechceu.gtceu.api.gui.misc.ProspectorMode");
        Object ores = mode.getField("ORE").get(null);
        Object bedrock = mode.getField("BEDROCK_ORE").get(null);
        java.lang.reflect.Constructor<?> found = Class.forName(mode.getName() + "$OreInfo").getConstructors()[0];
        Map<String, Object> materials = new java.util.HashMap<>();
        Set<String> names = new java.util.LinkedHashSet<>();
        Object manager = Class.forName("com.gregtechceu.gtceu.api.GTCEuAPI").getField("materialManager").get(null);
        Class<?> keys = Class.forName("com.gregtechceu.gtceu.api.data.chemical.material.properties.PropertyKey");
        Object ore = keys.getField("ORE").get(null);
        for (Object material : (Iterable<?>) call(manager, "getRegisteredMaterials")) {
            if ((boolean) material.getClass().getMethod("hasProperty", keys).invoke(material, ore)) {
                names.add("material_" + material);
                materials.put("material_" + material, material);
            }
        }
        for (net.minecraft.world.level.block.Block block : net.minecraft.core.registries.BuiltInRegistries.BLOCK) {
            String name = net.minecraft.core.registries.BuiltInRegistries.BLOCK.getKey(block).toString();
            if (!name.startsWith("gtceu:") && block.defaultBlockState().is(net.minecraftforge.common.Tags.Blocks.ORES)) {
                names.add(name);
            }
        }
        JsonObject all = new JsonObject();
        for (String name : names) {
            JsonObject row = new JsonObject();
            row.addProperty("name", (String) mode.getMethod("getDescriptionId", Object.class).invoke(ores, name));
            row.addProperty("color", (int) mode.getMethod("getItemColor", Object.class).invoke(ores, name));
            JsonElement icon = value(mode.getMethod("getItemIcon", Object.class).invoke(ores, name), 0);
            if (icon != null) {
                row.add("icon", icon);
            }
            // Below the bedrock the same ore has another picture, by the mod's settings.
            if (materials.containsKey(name)) {
                Object info = found.newInstance(materials.get(name), 1, 1, 1);
                JsonElement below = value(mode.getMethod("getItemIcon", Object.class).invoke(bedrock, info), 0);
                if (below != null) {
                    row.add("bedrock_icon", below);
                }
            }
            all.add(name, row);
        }
        resources = all;
        return all;
    }

    /** A conveyor's switch says which way it goes, but a server leaves the way out of its words. */
    private static void modes(JsonObject row) throws ReflectiveOperationException {
        String mode = "cover.conveyor.mode";
        if (row.has("tips") && row.get("tips").toString().equals("[{\"translate\":\"" + mode + "\"}]")) {
            Class<?> ways = Class.forName("com.gregtechceu.gtceu.api.capability.recipe.IO");
            for (String way : List.of("OUT", "IN")) {
                JsonObject word = new JsonObject();
                word.addProperty("translate", (String) ways.getField("tooltip").get(ways.getField(way).get(null)));
                JsonArray with = new JsonArray();
                with.add(word);
                JsonObject line = new JsonObject();
                line.addProperty("translate", mode);
                line.add("with", with);
                JsonArray tips = new JsonArray();
                tips.add(line);
                row.add(way.equals("IN") ? "tips_on" : "tips", tips);
            }
        }
        if (row.has("children")) {
            for (JsonElement child : row.getAsJsonArray("children")) {
                modes(child.getAsJsonObject());
            }
        }
    }

    /** The way items are handed out only matters to pipes: which switch says on what side of the cover one must be. */
    private void beside(Object main, JsonObject row) throws ReflectiveOperationException {
        Map<JsonArray, Boolean> all = new LinkedHashMap<>();
        seen(main, new JsonArray(), all, new LinkedHashMap<>());
        for (JsonArray path : all.keySet()) {
            Object at = main;
            for (JsonElement step : path) {
                at = ((List<?>) group.getField("widgets").get(at)).get(step.getAsInt());
            }
            if (kind(at.getClass()).equals("SwitchWidget")) {
                row.add("beside_pipe", path);
                return;
            }
        }
    }

    private void seen(Object from, JsonArray path, Map<JsonArray, Boolean> all, Map<JsonArray, JsonElement> hints)
            throws ReflectiveOperationException {
        all.put(path, (boolean) widget.getMethod("isVisible").invoke(from));
        if (held(from, "hover") instanceof Component hint) {
            hints.put(path, Component.Serializer.toJsonTree(hint));
        }
        if (group.isInstance(from) && path.size() < DEPTH) {
            int number = 0;
            for (Object child : (List<?>) group.getField("widgets").get(from)) {
                JsonArray below = path.deepCopy();
                below.add(number++);
                seen(child, below, all, hints);
            }
        }
    }

    /** The screen, laid out as when it opens, as its number in the table. `with` are the same with a filter in it. */
    private int screen(Object screen, Player player, Class<?> menu, String name, JsonArray with) throws ReflectiveOperationException {
        texts.clear();
        backs.clear();
        outputs.clear();
        turns = null;
        turners.clear();
        screen.getClass().getMethod("initWidgets").invoke(screen);
        // The menu numbers the slots, in the order the widgets added them.
        menu.getConstructor(screen.getClass(), int.class).newInstance(screen, 1);
        JsonObject row = new JsonObject();
        row.addProperty("width", (int) screen.getClass().getMethod("getWidth").invoke(screen));
        row.addProperty("height", (int) screen.getClass().getMethod("getHeight").invoke(screen));
        Object main = screen.getClass().getField("mainGroup").get(screen);
        // A frame with tabs has pages of its own.
        List<?> first = (List<?>) group.getField("widgets").get(main);
        if (first.isEmpty() || held(first.get(0), "sideTabsWidget") == null) {
            turns = new java.util.IdentityHashMap<>();
        }
        JsonObject root = widget(main, 0);
        try {
            if (owner != null) {
                fields(main, root);
                modes(root);
            }
            choices(main, root, main);
        } catch (ReflectiveOperationException | RuntimeException | LinkageError e) {
            Throwable cause = e.getCause() == null ? e : e.getCause();
            warn.accept(name + ": choices: " + cause + at(cause));
        }
        row.add("root", root);
        if (with != null && !with.isEmpty()) {
            row.add("with", with);
        }
        JsonArray pages = turns == null ? pages(main, name) : swapped(main);
        if (!pages.isEmpty()) {
            row.add("pages", pages);
        }
        return trees.computeIfAbsent(row, tree -> trees.size());
    }

    /** Whether the machine has energy that a cover can read. */
    private static boolean powered(BlockEntity made) {
        try {
            Class<?> all = Class.forName("com.gregtechceu.gtceu.api.capability.forge.GTCapability");
            Object energy = all.getField("CAPABILITY_ENERGY_INFO_PROVIDER").get(null);
            return made.getCapability((net.minecraftforge.common.capabilities.Capability<?>) energy, null).isPresent();
        } catch (ReflectiveOperationException | LinkageError e) {
            return false;
        }
    }

    /** The screens of GregTech's covers, by their names, as each is on some machine. */
    private JsonObject covers(Object coverable, Player player, Class<?> menu) {
        JsonObject names = new JsonObject();
        try {
            Object all = Class.forName("com.gregtechceu.gtceu.api.registry.GTRegistries").getField("COVERS").get(null);
            Class<?> screened = Class.forName("com.gregtechceu.gtceu.api.cover.IUICover");
            Class<?> held = Class.forName("com.gregtechceu.gtceu.api.capability.ICoverable");
            for (Object definition : (Iterable<?>) all) {
                String name = String.valueOf(call(definition, "getId"));
                try {
                    Object cover = definition.getClass().getMethod("createCoverBehavior", held, net.minecraft.core.Direction.class)
                            .invoke(definition, coverable, net.minecraft.core.Direction.UP);
                    if (!screened.isInstance(cover)) {
                        continue;
                    }
                    // A filter's screen is made from its item, of the same name.
                    ItemStack own = new ItemStack(net.minecraft.core.registries.BuiltInRegistries.ITEM.get(new ResourceLocation(name)));
                    if (!own.isEmpty()) {
                        Field item = Class.forName("com.gregtechceu.gtceu.api.cover.CoverBehavior").getDeclaredField("attachItem");
                        item.setAccessible(true);
                        item.set(cover, own);
                    }
                    Object screen = screened.getMethod("createUI", Player.class).invoke(cover, player);
                    owner = cover;
                    names.addProperty(name, filtered(cover, screen, player, menu, name,
                            () -> screened.getMethod("createUI", Player.class).invoke(cover, player)));
                } catch (Throwable e) {
                    Throwable cause = e.getCause() == null ? e : e.getCause();
                    warn.accept(name + ": screen: " + cause + at(cause));
                } finally {
                    owner = null;
                }
            }
        } catch (ReflectiveOperationException | LinkageError e) {
            warn.accept("covers: " + e);
        }
        return names;
    }

    /** The screens of items that open one in the hand, by their names. */
    private JsonObject items(Player player, Class<?> menu) {
        JsonObject names = new JsonObject();
        net.minecraft.world.InteractionHand hand = net.minecraft.world.InteractionHand.MAIN_HAND;
        // Tools open theirs for a player who sneaks.
        player.setShiftKeyDown(true);
        try {
            Class<?> screened = Class.forName(GUI + "modular.IUIHolder$ItemUI");
            Class<?> holder = Class.forName(GUI + "factory.HeldItemUIFactory$HeldItemHolder");
            for (net.minecraft.world.item.Item item : net.minecraft.core.registries.BuiltInRegistries.ITEM) {
                if (!screened.isInstance(item)) {
                    continue;
                }
                String name = net.minecraft.core.registries.BuiltInRegistries.ITEM.getKey(item).toString();
                try {
                    player.setItemInHand(hand, item.getDefaultInstance());
                    Object held = holder.getConstructor(Player.class, net.minecraft.world.InteractionHand.class)
                            .newInstance(player, hand);
                    Object screen = screened.getMethod("createUI", Player.class, holder).invoke(item, player, held);
                    Object main = screen == null ? null : screen.getClass().getField("mainGroup").get(screen);
                    if (main != null && !((List<?>) group.getField("widgets").get(main)).isEmpty()) {
                        names.addProperty(name, screen(screen, player, menu, name, null));
                    }
                } catch (Throwable e) {
                    Throwable cause = e.getCause() == null ? e : e.getCause();
                    warn.accept(name + ": screen: " + cause + at(cause));
                }
            }
        } catch (ReflectiveOperationException | LinkageError e) {
            warn.accept("screens of items: " + e);
        } finally {
            player.setItemInHand(hand, ItemStack.EMPTY);
            player.setShiftKeyDown(false);
        }
        return names;
    }

    /** The trees of a screen: its first page's, then those behind its tabs. */
    private static JsonArray roots(JsonElement tree) {
        JsonArray all = new JsonArray();
        all.add(tree.getAsJsonObject().get("root"));
        if (tree.getAsJsonObject().has("pages")) {
            all.addAll(tree.getAsJsonObject().getAsJsonArray("pages"));
        }
        return all;
    }

    /** The whole screen as it is behind each side tab, in their order; the frame is turned back to the first. */
    private JsonArray pages(Object main, String name) throws ReflectiveOperationException {
        JsonArray pages = new JsonArray();
        List<?> inside = (List<?>) group.getField("widgets").get(main);
        Object frame = inside.isEmpty() ? null : inside.get(0);
        if (frame == null || held(frame, "sideTabsWidget") == null) {
            return pages;
        }
        java.lang.reflect.Method turn = null;
        for (Class<?> at = frame.getClass(); at != null && turn == null; at = at.getSuperclass()) {
            for (java.lang.reflect.Method method : at.getDeclaredMethods()) {
                if (method.getName().equals("navigate") && method.getParameterCount() == 1) {
                    turn = method;
                }
            }
        }
        if (turn == null) {
            return pages;
        }
        turn.setAccessible(true);
        try {
            for (Object tab : List.copyOf((List<?>) held(held(frame, "sideTabsWidget"), "subTabs"))) {
                turn.invoke(frame, tab);
                pages.add(widget(main, 0));
            }
        } catch (ReflectiveOperationException | RuntimeException | LinkageError e) {
            // A page's number is its place, so those after it are left out too.
            Throwable cause = e.getCause() == null ? e : e.getCause();
            warn.accept(name + ": page " + pages.size() + ": " + cause + at(cause));
        }
        return pages;
    }

    /** The whole screen after each button that puts one group in the place of another; it is turned back to the first. */
    private JsonArray swapped(Object main) throws ReflectiveOperationException {
        JsonArray pages = new JsonArray();
        for (int number = 1; number < turns.size(); number++) {
            turner(number).accept(null);
            pages.add(widget(main, 0));
        }
        if (!pages.isEmpty() && turner(0) != null) {
            turner(0).accept(null);
        }
        return pages;
    }

    private java.util.function.Consumer<Object> turner(int page) {
        for (Map.Entry<Object, Integer> turn : turns.entrySet()) {
            if (turn.getValue() == page) {
                return turners.get(turn.getKey());
            }
        }
        return null;
    }

    /** The page that a button turns to: what it does knows two groups, the one that holds the page and the next page. */
    @SuppressWarnings("unchecked")
    private Integer turn(Object button) throws ReflectiveOperationException {
        if (turns == null || !(held(button, "onPressCallback") instanceof java.util.function.Consumer<?> press)) {
            return null;
        }
        Field[] known = press.getClass().getDeclaredFields();
        if (known.length != 2 || known[0].getType() != group || known[1].getType() != group) {
            return null;
        }
        Object holder = read(known[0], press);
        Object next = read(known[1], press);
        List<?> now = holder == null || next == null ? List.of() : (List<?>) group.getField("widgets").get(holder);
        if (now.size() != 1 || now.get(0) != held(button, "parent") || turns.size() >= 16) {
            return null;
        }
        if (turns.isEmpty()) {
            turns.put(now.get(0), 0);
        }
        if (!turns.containsKey(next)) {
            turns.put(next, turns.size());
        }
        turners.putIfAbsent(next, (java.util.function.Consumer<Object>) press);
        return turns.get(next);
    }

    /** For each class the fields all its widgets have, where most of them have the same value. */
    private static JsonObject usual(Iterable<JsonElement> trees) {
        Map<String, Integer> widgets = new TreeMap<>();
        Map<String, Map<String, Map<JsonElement, Integer>>> values = new TreeMap<>();
        for (JsonElement tree : trees) {
            roots(tree).forEach(root -> tally(root.getAsJsonObject(), widgets, values));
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
        words(from);
        if (texts.containsKey(from)) {
            row.add("says", texts.get(from));
        }
        if (outputs.containsKey(from)) {
            row.add("output", outputs.get(from));
        }
        flag(row, "back", backs.contains(from));
        // A scrolled group hides what is out of its sight.
        flag(row, "hidden", !(boolean) widget.getMethod("isVisible").invoke(from) && held(held(from, "parent"), "scrollYOffset") == null);
        flag(row, "inactive", !(boolean) widget.getMethod("isActive").invoke(from));
        flag(row, "client", (boolean) widget.getMethod("isClientSideWidget").invoke(from));
        JsonArray tips = new JsonArray();
        for (Object line : (List<?>) widget.getMethod("getTooltipTexts").invoke(from)) {
            tips.add(Component.Serializer.toJsonTree((Component) line));
        }
        if (!tips.isEmpty()) {
            row.add("tips", tips);
        }
        if (held(from, "textResponder") != null || kind(from.getClass()).equals("TextFieldWidget")) {
            row.addProperty("isBordered", PictureTexts.bordered(from));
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
        Integer page = kind(from.getClass()).equals("ButtonWidget") ? turn(from) : null;
        if (page != null) {
            row.addProperty("turn", page);
        }
        // What a button that goes through values looks like with each.
        if (kind(from.getClass()).equals("CycleButtonWidget") && held(from, "range") instanceof Integer range
                && held(from, "texture") instanceof it.unimi.dsi.fastutil.ints.Int2ObjectFunction<?> looks) {
            JsonArray all = new JsonArray();
            for (int i = 0; i < Math.min(range, 64); i++) {
                JsonElement look = value(looks.get(i), 0);
                all.add(look == null ? com.google.gson.JsonNull.INSTANCE : look);
            }
            row.add("looks", all);
        }
        if (kind(from.getClass()).equals("TextBoxWidget") && held(from, "content") instanceof List<?> lines) {
            JsonArray all = new JsonArray();
            lines.forEach(line -> all.add(String.valueOf(line)));
            row.add("lines", all);
        }
        if (kind(from.getClass()).equals("ProspectingMapWidget")) {
            row.add("resources", resources());
            JsonArray modes = new JsonArray();
            Class<?> mode = Class.forName("com.gregtechceu.gtceu.api.gui.misc.ProspectorMode");
            for (String name : List.of("ORE", "FLUID", "BEDROCK_ORE")) {
                modes.add((String) held(mode.getField(name).get(null), "unlocalizedName"));
            }
            row.add("modes", modes);
        }
        if (kind(from.getClass()).endsWith("$VirtualEntryWidget")) {
            Class<?> looks = Class.forName("com.gregtechceu.gtceu.api.gui.GuiTextures");
            row.add("clear", value(looks.getField("BUTTON_CLEAR_GRID").get(null), 0));
            // What a channel's whole name starts with.
            Object cover = held(from, "cover");
            java.lang.reflect.Method start = cover.getClass().getDeclaredMethod("identifier");
            start.setAccessible(true);
            row.addProperty("identifier", (String) start.invoke(cover));
            // What is behind a channel's item or fluid in the list: a tank's own picture, or that of a slot in a group.
            java.lang.reflect.Method entry = cover.getClass().getDeclaredMethod("getEntry");
            entry.setAccessible(true);
            for (java.lang.reflect.Method made : cover.getClass().getDeclaredMethods()) {
                if (made.getName().equals("addVirtualEntryWidget") && !made.isBridge()) {
                    made.setAccessible(true);
                    Object shown = made.invoke(cover, entry.invoke(cover), 0, 0, 16, 16, false);
                    if (group.isInstance(shown) && !((List<?>) held(shown, "widgets")).isEmpty()) {
                        shown = ((List<?>) held(shown, "widgets")).get(0);
                    }
                    row.add("slot", value(held(shown, "backgroundTexture"), 0));
                }
            }
        }
        if (filters != null) {
            flag(row, "filled", from == held(filters, "filterGroup"));
            Object goes = slotOf(filters);
            flag(row, "filter", goes == held(from, "itemHandler") || goes == held(held(from, "slotReference"), "itemHandler"));
        }
        if (group.isInstance(from) && depth < DEPTH) {
            JsonArray children = new JsonArray();
            for (Object child : (List<?>) group.getField("widgets").get(from)) {
                children.add(widget(child, depth + 1));
            }
            if (children.isEmpty()) {
                portrait(from, children);
            }
            row.add("children", children);
        }
        return row;
    }

    /** The picture that a client adds to the page of a machine without controls: itself, and its shadow. */
    private void portrait(Object from, JsonArray children) throws ReflectiveOperationException {
        Object size = widget.getMethod("getSize").invoke(from);
        if (pictured == null || number(size, "width") != 100 || number(size, "height") != 100) {
            return;
        }
        Object shadow = Class.forName("com.gregtechceu.gtceu.api.gui.GuiTextures").getField("SCENE").get(null);
        Object item = Class.forName(GUI + "texture.ItemStackTexture").getConstructor(ItemStack[].class)
                .newInstance((Object) new ItemStack[] {pictured});
        children.add(drawn(shadow, 26, 60, 48, 16));
        children.add(drawn(item, 27, 27, 46, 46));
    }

    private JsonObject drawn(Object shown, int... place) {
        JsonObject row = new JsonObject();
        row.addProperty("class", "ImageWidget");
        JsonArray rect = new JsonArray();
        for (int side : place) {
            rect.add(side);
        }
        row.add("rect", rect);
        row.addProperty("client", true);
        row.add("backgroundTexture", value(shown, 0));
        return row;
    }

    /** Remembers what the pictures of the widgets in `from` say, where its class decides that. */
    private void words(Object from) throws ReflectiveOperationException {
        if (held(from, "backButton") != null && held(from, "menuButton") != null) {
            texts.put(held(from, "backButton"), new com.google.gson.JsonPrimitive(" <"));
            backs.add(held(from, "backButton"));
            texts.put(held(from, "menuButton"), new com.google.gson.JsonPrimitive("+"));
        }
        // The page's name, which its own class asks for as it is drawn.
        Object page = held(from, "titleBar") == null ? null : held(from, "currentPage");
        if (page != null) {
            JsonObject title = Component.Serializer.toJsonTree(((Component) call(page, "getTitle")).copy().withStyle(net.minecraft.ChatFormatting.BLACK)).getAsJsonObject();
            texts.put(held(held(from, "titleBar"), "tabTitle"), title);
        }
        outputs(from);
        Object side = held(from, "configurator");
        Object view = held(from, "view");
        if (side != null && group.isInstance(view)) {
            List<?> inside = (List<?>) group.getField("widgets").get(view);
            if (inside.size() > 1) {
                texts.put(inside.get(1), Component.Serializer.toJsonTree((Component) call(side, "getTitle")));
            }
        }
        if (!group.isInstance(from)) {
            return;
        }
        List<?> inside = (List<?>) group.getField("widgets").get(from);
        if (held(from, "textField") != null && held(from, "onChanged") != null && inside.size() == 3) {
            texts.put(inside.get(0), new com.google.gson.JsonPrimitive("-1"));
            texts.put(inside.get(2), new com.google.gson.JsonPrimitive("+1"));
        }
        // The machine's modes: a button and a picture with its name for each.
        if (kind(from.getClass()).endsWith("$MachineModeConfigurator")) {
            Object[] modes = (Object[]) call(held(held(from, "this$0"), "machine"), "getRecipeTypes");
            for (int i = 0; i < modes.length && 2 * i + 1 < inside.size(); i++) {
                ResourceLocation name = (ResourceLocation) held(modes[i], "registryName");
                texts.put(inside.get(2 * i + 1), Component.Serializer.toJsonTree(Component.translatable(name.toLanguageKey())));
            }
        }
    }

    /** Finds what shows, on the page of a machine's sides, where it puts items and fluids. */
    private void outputs(Object from) {
        if (!(held(from, "configHandlers") instanceof Object[] handlers)) {
            return;
        }
        for (Object handler : handlers) {
            Object button = held(handler, "ioModeButton");
            if (button == null) {
                continue;
            }
            boolean fluids = handler.getClass().getSimpleName().contains("Fluid");
            JsonObject row = new JsonObject();
            row.addProperty("side", fluids ? "outputFacingFluids" : "outputFacingItems");
            row.addProperty("auto", fluids ? "autoOutputFluids" : "autoOutputItems");
            // Its label is of a class inside the handler's.
            for (Object child : (List<?>) held(from, "widgets")) {
                if (held(child, "this$0") == handler) {
                    outputs.put(child, row);
                }
            }
            JsonObject own = row.deepCopy();
            own.addProperty("tips", fluids ? "gtceu.gui.fluid_auto_output" : "gtceu.gui.item_auto_output");
            JsonArray looks = new JsonArray();
            for (String look : List.of("TEXTURE_OFF", "TEXTURE_OUTPUT", "TEXTURE_AUTO")) {
                try {
                    looks.add(value(read(handler.getClass().getDeclaredField(look), null), 0));
                } catch (NoSuchFieldException e) {
                    warn.accept("no " + look + " in " + handler.getClass());
                }
            }
            own.add("looks", looks);
            outputs.put(button, own);
        }
    }

    /** A side button that goes through the values of a field of the machine: what it shows for each of them. */
    private void choices(Object button, JsonObject side) throws ReflectiveOperationException {
        if (machine == null || !kind(button.getClass()).equals("FancySelectorConfigurator")) {
            return;
        }
        Object selector = held(button, "widget");
        List<?> values = (List<?>) held(selector, "values");
        List<String> synced = SyncTable.fields(call(machine, "getSyncStorage"));
        String goes = null;
        for (Class<?> at = machine.getClass(); at != null && goes == null; at = at.getSuperclass()) {
            for (Field field : at.getDeclaredFields()) {
                if (field.getType().isInstance(values.get(0)) && field.getType().isEnum() && synced.contains(field.getName())) {
                    goes = field.getName();
                }
            }
        }
        if (goes == null) {
            return;
        }
        Field selected = selector.getClass().getDeclaredField("selected");
        selected.setAccessible(true);
        Object before = selected.get(selector);
        JsonArray names = new JsonArray();
        JsonArray choices = new JsonArray();
        try {
            for (int i = 0; i < values.size(); i++) {
                selected.set(selector, i);
                choices.add(shown(button, "getIcon", "getTooltips"));
                names.add(name(values.get(i)));
            }
        } finally {
            selected.set(selector, before);
        }
        side.addProperty("field", goes);
        side.add("names", names);
        side.add("choices", choices);
    }

    /** What an enum's value is called in the data of a block. */
    private static String name(Object value) {
        return value instanceof net.minecraft.util.StringRepresentable own ? own.getSerializedName() : ((Enum<?>) value).name();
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
            // So has it other words.
            if (side.has("pressed") && press(button, true)) {
                JsonArray on = tips((List<?>) call(button, "getTooltips"));
                press(button, false);
                side.add("tips", tips((List<?>) call(button, "getTooltips")));
                side.add("tips_on", on);
            }
            choices(button, side);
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
                if (kind(note.getClass()).equals("RecipeLogic")) {
                    // Why the machine waits, which its synced field says; a new one doesn't.
                    one.addProperty("waits", "recipeLogic");
                    Object icon = Class.forName("com.gregtechceu.gtceu.api.gui.GuiTextures")
                            .getField("INSUFFICIENT_INPUT").get(null);
                    one.add("icon", value(icon, 0));
                }
                all.add(one);
            }
            row.add("notes", all);
        }
    }

    private static JsonArray tips(List<?> lines) {
        JsonArray tips = new JsonArray();
        lines.forEach(line -> tips.add(Component.Serializer.toJsonTree((Component) line)));
        return tips;
    }

    /** Sets what a switch beside the window takes itself for; false if it can't be. */
    private static boolean press(Object button, boolean on) {
        for (Class<?> at = button.getClass(); at != null; at = at.getSuperclass()) {
            try {
                Field field = at.getDeclaredField("isPressed");
                field.setAccessible(true);
                field.setBoolean(button, on);
                return true;
            } catch (ReflectiveOperationException | RuntimeException e) {
                // Its parent may have it.
            }
        }
        return false;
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
        if (of == null) {
            return null;
        }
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
            String name = net.minecraft.core.registries.BuiltInRegistries.ITEM.getKey(stack.getItem()).toString();
            if (!stack.hasTag()) {
                return new com.google.gson.JsonPrimitive(name);
            }
            JsonObject row = new JsonObject();
            row.addProperty("id", name);
            row.addProperty("tag", stack.getTag().toString());
            return row;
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
        String text = PictureTexts.of(of);
        if (text != null) {
            // A name to translate, or the words themselves.
            row.add("text", text.isEmpty() ? new com.google.gson.JsonPrimitive("") : Component.Serializer.toJsonTree(Component.translatable(text)));
        }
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
