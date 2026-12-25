package rs.pomme.exporter;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import io.netty.buffer.ByteBufUtil;
import io.netty.buffer.Unpooled;
import it.unimi.dsi.fastutil.ints.Int2ObjectMap;
import java.lang.reflect.Field;
import java.util.ArrayList;
import java.util.Collection;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Set;
import java.util.stream.Stream;
import net.minecraft.client.Minecraft;
import net.minecraft.core.Holder;
import net.minecraft.core.Registry;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.network.syncher.EntityDataAccessor;
import net.minecraft.network.syncher.SynchedEntityData;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.Mob;
import net.minecraft.world.entity.Pose;

/**
 * The entity data a mob's look may depend on, such as its variant or whether it is a baby:
 * each field a server sends, and the values worth trying in it.
 */
final class Looks {
    /** Where {@code Entity}'s and {@code LivingEntity}'s own fields end; those never pick a look. */
    private static final int ENTITY_FIELDS = 8;
    private static final int LIVING_FIELDS = 15;
    private static final byte AGGRESSIVE = 4;
    private static final int LARGEST_NUMBER = 47;
    private static final int MOST_VALUES = 256;

    /** One value of one field. */
    record Value(EntityDataAccessor<Object> field, Object value) {
        void set(Entity entity) {
            entity.getEntityData().set(field, field.getSerializer().copy(value), true);
        }

        /** As a server writes it, in hexadecimal. */
        String wire() {
            FriendlyByteBuf buffer = new FriendlyByteBuf(Unpooled.buffer());
            field.getSerializer().write(buffer, value);
            return ByteBufUtil.hexDump(buffer);
        }
    }

    private Looks() {}

    /** The fields of {@code entity} and what to try in each. Those nothing is known of are left out. */
    static List<List<Value>> fields(Minecraft game, Entity entity) throws ReflectiveOperationException {
        List<List<Value>> fields = new ArrayList<>();
        int mobFlags = DataLayout.mobFlags();
        List<Integer> added = DataLayout.added(entity);
        int first = entity instanceof LivingEntity ? LIVING_FIELDS : ENTITY_FIELDS;
        for (SynchedEntityData.DataItem<?> item : items(entity.getEntityData())) {
            int index = item.getAccessor().getId();
            if (index < first || added.contains(index)) {
                continue;
            }
            @SuppressWarnings("unchecked")
            EntityDataAccessor<Object> field = (EntityDataAccessor<Object>) item.getAccessor();
            Object now = item.getValue();
            Set<Object> values = new LinkedHashSet<>();
            if (index == mobFlags && entity instanceof Mob) {
                values.add(AGGRESSIVE);
            } else if (now instanceof Boolean on) {
                values.add(!on);
            } else if (now instanceof Byte bits) {
                for (int bit = 0; bit < 8; bit++) {
                    values.add((byte) (bits ^ 1 << bit));
                }
                for (byte number = 0; number < 16; number++) {
                    values.add(number);
                }
            } else if (now instanceof Integer) {
                for (int number = 0; number <= LARGEST_NUMBER; number++) {
                    values.add(number);
                }
            } else if (now instanceof Enum<?> choice) {
                values.addAll(List.of(choice.getDeclaringClass().getEnumConstants()));
            } else if (now != null) {
                Collection<?> known = registered(game.level.registryAccess(), now);
                values.addAll(known.isEmpty() && now instanceof String ? own(game, entity) : known);
            }
            values.remove(now);
            if (!values.isEmpty()) {
                fields.add(values.stream().limit(MOST_VALUES).map(value -> new Value(field, value)).toList());
            }
        }
        return fields;
    }

    /** The poses vanilla has, which mods' mobs have animations for too. */
    @SuppressWarnings("unchecked")
    static List<Value> poses(Entity entity) throws ReflectiveOperationException {
        for (SynchedEntityData.DataItem<?> item : items(entity.getEntityData())) {
            if (item.getAccessor().getId() < ENTITY_FIELDS && item.getValue() instanceof Pose now) {
                EntityDataAccessor<Object> field = (EntityDataAccessor<Object>) item.getAccessor();
                return Stream.of(Pose.values()).filter(pose -> pose != now).map(pose -> new Value(field, pose)).toList();
            }
        }
        return List.of();
    }

    /** Text fields holding no registry's name, which can't be guessed at. */
    static List<Integer> unknown(Minecraft game, Entity entity) throws ReflectiveOperationException {
        List<Integer> fields = new ArrayList<>();
        for (SynchedEntityData.DataItem<?> item : items(entity.getEntityData())) {
            if (item.getAccessor().getId() >= ENTITY_FIELDS && item.getValue() instanceof String text
                    && registered(game.level.registryAccess(), text).isEmpty() && own(game, entity).isEmpty()) {
                fields.add(item.getAccessor().getId());
            }
        }
        return fields;
    }

    /** The names in the registries of the entity's own mod: what an unset text may come to hold. */
    private static List<String> own(Minecraft game, Entity entity) {
        String mod = BuiltInRegistries.ENTITY_TYPE.getKey(entity.getType()).getNamespace();
        return game.level.registryAccess().registries()
                .filter(entry -> !mod.equals("minecraft") && entry.key().location().getNamespace().equals(mod))
                .flatMap(entry -> entry.value().keySet().stream()).map(ResourceLocation::toString).toList();
    }

    /** Everything in the registry {@code now} is from, in the form it has. */
    private static Collection<?> registered(RegistryAccess registries, Object now) {
        for (RegistryAccess.RegistryEntry<?> entry : registries.registries().toList()) {
            @SuppressWarnings("unchecked")
            Registry<Object> registry = (Registry<Object>) entry.value();
            if (now instanceof String text) {
                ResourceLocation name = ResourceLocation.tryParse(text);
                if (name != null && text.contains(":") && registry.containsKey(name)) {
                    return registry.keySet().stream().map(ResourceLocation::toString).toList();
                }
            } else if (now instanceof ResourceLocation name) {
                if (registry.containsKey(name)) {
                    return registry.keySet();
                }
            } else if (now instanceof Holder<?> holder) {
                if (holder.unwrapKey().filter(key -> key.isFor(registry.key())).isPresent()) {
                    return registry.holders().toList();
                }
            } else {
                try {
                    if (registry.getResourceKey(now).isPresent()) {
                        return registry.stream().toList();
                    }
                } catch (RuntimeException e) {
                    // Not this one: it can't even look the value up.
                }
            }
        }
        return List.of();
    }

    @SuppressWarnings("unchecked")
    static Collection<SynchedEntityData.DataItem<?>> items(SynchedEntityData data) throws ReflectiveOperationException {
        for (Field field : SynchedEntityData.class.getDeclaredFields()) {
            if (field.getType() == Int2ObjectMap.class) {
                field.setAccessible(true);
                return ((Int2ObjectMap<SynchedEntityData.DataItem<?>>) field.get(data)).values();
            }
        }
        throw new NoSuchFieldException("the entity's data");
    }
}
