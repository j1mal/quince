package rs.pomme.exporter;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import java.lang.reflect.AccessibleObject;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import java.util.function.Consumer;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.screens.inventory.AbstractContainerScreen;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.inventory.ClickType;
import net.minecraft.world.inventory.Slot;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.item.crafting.Recipe;

/**
 * The lists a menu like the stonecutter offers: what can be made from each item, in the
 * screen's order, how the screen lays them out and what choosing one sends. Found by giving the
 * client's side of the menu every item and looking for a list of recipes or items it keeps.
 */
final class ChoiceCapture {
    private static final int MOST = 1024;

    private final Minecraft game;
    private final AbstractContainerScreen<?> screen;
    private final AbstractContainerMenu menu;
    private final PacketTap tap;
    private final VanillaTextures vanilla;
    private final BlockPos block;
    private final Consumer<String> warn;
    private Slot input;
    /** Items are chosen in the player's inventory, not put in a slot. */
    private boolean pointed;

    ChoiceCapture(Minecraft game, AbstractContainerScreen<?> screen, PacketTap tap, VanillaTextures vanilla, BlockPos block,
            Consumer<String> warn) {
        this.game = game;
        this.screen = screen;
        this.menu = screen.getMenu();
        this.tap = tap;
        this.vanilla = vanilla;
        this.block = block;
        this.warn = warn;
    }

    JsonObject run() {
        try {
            for (Slot slot : menu.slots) {
                if (slot.container instanceof Inventory) {
                    break;
                }
                slot.set(ItemStack.EMPTY);
            }
            input = menu.slots.isEmpty() ? null : menu.getSlot(0);
            Field list = input == null ? null : list();
            if (list == null) {
                return null;
            }
            pointed = input.container instanceof Inventory;
            return record(list);
        } catch (Throwable e) {
            warn.accept("choices of " + screen.getClass().getName() + ": " + e);
            return null;
        }
    }

    private void give(ItemStack stack) {
        if (input.container instanceof Inventory) {
            input.container.setItem(input.getSlotIndex(), stack);
            menu.clicked(input.index, 0, ClickType.PICKUP, game.player);
            menu.setCarried(ItemStack.EMPTY);
        } else {
            input.set(stack);
        }
    }

    /** A field of the menu that holds a list of what items can become, tried with common ones. */
    private Field list() throws IllegalAccessException {
        List<Field> fields = new ArrayList<>();
        for (Class<?> type = menu.getClass(); type != AbstractContainerMenu.class && type != null; type = type.getSuperclass()) {
            for (Field field : type.getDeclaredFields()) {
                if (List.class.isAssignableFrom(field.getType()) && field.trySetAccessible()) {
                    fields.add(field);
                }
            }
        }
        if (fields.isEmpty()) {
            return null;
        }
        for (Item item : List.of(Items.OAK_LOG, Items.STONE, Items.GLASS, Items.WHITE_WOOL, Items.OAK_PLANKS, Items.COBBLESTONE)) {
            give(new ItemStack(item, 16));
            for (Field field : fields) {
                List<?> list = (List<?>) field.get(menu);
                if (list != null && list.size() > 1 && !list.contains(input) && !made(list.get(0)).isEmpty()) {
                    return field;
                }
            }
        }
        return null;
    }

    /** The item that an entry of the list stands for. */
    private ItemStack made(Object entry) {
        if (entry instanceof ItemStack stack) {
            return stack;
        }
        if (entry instanceof Recipe<?> recipe) {
            return recipe.getResultItem(game.level.registryAccess());
        }
        // A mod's own wrapping of a recipe.
        for (Method method : entry.getClass().getDeclaredMethods()) {
            if (method.getParameterCount() == 0 && Recipe.class.isAssignableFrom(method.getReturnType())
                    && open(method, entry)) {
                try {
                    return made(method.invoke(entry));
                } catch (ReflectiveOperationException e) {
                    return ItemStack.EMPTY;
                }
            }
        }
        return ItemStack.EMPTY;
    }

    private static boolean open(AccessibleObject member, Object of) {
        return member.canAccess(of) || member.trySetAccessible();
    }

    private JsonObject record(Field list) throws IllegalAccessException {
        Map<String, JsonArray> lists = new TreeMap<>();
        TreeMap<Integer, Item> sizes = new TreeMap<>();
        for (Item item : BuiltInRegistries.ITEM) {
            if (item == Items.AIR) {
                continue;
            }
            try {
                give(ItemStack.EMPTY);
                give(new ItemStack(item, new ItemStack(item).getMaxStackSize()));
            } catch (RuntimeException e) {
                continue;
            }
            List<?> made = (List<?>) list.get(menu);
            if (made == null || made.isEmpty() || made.size() > MOST) {
                continue;
            }
            JsonArray row = new JsonArray();
            for (Object entry : made) {
                ItemStack stack = made(entry);
                JsonArray one = new JsonArray();
                one.add(Export.name(BuiltInRegistries.ITEM.getKey(stack.getItem())));
                one.add(stack.getCount());
                row.add(one);
            }
            lists.put(Export.name(BuiltInRegistries.ITEM.getKey(item)), row);
            sizes.putIfAbsent(made.size(), item);
        }
        if (sizes.isEmpty()) {
            return null;
        }
        JsonObject all = new JsonObject();
        all.addProperty("slot", pointed ? -1 : input.index);
        all.add("layouts", new JsonArray());
        // A long list may be laid out in another way, with a search box say.
        for (Map.Entry<Integer, Item> size : sizes.entrySet()) {
            show(size.getValue());
            layout(all, size.getKey(), (List<?>) list.get(menu));
        }
        send(all, (List<?>) list.get(menu));
        all.add("lists", ClientExport.JSON.toJsonTree(lists));
        return all;
    }

