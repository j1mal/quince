package rs.pomme.exporter;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import java.util.Arrays;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Optional;
import java.util.Set;
import java.util.function.Consumer;
import net.minecraft.client.Minecraft;
import net.minecraft.client.renderer.FaceInfo;
import net.minecraft.client.renderer.block.model.BakedQuad;
import net.minecraft.client.renderer.texture.TextureAtlasSprite;
import net.minecraft.client.resources.model.BakedModel;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.packs.resources.ResourceManager;
import net.minecraft.util.RandomSource;
import net.minecraft.world.item.BlockItem;
import net.minecraft.world.item.Item;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.RenderShape;
import net.minecraft.world.level.block.state.BlockState;

/**
 * Modded blocks and items whose models a mod makes in code while the game loads, so that no
 * file has them. The finished model becomes an ordinary model file again.
 */
final class ModelCapture {
    /** Vertex layout of a baked quad: ints per vertex, and where the texture position is. */
    private static final int STRIDE = 8;
    private static final int UV = 4;
    /** Every list of a random model is asked with this, so all its parts fit together. */
    private static final long SEED = 42;

    private final Consumer<String> warn;
    private final BlockCapture blocks;
    private final VanillaTextures vanilla;

    ModelCapture(Consumer<String> warn, BlockCapture blocks, VanillaTextures vanilla) {
        this.warn = warn;
        this.blocks = blocks;
        this.vanilla = vanilla;
    }

    void run(Minecraft game) {
        ResourceManager files = game.getResourceManager();
        int count = 0;
        for (Block block : BuiltInRegistries.BLOCK) {
            ResourceLocation name = BuiltInRegistries.BLOCK.getKey(block);
            if (name.getNamespace().equals("minecraft") || block.defaultBlockState().getRenderShape() != RenderShape.MODEL
                    || files.getResource(name.withPath(path -> "blockstates/" + path + ".json")).isPresent()) {
                continue;
            }
            try {
                boolean many = block.getStateDefinition().getPossibleStates().size() > BlockCapture.MAX_STATES;
                if (many && blocks.captureParts(name, block, (state, without, all) -> block(game, state, without, all))
                        || blocks.capture(name, block, state -> block(game, state, Set.of(), new HashSet<>()))) {
                    count++;
                }
            } catch (Throwable e) {
                warn.accept("model of " + name + ": " + e);
            }
        }
        ExporterMod.LOG.info("Captured {} blocks with models made by code", count);
        for (Item item : BuiltInRegistries.ITEM) {
            ResourceLocation name = BuiltInRegistries.ITEM.getKey(item);
            if (name.getNamespace().equals("minecraft")
                    || files.getResource(name.withPath(path -> "models/item/" + path + ".json")).isPresent()) {
                continue;
            }
            try {
                item(game, name, item);
            } catch (Throwable e) {
                warn.accept("model of item " + name + ": " + e);
            }
        }
    }

    private BlockCapture.Model block(Minecraft game, BlockState state, Set<String> without, Set<String> all) {
        BakedModel model = game.getBlockRenderer().getBlockModel(state);
        if (model == game.getModelManager().getMissingModel()) {
            return BlockCapture.Model.EMPTY;
        }
        JsonObject textures = new JsonObject();
        textures.addProperty("particle", texture(model.getParticleIcon()));
        JsonArray elements = new JsonArray();
        StringBuilder mesh = new StringBuilder();
        int[] vertices = {0};
        boolean flat = true;
        for (Direction side : sides()) {
            for (BakedQuad quad : model.getQuads(state, side, RandomSource.create(SEED))) {
                String key = side + " " + quad.getTintIndex() + " " + Arrays.toString(quad.getVertices());
                all.add(key);
                if (without.contains(key)) {
                    continue;
                }
                Optional<JsonObject> element = element(quad, side, textures);
                flat &= element.isPresent();
                element.ifPresent(elements::add);
                mesh(quad, mesh, vertices);
            }
        }
        if (elements.isEmpty() && mesh.isEmpty()) {
            return BlockCapture.Model.EMPTY;
        }
        if (!flat) {
            return BlockCapture.Model.mesh(mesh.toString());
        }
        JsonObject file = new JsonObject();
        file.addProperty("parent", "minecraft:block/block");
        if (!model.useAmbientOcclusion()) {
            file.addProperty("ambientocclusion", false);
        }
        file.add("textures", textures);
        file.add("elements", elements);
        return BlockCapture.Model.file(ClientExport.JSON.toJson(file));
    }

    /** The face lists of a model: each side's, and last those no neighbour hides. */
    private static Direction[] sides() {
        Direction[] sides = new Direction[7];
        System.arraycopy(Direction.values(), 0, sides, 0, 6);
        return sides;
    }

