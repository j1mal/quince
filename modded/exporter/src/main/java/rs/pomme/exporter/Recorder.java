package rs.pomme.exporter;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import com.mojang.blaze3d.platform.Window;
import java.util.ArrayList;
import java.util.List;
import java.util.Optional;
import java.util.function.Predicate;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.Font;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.gui.screens.inventory.tooltip.ClientTooltipPositioner;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.util.FormattedCharSequence;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.inventory.tooltip.TooltipComponent;
import net.minecraft.world.item.ItemStack;
import org.joml.Matrix4f;
import org.lwjgl.opengl.GL11;

/** Notes images and text instead of drawing them. */
class Recorder extends GuiGraphics {
    final JsonArray images = new JsonArray();
    final JsonArray texts = new JsonArray();
    /** The lines of what tooltips there were. */
    final JsonArray tips = new JsonArray();
    /** The items drawn, slots' included. */
    final List<Drawn> items = new ArrayList<>();
    private final int left;
    private final int top;

    private final VanillaTextures vanilla;
    private boolean jei;
    /** Tells what mods add to a screen that isn't theirs. */
    private Predicate<StackWalker.StackFrame> others = frame -> false;

    Recorder(Minecraft game, int left, int top, VanillaTextures vanilla) {
        super(game, game.renderBuffers().bufferSource());
        this.left = left;
        this.vanilla = vanilla;
        this.top = top;
    }

    /** Some mods draw the open screen once more for themselves, while it is drawn. */
    void once() {
        for (JsonArray rows : new JsonArray[] {images, texts, tips}) {
            int half = rows.size() / 2;
            boolean twice = half > 0 && rows.size() % 2 == 0;
            for (int i = 0; twice && i < half; i++) {
                twice = rows.get(i).equals(rows.get(half + i));
            }
            while (twice && rows.size() > half) {
                rows.remove(rows.size() - 1);
            }
        }
    }

    /** Leaves out what {@code others}' code draws. */
    Recorder without(Predicate<StackWalker.StackFrame> others) {
        this.others = others;
        return this;
    }

    /** A picture that fills, or empties, from a side over so many milliseconds. */
    record Fill(String from, int time, boolean fills) {}

    record Drawn(ItemStack stack, float x, float y) {}

    /** For JEI's recipes, which it draws itself. */
    Recorder ofJei() {
        jei = true;
        return this;
    }

    /** JEI draws its own list around every screen, which isn't the screen's. */
    private boolean foreign() {
        return !jei && StackWalker.getInstance(StackWalker.Option.RETAIN_CLASS_REFERENCE).walk(frames -> frames
                .anyMatch(frame -> frame.getClassName().startsWith("mezz.jei.") || others.test(frame)));
    }

    private float[] place(float x, float y) {
        Matrix4f pose = pose().last().pose();
        return new float[] {pose.m00() * x + pose.m30() - left, pose.m11() * y + pose.m31() - top};
    }

    /** Whether the middle is outside the part of the window that is drawn on. */
    private boolean cut(float[] at, float w, float h) {
        if (!GL11.glIsEnabled(GL11.GL_SCISSOR_TEST)) {
            return false;
        }
        int[] box = new int[4];
        GL11.glGetIntegerv(GL11.GL_SCISSOR_BOX, box);
        Window window = Minecraft.getInstance().getWindow();
        double x = (at[0] + left + w / 2) * window.getGuiScale();
        double y = window.getHeight() - (at[1] + top + h / 2) * window.getGuiScale();
        return x < box[0] || y < box[1] || x > box[0] + box[2] || y > box[1] + box[3];
    }

    private void image(ResourceLocation texture, int x, int y, int w, int h, float u, float v, int uw, int vh, int tw, int th) {
        if (foreign()) {
            return;
        }
        float[] uv = {u / tw, v / th, (u + uw) / tw, (v + vh) / th};
        add(texture, place(x, y), w, h, uv, null);
    }

    /** A picture drawn past {@link GuiGraphics}, at its place in the window. */
    void direct(ResourceLocation texture, float x, float y, float w, float h, float[] uv, Fill fill) {
        if (!foreign()) {
            add(texture, new float[] {x - left, y - top}, w, h, uv, fill);
        }
    }

