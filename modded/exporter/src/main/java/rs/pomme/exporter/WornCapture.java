package rs.pomme.exporter;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import com.mojang.authlib.GameProfile;
import com.mojang.blaze3d.vertex.PoseStack;
import java.io.IOException;
import java.lang.reflect.Constructor;
import java.lang.reflect.Field;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.TreeMap;
import java.util.UUID;
import java.util.function.Consumer;
import net.minecraft.client.Minecraft;
import net.minecraft.client.model.HumanoidModel;
import net.minecraft.client.model.geom.ModelPart;
import net.minecraft.client.player.RemotePlayer;
import net.minecraft.client.renderer.LightTexture;
import net.minecraft.client.renderer.MultiBufferSource;
import net.minecraft.client.renderer.entity.LivingEntityRenderer;
import net.minecraft.client.renderer.entity.RenderLayerParent;
import net.minecraft.client.renderer.entity.layers.RenderLayer;
import net.minecraft.client.resources.DefaultPlayerSkin;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.world.entity.EquipmentSlot;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.item.DyeableLeatherItem;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;

/**
 * What modded armour and Curios items look like on a player: the quads the real layers draw,
 * each with the limb it follows. Limbs are told apart by moving one at a time and seeing
 * which corners go with it, so no mod's model has to be understood.
 */
final class WornCapture {
    private static final List<String> LIMBS = List.of("head", "body", "right_arm", "left_arm", "right_leg", "left_leg");
    private static final int BODY = 1;
    /** How far a limb is moved, in the model's pixels, and in what is drawn. */
    private static final float NUDGE = 16;
    private static final float MOVED = 0.5f;
    private static final int MAX_VERTICES = 60_000;
    /** Bytes of one vertex in the file. */
    private static final int STRIDE = 28;
    /** Any colour no mod uses by itself. */
    private static final int DYE = 0x123456;

    private interface Drawing {
        void draw(MultiBufferSource source) throws ReflectiveOperationException;
    }

    private final Consumer<String> warn;
    private final EntityCapture quads;
    private final VanillaTextures vanilla;
    private final LivingEntityRenderer<LivingEntity, HumanoidModel<LivingEntity>> renderer;
    private final List<RenderLayer<LivingEntity, HumanoidModel<LivingEntity>>> layers;
    private final RemotePlayer wearer;
    private final Optional<Curios> curios;
    private final List<ByteBuffer> data = new ArrayList<>();
    private int size;

    @SuppressWarnings("unchecked")
    WornCapture(Minecraft game, Consumer<String> warn, EntityCapture quads, VanillaTextures vanilla)
            throws ReflectiveOperationException {
        this.warn = warn;
        this.quads = quads;
        this.vanilla = vanilla;
        renderer = (LivingEntityRenderer<LivingEntity, HumanoidModel<LivingEntity>>)
                (Object) game.getEntityRenderDispatcher().getSkinMap().get("default");
        List<RenderLayer<LivingEntity, HumanoidModel<LivingEntity>>> found = null;
        for (Field field : LivingEntityRenderer.class.getDeclaredFields()) {
            if (field.getType() == List.class) {
                field.setAccessible(true);
                found = (List<RenderLayer<LivingEntity, HumanoidModel<LivingEntity>>>) field.get(renderer);
            }
        }
        if (found == null) {
            throw new NoSuchFieldException("the renderer's layers");
        }
        layers = found;
        wearer = new RemotePlayer(game.level, new GameProfile(wide(), "export"));
        wearer.setPos(game.player.getX(), game.player.getY(), game.player.getZ());
        curios = Curios.find();
    }

    /** A player with the wide model, which some renderers look up by themselves. */
    private static UUID wide() {
        long number = 0;
        while (!DefaultPlayerSkin.getSkinModelName(new UUID(0, number)).equals("default")) {
            number++;
        }
        return new UUID(0, number);
    }

