package rs.pomme.exporter;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.io.Reader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.Map;
import java.util.Properties;
import java.util.Set;
import java.util.function.Consumer;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.packs.resources.Resource;
import net.minecraft.server.packs.resources.ResourceManager;
import net.minecraftforge.fml.ModList;

/**
 * Pictures a resource pack gives to some stacks of an item, as {@code item_pictures.json}: OptiFine's
 * {@code cit} files, which CIT Resewn reads. Only what depends on enchantments, the common use.
 */
final class PictureCapture {
    private static final List<String> FOLDERS = List.of("citresewn/cit", "optifine/cit", "mcpatcher/cit");
    private static final Set<String> KNOWN = Set.of("type", "items", "matchItems", "texture", "weight", "enchantments",
            "enchantmentIDs", "enchantmentLevels");

    private record Rule(int weight, String path, JsonObject row) {}

    private final Consumer<String> warn;
    /** Where the pictures go in the resources: written out like recorded files. */
    private final Map<String, byte[]> files;
    private final List<Rule> rules = new ArrayList<>();

    PictureCapture(Consumer<String> warn, Map<String, byte[]> files) {
        this.warn = warn;
        this.files = files;
    }

    void write(ResourceManager resources, Path out) throws java.io.IOException {
        if (!ModList.get().isLoaded("citresewn") && !ModList.get().isLoaded("optifine")) {
            return;
        }
        for (String folder : FOLDERS) {
            resources.listResources(folder, id -> id.getPath().endsWith(".properties")).forEach((id, file) -> {
                try {
                    rule(resources, id, file);
                } catch (Throwable e) {
                    warn.accept("picture " + id + ": " + e);
                }
            });
        }
        // The first that fits is used.
        rules.sort(Comparator.comparingInt((Rule rule) -> -rule.weight).thenComparing(Rule::path));
        JsonArray rows = new JsonArray();
        rules.forEach(rule -> rows.add(rule.row));
        Files.writeString(out, ClientExport.JSON.toJson(rows));
    }

    private void rule(ResourceManager resources, ResourceLocation id, Resource file) throws java.io.IOException {
        Properties settings = new Properties();
        try (Reader in = new InputStreamReader(file.open(), StandardCharsets.UTF_8)) {
            settings.load(in);
        }
        if (!settings.getProperty("type", "item").trim().equals("item")) {
            return;
        }
        for (String key : settings.stringPropertyNames()) {
            if (!KNOWN.contains(key)) {
                warn.accept("picture " + id + ": leaves out " + key);
                return;
            }
        }
        JsonArray items = names(settings, BuiltInRegistries.ITEM.keySet(), "items", "matchItems");
        JsonArray enchantments = names(settings, BuiltInRegistries.ENCHANTMENT.keySet(), "enchantments", "enchantmentIDs");
        // Packs cover many mods, most of them absent.
        if (items.isEmpty() || enchantments.isEmpty()) {
            return;
        }
        String path = id.getPath().substring(0, id.getPath().length() - ".properties".length());
        ResourceLocation texture = texture(id, settings.getProperty("texture", path.substring(path.lastIndexOf('/') + 1)).trim());
        Resource picture = resources.getResource(texture).orElse(null);
        if (picture == null) {
            warn.accept("picture " + id + ": no " + texture);
            return;
        }
        String name = "item/cit/" + texture.getNamespace() + "/" + texture.getPath().replaceFirst("\\.png$", "");
        try (InputStream in = picture.open()) {
            files.put(VanillaTextures.NAMESPACE + "/textures/" + name + ".png", in.readAllBytes());
        }
        JsonObject row = new JsonObject();
        row.add("items", items);
        row.add("enchantments", enchantments);
        String levels = settings.getProperty("enchantmentLevels");
        if (levels != null) {
            String[] ends = levels.trim().split("-", -1);
            JsonArray range = new JsonArray();
            range.add(ends[0].isEmpty() ? 0 : Integer.parseInt(ends[0]));
            String last = ends[ends.length - 1];
            range.add(last.isEmpty() ? Integer.MAX_VALUE : Integer.parseInt(last));
            row.add("levels", range);
        }
        row.addProperty("texture", VanillaTextures.NAMESPACE + ":" + name);
        rules.add(new Rule(Integer.parseInt(settings.getProperty("weight", "0").trim()), id.getPath(), row));
    }

    private static JsonArray names(Properties settings, Set<ResourceLocation> known, String... keys) {
        JsonArray names = new JsonArray();
        for (String key : keys) {
            for (String name : settings.getProperty(key, "").trim().split("\\s+")) {
                ResourceLocation id = ResourceLocation.tryParse(name);
                if (!name.isEmpty() && id != null && known.contains(id)) {
                    names.add(Export.name(id));
                }
            }
        }
        return names;
    }

    /** A plain name is beside the file, {@code ~/} is the optifine folder. */
    private static ResourceLocation texture(ResourceLocation file, String name) {
        String path = name.endsWith(".png") ? name : name + ".png";
        if (path.contains(":")) {
            return new ResourceLocation(path);
        }
        if (path.startsWith("~/")) {
            path = "optifine/" + path.substring(2);
        } else if (path.startsWith("./") || !path.contains("/")) {
            path = file.getPath().substring(0, file.getPath().lastIndexOf('/') + 1) + path.replaceFirst("^\\./", "");
        }
        return new ResourceLocation(file.getNamespace(), path);
    }
}