    /** A picture whose edges stay as they are: left, right, top, bottom, then its own size. */
    void frame(ResourceLocation texture, int x, int y, int w, int h, float[] edges) {
        JsonObject image = add(texture, place(x, y), w, h, new float[] {0, 0, 1, 1}, null);
        if (image != null) {
            JsonArray row = new JsonArray();
            for (float value : edges) {
                row.add(value);
            }
            image.add("edges", row);
        }
    }

    private JsonObject add(ResourceLocation texture, float[] at, float w, float h, float[] corners, Fill fill) {
        if (cut(at, w, h)) {
            return null;
        }
        JsonObject image = new JsonObject();
        image.addProperty("texture", vanilla.name(texture));
        JsonArray rect = new JsonArray();
        for (float value : new float[] {at[0], at[1], w, h}) {
            rect.add(value);
        }
        image.add("rect", rect);
        JsonArray uv = new JsonArray();
        for (float value : corners) {
            uv.add(value);
        }
        image.add("uv", uv);
        if (fill != null) {
            JsonArray moves = new JsonArray();
            moves.add(fill.from());
            moves.add(fill.time());
            moves.add(fill.fills());
            image.add("fill", moves);
        }
        if (jei && items.stream().anyMatch(item -> item.x() < at[0] + w && at[0] < item.x() + 16
                && item.y() < at[1] + h && at[1] < item.y() + 16)) {
            image.addProperty("over", true);
        }
        images.add(image);
        return image;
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
    public int drawString(Font font, FormattedCharSequence text, int x, int y, int color, boolean shadow) {
        StringBuilder plain = new StringBuilder();
        text.accept((index, style, point) -> {
            plain.appendCodePoint(point);
            return true;
        });
        text(plain.toString(), x, y, color, shadow);
        return x + font.width(text);
    }

    @Override
    public int drawString(Font font, String text, int x, int y, int color, boolean shadow) {
        text(text, x, y, color, shadow);
        return text == null ? 0 : x + font.width(text);
    }

    private void text(String text, int x, int y, int color, boolean shadow) {
        if (text == null || text.isBlank() || foreign()) {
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

    private void item(ItemStack stack, int x, int y) {
        if (!stack.isEmpty() && !foreign()) {
            float[] at = place(x, y);
            if (!cut(at, 16, 16)) {
                items.add(new Drawn(stack, at[0], at[1]));
            }
        }
    }

    @Override
    public void renderItem(ItemStack stack, int x, int y) {
        item(stack, x, y);
    }

    @Override
    public void renderItem(ItemStack stack, int x, int y, int seed) {
        item(stack, x, y);
    }

    @Override
    public void renderItem(ItemStack stack, int x, int y, int seed, int depth) {
        item(stack, x, y);
    }

    @Override
    public void renderItem(LivingEntity entity, ItemStack stack, int x, int y, int seed) {
        item(stack, x, y);
    }

    @Override
    public void renderFakeItem(ItemStack stack, int x, int y) {
        item(stack, x, y);
    }

    @Override
    public void renderItemDecorations(Font font, ItemStack stack, int x, int y, String text) {}

    private void tip(String line) {
        if (!line.isBlank() && !foreign()) {
            tips.add(line);
        }
    }

    private void tip(FormattedCharSequence line) {
        StringBuilder plain = new StringBuilder();
        line.accept((index, style, point) -> {
            plain.appendCodePoint(point);
            return true;
        });
        tip(plain.toString());
    }

    /** An item's is known without the screen. */
    @Override
    public void renderTooltip(Font font, ItemStack stack, int x, int y) {}

    @Override
    public void renderTooltip(Font font, List<Component> lines, Optional<TooltipComponent> picture, int x, int y) {
        lines.forEach(line -> tip(line.getString()));
    }

    @Override
    public void renderTooltip(Font font, Component line, int x, int y) {
        tip(line.getString());
    }

    @Override
    public void renderComponentTooltip(Font font, List<Component> lines, int x, int y) {
        lines.forEach(line -> tip(line.getString()));
    }

    @Override
    public void renderTooltip(Font font, List<? extends FormattedCharSequence> lines, int x, int y) {
        lines.forEach(this::tip);
    }

    @Override
    public void renderTooltip(Font font, List<FormattedCharSequence> lines, ClientTooltipPositioner place, int x, int y) {
        lines.forEach(this::tip);
    }
}