    void run(Path json, Path bin) throws IOException {
        Map<String, JsonObject> rows = new TreeMap<>();
        for (Item item : BuiltInRegistries.ITEM) {
            ResourceLocation id = BuiltInRegistries.ITEM.getKey(item);
            // The game's own are for mobs that only have a recording; Quince draws them on anyone else.
            boolean own = id.getNamespace().equals("minecraft");
            JsonObject row = new JsonObject();
            try {
                EquipmentSlot slot = LivingEntity.getEquipmentSlotForItem(new ItemStack(item));
                if (slot.isArmor()) {
                    add(row, "worn", item, stack -> layered(slot, stack));
                    row.addProperty("slot", slot.getName());
                }
            } catch (Throwable e) {
                warn.accept("worn " + id + ": " + e);
            }
            try {
                Object renderer = curios.isPresent() && !own ? curios.get().renderer(item) : null;
                if (renderer != null) {
                    add(row, "curio", item, stack -> source -> curios.get().draw(renderer, stack, wearer, this.renderer, source));
                }
            } catch (Throwable e) {
                warn.accept("curio " + id + ": " + e);
            }
            if (row.size() > 0 && !(own && (!row.has("worn") || row.getAsJsonArray("worn").isEmpty()))) {
                rows.put(id.toString(), row);
            }
        }
        ByteBuffer all = ByteBuffer.allocate(size);
        data.forEach(part -> all.put(part.array()));
        Files.write(bin, all.array());
        Files.writeString(json, ClientExport.JSON.toJson(rows));
        ExporterMod.LOG.info("Captured {} worn items", rows.size());
    }

    /** What the player's own layers draw because of {@code stack} in {@code slot}. */
    private Drawing layered(EquipmentSlot slot, ItemStack stack) {
        return source -> {
            wearer.setItemSlot(slot, stack);
            try {
                for (RenderLayer<LivingEntity, HumanoidModel<LivingEntity>> layer : layers) {
                    layer.render(new PoseStack(), source, LightTexture.FULL_BRIGHT, wearer, 0, 0, 0, 0, 0, 0);
                }
            } finally {
                wearer.setItemSlot(slot, ItemStack.EMPTY);
            }
        };
    }

    private void add(JsonObject row, String key, Item item, java.util.function.Function<ItemStack, Drawing> look) {
        Drawing plain = look.apply(new ItemStack(item));
        Map<EntityCapture.Key, EntityCapture.Part> bare = draw(source -> layered(EquipmentSlot.HEAD, ItemStack.EMPTY).draw(source), -1);
        Map<EntityCapture.Key, EntityCapture.Part> still = draw(plain, -1);
        if (key.equals("worn")) {
            still.keySet().removeAll(bare.keySet());
        }
        int count = still.values().stream().mapToInt(EntityCapture.Part::count).sum();
        if (count == 0) {
            row.add(key, new JsonArray());
            return;
        }
        if (count > MAX_VERTICES) {
            throw new IllegalStateException(count + " vertices are too many");
        }
        List<Map<EntityCapture.Key, EntityCapture.Part>> moved = new ArrayList<>();
        for (int limb = 0; limb < LIMBS.size(); limb++) {
            moved.add(draw(plain, limb));
        }
        Map<EntityCapture.Key, EntityCapture.Part> dyed = null;
        int undyed = -1;
        if (item instanceof DyeableLeatherItem dyeable) {
            ItemStack stack = new ItemStack(item);
            undyed = dyeable.getColor(stack);
            dyeable.setColor(stack, DYE);
            dyed = draw(look.apply(stack), -1);
        }
        JsonArray parts = new JsonArray();
        for (Map.Entry<EntityCapture.Key, EntityCapture.Part> entry : still.entrySet()) {
            EntityCapture.Key name = entry.getKey();
            List<float[]> corners = entry.getValue().corners();
            boolean takesDye = dyed != null && dyed.containsKey(name) && dyed.get(name).count() == corners.size()
                    && !Arrays.equals(corners.get(0), 5, 8, dyed.get(name).corners().get(0), 5, 8);
            ByteBuffer out = ByteBuffer.allocate(corners.size() * STRIDE).order(ByteOrder.LITTLE_ENDIAN);
            for (int i = 0; i < corners.size(); i++) {
                float[] at = corners.get(i);
                for (int j = 0; j < 5; j++) {
                    out.putFloat(at[j]);
                }
                for (int j = 5; j < 9; j++) {
                    float shade = takesDye && j < 8 ? 1 : at[j];
                    out.put((byte) Math.round(Math.max(0, Math.min(1, shade)) * 255));
                }
                out.putInt(limb(name, corners, i / 4 * 4, moved));
            }
            JsonObject part = new JsonObject();
            part.addProperty("texture", vanilla.name(new ResourceLocation(name.texture())));
            part.addProperty("blend", name.blend());
            part.addProperty("vertices", corners.size());
            part.addProperty("offset", size);
            if (takesDye) {
                part.addProperty("dye", undyed & 0xFFFFFF);
            }
            parts.add(part);
            data.add(out);
            size += out.capacity();
        }
        row.add(key, parts);
    }

