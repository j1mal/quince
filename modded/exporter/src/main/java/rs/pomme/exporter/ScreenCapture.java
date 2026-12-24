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
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.gui.screens.inventory.AbstractContainerScreen;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.inventory.Slot;
import org.joml.Matrix4f;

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

    private void record(Minecraft game, AbstractContainerScreen<?> screen, JsonObject row) {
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
        row.add("images", recorder.images);
        row.add("texts", recorder.texts);
    }

    /** Notes images and text instead of drawing them. */
    private static final class Recorder extends GuiGraphics {
        final JsonArray images = new JsonArray();
        final JsonArray texts = new JsonArray();
        private final int left;
        private final int top;

        private final VanillaTextures vanilla;

        Recorder(Minecraft game, int left, int top, VanillaTextures vanilla) {
            super(game, game.renderBuffers().bufferSource());
            this.left = left;
            this.vanilla = vanilla;
            this.top = top;
        }

        private float[] place(float x, float y) {
            Matrix4f pose = pose().last().pose();
            return new float[] {pose.m00() * x + pose.m30() - left, pose.m11() * y + pose.m31() - top};
        }

        private void image(ResourceLocation texture, int x, int y, int w, int h, float u, float v, int uw, int vh, int tw, int th) {
            float[] at = place(x, y);
            JsonObject image = new JsonObject();
            image.addProperty("texture", vanilla.name(texture));
            JsonArray rect = new JsonArray();
            for (float value : new float[] {at[0], at[1], w, h}) {
                rect.add(value);
            }
            image.add("rect", rect);
            JsonArray uv = new JsonArray();
            for (float value : new float[] {u / tw, v / th, (u + uw) / tw, (v + vh) / th}) {
                uv.add(value);
            }
            image.add("uv", uv);
            images.add(image);
        }

        @Override
        public void blit(ResourceLocation texture, int x, int y, int u, int v, int w, int h) {
            image(texture, x, y, w, h, u, v, w, h, 256, 256);
        }

        @Override
        public void blit(ResourceLocation texture, int x, int y, int z, float u, float v, int w, int h, int tw, int th) {
            image(texture, x, y, w, h, u, v, w, h, tw, th);
        }

        @Override
        public void blit(ResourceLocation texture, int x, int y, int w, int h, float u, float v, int uw, int vh, int tw, int th) {
            image(texture, x, y, w, h, u, v, uw, vh, tw, th);
        }

        @Override
        public void blit(ResourceLocation texture, int x, int y, float u, float v, int w, int h, int tw, int th) {
            image(texture, x, y, w, h, u, v, w, h, tw, th);
        }

        @Override
        public int drawString(net.minecraft.client.gui.Font font, net.minecraft.util.FormattedCharSequence text, int x, int y, int color, boolean shadow) {
            StringBuilder plain = new StringBuilder();
            text.accept((index, style, point) -> {
                plain.appendCodePoint(point);
                return true;
            });
            text(plain.toString(), x, y, color, shadow);
            return x + font.width(text);
        }

        @Override
        public int drawString(net.minecraft.client.gui.Font font, String text, int x, int y, int color, boolean shadow) {
            text(text, x, y, color, shadow);
            return text == null ? 0 : x + font.width(text);
        }

        private void text(String text, int x, int y, int color, boolean shadow) {
            if (text == null || text.isBlank()) {
                return;
            }
            float[] at = place(x, y);
            JsonObject row = new JsonObject();
            row.addProperty("text", text);
            row.addProperty("x", at[0]);
            row.addProperty("y", at[1]);
            row.addProperty("color", color);
            row.addProperty("shadow", shadow);
            texts.add(row);
        }
    }
}
