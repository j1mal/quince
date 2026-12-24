package rs.pomme.exporter;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import java.util.TreeSet;

/**
 * A model's 1.20.1 {@code overrides} for an item in use, as the item definition later versions
 * have for them. Overrides on anything else (a clock's time, a mod's own property) are left out.
 */
final class UseOverrides {
    /** Properties that are 1 while the item is in use. {@code pull} goes up by 1 a second. */
    private static final Set<String> IN_USE = Set.of("pulling", "blocking", "throwing");

    private record Override(String model, Map<String, Float> when) {
        boolean matches(boolean using, float pull) {
            return when.entrySet().stream().allMatch(
                    e -> (IN_USE.contains(e.getKey()) ? (using ? 1 : 0) : using ? pull : 0) >= e.getValue());
        }
    }

    private UseOverrides() {}

    /** The definition's {@code model} for the item whose model {@code name} is in {@code file}. */
    static JsonObject convert(String name, Path file, JsonArray tints) {
        List<Override> overrides;
        try {
            overrides = read(JsonParser.parseString(Files.readString(file)).getAsJsonObject());
        } catch (Exception e) {
            overrides = List.of();
        }
        String idle = pick(name, overrides, false, 0);
        String used = pick(name, overrides, true, 0);
        TreeSet<Float> pulls = new TreeSet<>();
        overrides.forEach(override -> {
            Float pull = override.when.get("pull");
            if (pull != null && pull > 0) {
                pulls.add(pull);
            }
        });
        JsonArray entries = new JsonArray();
        String before = used;
        for (float pull : pulls) {
            String model = pick(name, overrides, true, pull);
            if (!model.equals(before)) {
                JsonObject entry = new JsonObject();
                entry.addProperty("threshold", pull);
                entry.add("model", model(model, tints));
                entries.add(entry);
                before = model;
            }
        }
        JsonObject using = model(used, tints);
        if (!entries.isEmpty()) {
            JsonObject range = new JsonObject();
            range.addProperty("type", "minecraft:range_dispatch");
            range.addProperty("property", "minecraft:use_duration");
            range.addProperty("scale", 0.05);
            range.add("entries", entries);
            range.add("fallback", using);
            using = range;
        } else if (used.equals(idle)) {
            return using;
        }
        JsonObject condition = new JsonObject();
        condition.addProperty("type", "minecraft:condition");
        condition.addProperty("property", "minecraft:using_item");
        condition.add("on_true", using);
        condition.add("on_false", model(idle, tints));
        return condition;
    }

    private static List<Override> read(JsonObject model) {
        List<Override> overrides = new ArrayList<>();
        if (!(model.get("overrides") instanceof JsonArray all)) {
            return overrides;
        }
        for (JsonElement element : all) {
            JsonObject override = element.getAsJsonObject();
            Map<String, Float> when = new TreeMap<>();
            for (var entry : override.getAsJsonObject("predicate").entrySet()) {
                when.put(entry.getKey().replaceFirst("^minecraft:", ""), entry.getValue().getAsFloat());
            }
            if (when.keySet().stream().allMatch(key -> key.equals("pull") || IN_USE.contains(key))) {
                overrides.add(new Override(override.get("model").getAsString(), when));
            }
        }
        return overrides;
    }

    /** The last override that matches wins, as in {@code ItemOverrides.resolve}. */
    private static String pick(String model, List<Override> overrides, boolean using, float pull) {
        for (Override override : overrides) {
            if (override.matches(using, pull)) {
                model = override.model;
            }
        }
        return model;
    }

    private static JsonObject model(String name, JsonArray tints) {
        JsonObject model = new JsonObject();
        model.addProperty("type", "minecraft:model");
        model.addProperty("model", name);
        if (tints != null) {
            model.add("tints", tints.deepCopy());
        }
        return model;
    }
}