    /** A quad as an element with one face; empty unless it is an upright rectangle. */
    private Optional<JsonObject> element(BakedQuad quad, Direction side, JsonObject textures) {
        float[][] corners = corners(quad);
        float[] box = new float[6];
        for (Direction direction : Direction.values()) {
            int axis = direction.getAxis().ordinal();
            float value = corners[0][axis];
            for (float[] corner : corners) {
                value = direction.getAxisDirection() == Direction.AxisDirection.POSITIVE
                        ? Math.max(value, corner[axis]) : Math.min(value, corner[axis]);
            }
            box[direction.get3DDataValue()] = value;
        }
        Direction facing = quad.getDirection();
        FaceInfo face = FaceInfo.fromFacing(facing);
        float[][] ordered = new float[4][];
        for (int i = 0; i < 4; i++) {
            FaceInfo.VertexInfo place = face.getVertexInfo(i);
            for (float[] corner : corners) {
                if (near(corner[0], box[place.xFace]) && near(corner[1], box[place.yFace]) && near(corner[2], box[place.zFace])) {
                    ordered[i] = corner;
                }
            }
            if (ordered[i] == null) {
                return Optional.empty();
            }
        }
        if (!near(box[facing.get3DDataValue()], box[facing.getOpposite().get3DDataValue()])) {
            return Optional.empty();
        }
        // `BlockFaceUV`: a turn by a quarter moves every corner's texture position on by one.
        for (int turn = 0; turn < 4; turn++) {
            float[] first = ordered[(4 - turn) % 4];
            float[] last = ordered[(6 - turn) % 4];
            float[] second = ordered[(5 - turn) % 4];
            float[] fourth = ordered[(7 - turn) % 4];
            if (!near(second[3], first[3]) || !near(second[4], last[4]) || !near(fourth[3], last[3]) || !near(fourth[4], first[4])) {
                continue;
            }
            JsonObject shown = new JsonObject();
            JsonArray uv = new JsonArray();
            for (float value : new float[] {first[3], first[4], last[3], last[4]}) {
                uv.add(Math.round(value * 1600) / 100.0);
            }
            shown.add("uv", uv);
            shown.addProperty("texture", "#" + slot(textures, texture(quad.getSprite())));
            if (turn != 0) {
                shown.addProperty("rotation", turn * 90);
            }
            if (side != null) {
                shown.addProperty("cullface", side.getName());
            }
            if (quad.isTinted()) {
                shown.addProperty("tintindex", quad.getTintIndex());
            }
            JsonObject faces = new JsonObject();
            faces.add(facing.getName(), shown);
            JsonObject element = new JsonObject();
            element.add("from", place(box, Direction.WEST, Direction.DOWN, Direction.NORTH));
            element.add("to", place(box, Direction.EAST, Direction.UP, Direction.SOUTH));
            if (!quad.isShade()) {
                element.addProperty("shade", false);
            }
            element.add("faces", faces);
            return Optional.of(element);
        }
        return Optional.empty();
    }

    private static JsonArray place(float[] box, Direction x, Direction y, Direction z) {
        JsonArray place = new JsonArray();
        for (Direction direction : List.of(x, y, z)) {
            place.add(Math.round(box[direction.get3DDataValue()] * 16000) / 1000.0);
        }
        return place;
    }

    private static boolean near(float a, float b) {
        return Math.abs(a - b) < 0.0005f;
    }

    /** The name a model gives {@code texture}, which it gets if it is new. */
    private static String slot(JsonObject textures, String texture) {
        for (var entry : textures.entrySet()) {
            if (!entry.getKey().equals("particle") && entry.getValue().getAsString().equals(texture)) {
                return entry.getKey();
            }
        }
        String slot = "t" + textures.size();
        textures.addProperty(slot, texture);
        return slot;
    }

    /** Each corner's position, and its place in the sprite from 0 to 1. */
    private static float[][] corners(BakedQuad quad) {
        int[] data = quad.getVertices();
        int stride = Math.max(STRIDE, data.length / 4);
        TextureAtlasSprite sprite = quad.getSprite();
        float[][] corners = new float[4][];
        for (int i = 0; i < 4; i++) {
            int at = i * stride;
            float u = Float.intBitsToFloat(data[at + UV]);
            float v = Float.intBitsToFloat(data[at + UV + 1]);
            corners[i] = new float[] {Float.intBitsToFloat(data[at]), Float.intBitsToFloat(data[at + 1]),
                    Float.intBitsToFloat(data[at + 2]), (u - sprite.getU0()) / (sprite.getU1() - sprite.getU0()),
                    (v - sprite.getV0()) / (sprite.getV1() - sprite.getV0())};
        }
        return corners;
    }

    private void mesh(BakedQuad quad, StringBuilder text, int[] vertices) {
        text.append("usemtl ").append(vanilla.name(file(quad.getSprite()))).append('\n');
        for (float[] v : corners(quad)) {
            text.append(String.format(Locale.ROOT, "v %.5f %.5f %.5f\nvt %.6f %.6f\n", v[0], v[1], v[2], v[3], v[4]));
        }
        int n = vertices[0] += 4;
        text.append(String.format("f %1$d/%1$d %2$d/%2$d %3$d/%3$d %4$d/%4$d\n", n - 3, n - 2, n - 1, n));
    }

    private static ResourceLocation file(TextureAtlasSprite sprite) {
        return sprite.contents().name().withPath(path -> "textures/" + path + ".png");
    }

    private String texture(TextureAtlasSprite sprite) {
        return BlockCapture.image(vanilla.name(file(sprite)));
    }

    /** A block's item shows the block; any other is flat, its icon the image it is made of. */
    private void item(Minecraft game, ResourceLocation name, Item item) {
        BakedModel model = game.getItemRenderer().getItemModelShaper().getItemModel(item);
        if (model == null || model == game.getModelManager().getMissingModel() || model.isCustomRenderer()) {
            return;
        }
        JsonObject file = new JsonObject();
        if (model.isGui3d() && item instanceof BlockItem block) {
            String shown = blocks.models.get(block.getBlock().defaultBlockState());
            if (shown == null) {
                return;
            }
            file.addProperty("parent", shown);
        } else {
            file.addProperty("parent", "minecraft:item/generated");
            JsonObject textures = new JsonObject();
            textures.addProperty("layer0", texture(model.getParticleIcon()));
            file.add("textures", textures);
        }
        blocks.put(name.getNamespace() + "/models/item/" + name.getPath() + ".json", ClientExport.JSON.toJson(file));
    }
}
