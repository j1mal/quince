package rs.pomme.exporter;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import java.io.BufferedWriter;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import java.util.function.Consumer;
import net.minecraft.client.Minecraft;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.chat.Component;
import net.minecraft.world.entity.EquipmentSlot;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.TooltipFlag;
import net.minecraft.world.item.alchemy.Potion;
import net.minecraft.world.item.alchemy.PotionUtils;
import net.minecraft.world.item.enchantment.Enchantment;

/**
 * What mods write under an item's name: {@code tooltips.json}. Only a plain stack's lines are
 * known, so whatever a mod reads from the stack's own data is missing.
 */
final class TooltipCapture {
    /** A tooltip longer than this is a mistake. */
    private static final int MAX_LINES = 64;

    private final Consumer<String> warn;

    TooltipCapture(Consumer<String> warn) {
        this.warn = warn;
    }

    void write(Minecraft game, Path file) throws IOException {
        JsonObject root = new JsonObject();
        root.add("items", items(game));
        root.add("enchantments", enchantments());
        root.add("potions", potions());
        try (BufferedWriter w = Files.newBufferedWriter(file)) {
            ClientExport.JSON.toJson(root, w);
        }
    }

    private JsonObject items(Minecraft game) {
        Map<String, JsonObject> rows = new TreeMap<>();
        for (Item item : BuiltInRegistries.ITEM) {
            String name = Export.name(BuiltInRegistries.ITEM.getKey(item));
            try {
                ItemStack stack = new ItemStack(item);
                List<Component> own = new ArrayList<>();
                item.appendHoverText(stack, game.level, own, TooltipFlag.NORMAL);
                JsonObject row = row(json(stack.getTooltipLines(game.player, TooltipFlag.NORMAL)), json(own));
                put(row, "modifiers", modifiers(stack));
                if (stack.hasFoil()) {
                    row.addProperty("foil", true);
                }
                if (row.size() > 0) {
                    rows.put(name, row);
                }
            } catch (Throwable e) {
                warn.accept("tooltip " + name + ": " + e);
            }
        }
        return object(rows);
    }

    private static List<JsonElement> json(List<Component> lines) {
        List<JsonElement> json = new ArrayList<>();
        for (Component line : lines.subList(0, Math.min(lines.size(), MAX_LINES))) {
            json.add(Component.Serializer.toJsonTree(line));
        }
        return json;
    }

    /**
     * The name is the first line. What the item says itself stands apart from what follows, as a
     * stack's enchantments and lore go between; so do the modifiers, as a stack may have others.
     */
    private static JsonObject row(List<JsonElement> lines, List<JsonElement> own) {
        List<JsonElement> rest = new ArrayList<>();
        for (int i = 1; i < lines.size(); i++) {
            boolean heads = i + 1 < lines.size() && lines.get(i + 1).toString().contains("\"item.modifiers.");
            String line = lines.get(i).toString();
            if (!heads && !line.contains("\"item.modifiers.") && !line.contains("\"attribute.modifier.")) {
                rest.add(lines.get(i));
            }
        }
        JsonArray text = new JsonArray();
        JsonArray after = new JsonArray();
        boolean first = rest.size() >= own.size() && rest.subList(0, own.size()).equals(own);
        for (int i = 0; i < rest.size(); i++) {
            (first && i < own.size() ? text : after).add(rest.get(i));
        }
        JsonObject row = new JsonObject();
        put(row, "text", text);
        put(row, "after", after);
        return row;
    }

    private static JsonArray modifiers(ItemStack stack) {
        JsonArray rows = new JsonArray();
        for (EquipmentSlot slot : EquipmentSlot.values()) {
            stack.getAttributeModifiers(slot).forEach((attribute, modifier) -> {
                JsonObject row = new JsonObject();
                row.addProperty("slot", slot.getName());
                row.addProperty("attribute", Export.name(BuiltInRegistries.ATTRIBUTE.getKey(attribute)));
                row.addProperty("name", attribute.getDescriptionId());
                row.addProperty("amount", modifier.getAmount());
                row.addProperty("operation", modifier.getOperation().toValue());
                row.addProperty("id", modifier.getId().toString().replace("-", ""));
                rows.add(row);
            });
        }
        return rows;
    }

    private static void put(JsonObject row, String key, JsonArray lines) {
        if (!lines.isEmpty()) {
            row.add(key, lines);
        }
    }

    private JsonObject enchantments() {
        Map<String, JsonObject> rows = new TreeMap<>();
        for (Enchantment enchantment : BuiltInRegistries.ENCHANTMENT) {
            JsonObject row = new JsonObject();
            row.addProperty("max_level", enchantment.getMaxLevel());
            row.addProperty("curse", enchantment.isCurse());
            rows.put(Export.name(BuiltInRegistries.ENCHANTMENT.getKey(enchantment)), row);
        }
        return object(rows);
    }

    private JsonObject potions() {
        Map<String, JsonObject> rows = new TreeMap<>();
        for (Potion potion : BuiltInRegistries.POTION) {
            String name = Export.name(BuiltInRegistries.POTION.getKey(potion));
            try {
                JsonObject row = new JsonObject();
                row.addProperty("name", potion.getName(""));
                row.addProperty("color", PotionUtils.getColor(potion));
                row.add("drink", effects(potion, 1));
                row.add("lingering", effects(potion, 0.25F));
                row.add("arrow", effects(potion, 0.125F));
                rows.put(name, row);
            } catch (Throwable e) {
                warn.accept("potion " + name + ": " + e);
            }
        }
        return object(rows);
    }

    private static JsonArray effects(Potion potion, float duration) {
        List<Component> lines = new ArrayList<>();
        PotionUtils.addPotionTooltip(potion.getEffects(), lines, duration);
        JsonArray json = new JsonArray();
        lines.forEach(line -> json.add(Component.Serializer.toJsonTree(line)));
        return json;
    }

    private static JsonObject object(Map<String, JsonObject> rows) {
        JsonObject all = new JsonObject();
        rows.forEach(all::add);
        return all;
    }
}
