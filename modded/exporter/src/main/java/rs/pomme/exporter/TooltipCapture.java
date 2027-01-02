package rs.pomme.exporter;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import java.io.BufferedWriter;
import java.io.IOException;
import java.lang.reflect.Method;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.TreeMap;
import java.util.function.Consumer;
import net.minecraft.client.Minecraft;
import net.minecraft.client.renderer.block.model.BakedQuad;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.util.RandomSource;
import net.minecraft.world.effect.MobEffect;
import net.minecraft.world.effect.MobEffectCategory;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.EquipmentSlot;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.ai.attributes.AttributeSupplier;
import net.minecraft.world.entity.ai.attributes.Attributes;
import net.minecraft.world.entity.ai.attributes.DefaultAttributes;
import net.minecraft.world.item.Equipable;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.item.TooltipFlag;
import net.minecraft.world.item.alchemy.Potion;
import net.minecraft.world.item.alchemy.PotionUtils;
import net.minecraft.world.item.enchantment.Enchantment;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.CocoaBlock;
import net.minecraft.world.level.block.CropBlock;
import net.minecraft.world.level.block.NetherWartBlock;
import net.minecraft.world.level.block.StemBlock;
import net.minecraft.world.level.block.SweetBerryBushBlock;
import net.minecraftforge.fml.ModList;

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
        root.add("blocks", blocks());
        root.add("mods", mods());
        root.add("entities", entities());
        root.add("effects", effects());
        root.add("armor_hud", armorHud());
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
                JsonObject row = lines(game, stack);
                JsonObject held = new JsonObject();
                for (HeldKeys key : HeldKeys.values()) {
                    JsonObject other = key.during(() -> lines(game, stack));
                    if (!other.equals(row)) {
                        held.add(key.id, other);
                    }
                }
                if (held.size() > 0) {
                    row.add("held", held);
                }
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

    /** The lines as they are now, with whatever key is held. */
    private static JsonObject lines(Minecraft game, ItemStack stack) {
        List<Component> own = new ArrayList<>();
        stack.getItem().appendHoverText(stack, game.level, own, TooltipFlag.NORMAL);
        return row(json(stack.getTooltipLines(game.player, TooltipFlag.NORMAL)), json(own));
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

    /** What the name of a block doesn't say: which item it is, and when a crop is grown. */
    private static JsonObject blocks() {
        Map<String, JsonObject> rows = new TreeMap<>();
        for (Block block : BuiltInRegistries.BLOCK) {
            ResourceLocation name = BuiltInRegistries.BLOCK.getKey(block);
            ResourceLocation item = BuiltInRegistries.ITEM.getKey(block.asItem());
            JsonObject row = new JsonObject();
            if (block.asItem() != Items.AIR && !item.equals(name)) {
                row.addProperty("item", Export.name(item));
            }
            int grown = block instanceof CropBlock crop ? crop.getMaxAge()
                    : block instanceof StemBlock ? StemBlock.MAX_AGE
                    : block instanceof CocoaBlock ? CocoaBlock.MAX_AGE
                    : block instanceof SweetBerryBushBlock ? SweetBerryBushBlock.MAX_AGE
                    : block instanceof NetherWartBlock ? NetherWartBlock.MAX_AGE : 0;
            if (grown > 0) {
                row.addProperty("crop", grown);
            }
            if (row.size() > 0) {
                rows.put(Export.name(name), row);
            }
        }
        return object(rows);
    }

    /** Mobs' own health and armour, which the server only sends once something changes them. */
    @SuppressWarnings("unchecked")
    private static JsonObject entities() {
        Map<String, JsonObject> rows = new TreeMap<>();
        for (EntityType<?> type : BuiltInRegistries.ENTITY_TYPE) {
            if (!DefaultAttributes.hasSupplier(type)) {
                continue;
            }
            AttributeSupplier own = DefaultAttributes.getSupplier((EntityType<? extends LivingEntity>) type);
            JsonObject row = new JsonObject();
            row.addProperty("max_health", own.getValue(Attributes.MAX_HEALTH));
            if (own.hasAttribute(Attributes.ARMOR) && own.getValue(Attributes.ARMOR) > 0) {
                row.addProperty("armor", own.getValue(Attributes.ARMOR));
            }
            rows.put(Export.name(BuiltInRegistries.ENTITY_TYPE.getKey(type)), row);
        }
        return object(rows);
    }

    /** What the client's list of effects goes by, for the ones mods add. */
    private static JsonObject effects() {
        Map<String, JsonObject> rows = new TreeMap<>();
        for (MobEffect effect : BuiltInRegistries.MOB_EFFECT) {
            ResourceLocation name = BuiltInRegistries.MOB_EFFECT.getKey(effect);
            if (!name.getNamespace().equals("minecraft")) {
                JsonObject row = new JsonObject();
                row.addProperty("color", effect.getColor() & 0xFFFFFF);
                row.addProperty("beneficial", effect.getCategory() == MobEffectCategory.BENEFICIAL);
                rows.put(name.toString(), row);
            }
        }
        return object(rows);
    }

    /** The picture Immersive Armor HUD gives each wearable item, asked of the mod itself. */
    private static JsonObject armorHud() {
        JsonObject pictures = new JsonObject();
        if (!ModList.get().isLoaded("immersivearmorhud")) {
            return pictures;
        }
        try {
            Method textureFor = Class.forName("toni.immersivearmorhud.foundation.ArmorHUDResourceListener")
                    .getMethod("textureFor", Item.class);
            for (Item item : BuiltInRegistries.ITEM) {
                Equipable worn = Equipable.get(new ItemStack(item));
                if (worn != null && worn.getEquipmentSlot().isArmor()) {
                    pictures.addProperty(Export.name(BuiltInRegistries.ITEM.getKey(item)),
                            textureFor.invoke(null, item).toString());
                }
            }
        } catch (ReflectiveOperationException | RuntimeException e) {
            ExporterMod.LOG.warn("No pictures of worn armour", e);
        }
        return pictures;
    }

    private static JsonObject mods() {
        JsonObject names = new JsonObject();
        ModList.get().getMods().forEach(mod -> names.addProperty(mod.getModId(), mod.getDisplayName()));
        return names;
    }

    private static final String QUARK = "org.violetmoon.quark.content.client.module.ImprovedTooltipsModule";

    /** The items Quark's tooltips of enchanted books choose from, as its settings have them. */
    private static List<?> quarkItems(String field) {
        try {
            return (List<?>) Class.forName(QUARK).getField(field).get(null);
        } catch (ReflectiveOperationException | LinkageError e) {
            return List.of();
        }
    }

    private static Optional<Item> item(String id) {
        return Optional.ofNullable(ResourceLocation.tryParse(id)).flatMap(BuiltInRegistries.ITEM::getOptional);
    }

    /** The texture of an item whose model is flat. */
    private static Optional<String> picture(Item item) {
        var model = Minecraft.getInstance().getItemRenderer().getItemModelShaper().getItemModel(new ItemStack(item));
        var quads = model == null ? List.<BakedQuad>of() : model.getQuads(null, null, RandomSource.create());
        return quads.stream().findFirst().map(quad -> quad.getSprite().contents().name().toString());
    }

    private JsonObject enchantments() {
        Map<Item, String> shown = new LinkedHashMap<>();
        for (Object id : quarkItems("enchantingStacks")) {
            item(id.toString()).ifPresent(item -> picture(item).ifPresent(name -> shown.put(item, name)));
        }
        Map<Enchantment, List<Item>> more = new HashMap<>();
        for (Object line : quarkItems("enchantingAdditionalStacks")) {
            String[] parts = line.toString().split("=", 2);
            ResourceLocation id = ResourceLocation.tryParse(parts[0]);
            if (parts.length == 2 && id != null && BuiltInRegistries.ENCHANTMENT.containsKey(id)) {
                more.put(BuiltInRegistries.ENCHANTMENT.get(id), Arrays.stream(parts[1].split(","))
                        .flatMap(name -> item(name).stream()).toList());
            }
        }
        Map<String, JsonObject> rows = new TreeMap<>();
        for (Enchantment enchantment : BuiltInRegistries.ENCHANTMENT) {
            JsonObject row = new JsonObject();
            row.addProperty("max_level", enchantment.getMaxLevel());
            row.addProperty("curse", enchantment.isCurse());
            JsonArray fits = new JsonArray();
            shown.forEach((item, picture) -> {
                if (enchantment.canEnchant(new ItemStack(item))) {
                    fits.add(picture);
                }
            });
            more.getOrDefault(enchantment, List.of()).forEach(item -> picture(item).ifPresent(fits::add));
            if (!fits.isEmpty()) {
                row.add("fits", fits);
            }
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
