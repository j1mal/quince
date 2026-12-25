package rs.pomme.exporter;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonPrimitive;
import io.netty.buffer.ByteBufUtil;
import java.io.BufferedWriter;
import java.io.ByteArrayOutputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Collection;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.function.Consumer;
import net.minecraft.client.Minecraft;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.NbtIo;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.world.flag.FeatureFlagSet;
import net.minecraft.world.item.CreativeModeTab;
import net.minecraft.world.item.CreativeModeTabs;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.TooltipFlag;
import net.minecraftforge.common.CreativeModeTabRegistry;
import net.minecraftforge.fml.ModList;

/** The creative inventory's tabs as the game shows them: {@code creative_tabs.json}. */
final class CreativeCapture {
    private static final ResourceLocation TAB_IMAGE =
            new ResourceLocation("textures/gui/container/creative_inventory/tabs.png");
    private static final String BACKGROUNDS = "minecraft:textures/gui/container/creative_inventory/tab_";
    private static final int LABEL_COLOR = 0x404040;
    private static final int SLOT_COLOR = 0x80FFFFFF;
    private static final int MAX_LINES = 64;

    private final Consumer<String> warn;
    private final Map<JsonElement, Integer> lines = new LinkedHashMap<>();
    /** By what a stack is written as; its row is its place here. */
    private final Map<JsonElement, Integer> places = new HashMap<>();
    private final JsonArray stacks = new JsonArray();

    CreativeCapture(Consumer<String> warn) {
        this.warn = warn;
    }

    void write(Minecraft game, Path file) throws IOException {
        FeatureFlagSet features = game.getConnection().enabledFeatures();
        HolderLookup.Provider registries = game.level.registryAccess();
        List<CreativeModeTab> all = CreativeModeTabs.allTabs();
        // With an operator's rights first, so that the game is left without.
        CreativeModeTabs.tryRebuildTabContents(features, true, registries);
        Map<CreativeModeTab, Contents> operator = contents(all);
        CreativeModeTabs.tryRebuildTabContents(features, false, registries);
        Map<CreativeModeTab, Contents> plain = contents(all);

        List<CreativeModeTab> shown = new ArrayList<>(CreativeModeTabRegistry.getSortedCreativeModeTabs());
        int paged = shown.size();
        shown.addAll(CreativeModeTabRegistry.getDefaultTabs());
        JsonArray tabs = new JsonArray();
        for (int i = 0; i < shown.size(); i++) {
            CreativeModeTab tab = shown.get(i);
            JsonObject row = row(game, tab);
            row.addProperty("place", all.indexOf(tab));
            if (i >= paged) {
                row.addProperty("every_page", true);
            }
            Contents contents = plain.get(tab);
            contents.write(row, "items", "search");
            Contents more = operator.get(tab);
            if (!more.equals(contents)) {
                more.write(row, "operator_items", "operator_search");
            }
            tabs.add(row);
        }
        JsonObject jei = null;
        if (ModList.get().isLoaded("jei") && SearchCapture.used()) {
            try {
                jei = new SearchCapture().write(RecipeCapture.runtime(), stack -> place(game, stack));
            } catch (Throwable e) {
                warn.accept("creative search: " + e);
            }
        }
        JsonObject root = new JsonObject();
        JsonArray texts = new JsonArray();
        lines.keySet().forEach(texts::add);
        root.add("lines", texts);
        root.add("stacks", stacks);
        root.add("tabs", tabs);
        if (jei != null) {
            root.add("jei", jei);
        }
        try (BufferedWriter w = Files.newBufferedWriter(file)) {
            ClientExport.JSON.toJson(root, w);
        }
        ExporterMod.LOG.info("Captured {} creative tabs with {} stacks", tabs.size(), stacks.size());
    }

