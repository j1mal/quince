package rs.pomme.exporter;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Deque;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import java.util.function.Consumer;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.components.AbstractSliderButton;
import net.minecraft.client.gui.components.AbstractWidget;
import net.minecraft.client.gui.components.EditBox;
import net.minecraft.client.gui.components.events.ContainerEventHandler;
import net.minecraft.client.gui.components.events.GuiEventListener;
import net.minecraft.client.gui.screens.inventory.AbstractContainerScreen;
import net.minecraft.core.BlockPos;
import net.minecraft.nbt.CollectionTag;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.Tag;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.inventory.Slot;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.Property;

/**
 * Finds out what one screen's buttons do by pressing them, on a real server: which messages go
 * out, and what the screen looks like afterwards. Each look is noted once, with the facts a
 * client can tell it by: the menu's numbers, the block's state and what the server said of it.
 */
final class ScreenSession {
    /** Ticks for the server's answer to a press. */
    private static final int ANSWER = 8;
    /** The longest a busy server may take for it. */
    private static final int LONGEST_ANSWER = 100;
    private static final int MOST_LOOKS = 32;
    private static final int MOST_PRESSES = 240;
    private static final int MOST_BUTTONS = 48;
    private static final int MOST_FACTS = 200;
    /** How far apart a screen without a widget there is tried for something to press. */
    private static final int STEP = 9;
    private static final int AWAY = -4096;
    /** Mods that write their own notes over any screen. */
    private static final Set<String> OVERLAYS = Set.of("clientsort", "watut");
    /** The number of a look too many. */
    private static final int UNKNOWN = -1;

    private static final class Button {
        float x;
        float y;
        float w;
        float h;
        JsonArray tips = new JsonArray();
        JsonArray hover = new JsonArray();
        /** Null until pressed. */
        JsonArray send;
        /** What is sent with an item on the cursor, if that differs. */
        JsonArray put;
        int to = -1;
        boolean closes;
        /** The empty slot it is, or -1. */
        int slot = -1;
        /** How many of the cursor's three sticks it shows afterwards. */
        int ghost;
    }

    private static final class Look {
        JsonObject row;
        final List<Button> buttons = new ArrayList<>();
        final Map<String, String> facts = new TreeMap<>();
        final Set<String> loose = new HashSet<>();
        /** The looks its buttons led to. */
        final Map<Integer, Button> ways = new HashMap<>();
    }

    /** A number written on the screen, and the facts that were always the same. */
    private static final class Count {
        float x;
        float middle;
        float y;
        boolean centred;
        Set<String> facts;
        final Set<String> values = new HashSet<>();
    }

    final String name;
    private final Minecraft game;
    private final VanillaTextures vanilla;
    private final PacketTap tap;
    private final Consumer<String> warn;
    private final int slots;
    private AbstractContainerScreen<?> screen;
    private boolean reopening;
    private boolean opened = true;

    private final List<Look> looks = new ArrayList<>();
    private final Map<String, Integer> known = new HashMap<>();
    /** Pictures that change by themselves. */
    private final Set<String> restless = new HashSet<>();
    private BarProbe bars;
    private int current = -1;
    private Button pressed;
    private int pressedIn;
    private int presses;
    private int wait = 4;
    private int stage;
    private final JsonArray filled = new JsonArray();
    private JsonObject scroll;
    /** Null until looked for. */
    private String ghosts;
    /** What the button being pressed sent. */
    private JsonArray sent = new JsonArray();
    private final List<Count> counts = new ArrayList<>();
    private JsonObject choices;
    /** For how long yet to wait for the server's answer. */
    private int asked;
    private String before;

    ScreenSession(Minecraft game, String name, AbstractContainerScreen<?> screen, VanillaTextures vanilla, PacketTap tap,
            Consumer<String> warn) {
        this.game = game;
        this.name = name;
        this.screen = screen;
        this.vanilla = vanilla;
        this.tap = tap;
        this.warn = warn;
        this.slots = screen.getMenu().slots.size();
    }

    boolean shows(AbstractContainerScreen<?> other) {
        return screen == other;
    }

    /** Whether a press may just have opened another screen. */
    boolean pressing() {
        return pressed != null;
    }

    boolean wants(String type, int count) {
        return reopening && type.equals(name) && count == slots;
    }

    void opened(AbstractContainerScreen<?> again) {
        screen = again;
        reopening = false;
        opened = true;
        wait = 4;
    }

    boolean open() {
        return opened && game.screen == screen;
    }

