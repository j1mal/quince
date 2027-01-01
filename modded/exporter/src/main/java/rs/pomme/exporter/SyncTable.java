package rs.pomme.exporter;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import com.google.gson.JsonPrimitive;
import java.lang.reflect.Array;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import java.util.function.Consumer;
import java.util.function.Supplier;
import net.minecraft.core.BlockPos;
import net.minecraft.core.IdMap;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.StateHolder;
import net.minecraft.world.level.block.state.properties.Property;

/**
 * What LDLib's block entities (GregTech's machines and pipes) send of themselves. Its messages
 * number the fields of a class, its kinds of value and a machine's looks, and never name them.
 * The library is reached by reflection, so a pack without it needs nothing here.
 */
final class SyncTable {
    private static final String LIBRARY = "com.lowdragmc.lowdraglib.syncdata.";
    private static final String MACHINE = "com.gregtechceu.gtceu.api.machine.MachineDefinition";

    /** More than any machine's model uses. */
    private static final int TINTS = 16;

    private final Consumer<String> warn;

    SyncTable(Consumer<String> warn) {
        this.warn = warn;
    }

    /** The table, or null in a pack without the library. */
    JsonObject write(List<Export.BlockEntry> blocks) {
        Class<?> managed;
        try {
            managed = Class.forName(LIBRARY + "blockentity.IManagedBlockEntity");
        } catch (ClassNotFoundException e) {
            return null;
        }
        // Many blocks share a list.
        Map<List<String>, Integer> lists = new LinkedHashMap<>();
        JsonObject names = new JsonObject();
        JsonObject inside = new JsonObject();
        for (Export.BlockEntry entry : blocks) {
            if (!(entry.block() instanceof EntityBlock maker)) {
                continue;
            }
            try {
                BlockEntity made = maker.newBlockEntity(BlockPos.ZERO, entry.states().get(0));
                if (managed.isInstance(made)) {
                    names.addProperty(entry.name(), lists.computeIfAbsent(fields(managed, made), list -> lists.size()));
                    JsonObject own = new JsonObject();
                    inner(managed, made).forEach((field, list) ->
                            own.addProperty(field, lists.computeIfAbsent(list, key -> lists.size())));
                    if (own.size() > 0) {
                        inside.add(entry.name(), own);
                    }
                }
            } catch (Throwable e) {
                warn.accept(entry.name() + ": synced fields: " + e);
            }
        }
        JsonObject table = new JsonObject();
        JsonArray fields = new JsonArray();
        lists.keySet().forEach(list -> fields.add(strings(list)));
        table.add("fields", fields);
        table.add("blocks", names);
        table.add("inside", inside);
        try {
            table.add("payloads", payloads());
        } catch (Throwable e) {
            warn.accept("kinds of synced value: " + e);
        }
        try {
            table.add("looks", looks());
            machines(blocks, table);
            table.add("colors", colors(blocks));
        } catch (ClassNotFoundException e) {
            // LDLib without GregTech.
        } catch (Throwable e) {
            warn.accept("looks of machines: " + e);
        }
        return table;
    }

    /** The names in the order of a message's bits. */
    private static List<String> fields(Class<?> managed, BlockEntity made) throws ReflectiveOperationException {
        return fields(managed.getMethod("getRootStorage").invoke(made));
    }

    /** Those of the fields that have fields of their own, by name. */
    private static Map<String, List<String>> inner(Class<?> managed, BlockEntity made)
            throws ReflectiveOperationException {
        Object refs = Class.forName(LIBRARY + "IManagedStorage").getMethod("getSyncFields")
                .invoke(managed.getMethod("getRootStorage").invoke(made));
        Class<?> ref = Class.forName(LIBRARY + "managed.IRef");
        Class<?> has = Class.forName(LIBRARY + "IManaged");
        Method name = Class.forName(LIBRARY + "field.ManagedKey").getMethod("getName");
        Map<String, List<String>> found = new LinkedHashMap<>();
        for (int i = 0; i < Array.getLength(refs); i++) {
            Object at = Array.get(refs, i);
            Object value = ref.getMethod("readRaw").invoke(at);
            if (has.isInstance(value)) {
                List<String> own = fields(has.getMethod("getSyncStorage").invoke(value));
                if (!own.isEmpty()) {
                    found.put((String) name.invoke(ref.getMethod("getKey").invoke(at)), own);
                }
            }
        }
        return found;
    }