    /** Has the screen offer what {@code item} becomes. */
    private void show(Item item) {
        give(ItemStack.EMPTY);
        give(new ItemStack(item, 16));
        if (pointed) {
            // The screen learns of a choice from a real click.
            press(input.x + 8, input.y + 8);
            menu.setCarried(ItemStack.EMPTY);
        }
    }

    private void press(float x, float y) {
        screen.mouseClicked(screen.getGuiLeft() + x, screen.getGuiTop() + y, 0);
        screen.mouseReleased(screen.getGuiLeft() + x, screen.getGuiTop() + y, 0);
    }

    private Recorder draw(double x, double y) {
        Recorder recorder = new Recorder(game, screen.getGuiLeft(), screen.getGuiTop(), vanilla);
        screen.renderWithTooltip(recorder, (int) x, (int) y, 0);
        recorder.once();
        return recorder;
    }

    /** Where a list of {@code size} is drawn, if that differs from a shorter one's. */
    private void layout(JsonObject all, int size, List<?> made) {
        Recorder look = draw(-4096, -4096);
        JsonArray cells = new JsonArray();
        for (Recorder.Drawn item : look.items) {
            if (menu.slots.stream().noneMatch(slot -> slot.x == item.x() && slot.y == item.y())
                    && cells.size() < Math.min(made.size(), 512)
                    && ItemStack.isSameItem(item.stack(), made(made.get(cells.size())))) {
                JsonArray at = new JsonArray();
                at.add(item.x());
                at.add(item.y());
                cells.add(at);
            }
        }
        JsonArray layouts = all.getAsJsonArray("layouts");
        if (!layouts.isEmpty()) {
            JsonObject last = layouts.get(layouts.size() - 1).getAsJsonObject();
            JsonArray known = last.getAsJsonArray("cells");
            boolean longer = cells.size() > known.size();
            JsonArray more = longer ? cells : known;
            JsonArray fewer = longer ? known : cells;
            boolean same = true;
            for (int i = 0; i < fewer.size(); i++) {
                same &= fewer.get(i).equals(more.get(i));
            }
            if (same && !longer) {
                return;
            }
            if (same) {
                layouts.remove(layouts.size() - 1);
                size = last.get("from").getAsInt();
            }
        }
        if (cells.size() < 2) {
            return;
        }
        JsonObject row = new JsonObject();
        layouts.add(row);
        row.addProperty("from", size);
        row.add("cells", cells);
        row.add("images", look.images);
        row.add("texts", look.texts);
        Set<String> usual = new HashSet<>();
        look.images.forEach(image -> usual.add(image.toString()));
        float x = cells.get(1).getAsJsonArray().get(0).getAsFloat() + 8;
        float y = cells.get(1).getAsJsonArray().get(1).getAsFloat() + 8;
        row.add("hover", changed(draw(screen.getGuiLeft() + x, screen.getGuiTop() + y), usual));
        press(x, y);
        row.add("chosen", changed(draw(-4096, -4096), usual));
    }

    /** What a click on the second of the list sends, as the first may be what a mistake does. */
    private void send(JsonObject all, List<?> made) {
        JsonArray layouts = all.getAsJsonArray("layouts");
        if (layouts.isEmpty() || made.size() < 2) {
            return;
        }
        JsonArray cell = layouts.get(layouts.size() - 1).getAsJsonObject().getAsJsonArray("cells").get(1).getAsJsonArray();
        float x = cell.get(0).getAsFloat() + 8;
        float y = cell.get(1).getAsFloat() + 8;
        tap.take(game);
        press(x, y);
        JsonArray sent = PacketTap.describe(game, tap.take(game), block, made(made.get(1)));
        if (!sent.isEmpty()) {
            all.add("send", sent);
        }
        List<net.minecraft.world.inventory.DataSlot> numbers = BarProbe.numbers(menu);
        for (int i = 0; i < numbers.size(); i++) {
            if (numbers.get(i).get() == 1) {
                all.addProperty("number", i);
            }
        }
        // Or a button that takes the choice.
        JsonArray buttons = new JsonArray();
        ItemStack chosen = made(made.get(1));
        for (net.minecraft.client.gui.components.events.GuiEventListener child : List.copyOf(screen.children())) {
            if (!sent.isEmpty() || !(child instanceof net.minecraft.client.gui.components.AbstractWidget widget)
                    || !widget.active || !widget.visible || widget instanceof net.minecraft.client.gui.components.EditBox) {
                continue;
            }
            JsonArray rect = new JsonArray();
            rect.add(widget.getX() - screen.getGuiLeft());
            rect.add(widget.getY() - screen.getGuiTop());
            rect.add(widget.getWidth());
            rect.add(widget.getHeight());
            tap.take(game);
            press(widget.getX() - screen.getGuiLeft() + widget.getWidth() / 2f,
                    widget.getY() - screen.getGuiTop() + widget.getHeight() / 2f);
            JsonArray packets = PacketTap.describe(game, tap.take(game), block, chosen);
            if (!packets.isEmpty()) {
                JsonObject button = new JsonObject();
                button.add("rect", rect);
                button.add("send", packets);
                buttons.add(button);
            }
        }
        if (!buttons.isEmpty()) {
            all.add("take", buttons);
        }
    }

    private static JsonArray changed(Recorder look, Set<String> usual) {
        JsonArray rows = new JsonArray();
        for (JsonElement image : look.images) {
            if (!usual.contains(image.toString())) {
                rows.add(image);
            }
        }
        return rows;
    }
}