    private void reopen() {
        opened = false;
        reopening = true;
        current = -1;
        pressed = null;
        game.getConnection().send(TourLink.AGAIN.packet());
    }

    /** The number the server gave the menu, a byte's worth. */
    int menu() {
        return screen.getMenu().containerId;
    }

    Recorder draw(double x, double y) {
        Recorder recorder = new Recorder(game, screen.getGuiLeft(), screen.getGuiTop(), vanilla)
                .without(ScreenSession::overlay);
        List<AbstractWidget> hidden = new ArrayList<>();
        for (GuiEventListener child : screen.children()) {
            child.setFocused(false); // an outline, or a cursor that blinks
            if (child instanceof AbstractWidget widget && widget.visible && foreign(widget)) {
                widget.visible = false;
                hidden.add(widget);
            }
        }
        DirectDraws.to = recorder;
        try {
            screen.renderWithTooltip(recorder, (int) x, (int) y, 0);
        } catch (RuntimeException e) {
            recorder.flush();
        } finally {
            DirectDraws.to = null;
        }
        hidden.forEach(widget -> widget.visible = true);
        recorder.once();
        return recorder;
    }

    /** Whether a mod that the screen's own doesn't know put it there. */
    boolean foreign(Object part) {
        return foreign(part.getClass().getModule().getName());
    }

    /** Whether it is the code of a mod that draws over others' screens. */
    private static boolean overlay(StackWalker.StackFrame code) {
        // A mixin's code is in the game's own class, under a name like handler$abc000$mod$method.
        String[] name = code.getMethodName().split("\\$");
        return OVERLAYS.contains(String.valueOf(code.getDeclaringClass().getModule().getName()))
                || name.length > 2 && OVERLAYS.contains(name[2]);
    }

    boolean foreign(String from) {
        String own = screen.getClass().getModule().getName();
        if (from == null || own == null || from.equals(own) || from.equals("minecraft") || from.equals("forge")) {
            return false;
        }
        return net.minecraftforge.fml.ModList.get().getModContainerById(from).isPresent()
                && net.minecraftforge.fml.ModList.get().getModContainerById(own).map(mod -> mod.getModInfo().getDependencies()
                        .stream().noneMatch(needed -> needed.getModId().equals(from))).orElse(false);
    }

    /** One step; true when there is nothing left to do. */
    boolean tick() throws IllegalAccessException {
        if (!open()) {
            if (!reopening) {
                if (pressed != null) {
                    pressed.closes = game.screen == null;
                    pressed.send = sent;
                    if (game.screen != null) {
                        pressed.send = new JsonArray(); // some other screen, which we don't have
                    }
                }
                reopen();
            }
            return false;
        }
        if (--wait > 0) {
            return false;
        }
        if (asked > 0) {
            // What it changed comes with the answer, or at the end of that tick.
            asked = tap.answered() ? 0 : asked - 1;
            wait = asked > 0 ? 1 : 3;
            return false;
        }
        if (stage == 0) {
            before = picture(draw(AWAY, AWAY)).toString();
            stage = 1;
            wait = 3;
            return false;
        }
        if (stage == 1) {
            // What moved without a press.
            Set<String> now = new HashSet<>();
            JsonArray after = picture(draw(AWAY, AWAY));
            after.forEach(image -> now.add(image.toString()));
            JsonArray first = com.google.gson.JsonParser.parseString(before).getAsJsonArray();
            Set<String> then = new HashSet<>();
            first.forEach(image -> then.add(image.toString()));
            now.stream().filter(image -> !then.contains(image)).forEach(restless::add);
            then.stream().filter(image -> !now.contains(image)).forEach(restless::add);
            stage = 2;
        }
        int look = look();
        if (pressed != null) {
            pressed.send = sent;
            pressed.to = look;
            if (pressedIn != look && look != UNKNOWN) {
                looks.get(pressedIn).ways.putIfAbsent(look, pressed);
            }
            pressed = null;
        }
        if (look == UNKNOWN) {
            // From the start again, for what is left there.
            if (presses++ < MOST_PRESSES) {
                reopen();
                return false;
            }
            look = 0;
        }
        current = look;
        if (stage == 2) {
            if (ghosts == null) {
                slotsAndSpots(looks.get(0));
                scroll = scroll();
                ghosts = "";
                if (putSecondGhost()) {
                    wait = ANSWER;
                    return false;
                }
            } else {
                CompoundTag tag = tap.blocks.get(target());
                String list = tag == null ? null : findGhost("tag", tag, 0);
                lateGhosts();
                ghosts = list == null ? "" : list;
                putSecondGhost();
            }
            stage = 3;
            if (looks.get(0).buttons.stream().anyMatch(button -> button.send != null)) {
                // Those presses may have changed something.
                reopen();
                return false;
            }
        }
        Button next = presses < MOST_PRESSES ? next() : null;
        if (next != null) {
            pressed = next;
            pressedIn = current;
            presses++;
            tap.take(game);
            draw(screen.getGuiLeft() + next.x + next.w / 2, screen.getGuiTop() + next.y + next.h / 2);
            press(screen.getGuiLeft() + next.x + next.w / 2, screen.getGuiTop() + next.y + next.h / 2);
            // Later messages are other mods' own: some send every tick.
            List<PacketTap.Sent> all = tap.take(game);
            ownOnly(all);
            sent = PacketTap.describe(game, all, target(), ItemStack.EMPTY);
            wait = ANSWER;
            tap.ask(game);
            asked = LONGEST_ANSWER;
            return false;
        }
        if (stage == 3) {
            stage = 4;
            game.getConnection().send(TourLink.FILL.packet());
            wait = ANSWER;
            return false;
        }
        if (stage == 4) {
            stage = 5;
            for (Slot slot : screen.getMenu().slots) {
                if (!(slot.container instanceof Inventory) && slot.hasItem()) {
                    filled.add(slot.index);
                }
            }
            return false;
        }
        choices = new ChoiceCapture(game, screen, tap, target(), warn).run(this);
        return true;
    }

