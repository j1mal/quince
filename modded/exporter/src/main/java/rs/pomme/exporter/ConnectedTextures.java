package rs.pomme.exporter;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.io.Reader;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.Map;
import java.util.Properties;
import java.util.TreeMap;
import java.util.function.Consumer;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.packs.PackResources;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.resources.IoSupplier;
import net.minecraft.server.packs.resources.Resource;
import net.minecraft.server.packs.resources.ResourceManager;
import net.minecraftforge.fml.ModList;

/**
 * The packs' connected textures ({@code optifine/ctm}): every rule that applies in one file, in order, and the
 * images they show beside the block textures. Without a mod that shows them, there are none.
 */
final class ConnectedTextures {
    private static final String FOLDER = "optifine/ctm";
    static final String FILE = "pomme/connected_textures.json";
    static final String MODELS = "pomme/connected_models.json";

    interface Files {
        void add(String path, String pack, IoSupplier<InputStream> file);
    }

    static JsonArray collect(ResourceManager resources, Files files, Consumer<String> warn) {
        JsonArray rules = new JsonArray();
        if (!ModList.get().isLoaded("continuity")) {
            return rules;
        }
        List<PackResources> packs = new ArrayList<>(resources.listPacks().toList());
        // The images of a later pack replace an earlier one's; the rules of the last pack come first.
        for (PackResources pack : packs) {
            for (var file : list(pack).entrySet()) {
                String path = file.getKey().getPath();
                if (path.endsWith(".png") || path.endsWith(".png.mcmeta")) {
                    files.add(file.getKey().getNamespace() + "/textures/block/" + path, pack.packId(), file.getValue());
                }
            }
        }
        Collections.reverse(packs);
        for (PackResources pack : packs) {
            for (var file : list(pack).entrySet()) {
                if (!file.getKey().getPath().endsWith(".properties")) {
                    continue;
                }
                Properties properties = new Properties();
                try (InputStream in = file.getValue().get()) {
                    properties.load(new InputStreamReader(in, StandardCharsets.UTF_8));
                } catch (IOException | IllegalArgumentException e) {
                    warn.accept("connected textures " + file.getKey() + ": " + e);
                    continue;
                }
                if (!applies(resources, properties.getProperty("resourceCondition", ""))) {
                    continue;
                }
                JsonObject values = new JsonObject();
                new TreeMap<>(properties).forEach((name, value) -> values.addProperty((String) name, (String) value));
                JsonObject rule = new JsonObject();
                rule.addProperty("path", file.getKey().toString());
                rule.add("properties", values);
                rules.add(rule);
            }
        }
        return rules;
    }

    private static Map<ResourceLocation, IoSupplier<InputStream>> list(PackResources pack) {
        Map<ResourceLocation, IoSupplier<InputStream>> found = new TreeMap<>();
        for (String namespace : pack.getNamespaces(PackType.CLIENT_RESOURCES)) {
            pack.listResources(PackType.CLIENT_RESOURCES, namespace, FOLDER, found::put);
        }
        return found;
    }

    /** Some rules are only for the game's own textures: {@code texture|texture@default}. */
    private static boolean applies(ResourceManager resources, String condition) {
        for (String wanted : condition.split("\\|")) {
            String[] parts = wanted.trim().split("@", 2);
            ResourceLocation id = ResourceLocation.tryParse(parts[0]);
            if (parts[0].isEmpty() || id == null || parts.length > 1 && !parts[1].equals("default")) {
                continue;
            }
            if (resources.getResource(id).map(Resource::sourcePackId).filter(pack -> !pack.equals("vanilla")).isPresent()) {
                return false;
            }
        }
        return true;
    }

    /** The blocks that Athena, a mod, shapes by their neighbours: it reads their block states itself. */
    static JsonObject models(ResourceManager resources) {
        JsonObject models = new JsonObject();
        if (!ModList.get().isLoaded("athena")) {
            return models;
        }
        resources.listResources("blockstates", id -> id.getPath().endsWith(".json")).forEach((id, file) -> {
            try (Reader in = file.openAsReader()) {
                JsonObject state = JsonParser.parseReader(in).getAsJsonObject();
                if (!state.has("athena:loader") || !state.has("ctm_textures")) {
                    return;
                }
                JsonObject model = new JsonObject();
                model.add("loader", state.get("athena:loader"));
                model.add("textures", state.get("ctm_textures"));
                for (String size : new String[] {"width", "height"}) {
                    if (state.has(size)) {
                        model.add(size, state.get(size));
                    }
                }
                String block = id.getPath().substring("blockstates/".length(), id.getPath().length() - ".json".length());
                models.add(id.getNamespace() + ":" + block, model);
            } catch (IOException | RuntimeException e) {
                // The game leaves out a file it can't read, too.
            }
        });
        return models;
    }

    private ConnectedTextures() {}
}
