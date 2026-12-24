package rs.pomme.exporter;

import com.google.gson.JsonObject;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.TreeMap;
import java.util.function.Consumer;
import java.util.function.Function;
import net.minecraft.client.Minecraft;
import net.minecraft.client.renderer.LightTexture;
import net.minecraft.client.renderer.blockentity.BlockEntityRenderer;
import net.minecraft.client.renderer.texture.OverlayTexture;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.block.RenderShape;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.Property;
import com.mojang.blaze3d.vertex.PoseStack;

/**
 * Modded blocks with no model, such as chests, which a block entity renderer draws. What it
 * draws for an untouched block becomes an ordinary blockstate file and meshes.
 */
final class BlockCapture {
    /** A state's model: a model file, or a mesh that needs one around it. */
    record Model(String text, boolean isMesh) {
        static final Model EMPTY = mesh("");

        static Model mesh(String text) {
            return new Model(text, true);
        }

        static Model file(String text) {
            return new Model(text, false);
        }
    }

    /** The most different states of one block worth a mesh each. */
    private static final int MAX_STATES = 512;

    private final Consumer<String> warn;
    private final EntityCapture quads;
    private final VanillaTextures vanilla;
    /** Asset paths, {@code <namespace>/<path>}, and their text. */
    final Map<String, byte[]> files = new TreeMap<>();
    /** The model each captured state got. */
    final Map<BlockState, String> models = new HashMap<>();

    BlockCapture(Consumer<String> warn, EntityCapture quads, VanillaTextures vanilla) {
        this.warn = warn;
        this.quads = quads;
        this.vanilla = vanilla;
    }

    void run(Minecraft game) {
        int blocks = 0;
        for (Block block : BuiltInRegistries.BLOCK) {
            ResourceLocation name = BuiltInRegistries.BLOCK.getKey(block);
            if (name.getNamespace().equals("minecraft") || !(block instanceof EntityBlock)
                    || block.defaultBlockState().getRenderShape() == RenderShape.MODEL) {
                continue;
            }
            try {
                if (capture(name, block, state -> Model.mesh(mesh(game, block, state)))) {
                    blocks++;
                }
            } catch (Throwable e) {
                warn.accept("block " + name + ": " + e);
            }
        }
        ExporterMod.LOG.info("Captured {} blocks drawn by code", blocks);
    }

    /** Writes a block's files from what {@code draw} makes of each state; false if that is nothing. */
    boolean capture(ResourceLocation name, Block block, Function<BlockState, Model> draw) {
        List<BlockState> states = block.getStateDefinition().getPossibleStates();
        if (states.size() > MAX_STATES) {
            warn.accept("block " + name + ": too many states to draw");
            return false;
        }
        Map<Model, String> meshes = new HashMap<>();
        JsonObject variants = new JsonObject();
        boolean drawn = false;
        for (BlockState state : states) {
            Model mesh = draw.apply(state);
            drawn |= !mesh.text().isEmpty();
            String model = meshes.get(mesh);
            if (model == null) {
                model = "block/pomme_export/" + name.getPath() + "_" + meshes.size();
                meshes.put(mesh, model);
            }
            JsonObject variant = new JsonObject();
            variant.addProperty("model", name.getNamespace() + ":" + model);
            models.put(state, name.getNamespace() + ":" + model);
            variants.add(variant(state), variant);
        }
        if (!drawn) {
            return false;
        }
        meshes.forEach((mesh, model) -> {
            if (mesh.isMesh()) {
                write(name, model, mesh.text(), new JsonObject());
            } else {
                put(name.getNamespace() + "/models/" + model + ".json", mesh.text());
            }
        });
        JsonObject blockstate = new JsonObject();
        blockstate.add("variants", variants);
        put(name.getNamespace() + "/blockstates/" + name.getPath() + ".json", ClientExport.JSON.toJson(blockstate));
        return true;
    }

    @SuppressWarnings({"rawtypes", "unchecked"})
    private String mesh(Minecraft game, Block block, BlockState state) {
        BlockEntity entity = ((EntityBlock) block).newBlockEntity(BlockPos.ZERO, state);
        if (entity == null) {
            return "";
        }
        entity.setLevel(game.level);
        BlockEntityRenderer renderer = game.getBlockEntityRenderDispatcher().getRenderer(entity);
        if (renderer == null) {
            return "";
        }
        return mesh(quads.record(source ->
                renderer.render(entity, 0, new PoseStack(), source, LightTexture.FULL_BRIGHT, OverlayTexture.NO_OVERLAY)));
    }

    /** What was recorded, as the text of a mesh file. */
    String mesh(Map<EntityCapture.Key, EntityCapture.Part> parts) {
        StringBuilder text = new StringBuilder();
        int vertex = 0;
        for (Map.Entry<EntityCapture.Key, EntityCapture.Part> entry : parts.entrySet()) {
            text.append("usemtl ").append(vanilla.name(new ResourceLocation(entry.getKey().texture()))).append('\n');
            for (float[] v : entry.getValue().corners()) {
                text.append(String.format(Locale.ROOT, "v %.5f %.5f %.5f\nvt %.6f %.6f\n", v[0], v[1], v[2], v[3], v[4]));
                if (++vertex % 4 == 0) {
                    text.append(String.format("f %1$d/%1$d %2$d/%2$d %3$d/%3$d %4$d/%4$d\n", vertex - 3, vertex - 2, vertex - 1, vertex));
                }
            }
        }
        return text.toString();
    }

    private static String variant(BlockState state) {
        Map<String, String> values = new LinkedHashMap<>();
        for (Property<?> property : state.getProperties()) {
            values.put(property.getName(), value(state, property));
        }
        StringBuilder key = new StringBuilder();
        values.forEach((name, value) -> key.append(key.isEmpty() ? "" : ",").append(name).append('=').append(value));
        return key.toString();
    }

    private static <T extends Comparable<T>> String value(BlockState state, Property<T> property) {
        return property.getName(state.getValue(property));
    }

    /** Writes {@code mesh} and the model file that shows it, which also gets {@code extra}. */
    void write(ResourceLocation name, String model, String mesh, JsonObject extra) {
        String base = name.getNamespace() + "/models/" + model;
        StringBuilder materials = new StringBuilder();
        JsonObject textures = new JsonObject();
        mesh.lines().filter(line -> line.startsWith("usemtl ")).map(line -> line.substring(7)).distinct().forEach(texture -> {
            String image = image(texture);
            materials.append("newmtl ").append(texture).append("\nmap_Kd ").append(image).append('\n');
            if (!textures.has("particle")) {
                textures.addProperty("particle", image);
            }
        });
        put(base + ".mtl", materials.toString());
        put(base + ".obj", "mtllib " + model.substring(model.lastIndexOf('/') + 1) + ".mtl\n" + mesh);
        JsonObject file = new JsonObject();
        file.addProperty("loader", "forge:obj");
        file.addProperty("model", name.getNamespace() + ":models/" + model + ".obj");
        file.add("textures", textures);
        extra.entrySet().forEach(entry -> file.add(entry.getKey(), entry.getValue()));
        put(base + ".json", ClientExport.JSON.toJson(file));
    }

    /** The name a model gives an image file: without its folder and ending. */
    static String image(String texture) {
        return texture.replaceFirst(":textures/", ":").replaceFirst("\\.png$", "");
    }

    void put(String path, String text) {
        files.put(path, text.getBytes(StandardCharsets.UTF_8));
    }
}