    void ownOnly(List<PacketTap.Sent> messages) {
        messages.removeIf(message -> foreign(message.channel().split(":")[0]));
    }

    /** Puts sticks in the second place that is no slot, or takes them out again. */
    private boolean putSecondGhost() {
        List<Button> all = looks.get(0).buttons.stream().filter(button -> button.put != null).toList();
        if (all.size() < 2) {
            return false;
        }
        Button second = all.get(1);
        screen.getMenu().setCarried(ghosts.isEmpty() ? new ItemStack(Items.STICK, 3) : ItemStack.EMPTY);
        spot(screen.getGuiLeft() + second.x + second.w / 2, screen.getGuiTop() + second.y + second.h / 2);
        screen.getMenu().setCarried(ItemStack.EMPTY);
        return true;
    }

    /** Those of a screen that shows what was put there only once the server says so, told by the second. */
    private void lateGhosts() {
        List<Button> all = looks.get(0).buttons.stream().filter(button -> button.put != null).toList();
        if (all.size() < 2) {
            return;
        }
        Button second = all.get(1);
        float w = second.w;
        float h = second.h;
        for (Recorder.Drawn item : draw(AWAY, AWAY).items) {
            float dx = item.x() - second.x;
            float dy = item.y() - second.y;
            if (!item.stack().is(Items.STICK) || dx < -1 || dy < -1 || dx > w - 15 || dy > h - 15) {
                continue;
            }
            for (Button button : all) {
                if (button.w == w && button.h == h) {
                    button.x += dx;
                    button.y += dy;
                    button.w = 16;
                    button.h = 16;
                    button.ghost = Math.max(button.ghost, item.stack().getCount());
                }
            }
            return;
        }
    }

    /** The path of the list in which the block keeps them, by their number. */
    private static String findGhost(String path, CompoundTag tag, int depth) {
        for (String key : tag.getAllKeys()) {
            Tag inner = tag.get(key);
            if (inner instanceof CompoundTag compound && depth < 6) {
                String found = findGhost(path + "." + key, compound, depth + 1);
                if (found != null) {
                    return found;
                }
            } else if (inner instanceof net.minecraft.nbt.ListTag list) {
                for (Tag entry : list) {
                    if (entry instanceof CompoundTag stack && stack.getString("id").equals("minecraft:stick")
                            && stack.getInt("Slot") == 1) {
                        return path + "." + key;
                    }
                }
            }
        }
        return null;
    }

    private void press(double x, double y) {
        screen.mouseClicked(x, y, 0);
        if (game.screen == screen) {
            screen.mouseReleased(x, y, 0);
        }
    }