    private static List<String> fields(Object storage) throws ReflectiveOperationException {
        Object refs = Class.forName(LIBRARY + "IManagedStorage").getMethod("getSyncFields").invoke(storage);
        Method key = Class.forName(LIBRARY + "managed.IRef").getMethod("getKey");
        Method name = Class.forName(LIBRARY + "field.ManagedKey").getMethod("getName");
        List<String> names = new ArrayList<>();
        for (int i = 0; i < Array.getLength(refs); i++) {
            names.add((String) name.invoke(key.invoke(Array.get(refs, i))));
        }
        return names;
    }

    /** By number, the class that reads the value. */
    private static JsonObject payloads() throws ReflectiveOperationException {
        Field field = Class.forName(LIBRARY + "TypedPayloadRegistries").getDeclaredField("factories");
        field.setAccessible(true);
        Map<Integer, String> names = new TreeMap<>();
        for (Map.Entry<?, ?> entry : ((Map<?, ?>) field.get(null)).entrySet()) {
            names.put(((Number) entry.getKey()).intValue(),
                    ((Supplier<?>) entry.getValue()).get().getClass().getName());
        }
        JsonObject result = new JsonObject();
        names.forEach((id, name) -> result.addProperty(Integer.toString(id), name));
        return result;
    }

    /** By number, the properties a machine's model is chosen by. */
    private static JsonArray looks() throws ReflectiveOperationException {
        JsonArray result = new JsonArray();
        for (Object look : looksById(Class.forName(MACHINE))) {
            JsonObject row = new JsonObject();
            ((StateHolder<?, ?>) look).getValues().forEach((property, value) -> row.add(property.getName(),
                    new JsonPrimitive(text(property, value))));
            result.add(row);
        }
        return result;
    }

    /** By block, the look of a new machine. */
    private static void machines(List<Export.BlockEntry> blocks, JsonObject table) throws ReflectiveOperationException {
        Class<?> machine = Class.forName("com.gregtechceu.gtceu.api.block.IMachineBlock");
        Class<?> type = Class.forName(MACHINE);
        IdMap<Object> numbers = looksById(type);
        JsonObject first = new JsonObject();
        for (Export.BlockEntry entry : blocks) {
            if (!machine.isInstance(entry.block())) {
                continue;
            }
            Object definition = machine.getMethod("getDefinition").invoke(entry.block());
            first.addProperty(entry.name(), numbers.getId(type.getMethod("defaultRenderState").invoke(definition)));
        }
        table.add("first_looks", first);
    }

    /** By block, then tint index, the colours of a new machine that aren't white. */
    private JsonObject colors(List<Export.BlockEntry> blocks) throws ReflectiveOperationException {
        Class<?> holder = Class.forName("com.gregtechceu.gtceu.api.machine.IMachineBlockEntity");
        Method machine = holder.getMethod("getMetaMachine");
        Method tint = Class.forName("com.gregtechceu.gtceu.api.machine.MetaMachine").getMethod("tintColor", int.class);
        JsonObject result = new JsonObject();
        for (Export.BlockEntry entry : blocks) {
            if (!(entry.block() instanceof EntityBlock maker)) {
                continue;
            }
            try {
                BlockEntity made = maker.newBlockEntity(BlockPos.ZERO, entry.states().get(0));
                if (!holder.isInstance(made)) {
                    continue;
                }
                JsonObject row = new JsonObject();
                for (int index = 0; index < TINTS; index++) {
                    int color = (int) tint.invoke(machine.invoke(made), index) & 0xFFFFFF;
                    if (color != 0xFFFFFF) {
                        row.addProperty(Integer.toString(index), color);
                    }
                }
                if (row.size() > 0) {
                    result.add(entry.name(), row);
                }
            } catch (Throwable e) {
                warn.accept(entry.name() + ": colours of a machine: " + e);
            }
        }
        return result;
    }

    @SuppressWarnings("unchecked")
    private static IdMap<Object> looksById(Class<?> type) throws ReflectiveOperationException {
        return (IdMap<Object>) type.getField("RENDER_STATE_REGISTRY").get(null);
    }

    @SuppressWarnings("unchecked")
    private static <T extends Comparable<T>> String text(Property<T> property, Comparable<?> value) {
        return property.getName((T) value);
    }

    private static JsonArray strings(List<String> list) {
        JsonArray array = new JsonArray();
        list.forEach(array::add);
        return array;
    }
}
