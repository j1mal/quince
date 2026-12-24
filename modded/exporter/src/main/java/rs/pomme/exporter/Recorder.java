package rs.pomme.exporter;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.Font;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.util.FormattedCharSequence;
import net.minecraft.world.item.ItemStack;
import org.joml.Matrix4f;

/** Notes images and text instead of drawing them. */
class Recorder extends GuiGraphics {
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

    /** Items are told apart by a screen's slots, not by what was drawn. */
    @Override
    public void renderItem(ItemStack stack, int x, int y) {}

    @Override
    public void renderItem(ItemStack stack, int x, int y, int seed) {}

    @Override
    public void renderItemDecorations(Font font, ItemStack stack, int x, int y, String text) {}
}