    /** The next button to press, going back to where one is left. */
    private Button next() {
        for (Button button : looks.get(current).buttons) {
            if (button.send == null) {
                return button;
            }
        }
        // The nearest look with something left, by the ways known.
        Deque<Integer> queue = new ArrayDeque<>(List.of(current));
        Map<Integer, Button> first = new HashMap<>();
        first.put(current, null);
        while (!queue.isEmpty()) {
            int at = queue.poll();
            for (Map.Entry<Integer, Button> way : looks.get(at).ways.entrySet()) {
                if (!first.containsKey(way.getKey()) && !way.getValue().closes) {
                    Button start = at == current ? way.getValue() : first.get(at);
                    first.put(way.getKey(), start);
                    queue.add(way.getKey());
                    if (looks.get(way.getKey()).buttons.stream().anyMatch(button -> button.send == null)) {
                        return start;
                    }
                }
            }
        }
        return null;
    }

    private BlockPos target() {
        return MenuTour.spot(game.player);
    }

    private JsonArray picture(Recorder recorder) {
        JsonArray all = new JsonArray();
        for (JsonArray rows : new JsonArray[] {recorder.images, recorder.texts}) {
            for (JsonElement row : rows) {
                if (!restless.contains(row.toString())) {
                    all.add(row);
                }
            }
        }
        return all;
    }

    private static JsonArray slots(AbstractContainerScreen<?> screen) {
        JsonArray slots = new JsonArray();
        for (Slot slot : screen.getMenu().slots) {
            JsonArray at = new JsonArray();
            at.add(slot.x);
            at.add(slot.y);
            // The player's inventory index, or -1 for one of the menu's own.
            at.add(slot.container instanceof Inventory ? slot.getSlotIndex() : -1);
            at.add(slot.isActive());
            slots.add(at);
        }
        return slots;
    }

    private List<AbstractWidget> widgets() {
        List<AbstractWidget> all = new ArrayList<>();
        widgets(screen.children(), all, 0);
        return all;
    }

    private void widgets(List<? extends GuiEventListener> from, List<AbstractWidget> to, int depth) {
        for (GuiEventListener child : from) {
            if (child.getClass().getName().startsWith("mezz.jei.") || foreign(child) || to.size() >= MOST_BUTTONS) {
                continue;
            }
            if (child instanceof AbstractWidget widget) {
                if (widget.visible && widget.active && widget.getWidth() > 0 && widget.getHeight() > 0
                        && !(child instanceof EditBox) && !(child instanceof AbstractSliderButton)) {
                    to.add(widget);
                }
            } else if (child instanceof ContainerEventHandler parent && depth < 4) {
                widgets(parent.children(), to, depth + 1);
            }
        }
    }

    /** The number of the look the screen has now, noting it if it is new. */
    private int look() throws IllegalAccessException {
        // Some set a button's picture after drawing it, for the next frame.
        draw(AWAY, AWAY);
        Recorder recorder = draw(AWAY, AWAY);
        JsonArray slotRows = slots(screen);
        List<AbstractWidget> widgets = widgets();
        Map<String, String> facts = facts();
        JsonArray picture = picture(recorder);
        for (int i = 0; i < picture.size(); i++) {
            Count count = picture.get(i).getAsJsonObject().has("text") ? count(picture.get(i).getAsJsonObject(), facts, true) : null;
            if (count != null && !count.facts.isEmpty()) {
                picture.set(i, new com.google.gson.JsonPrimitive("count " + counts.indexOf(count)));
            }
        }
        StringBuilder sign = new StringBuilder(picture.toString()).append(slotRows);
        for (AbstractWidget widget : widgets) {
            sign.append('/').append(widget.getX()).append(',').append(widget.getY()).append(',').append(widget.getWidth());
        }
        Integer old = known.get(sign.toString());
        if (old == null && looks.size() >= MOST_LOOKS) {
            return UNKNOWN;
        }
        if (old != null) {
            Look look = looks.get(old);
            for (Map.Entry<String, String> fact : look.facts.entrySet()) {
                if (!fact.getValue().equals(facts.get(fact.getKey()))) {
                    look.loose.add(fact.getKey());
                }
            }
            return old;
        }
        Look look = new Look();
        look.facts.putAll(facts);
        JsonObject row = new JsonObject();
        look.row = row;
        row.addProperty("width", screen.getXSize());
        row.addProperty("height", screen.getYSize());
        row.addProperty("title", screen.getTitle().getString());
        row.add("slots", slotRows);
        row.add("images", recorder.images);
        row.add("texts", recorder.texts);
        known.put(sign.toString(), looks.size());
        looks.add(look);
        Set<String> usual = new HashSet<>();
        recorder.images.forEach(image -> usual.add(image.toString()));
        for (AbstractWidget widget : widgets) {
            Button button = new Button();
            button.x = widget.getX() - screen.getGuiLeft();
            button.y = widget.getY() - screen.getGuiTop();
            button.w = widget.getWidth();
            button.h = widget.getHeight();
            hover(button, usual);
            look.buttons.add(button);
        }
        if (looks.size() == 1) {
            bars = new BarProbe(screen.getMenu(), () -> draw(AWAY, AWAY).images);
            bars.run();
        }
        return looks.size() - 1;
    }

