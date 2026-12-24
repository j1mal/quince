package rs.pomme.exporter;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Arrays;
import java.util.Comparator;
import java.util.List;
import java.util.function.Consumer;
import java.util.stream.Stream;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.ResourceLocation;
import net.minecraftforge.fml.ModList;
import net.minecraftforge.forgespi.language.IModFileInfo;

/**
 * Copies every mod's {@code assets} into one resource pack, in mod load order. The game
 * keeps each mod as its own pack, so files it merges across packs are merged here.
 */
final class ResourceCollector {
    /** Valid from 1.20.1's format up to whatever the client is on. */
    private static final String METADATA = """
            {
              "pack": {
                "description": "Mod assets",
                "pack_format": 15,
                "supported_formats": [15, 9999],
                "min_format": 15,
                "max_format": 9999
              }
            }
            """;

    private final Path out;
    private final Consumer<String> warn;

    ResourceCollector(Path out, Consumer<String> warn) {
        this.out = out;
        this.warn = warn;
    }

    void collect() throws IOException {
        clear();
        Files.createDirectories(out);
        Files.writeString(out.resolve("pack.mcmeta"), METADATA);
        for (IModFileInfo file : ModList.get().getModFiles()) {
            String id = file.getMods().isEmpty() ? file.getFile().getFileName() : file.getMods().get(0).getModId();
            if (id.equals("minecraft")) {
                continue;
            }
            try {
                copy(id, file.getFile().findResource("assets"));
            } catch (Throwable e) {
                warn.accept("assets of " + id + ": " + e);
            }
        }
        for (ResourceLocation item : BuiltInRegistries.ITEM.keySet()) {
            if (!item.getNamespace().equals("minecraft")) {
                define(item);
            }
        }
    }

    /** Files an earlier export left would otherwise mix into this one. */
    private void clear() throws IOException {
        // Only ever a folder this class wrote.
        if (!Files.exists(out.resolve("pack.mcmeta"))) {
            return;
        }
        List<Path> old;
        try (Stream<Path> walk = Files.walk(out)) {
            old = walk.sorted(Comparator.reverseOrder()).toList();
        }
        for (Path path : old) {
            Files.delete(path);
        }
    }

    /** Newer clients find an item's model through a definition file, which 1.20.1 has none of. */
    private void define(ResourceLocation item) {
        Path assets = out.resolve("assets").resolve(item.getNamespace());
        Path definition = assets.resolve("items/" + item.getPath() + ".json");
        if (Files.exists(definition) || !Files.exists(assets.resolve("models/item/" + item.getPath() + ".json"))) {
            return;
        }
        JsonObject model = new JsonObject();
        model.addProperty("type", "minecraft:model");
        model.addProperty("model", item.getNamespace() + ":item/" + item.getPath());
        JsonObject root = new JsonObject();
        root.add("model", model);
        try {
            Files.createDirectories(definition.getParent());
            Files.writeString(definition, root.toString());
        } catch (IOException e) {
            warn.accept("item definition of " + item + ": " + e);
        }
    }

    private void copy(String mod, Path assets) throws IOException {
        if (!Files.isDirectory(assets)) {
            return;
        }
        List<Path> files;
        try (Stream<Path> walk = Files.walk(assets)) {
            files = walk.filter(Files::isRegularFile).toList();
        }
        for (Path file : files) {
            String relative = assets.relativize(file).toString().replace('\\', '/');
            try {
                Path target = out.resolve("assets").resolve(relative).normalize();
                if (!target.startsWith(out)) {
                    throw new IOException("leaves the export folder");
                }
                Files.createDirectories(target.getParent());
                Files.write(target, merged(mod, relative, target, Files.readAllBytes(file)));
            } catch (Throwable e) {
                warn.accept("asset " + relative + " of " + mod + ": " + e);
            }
        }
    }

    private byte[] merged(String mod, String path, Path existing, byte[] added) throws IOException {
        if (!Files.exists(existing)) {
            return added;
        }
        byte[] before = Files.readAllBytes(existing);
        if (Arrays.equals(before, added)) {
            return added;
        }
        String[] parts = path.split("/");
        String kind = parts.length > 1 ? parts[1] : "";
        if (path.endsWith(".json") && List.of("atlases", "lang", "sounds.json").contains(kind)) {
            JsonObject all = parse(before);
            for (var entry : parse(added).entrySet()) {
                if (kind.equals("atlases") && all.get(entry.getKey()) instanceof JsonArray sources) {
                    sources.addAll(entry.getValue().getAsJsonArray());
                } else {
                    all.add(entry.getKey(), entry.getValue());
                }
            }
            return all.toString().getBytes(StandardCharsets.UTF_8);
        }
        warn.accept("asset " + path + ": " + mod + " replaces an earlier mod's");
        return added;
    }

    private static JsonObject parse(byte[] json) {
        return JsonParser.parseString(new String(json, StandardCharsets.UTF_8)).getAsJsonObject();
    }
}
