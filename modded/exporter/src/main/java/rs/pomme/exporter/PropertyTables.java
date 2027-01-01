package rs.pomme.exporter;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import java.util.function.Consumer;
import net.minecraft.core.particles.ParticleType;
import net.minecraft.core.particles.SimpleParticleType;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.entity.EquipmentSlot;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.food.FoodProperties;
import net.minecraft.world.item.ArmorItem;
import net.minecraft.world.item.BowItem;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.RecordItem;
import net.minecraft.world.item.SwordItem;
import net.minecraft.world.item.TieredItem;
import net.minecraft.world.item.UseAnim;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.SoundType;
import net.minecraftforge.common.ToolAction;
import net.minecraftforge.common.ToolActions;
import net.minecraftforge.coremod.api.ASMAPI;

/**
 * What the client predicts from a block's or an item's own code rather than from data the
 * server sends: {@code block_sounds.json}, {@code movement.json}, {@code items.json} and
 * {@code particles.json}. A value a mod can't give is reported and left out.
 */
final class PropertyTables {
    /** The event an intentionally silent action plays. */
    private static final String SILENT = "intentionally_empty";

    /**
     * What later versions call the way an item is held while in use. A crossbow is left out: whether
     * it starts depends on what is loaded.
     */
    private static final Map<UseAnim, String> HELD = Map.of(UseAnim.BLOCK, "block", UseAnim.BOW, "bow",
            UseAnim.SPEAR, "trident", UseAnim.SPYGLASS, "spyglass", UseAnim.TOOT_HORN, "toot_horn",
            UseAnim.BRUSH, "brush");

    private record Mining(ToolAction action, Block sample, String tag) {}

    /** The tags a digging tool is fast on, and a block of each to read the speed from. */
    private static final List<Mining> MINING = List.of(
            new Mining(ToolActions.PICKAXE_DIG, Blocks.STONE, "mineable/pickaxe"),
            new Mining(ToolActions.AXE_DIG, Blocks.OAK_PLANKS, "mineable/axe"),
            new Mining(ToolActions.SHOVEL_DIG, Blocks.DIRT, "mineable/shovel"),
            new Mining(ToolActions.HOE_DIG, Blocks.HAY_BLOCK, "mineable/hoe"));

    private final Consumer<String> warn;

    PropertyTables(Consumer<String> warn) {
        this.warn = warn;
    }

    private interface Fill {
        void into(JsonObject row) throws Throwable;
    }

    /** Runs one part of a row by itself, so a broken value costs only itself. */
    private void part(String owner, String what, JsonObject row, Fill fill) {
        try {
            fill.into(row);
        } catch (Throwable e) {
            warn.accept(owner + ": " + what + ": " + e);
        }
    }

    JsonObject blockSounds(List<Export.BlockEntry> blocks) {
        Map<JsonObject, Integer> types = new LinkedHashMap<>();
        JsonObject byBlock = new JsonObject();
        for (Export.BlockEntry entry : blocks) {
            part(entry.name(), "sound type", byBlock, all -> {
                JsonObject type = soundType(entry.block().defaultBlockState().getSoundType());
                Integer known = types.putIfAbsent(type, types.size());
                all.addProperty(entry.name(), known == null ? types.size() - 1 : known);
            });
        }
        JsonArray list = new JsonArray();
        types.keySet().forEach(list::add);
        JsonObject root = new JsonObject();
        root.add("types", list);
        root.add("blocks", byBlock);
        return root;
    }

    private static JsonObject soundType(SoundType type) {
        JsonObject row = new JsonObject();
        row.addProperty("volume", type.getVolume());
        row.addProperty("pitch", type.getPitch());
        row.addProperty("break_event", event(type.getBreakSound()));
        row.addProperty("step_event", event(type.getStepSound()));
        row.addProperty("place_event", event(type.getPlaceSound()));
        row.addProperty("hit_event", event(type.getHitSound()));
        row.addProperty("fall_event", event(type.getFallSound()));
        return row;
    }

    private static String event(SoundEvent sound) {
        String name = Export.name(sound.getLocation());
        return name.equals(SILENT) ? "" : name;
    }

    /** Lists only the blocks that move entities differently from a plain one. */
    Map<String, JsonObject> movement(List<Export.BlockEntry> blocks) {
        Map<String, JsonObject> rows = new TreeMap<>();
        for (Export.BlockEntry entry : blocks) {
            JsonObject row = new JsonObject();
            part(entry.name(), "friction", row, r -> differing(r, "friction", entry.block().getFriction(), 0.6f));
            part(entry.name(), "speed factor", row,
                    r -> differing(r, "speed_factor", entry.block().getSpeedFactor(), 1));
            part(entry.name(), "jump factor", row,
                    r -> differing(r, "jump_factor", entry.block().getJumpFactor(), 1));
            if (row.size() > 0) {
                rows.put(entry.name(), row);
            }
        }
        return rows;
    }

    private static void differing(JsonObject row, String key, float value, float usual) {
        if (value != usual) {
            row.addProperty(key, value);
        }
    }

    /** Whether the item's class does something of its own when used. {@code Item}'s only eats. */
    private static boolean startsUse(Item item) throws NoSuchMethodException {
        return item.getClass()
                .getMethod(ASMAPI.mapMethod("m_7203_"), Level.class, Player.class, InteractionHand.class)
                .getDeclaringClass() != Item.class;
    }