    /** The number that {@code text} is, or null. */
    private Count count(JsonObject text, Map<String, String> facts, boolean learn) {
        String value = text.get("text").getAsString();
        if (!value.matches("-?\\d{1,6}")) {
            return null;
        }
        float x = text.get("x").getAsFloat();
        float y = text.get("y").getAsFloat();
        float middle = x + game.font.width(value) / 2f;
        for (Count count : counts) {
            if (count.y == y && (count.x == x || Math.abs(count.middle - middle) <= 1.5f)) {
                if (learn) {
                    count.centred |= count.x != x;
                    count.values.add(value);
                    count.facts.removeIf(fact -> !value.equals(facts.get(fact)));
                }
                return count;
            }
        }
        if (!learn) {
            return null;
        }
        Count count = new Count();
        count.x = x;
        count.y = y;
        count.middle = middle;
        count.values.add(value);
        count.facts = new java.util.TreeSet<>(facts.keySet());
        count.facts.removeIf(fact -> !value.equals(facts.get(fact)));
        counts.add(count);
        return count;
    }

    private void hover(Button button, Set<String> usual) {
        Recorder over = draw(screen.getGuiLeft() + button.x + button.w / 2, screen.getGuiTop() + button.y + button.h / 2);
        for (JsonElement image : over.images) {
            if (!usual.contains(image.toString()) && !restless.contains(image.toString())) {
                button.hover.add(image);
            }
        }
        button.tips = over.tips;
    }

    private Map<String, String> facts() {
        Map<String, String> facts = new TreeMap<>();
        List<net.minecraft.world.inventory.DataSlot> numbers = BarProbe.numbers(screen.getMenu());
        for (int i = 0; i < Math.min(numbers.size(), BarProbe.MAX_NUMBERS); i++) {
            facts.put("number." + i, Integer.toString(numbers.get(i).get()));
        }
        BlockState state = game.level.getBlockState(target());
        for (Map.Entry<Property<?>, Comparable<?>> value : state.getValues().entrySet()) {
            facts.put("block." + value.getKey().getName(), value(value.getKey(), value.getValue()));
        }
        CompoundTag tag = tap.blocks.get(target());
        if (tag != null) {
            flatten("tag", tag, facts, 0);
        }
        CompoundTag held = game.player.getMainHandItem().getTag();
        if (held != null) {
            flatten("held", held, facts, 0);
        }
        boolean any = false;
        for (JsonElement slot : filled) {
            any |= screen.getMenu().getSlot(slot.getAsInt()).hasItem();
        }
        facts.put("filled", Boolean.toString(any || stage == 4));
        return facts;
    }

    @SuppressWarnings("unchecked")
    private static <T extends Comparable<T>> String value(Property<T> property, Comparable<?> value) {
        return property.getName((T) value);
    }

    /** The numbers and short texts of {@code tag}, each by its path. */
    private static void flatten(String path, Tag tag, Map<String, String> facts, int depth) {
        if (facts.size() >= MOST_FACTS || depth > 6) {
            return;
        }
        if (tag instanceof CompoundTag compound) {
            for (String key : compound.getAllKeys()) {
                flatten(path + "." + key, compound.get(key), facts, depth + 1);
            }
        } else if (tag instanceof CollectionTag<?> list) {
            for (int i = 0; i < Math.min(list.size(), 16); i++) {
                flatten(path + "." + i, (Tag) list.get(i), facts, depth + 1);
            }
        } else if (tag instanceof net.minecraft.nbt.NumericTag number) {
            facts.put(path, number.getAsNumber().toString());
        } else if (tag.getAsString().length() <= 64) {
            facts.put(path, tag.getAsString());
        }
    }

