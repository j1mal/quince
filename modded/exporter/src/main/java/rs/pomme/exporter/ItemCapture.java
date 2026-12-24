package rs.pomme.exporter;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import com.mojang.blaze3d.vertex.PoseStack;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.function.Consumer;
import net.minecraft.client.Minecraft;
import net.minecraft.client.renderer.LightTexture;
import net.minecraft.client.renderer.RenderType;
import net.minecraft.client.renderer.block.model.ItemTransform;
import net.minecraft.client.renderer.texture.OverlayTexture;
import net.minecraft.client.resources.model.BakedModel;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemDisplayContext;
import net.minecraft.world.item.ItemStack;
import net.minecraftforge.client.extensions.common.IClientItemExtensions;
import org.joml.Vector3f;

/**
 * Modded items a renderer draws, such as many weapons, and those with another model in the
 * hand than in the inventory. Each becomes meshes, and an item definition that picks one by
 * where the item is shown.
 */
final class ItemCapture {
    /** The places that may differ, by the definition's name for them. The first is the fallback. */
    private static final Map<ItemDisplayContext, String> CONTEXTS = new LinkedHashMap<>();

    static {
        for (ItemDisplayContext context : List.of(ItemDisplayContext.THIRD_PERSON_RIGHT_HAND,
                ItemDisplayContext.THIRD_PERSON_LEFT_HAND, ItemDisplayContext.FIRST_PERSON_RIGHT_HAND,
                ItemDisplayContext.FIRST_PERSON_LEFT_HAND, ItemDisplayContext.GUI, ItemDisplayContext.GROUND,
                ItemDisplayContext.FIXED, ItemDisplayContext.HEAD)) {
            CONTEXTS.put(context, context.getSerializedName());
        }
    }

    private final Consumer<String> warn;
    private final EntityCapture quads;
    private final BlockCapture files;

    ItemCapture(Consumer<String> warn, EntityCapture quads, BlockCapture files) {
        this.warn = warn;
        this.quads = quads;
        this.files = files;
    }

    void run(Minecraft game) {
        int count = 0;
        for (Item item : BuiltInRegistries.ITEM) {
            ResourceLocation name = BuiltInRegistries.ITEM.getKey(item);
            if (name.getNamespace().equals("minecraft")) {
                continue;
            }
            try {
                if (capture(game, name, new ItemStack(item))) {
                    count++;
                }
            } catch (Throwable e) {
                warn.accept("item " + name + ": " + e);
            }
        }
        ExporterMod.LOG.info("Captured {} items drawn by code", count);
    }

    private boolean capture(Minecraft game, ResourceLocation name, ItemStack stack) {
        BakedModel model = game.getItemRenderer().getModel(stack, null, null, 0);
        Map<ItemDisplayContext, BakedModel> shown = new LinkedHashMap<>();
        for (ItemDisplayContext context : CONTEXTS.keySet()) {
            shown.put(context, model.applyTransform(context, new PoseStack(), false));
        }
        boolean code = shown.values().stream().anyMatch(BakedModel::isCustomRenderer);
        if (!code && shown.values().stream().distinct().count() == 1) {
            return false;
        }
        Map<String, String> written = new HashMap<>();
        JsonArray cases = new JsonArray();
        String fallback = null;
        for (Map.Entry<ItemDisplayContext, BakedModel> entry : shown.entrySet()) {
            String mesh = files.mesh(quads.record(source -> draw(game, stack, entry.getKey(), entry.getValue(), source)));
            if (mesh.isEmpty()) {
                continue;
            }
            JsonObject display = new JsonObject();
            for (Map.Entry<ItemDisplayContext, String> place : CONTEXTS.entrySet()) {
                display.add(place.getValue(), transform(entry.getValue().getTransforms().getTransform(place.getKey())));
            }
            String key = mesh + display + entry.getValue().usesBlockLight();
            String path = written.get(key);
            if (path == null) {
                path = "item/pomme_export/" + name.getPath() + "_" + written.size();
                written.put(key, path);
                JsonObject extra = new JsonObject();
                extra.add("display", display);
                extra.addProperty("gui_light", entry.getValue().usesBlockLight() ? "side" : "front");
                files.write(name, path, mesh, extra);
            }
            JsonObject shows = new JsonObject();
            shows.addProperty("type", "minecraft:model");
            shows.addProperty("model", name.getNamespace() + ":" + path);
            JsonObject choice = new JsonObject();
            choice.addProperty("when", CONTEXTS.get(entry.getKey()));
            choice.add("model", shows);
            cases.add(choice);
            fallback = fallback == null ? name.getNamespace() + ":" + path : fallback;
        }
        if (fallback == null) {
            warn.accept("item " + name + ": its renderer draws nothing");
            return false;
        }
        JsonObject other = new JsonObject();
        other.addProperty("type", "minecraft:model");
        other.addProperty("model", fallback);
        JsonObject select = new JsonObject();
        select.addProperty("type", "minecraft:select");
        select.addProperty("property", "minecraft:display_context");
        select.add("cases", cases);
        select.add("fallback", other);
        JsonObject root = new JsonObject();
        root.add("model", written.size() == 1 ? other : select);
        files.put(name.getNamespace() + "/items/" + name.getPath() + ".json", ClientExport.JSON.toJson(root));
        return true;
    }

    /** {@code ItemRenderer.render} without the place's transform, which the model file keeps. */
    private static void draw(Minecraft game, ItemStack stack, ItemDisplayContext context, BakedModel model,
            net.minecraft.client.renderer.MultiBufferSource source) {
        if (model.isCustomRenderer()) {
            IClientItemExtensions.of(stack).getCustomRenderer().renderByItem(stack, context, new PoseStack(), source,
                    LightTexture.FULL_BRIGHT, OverlayTexture.NO_OVERLAY);
            return;
        }
        for (BakedModel pass : model.getRenderPasses(stack, true)) {
            for (RenderType type : pass.getRenderTypes(stack, true)) {
                game.getItemRenderer().renderModelLists(pass, stack, LightTexture.FULL_BRIGHT, OverlayTexture.NO_OVERLAY,
                        new PoseStack(), source.getBuffer(type));
            }
        }
    }

    private static JsonObject transform(ItemTransform transform) {
        JsonObject json = new JsonObject();
        json.add("rotation", vector(transform.rotation, 1));
        json.add("translation", vector(transform.translation, 16));
        json.add("scale", vector(transform.scale, 1));
        return json;
    }

    private static JsonArray vector(Vector3f vector, float scale) {
        JsonArray json = new JsonArray();
        json.add(vector.x * scale);
        json.add(vector.y * scale);
        json.add(vector.z * scale);
        return json;
    }
}