    private JsonObject row(Minecraft game, CreativeModeTab tab) {
        JsonObject row = new JsonObject();
        row.addProperty("id", CreativeModeTabRegistry.getName(tab).toString());
        row.addProperty("type", tab.getType().name().toLowerCase(Locale.ROOT));
        row.add("title", json(tab.getDisplayName()));
        try {
            if (!tab.getIconItem().isEmpty()) {
                row.addProperty("icon", place(game, tab.getIconItem()));
            }
        } catch (Throwable e) {
            warn.accept("creative tab " + row.get("id") + ": icon: " + e);
        }
        flag(row, "aligned_right", tab.isAlignedRight());
        flag(row, "no_title", !tab.showTitle());
        flag(row, "no_scroll", !tab.canScroll());
        if (tab.hasSearchBar()) {
            row.addProperty("search_bar", tab.getSearchBarWidth());
        }
        String background = tab.getBackgroundLocation().toString();
        if (!background.startsWith(BACKGROUNDS)) {
            row.addProperty("background", background);
        }
        if (!tab.getTabsImage().equals(TAB_IMAGE)) {
            row.addProperty("image", tab.getTabsImage().toString());
        }
        if (tab.getLabelColor() != LABEL_COLOR) {
            row.addProperty("label_color", tab.getLabelColor());
        }
        if (tab.getSlotColor() != SLOT_COLOR) {
            row.addProperty("slot_color", tab.getSlotColor());
        }
        return row;
    }

    private static void flag(JsonObject row, String key, boolean on) {
        if (on) {
            row.addProperty(key, true);
        }
    }

    /** What a tab shows, and what of it the search and the tooltips know; both by the stacks' places. */
    private record Contents(List<Integer> items, List<Integer> search) {
        void write(JsonObject row, String itemsKey, String searchKey) {
            row.add(itemsKey, numbers(items));
            if (!search.equals(items)) {
                row.add(searchKey, numbers(search));
            }
        }

        private static JsonArray numbers(List<Integer> list) {
            JsonArray json = new JsonArray();
            list.forEach(json::add);
            return json;
        }
    }

    private Map<CreativeModeTab, Contents> contents(List<CreativeModeTab> tabs) {
        Minecraft game = Minecraft.getInstance();
        Map<CreativeModeTab, Contents> all = new HashMap<>();
        for (CreativeModeTab tab : tabs) {
            all.put(tab, new Contents(places(game, tab.getDisplayItems()), places(game, tab.getSearchTabDisplayItems())));
        }
        return all;
    }

    private List<Integer> places(Minecraft game, Collection<ItemStack> items) {
        List<Integer> list = new ArrayList<>();
        for (ItemStack stack : items) {
            try {
                list.add(place(game, stack));
            } catch (Throwable e) {
                warn.accept("creative stack " + stack + ": " + e);
            }
        }
        return list;
    }

    private int place(Minecraft game, ItemStack stack) throws IOException {
        JsonElement written = stack(stack);
        Integer known = places.get(written);
        if (known != null) {
            return known;
        }
        JsonObject row = new JsonObject();
        if (written.isJsonArray()) {
            row.add("item", written.getAsJsonArray().get(0));
            row.add("tag", written.getAsJsonArray().get(1));
        } else {
            row.add("item", written);
        }
        row.add("lines", lines(game, stack));
        places.put(written, stacks.size());
        stacks.add(row);
        return stacks.size() - 1;
    }

    /** The item's name, or with its tag as NBT in hexadecimal. */
    static JsonElement stack(ItemStack stack) throws IOException {
        JsonPrimitive item = new JsonPrimitive(Export.name(BuiltInRegistries.ITEM.getKey(stack.getItem())));
        CompoundTag tag = stack.getTag();
        if (tag == null) {
            return item;
        }
        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        NbtIo.write(tag, new DataOutputStream(bytes));
        JsonArray both = new JsonArray();
        both.add(item);
        both.add(ByteBufUtil.hexDump(bytes.toByteArray()));
        return both;
    }

    /** The tooltip the game's search looks in: a creative one, of nobody. */
    private JsonArray lines(Minecraft game, ItemStack stack) {
        TooltipFlag flag = TooltipFlag.NORMAL.asCreative();
        List<Component> tooltip;
        try {
            tooltip = stack.getTooltipLines(null, flag);
        } catch (Throwable e) {
            tooltip = stack.getTooltipLines(game.player, flag);
        }
        JsonArray row = new JsonArray();
        for (Component line : tooltip.subList(0, Math.min(tooltip.size(), MAX_LINES))) {
            row.add(lines.computeIfAbsent(json(line), key -> lines.size()));
        }
        return row;
    }

    private static JsonElement json(Component line) {
        try {
            return Component.Serializer.toJsonTree(line);
        } catch (RuntimeException e) {
            return new JsonPrimitive(line.getString());
        }
    }
}
