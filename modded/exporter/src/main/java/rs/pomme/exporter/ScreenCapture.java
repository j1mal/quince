package rs.pomme.exporter;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Map;
import java.util.TreeMap;
import java.util.function.Consumer;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.screens.inventory.AbstractContainerScreen;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.inventory.Slot;

/**
 * Records each modded menu's screen as it opens: its size, slots and the images it draws,
 * by menu type. docs/modded/pack-format.md has the format.
 */
final class ScreenCapture {
    private final Map<String, JsonObject> screens = new TreeMap<>();
    private final Consumer<String> warn;

    private final VanillaTextures vanilla;

    ScreenCapture(Consumer<String> warn, VanillaTextures vanilla) {
        this.vanilla = vanilla;
        this.warn = warn;
    }

    /** Called when a screen has been laid out; each menu type is recorded once. */
    void capture(Minecraft game, AbstractContainerScreen<?> screen) {
        String name;
        try {
            name = Export.name(BuiltInRegistries.MENU.getKey(screen.getMenu().getType()));
        } catch (UnsupportedOperationException e) {
            return; // the player's own inventory has no type
        }
        if (!name.contains(":") || screens.containsKey(name)) {
            return;
        }
        JsonObject row = new JsonObject();
        screens.put(name, row);
        try {
            record(game, screen, row);
        } catch (Throwable e) {
            warn.accept("screen " + name + ": " + e);
        }
    }

    void write(Path file) throws IOException {
        Files.writeString(file, ClientExport.JSON.toJson(screens));
        ExporterMod.LOG.info("Captured {} screens", screens.size());
    }

    private void record(Minecraft game, AbstractContainerScreen<?> screen, JsonObject row) throws IllegalAccessException {
        row.addProperty("width", screen.getXSize());
        row.addProperty("height", screen.getYSize());
        row.addProperty("title", screen.getTitle().getString());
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
        row.add("slots", slots);
        Recorder recorder = new Recorder(game, screen.getGuiLeft(), screen.getGuiTop(), vanilla);
        screen.render(recorder, -4096, -4096, 0);
        row.add("texts", recorder.texts);
        BarProbe probe = new BarProbe(screen.getMenu(), () -> {
            Recorder again = new Recorder(game, screen.getGuiLeft(), screen.getGuiTop(), vanilla);
            screen.render(again, -4096, -4096, 0);
            return again.images;
        });
        row.add("images", recorder.images);
        probe.run();
        if (probe.still != null) {
            row.add("images", probe.still);
            row.add("bars", probe.bars);
        }
    }
}