    /** What a click on an empty slot, or on nothing in particular, sends besides the usual. */
    private void slotsAndSpots(Look look) {
        int left = screen.getGuiLeft();
        int top = screen.getGuiTop();
        List<float[]> taken = new ArrayList<>();
        for (Button button : look.buttons) {
            taken.add(new float[] {button.x, button.y, button.w, button.h});
        }
        int own = 0;
        for (Slot slot : screen.getMenu().slots) {
            if (!slot.isActive()) {
                continue;
            }
            taken.add(new float[] {slot.x - 1, slot.y - 1, 18, 18});
            if (slot.container instanceof Inventory || slot.hasItem() || ++own > 30) {
                continue;
            }
            Button button = spot(left + slot.x + 8, top + slot.y + 8);
            // A library may send the click itself in its own way.
            if (button != null && own(button.send)) {
                button.x = slot.x;
                button.y = slot.y;
                button.w = 16;
                button.h = 16;
                button.slot = slot.index;
                look.buttons.add(button);
            }
        }
        String everywhere = everywhere(taken);
        look.buttons.removeIf(button -> button.slot >= 0 && button.send.toString().equals(everywhere));
        for (int y = STEP / 2; y < screen.getYSize(); y += STEP) {
            for (int x = STEP / 2; x < screen.getXSize(); x += STEP) {
                if (inside(taken, x, y) || look.buttons.size() >= MOST_BUTTONS) {
                    continue;
                }
                Button button = spot(left + x, top + y);
                if (button == null || button.send.toString().equals(everywhere)) {
                    continue;
                }
                String what = button.send.toString();
                // To its edges, as long as it sends the same.
                int[] edges = {x, y, x, y};
                for (int side = 0; side < 4; side++) {
                    while (edges[side] > 0 && Math.abs(edges[side] - (side % 2 == 0 ? x : y)) < 64) {
                        int next = edges[side] + (side < 2 ? -1 : 1);
                        Button there = side % 2 == 0 ? spot(left + next, top + y) : spot(left + x, top + next);
                        if (there == null || !there.send.toString().equals(what)) {
                            break;
                        }
                        edges[side] = next;
                    }
                }
                button.x = edges[0];
                button.y = edges[1];
                button.w = edges[2] - edges[0] + 1;
                button.h = edges[3] - edges[1] + 1;
                put(button);
                taken.add(new float[] {button.x, button.y, button.w, button.h});
                look.buttons.add(button);
            }
        }
    }

    /** What a click sends at most of the places tried: some screens tell the server of each. Null for nothing. */
    private String everywhere(List<float[]> taken) {
        Map<String, Integer> all = new HashMap<>();
        int places = 0;
        for (int y = STEP / 2; y < screen.getYSize(); y += STEP) {
            for (int x = STEP / 2; x < screen.getXSize(); x += STEP) {
                if (!inside(taken, x, y)) {
                    Button button = spot(screen.getGuiLeft() + x, screen.getGuiTop() + y);
                    all.merge(button == null ? "" : button.send.toString(), 1, Integer::sum);
                    places++;
                }
            }
        }
        for (Map.Entry<String, Integer> what : all.entrySet()) {
            if (what.getValue() > places / 3 && !what.getKey().isEmpty()) {
                return what.getKey();
            }
        }
        return null;
    }

    /** Whether the messages are the game's or the screen's own mod's. */
    private boolean own(JsonArray messages) {
        String mod = screen.getClass().getModule().getName();
        for (JsonElement message : messages) {
            JsonElement channel = message.getAsJsonObject().get("channel");
            if (channel != null && !channel.getAsString().startsWith(mod + ":")) {
                return false;
            }
        }
        return true;
    }

    private static boolean inside(List<float[]> taken, float x, float y) {
        return taken.stream().anyMatch(at -> x >= at[0] && y >= at[1] && x < at[0] + at[2] && y < at[1] + at[3]);
    }

    /** What pressing there sends, or null for nothing. */
    private Button spot(double x, double y) {
        if (game.screen != screen) {
            return null;
        }
        tap.take(game);
        try {
            draw(x, y);
            press(x, y);
        } catch (RuntimeException e) {
            return null;
        }
        List<PacketTap.Sent> sent = tap.take(game);
        sent.removeIf(message -> foreign(message.channel().split(":")[0]));
        if (sent.isEmpty()) {
            return null;
        }
        Button button = new Button();
        button.send = PacketTap.describe(game, sent, target(), ItemStack.EMPTY);
        return button;
    }

