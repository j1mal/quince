package rs.pomme.exporter;

import java.io.IOException;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import java.util.function.Consumer;
import net.minecraft.client.Minecraft;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.syncher.EntityDataAccessor;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.Mob;
import net.minecraftforge.fml.loading.FMLEnvironment;

/**
 * The entity data mods add to vanilla's entities. Each value has a number, counted up through
 * an entity's classes, so one added to {@code LivingEntity} moves all those of every mob.
 */
final class DataLayout {
    private DataLayout() {}

    /** Writes, for each vanilla entity that has some, the numbers of the values that aren't vanilla's. */
    static void run(Minecraft game, Consumer<String> warn, Path file) throws IOException {
        Map<String, List<Integer>> added = new TreeMap<>();
        for (EntityType<?> type : BuiltInRegistries.ENTITY_TYPE) {
            ResourceLocation name = BuiltInRegistries.ENTITY_TYPE.getKey(type);
            if (!name.getNamespace().equals("minecraft")) {
                continue;
            }
            try {
                Entity entity = type == EntityType.PLAYER ? game.player : type.create(game.level);
                if (entity != null) {
                    List<Integer> extra = added(entity);
                    if (!extra.isEmpty()) {
                        added.put(name.toString(), extra);
                    }
                }
            } catch (Throwable e) {
                warn.accept("entity data of " + name + ": " + e);
            }
        }
        Files.writeString(file, ClientExport.JSON.toJson(added));
        ExporterMod.LOG.info("Mods add entity data to {} vanilla entities", added.size());
    }

    /** The numbers of {@code entity}'s values that mods added to vanilla's classes. */
    static List<Integer> added(Entity entity) throws ReflectiveOperationException {
        Set<Integer> known = new HashSet<>();
        for (Class<?> owner = entity.getClass(); owner != Object.class; owner = owner.getSuperclass()) {
            for (Field field : owner.getDeclaredFields()) {
                boolean own = !owner.getName().startsWith("net.minecraft.") || isVanilla(field);
                if (field.getType() == EntityDataAccessor.class && Modifier.isStatic(field.getModifiers()) && own) {
                    field.setAccessible(true);
                    known.add(((EntityDataAccessor<?>) field.get(null)).getId());
                }
            }
        }
        return Looks.items(entity.getEntityData()).stream().map(item -> item.getAccessor().getId())
                .filter(id -> !known.contains(id)).sorted().toList();
    }

    /** The number of {@code Mob}'s own flags. */
    static int mobFlags() throws ReflectiveOperationException {
        int first = Integer.MAX_VALUE;
        for (Field field : Mob.class.getDeclaredFields()) {
            if (field.getType() == EntityDataAccessor.class && isVanilla(field)) {
                field.setAccessible(true);
                first = Math.min(first, ((EntityDataAccessor<?>) field.get(null)).getId());
            }
        }
        return first;
    }

    /** Vanilla's names are numbers in a pack, and in capitals while developing; mixins' have a mark. */
    private static boolean isVanilla(Field field) {
        String name = field.getName();
        return name.matches("f_\\d+_") || !FMLEnvironment.production && name.matches("[A-Z][A-Z0-9_]*");
    }
}
