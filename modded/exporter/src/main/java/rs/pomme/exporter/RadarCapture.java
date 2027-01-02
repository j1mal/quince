package rs.pomme.exporter;

import com.google.gson.JsonObject;
import com.mojang.blaze3d.pipeline.RenderTarget;
import com.mojang.blaze3d.platform.NativeImage;
import com.mojang.blaze3d.systems.RenderSystem;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Collections;
import java.util.Deque;
import java.util.HashMap;
import java.util.IdentityHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import java.util.function.Consumer;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.LivingEntity;

/**
 * The heads Xaero's minimap draws for living things, all on one image. The mod makes them
 * itself, from each mob's model, so it is asked for them.
 */
final class RadarCapture {
    private static final String MOD = "xaero.common.HudMod";
    private static final String MANAGER = "xaero.hud.minimap.radar.icon.RadarIconManager";
    private static final int SIDE = 64;
    private static final int COLUMNS = 32;
    /** Objects looked through for the mod's manager. */
    private static final int MOST = 20_000;

    private final Consumer<String> warn;

    RadarCapture(Consumer<String> warn) {
        this.warn = warn;
    }

    /** What goes in {@code radar.json} and its image, or null without the mod. */
    record Sheet(JsonObject json, byte[] image) {}

    Sheet run(Minecraft game) throws Exception {
        Object mod;
        try {
            mod = Class.forName(MOD).getField("INSTANCE").get(null);
        } catch (ClassNotFoundException e) {
            return null;
        }
        Object manager = find(mod);
        if (manager == null) {
            warn.accept("radar: no icons found in the minimap");
            return null;
        }
        Method get = null;
        for (Method method : manager.getClass().getMethods()) {
            if (method.getName().equals("get") && method.getParameterCount() == 6) {
                get = method;
            }
        }
        if (get == null) {
            throw new NoSuchMethodException("the minimap's icons");
        }
        Method allow = manager.getClass().getMethod("allowPrerender");
        List<Object> none = List.of(manager.getClass().getField("FAILED").get(null), manager.getClass().getField("DOT").get(null));
        GuiGraphics graphics = new GuiGraphics(game, game.renderBuffers().bufferSource());
        RenderTarget target = game.getMainRenderTarget();
        Map<String, Object> icons = new TreeMap<>();
        for (EntityType<?> type : BuiltInRegistries.ENTITY_TYPE) {
            String name = Export.name(BuiltInRegistries.ENTITY_TYPE.getKey(type));
            try {
                Entity entity = type == EntityType.PLAYER ? null : EntityCapture.create(game, type, List.of());
                if (!(entity instanceof LivingEntity)) {
                    continue;
                }
                allow.invoke(manager);
                Object icon = get.invoke(manager, entity, 1F, false, false, graphics, target);
                if (icon != null && !none.contains(icon)) {
                    icons.put(name, icon);
                }
            } catch (Throwable e) {
                warn.accept("radar " + name + ": " + (e.getCause() == null ? e : e.getCause()));
            }
        }
        target.bindWrite(true);
        return sheet(icons);
    }

    private Sheet sheet(Map<String, Object> icons) throws Exception {
        Map<Integer, NativeImage> atlases = new HashMap<>();
        JsonObject places = new JsonObject();
        int rows = Math.max(1, (icons.size() + COLUMNS - 1) / COLUMNS);
        try (NativeImage image = new NativeImage(COLUMNS * SIDE, rows * SIDE, true)) {
            int index = 0;
            for (Map.Entry<String, Object> entry : icons.entrySet()) {
                Object icon = entry.getValue();
                Object atlas = icon.getClass().getMethod("getTextureAtlas").invoke(icon);
                int id = (int) atlas.getClass().getMethod("getTextureId").invoke(atlas);
                int width = (int) atlas.getClass().getMethod("getWidth").invoke(atlas);
                int x = (int) icon.getClass().getMethod("getOffsetX").invoke(icon);
                int y = (int) icon.getClass().getMethod("getOffsetY").invoke(icon);
                NativeImage from = atlases.computeIfAbsent(id, texture -> {
                    NativeImage whole = new NativeImage(width, width, false);
                    RenderSystem.bindTexture(texture);
                    whole.downloadTexture(0, false);
                    return whole;
                });
                int column = index % COLUMNS * SIDE;
                int row = index / COLUMNS * SIDE;
                for (int i = 0; i < SIDE * SIDE; i++) {
                    image.setPixelRGBA(column + i % SIDE, row + SIDE - 1 - i / SIDE, from.getPixelRGBA(x + i % SIDE, y + i / SIDE));
                }
                places.addProperty(entry.getKey(), index++);
            }
            JsonObject json = new JsonObject();
            json.addProperty("side", SIDE);
            json.addProperty("columns", COLUMNS);
            json.addProperty("rows", rows);
            json.add("icons", places);
            ExporterMod.LOG.info("Captured {} radar icons", icons.size());
            return new Sheet(json, image.asByteArray());
        } finally {
            atlases.values().forEach(NativeImage::close);
        }
    }

    /** The manager, somewhere among the mod's own objects. */
    private static Object find(Object mod) {
        Set<Object> seen = Collections.newSetFromMap(new IdentityHashMap<>());
        Deque<Object> next = new ArrayDeque<>(List.of(mod));
        while (!next.isEmpty() && seen.size() < MOST) {
            Object at = next.poll();
            if (!seen.add(at)) {
                continue;
            }
            if (at.getClass().getName().equals(MANAGER)) {
                return at;
            }
            if (at instanceof Iterable<?> many && at.getClass().getName().startsWith("java.")) {
                many.forEach(one -> offer(next, one));
            } else if (at instanceof Map<?, ?> many) {
                new ArrayList<Object>(many.values()).forEach(one -> offer(next, one));
            }
            for (Class<?> type = at.getClass(); type != null && type.getName().startsWith("xaero."); type = type.getSuperclass()) {
                for (Field field : type.getDeclaredFields()) {
                    if (!field.getType().isPrimitive() && !Modifier.isStatic(field.getModifiers())) {
                        try {
                            field.setAccessible(true);
                            offer(next, field.get(at));
                        } catch (Exception e) {
                            // Not one of its own, then.
                        }
                    }
                }
            }
        }
        return null;
    }

    private static void offer(Deque<Object> next, Object one) {
        if (one != null && (one.getClass().getName().startsWith("xaero.")
                || one instanceof Iterable<?> && one.getClass().getName().startsWith("java.") || one instanceof Map<?, ?>)) {
            next.add(one);
        }
    }
}