    /** What the same spot does with an item on the cursor. */
    private void put(Button button) {
        float x = button.x + button.w / 2;
        float y = button.y + button.h / 2;
        ItemStack held = new ItemStack(Items.STICK, 3);
        screen.getMenu().setCarried(held);
        Button with = spot(screen.getGuiLeft() + x, screen.getGuiTop() + y);
        if (with != null && !with.send.equals(button.send)) {
            button.put = with.send;
            button.ghost = draw(AWAY, AWAY).items.stream().filter(item -> item.stack().is(Items.STICK)
                    && x >= item.x() && y >= item.y() && x < item.x() + 16 && y < item.y() + 16)
                    .mapToInt(item -> item.stack().getCount()).findFirst().orElse(0);
        }
        screen.getMenu().setCarried(ItemStack.EMPTY);
        if (button.ghost > 0) {
            spot(screen.getGuiLeft() + x, screen.getGuiTop() + y);
        }
    }

    /** How the menu's own slots move when the wheel turns, if they do. */
    private JsonObject scroll() {
        List<net.minecraft.world.inventory.DataSlot> numbers = BarProbe.numbers(screen.getMenu());
        int[] was = numbers.stream().mapToInt(net.minecraft.world.inventory.DataSlot::get).toArray();
        try {
            for (int number = -1; number < Math.min(numbers.size(), BarProbe.MAX_NUMBERS); number++) {
                int[] steps = new int[2];
                JsonObject row = new JsonObject();
                for (int round = 0; round < 2; round++) {
                    for (int i = 0; i < was.length; i++) {
                        numbers.get(i).set(i == number ? 90 * (round + 1) : was[i]);
                    }
                    steps[round] = turn(row);
                    if (steps[round] == 0) {
                        break;
                    }
                }
                if (steps[0] == 0) {
                    continue;
                }
                if (number >= 0 && steps[1] > steps[0]) {
                    row.addProperty("number", number);
                    row.addProperty("per", 90f / (steps[1] - steps[0]));
                } else {
                    row.addProperty("steps", steps[0]);
                }
                return row;
            }
        } catch (RuntimeException e) {
            warn.accept("screen " + name + ": scrolling: " + e);
        } finally {
            for (int i = 0; i < was.length; i++) {
                numbers.get(i).set(was[i]);
            }
        }
        return null;
    }

    /** Turns the wheel down as far as it goes and back; how many steps that was. */
    private int turn(JsonObject row) {
        double x = screen.getGuiLeft() + screen.getXSize() / 2.0;
        double y = screen.getGuiTop() + 30;
        int steps = 0;
        Recorder start = draw(AWAY, AWAY);
        while (steps < 400) {
            JsonArray before = slots(screen);
            tap.take(game);
            screen.mouseScrolled(x, y, -1);
            JsonArray after = slots(screen);
            if (after.equals(before)) {
                break;
            }
            if (steps++ == 0) {
                row.add("down", PacketTap.describe(game, tap.take(game), target(), ItemStack.EMPTY));
                for (int i = 0; i < before.size(); i++) {
                    int shift = after.get(i).getAsJsonArray().get(1).getAsInt() - before.get(i).getAsJsonArray().get(1).getAsInt();
                    if (shift != 0) {
                        row.addProperty("shift", shift);
                    }
                }
            }
        }
        // The image that moved is the bar's handle.
        Recorder end = draw(AWAY, AWAY);
        Set<String> usual = new HashSet<>();
        start.images.forEach(image -> usual.add(image.toString()));
        for (JsonElement image : end.images) {
            if (usual.contains(image.toString()) || steps == 0) {
                continue;
            }
            for (JsonElement other : start.images) {
                JsonObject a = image.getAsJsonObject();
                JsonObject b = other.getAsJsonObject();
                JsonArray to = a.getAsJsonArray("rect");
                JsonArray from = b.getAsJsonArray("rect");
                if (a.get("texture").equals(b.get("texture")) && a.get("uv").equals(b.get("uv"))
                        && to.get(0).equals(from.get(0)) && to.get(2).equals(from.get(2)) && to.get(3).equals(from.get(3))) {
                    row.add("handle", b);
                    row.add("end", to);
                }
            }
        }
        for (int i = 0; i < steps; i++) {
            tap.take(game);
            screen.mouseScrolled(x, y, 1);
            if (i == 0) {
                row.add("up", PacketTap.describe(game, tap.take(game), target(), ItemStack.EMPTY));
            }
        }
        return steps;
    }

