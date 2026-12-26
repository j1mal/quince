package rs.pomme.exporter;

import com.google.gson.JsonObject;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import java.util.function.Consumer;
import net.minecraft.client.Minecraft;
import net.minecraft.locale.Language;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.packs.resources.Resource;
import net.minecraft.server.packs.resources.ResourceManager;

/** The texts no language file has: some mods name what they make from other mods' woods while the game runs. */
final class LangCapture {
    private LangCapture() {}

    /** Adds them to {@code files} as one more language file, by its path in the resources. */
    static void run(Minecraft game, Consumer<String> warn, Map<String, byte[]> files) {
        ResourceManager resources = game.getResourceManager();
        Set<String> filed = new HashSet<>();
        for (String language : new HashSet<>(List.of("en_us", game.getLanguageManager().getSelected()))) {
            for (String namespace : resources.getNamespaces()) {
                ResourceLocation id = new ResourceLocation(namespace, "lang/" + language + ".json");
                for (Resource file : resources.getResourceStack(id)) {
                    try (InputStream in = file.open()) {
                        Language.loadFromJson(in, (key, text) -> filed.add(key));
                    } catch (IOException | RuntimeException e) {
                        warn.accept("language " + id + " of " + file.sourcePackId() + ": " + e);
                    }
                }
            }
        }
        JsonObject made = new JsonObject();
        new TreeMap<>(Language.getInstance().getLanguageData()).forEach((key, text) -> {
            if (!filed.contains(key)) {
                made.addProperty(key, text);
            }
        });
        if (made.size() > 0) {
            files.put(ExporterMod.ID + "/lang/en_us.json", made.toString().getBytes(StandardCharsets.UTF_8));
        }
        ExporterMod.LOG.info("{} texts are in no language file", made.size());
    }
}
