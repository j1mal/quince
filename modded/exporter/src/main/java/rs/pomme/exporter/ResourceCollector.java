package rs.pomme.exporter;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Comparator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ForkJoinPool;
import java.util.function.Consumer;
import java.util.stream.Stream;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.resources.IoSupplier;
import net.minecraft.server.packs.resources.Resource;
import net.minecraft.server.packs.resources.ResourceManager;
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

    private static final int WORKERS = 4;

    private interface Reader {
        byte[] read() throws IOException;
    }

    private record Source(String mod, Reader file) {}

    /** The asset folders the client reads. */
    private static final List<String> FOLDERS = List.of("animations", "atlases", "blockstates", "font", "geo", "lang",
            "models", "particles", "sounds", "textures");

    /** The folders the client takes the game's own files of, in place of its newer ones. */
    private static final List<String> GAME_FOLDERS = List.of("models/block", "textures/block", "textures/entity",
            "textures/item");

    private final Path out;
    /** Every mod's version of each file, in load order. */
    private final Map<String, List<Source>> sources = new LinkedHashMap<>();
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
                list(id, file.getFile().findResource("assets"));
            } catch (Throwable e) {
                warn.accept("assets of " + id + ": " + e);
            }
        }
        write(Map.of());
    }

    /**
     * What a running client uses, vanilla's own files aside: the mods' files, those they
     * generate, and the enabled resource packs. {@code tints} are the items' colours, and
     * {@code vanilla} the game's own files that recordings need. {@code recorded} files replace
     * the mods' own.
     */
    void collect(ResourceManager resources, Map<String, JsonArray> tints, Set<ResourceLocation> vanilla,
            Map<String, byte[]> recorded) throws IOException {
        clear();
        Files.createDirectories(out);
        Files.writeString(out.resolve("pack.mcmeta"), METADATA);
        for (String folder : FOLDERS) {
            resources.listResourceStacks(folder, id -> true).forEach(this::add);
        }
        for (String namespace : resources.getNamespaces()) {
            ResourceLocation sounds = new ResourceLocation(namespace, "sounds.json");
            add(sounds, resources.getResourceStack(sounds));
        }
        for (String folder : GAME_FOLDERS) {
            resources.listResourceStacks(folder, id -> id.getNamespace().equals("minecraft")).forEach(this::addGame);
        }
        for (ResourceLocation id : vanilla) {
            Resource file = resources.getResourceOrThrow(id);
            sources.put(VanillaTextures.NAMESPACE + "/" + id.getPath(), List.of(new Source("vanilla", () -> {
                try (InputStream in = file.open()) {
                    return in.readAllBytes();
                }
            })));
        }
        JsonArray connected = ConnectedTextures.collect(resources, (path, pack, file) -> sources.put(path,
                List.of(new Source(pack, () -> {
                    try (InputStream in = file.get()) {
                        return in.readAllBytes();
                    }
                }))), warn);
        if (!connected.isEmpty()) {
            byte[] rules = connected.toString().getBytes(StandardCharsets.UTF_8);
            sources.put(ConnectedTextures.FILE, List.of(new Source("exporter", () -> rules)));
        }
        JsonObject models = ConnectedTextures.models(resources);
        if (models.size() > 0) {
            byte[] shapes = models.toString().getBytes(StandardCharsets.UTF_8);
            sources.put(ConnectedTextures.MODELS, List.of(new Source("exporter", () -> shapes)));
        }
        recorded.forEach((path, data) -> sources.put(path, List.of(new Source("recorded", () -> data))));
        write(tints);
    }

    /** The game's own version of a file, which a newer game may have changed. */
    private void addGame(ResourceLocation id, List<Resource> versions) {
        Resource own = versions.get(0);
        if (!own.sourcePackId().equals("vanilla")) {
            return;
        }
        String path = VanillaTextures.NAMESPACE + "/" + id.getPath();
        sources.put(path, List.of(new Source("vanilla", () -> {
            try (InputStream in = own.open()) {
                return in.readAllBytes();
            }
        })));
        if (path.endsWith(".png")) {
            addMetadata(id, path, own);
        }
    }

    private void add(ResourceLocation id, List<Resource> versions) {
        List<Source> added = new ArrayList<>();
        for (Resource version : versions) {
            if (!version.sourcePackId().equals("vanilla")) {
                added.add(new Source(version.sourcePackId(), () -> {
                    try (InputStream in = version.open()) {
                        return in.readAllBytes();
                    }
                }));
            }
        }
        if (added.isEmpty()) {
            return;
        }
        String path = id.getNamespace() + "/" + id.getPath();
        sources.put(path, added);
        if (path.endsWith(".png")) {
            addMetadata(id, path, versions.get(versions.size() - 1));
        }
    }

    /** A texture's animation. The game's listings leave these files out, and it takes them from the texture's own pack. */
    private void addMetadata(ResourceLocation id, String path, Resource texture) {
        ResourceLocation metadata = new ResourceLocation(id.getNamespace(), id.getPath() + ".mcmeta");
        IoSupplier<InputStream> file = texture.source().getResource(PackType.CLIENT_RESOURCES, metadata);
        if (file != null) {
            sources.put(path + ".mcmeta", List.of(new Source(texture.sourcePackId(), () -> {
                try (InputStream in = file.get()) {
                    return in.readAllBytes();
                }
            })));
        }
    }

    private void write(Map<String, JsonArray> tints) {
        ForkJoinPool pool = new ForkJoinPool(WORKERS);
        try {
            pool.submit(() -> sources.entrySet().parallelStream().forEach(e -> copy(e.getKey(), e.getValue()))).join();
        } finally {
            pool.shutdown();
        }
        for (ResourceLocation item : BuiltInRegistries.ITEM.keySet()) {
            if (!item.getNamespace().equals("minecraft")) {
                define(item, tints.get(item.toString()));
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
    private void define(ResourceLocation item, JsonArray tints) {
        Path assets = out.resolve("assets").resolve(item.getNamespace());
        Path definition = assets.resolve("items/" + item.getPath() + ".json");
        Path file = assets.resolve("models/item/" + item.getPath() + ".json");
        if (Files.exists(definition) || !Files.exists(file)) {
            return;
        }
        JsonObject root = new JsonObject();
        root.add("model", UseOverrides.convert(item.getNamespace() + ":item/" + item.getPath(), file, tints));
        try {
            Files.createDirectories(definition.getParent());
            Files.writeString(definition, root.toString());
        } catch (IOException e) {
            warn.accept("item definition of " + item + ": " + e);
        }
    }

    private void list(String mod, Path assets) throws IOException {
        if (!Files.isDirectory(assets)) {
            return;
        }
        List<Path> files;
        try (Stream<Path> walk = Files.walk(assets)) {
            files = walk.filter(Files::isRegularFile).toList();
        }
        for (Path file : files) {
            String relative = assets.relativize(file).toString().replace('\\', '/');
            sources.computeIfAbsent(relative, path -> new ArrayList<>()).add(new Source(mod, () -> Files.readAllBytes(file)));
        }
    }

    private void copy(String relative, List<Source> versions) {
        byte[] content = null;
        for (Source source : versions) {
            try {
                byte[] added = source.file().read();
                content = content == null ? added : merged(source.mod(), relative, content, added);
            } catch (Throwable e) {
                warn.accept("asset " + relative + " of " + source.mod() + ": " + e);
            }
        }
        if (content == null) {
            return;
        }
        try {
            Path target = out.resolve("assets").resolve(relative).normalize();
            if (!target.startsWith(out)) {
                throw new IOException("leaves the export folder");
            }
            if (relative.endsWith(".json")) {
                content = strict(content);
            }
            Files.createDirectories(target.getParent());
            Files.write(target, content);
        } catch (Throwable e) {
            warn.accept("asset " + relative + ": " + e);
        }
    }

    /**
     * The game accepts comments and unquoted names in JSON; the client doesn't. Fails, leaving
     * the file out, on JSON the game couldn't read either.
     */
    private static byte[] strict(byte[] json) {
        return JsonParser.parseString(new String(json, StandardCharsets.UTF_8)).toString().getBytes(StandardCharsets.UTF_8);
    }

    private byte[] merged(String mod, String path, byte[] before, byte[] added) {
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
        // The game applies every pack's blockstate file state by state, a later one replacing
        // what it lists: "" stands for every state, so nothing of the earlier files is left.
        if (path.endsWith(".json") && kind.equals("blockstates")) {
            JsonObject all = parse(before);
            JsonObject top = parse(added);
            if (all.get("variants") instanceof JsonObject variants && top.get("variants") instanceof JsonObject later) {
                for (var variant : later.entrySet()) {
                    Set<String> states = properties(variant.getKey());
                    variants.keySet().removeIf(key -> !later.has(key) && properties(key).containsAll(states));
                    variants.add(variant.getKey(), variant.getValue());
                }
                return all.toString().getBytes(StandardCharsets.UTF_8);
            }
        }
        warn.accept("asset " + path + ": " + mod + " replaces an earlier mod's");
        return added;
    }

    /** What a variant's key asks of a state: `facing=north,lit=true` in parts. */
    private static Set<String> properties(String key) {
        return key.isEmpty() ? Set.of() : Set.copyOf(List.of(key.split(",")));
    }

    private static JsonObject parse(byte[] json) {
        return JsonParser.parseString(new String(json, StandardCharsets.UTF_8)).getAsJsonObject();
    }
}