    /** The recording: the first look, with the others as {@code looks}. */
    JsonObject row() {
        if (looks.isEmpty()) {
            return new JsonObject();
        }
        Look first = looks.get(0);
        // Facts that tell looks apart.
        Set<String> telling = new LinkedHashSet<>();
        for (Look look : looks) {
            for (Map.Entry<String, String> fact : look.facts.entrySet()) {
                if (!fact.getValue().equals(first.facts.get(fact.getKey()))) {
                    telling.add(fact.getKey());
                }
            }
        }
        looks.forEach(look -> telling.removeAll(look.loose));
        Set<String> idle = new HashSet<>();
        if (bars != null && bars.still != null) {
            first.row.getAsJsonArray("images").forEach(image -> idle.add(image.toString()));
            bars.still.forEach(image -> idle.remove(image.toString()));
            first.row.add("bars", bars.bars);
        }
        JsonArray others = new JsonArray();
        for (Look look : looks) {
            JsonObject row = look.row;
            row.add("images", without(row.getAsJsonArray("images"), idle));
            for (JsonElement text : row.getAsJsonArray("texts")) {
                Count count = count(text.getAsJsonObject(), look.facts, false);
                if (count != null && count.values.size() > 1 && !count.facts.isEmpty()) {
                    text.getAsJsonObject().addProperty("fact", count.facts.iterator().next());
                    if (count.centred) {
                        text.getAsJsonObject().addProperty("centred", true);
                    }
                }
            }
            JsonObject when = new JsonObject();
            for (String fact : telling) {
                String value = look.facts.get(fact);
                when.addProperty(fact, value == null ? "" : value);
            }
            if (looks.size() > 1 && when.size() > 0) {
                row.add("when", when);
            }
            JsonArray buttons = new JsonArray();
            for (Button button : look.buttons) {
                if (button.send == null && button.put == null && ofChoices(button)) {
                    continue;
                }
                buttons.add(describe(button, looks.indexOf(look)));
            }
            if (!buttons.isEmpty()) {
                row.add("buttons", buttons);
            }
            if (look != first) {
                if (row.get("slots").equals(first.row.get("slots"))) {
                    row.remove("slots");
                }
                others.add(row);
            }
        }
        if (!others.isEmpty()) {
            first.row.add("looks", others);
        }
        if (!filled.isEmpty() && telling.contains("filled")) {
            first.row.add("filled", filled);
        }
        if (ghosts != null && !ghosts.isEmpty()) {
            first.row.addProperty("ghosts", ghosts);
        }
        if (scroll != null) {
            first.row.add("scroll", scroll);
        }
        if (choices != null) {
            first.row.add("choices", choices);
        }
        return first.row;
    }

    /** Whether the list to choose from has it: a cell, or what takes the choice. */
    private boolean ofChoices(Button button) {
        if (choices == null) {
            return false;
        }
        float x = button.x + button.w / 2;
        float y = button.y + button.h / 2;
        for (JsonElement layout : choices.getAsJsonArray("layouts")) {
            for (JsonElement cell : layout.getAsJsonObject().getAsJsonArray("cells")) {
                float dx = x - cell.getAsJsonArray().get(0).getAsFloat();
                float dy = y - cell.getAsJsonArray().get(1).getAsFloat();
                if (dx >= 0 && dy >= 0 && dx <= 16 && dy <= 16) {
                    return true;
                }
            }
        }
        return false;
    }

    private static JsonArray without(JsonArray images, Set<String> left) {
        JsonArray kept = new JsonArray();
        for (JsonElement image : images) {
            if (!left.contains(image.toString())) {
                kept.add(image);
            }
        }
        return kept;
    }

    private static JsonObject describe(Button button, int at) {
        JsonObject row = new JsonObject();
        JsonArray rect = new JsonArray();
        for (float value : new float[] {button.x, button.y, button.w, button.h}) {
            rect.add(value);
        }
        row.add("rect", rect);
        if (!button.tips.isEmpty()) {
            row.add("tips", button.tips);
        }
        if (!button.hover.isEmpty()) {
            row.add("hover", button.hover);
        }
        if (button.send != null && !button.send.isEmpty()) {
            row.add("send", button.send);
        }
        if (button.put != null) {
            row.add("put", button.put);
        }
        if (button.ghost > 0) {
            row.addProperty("ghost", button.ghost > 1 ? "whole" : "one");
        }
        if (button.slot >= 0) {
            row.addProperty("slot", button.slot);
        }
        if (button.closes) {
            row.addProperty("closes", true);
        }
        if (button.to >= 0 && button.to != at) {
            row.addProperty("to", button.to);
        }
        return row;
    }
}