    Map<String, JsonObject> items() {
        Map<String, JsonObject> rows = new TreeMap<>();
        for (Item item : BuiltInRegistries.ITEM) {
            String name = Export.name(BuiltInRegistries.ITEM.getKey(item));
            JsonObject row = new JsonObject();
            part(name, "item", row, r -> item(name, item, new ItemStack(item), r));
            rows.put(name, row);
        }
        return rows;
    }

    private void item(String name, Item item, ItemStack stack, JsonObject row) {
        part(name, "stack size", row, r -> r.addProperty("max_stack_size", stack.getMaxStackSize()));
        part(name, "name", row, r -> {
            ResourceLocation id = BuiltInRegistries.ITEM.getKey(item);
            if (id.getNamespace().equals("minecraft")) {
                return;
            }
            Component text = item.getName(stack);
            // What every item is called that says nothing of it itself.
            String usual = net.minecraft.Util.makeDescriptionId(item instanceof net.minecraft.world.item.BlockItem ? "block" : "item", id);
            if (!text.equals(Component.translatable(usual)) && !text.getString().isEmpty()) {
                r.add("name", Component.Serializer.toJsonTree(text));
            }
        });
        part(name, "durability", row, r -> {
            if (stack.getMaxDamage() > 0) {
                r.addProperty("max_damage", stack.getMaxDamage());
            }
        });
        part(name, "rarity", row, r -> {
            // A mod can add rarities; those have no equivalent to name.
            String rarity = stack.getRarity().name().toLowerCase(java.util.Locale.ROOT);
            if (List.of("uncommon", "rare", "epic").contains(rarity)) {
                r.addProperty("rarity", rarity);
            }
        });
        part(name, "food", row, r -> {
            FoodProperties food = stack.getFoodProperties(null);
            if (food != null) {
                r.add("food", food(food));
            }
        });
        part(name, "use", row, r -> {
            UseAnim animation = stack.getUseAnimation();
            if (animation == UseAnim.EAT || animation == UseAnim.DRINK) {
                JsonObject consume = new JsonObject();
                consume.addProperty("ticks", stack.getUseDuration());
                consume.addProperty("animation", animation == UseAnim.EAT ? "eat" : "drink");
                SoundEvent sound = animation == UseAnim.EAT ? stack.getEatingSound() : stack.getDrinkingSound();
                consume.addProperty("sound", event(sound));
                r.add("consume", consume);
            } else if (HELD.containsKey(animation) && stack.getUseDuration() > 0 && startsUse(item)) {
                JsonObject hold = new JsonObject();
                hold.addProperty("ticks", stack.getUseDuration());
                hold.addProperty("animation", HELD.get(animation));
                hold.addProperty("needs_ammo", item instanceof BowItem);
                r.add("hold", hold);
            }
        });
        part(name, "tool", row, r -> {
            JsonObject tool = tool(item, stack);
            if (tool != null) {
                r.add("tool", tool);
            }
        });
        if (item instanceof ArmorItem armor) {
            part(name, "equipment", row, r -> {
                JsonObject equipment = new JsonObject();
                EquipmentSlot slot = armor.getEquipmentSlot();
                equipment.addProperty("slot", slot.getName());
                equipment.addProperty("sound", event(armor.getEquipSound()));
                r.add("equipment", equipment);
            });
        }
        if (item instanceof RecordItem record) {
            part(name, "record", row, r -> {
                JsonObject song = new JsonObject();
                song.addProperty("sound", event(record.getSound()));
                song.addProperty("ticks", record.getLengthInTicks());
                r.add("record", song);
            });
        }
    }

    private static JsonObject food(FoodProperties food) {
        JsonObject row = new JsonObject();
        row.addProperty("nutrition", food.getNutrition());
        row.addProperty("saturation_modifier", food.getSaturationModifier());
        row.addProperty("always_edible", food.canAlwaysEat());
        return row;
    }

    private static JsonObject tool(Item item, ItemStack stack) {
        JsonObject row = new JsonObject();
        if (item instanceof SwordItem) {
            row.addProperty("sword", true);
            return row;
        }
        JsonObject speeds = new JsonObject();
        for (Mining mining : MINING) {
            if (stack.canPerformAction(mining.action())) {
                speeds.addProperty(mining.tag(), stack.getDestroySpeed(mining.sample().defaultBlockState()));
            }
        }
        if (speeds.size() == 0) {
            return null;
        }
        row.add("speeds", speeds);
        if (item instanceof TieredItem tiered) {
            row.addProperty("level", tiered.getTier().getLevel());
        }
        return row;
    }

    /** Whether a type carries nothing after its id, and is shown however far away it is. */
    Map<String, JsonObject> particles() {
        Map<String, JsonObject> rows = new TreeMap<>();
        for (ParticleType<?> type : BuiltInRegistries.PARTICLE_TYPE) {
            ResourceLocation key = BuiltInRegistries.PARTICLE_TYPE.getKey(type);
            JsonObject row = new JsonObject();
            row.addProperty("simple", type instanceof SimpleParticleType);
            row.addProperty("always_show", type.getOverrideLimiter());
            rows.put(Export.name(key), row);
        }
        return rows;
    }
}