    /** The limb the quad at {@code first} moved with; the body if none. */
    private static int limb(EntityCapture.Key name, List<float[]> still, int first,
            List<Map<EntityCapture.Key, EntityCapture.Part>> moved) {
        for (int limb = 0; limb < moved.size(); limb++) {
            EntityCapture.Part part = moved.get(limb).get(name);
            if (part != null && part.count() == still.size()
                    && part.corners().get(first)[0] - still.get(first)[0] > MOVED) {
                return limb;
            }
        }
        return BODY;
    }

    /** One drawing on a player standing straight, with one limb moved aside unless -1. */
    private Map<EntityCapture.Key, EntityCapture.Part> draw(Drawing drawing, int limb) {
        HumanoidModel<LivingEntity> model = renderer.getModel();
        List<ModelPart> parts = List.of(model.head, model.body, model.rightArm, model.leftArm, model.rightLeg, model.leftLeg, model.hat);
        model.young = false;
        model.riding = false;
        model.crouching = false;
        model.attackTime = 0;
        model.swimAmount = 0;
        parts.forEach(ModelPart::resetPose);
        if (limb >= 0) {
            parts.get(limb).x += NUDGE;
            if (limb == 0) {
                model.hat.x += NUDGE;
            }
        }
        try {
            return quads.record(source -> {
                try {
                    drawing.draw(source);
                } catch (InvocationTargetException e) {
                    throw new IllegalStateException(e.getCause().toString(), e.getCause());
                } catch (ReflectiveOperationException e) {
                    throw new IllegalStateException(e);
                }
            });
        } finally {
            parts.forEach(ModelPart::resetPose);
        }
    }

    /** Curios' API, found by name as a pack may not have it. */
    private record Curios(Method lookup, Method render, Constructor<?> context) {
        static Optional<Curios> find() {
            try {
                Class<?> renderer = Class.forName("top.theillusivec4.curios.api.client.ICurioRenderer");
                Class<?> context = Class.forName("top.theillusivec4.curios.api.SlotContext");
                Method lookup = Class.forName("top.theillusivec4.curios.api.client.CuriosRendererRegistry")
                        .getMethod("getRenderer", Item.class);
                Method render = Arrays.stream(renderer.getMethods())
                        .filter(method -> method.getName().equals("render")).findFirst().orElseThrow();
                return Optional.of(new Curios(lookup, render,
                        context.getConstructor(String.class, LivingEntity.class, int.class, boolean.class, boolean.class)));
            } catch (ReflectiveOperationException | LinkageError e) {
                return Optional.empty();
            }
        }

        Object renderer(Item item) throws ReflectiveOperationException {
            return ((Optional<?>) lookup.invoke(null, item)).orElse(null);
        }

        void draw(Object renderer, ItemStack stack, LivingEntity wearer, RenderLayerParent<?, ?> parent,
                MultiBufferSource source) throws ReflectiveOperationException {
            render.invoke(renderer, stack, context.newInstance("curio", wearer, 0, false, true), new PoseStack(), parent,
                    source, LightTexture.FULL_BRIGHT, 0f, 0f, 0f, 0f, 0f, 0f);
        }
    }
}
