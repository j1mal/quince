package rs.pomme.exporter;

import com.mojang.blaze3d.systems.RenderSystem;
import com.mojang.blaze3d.vertex.BufferBuilder;
import com.mojang.blaze3d.vertex.DefaultVertexFormat;
import com.mojang.blaze3d.vertex.VertexFormat;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.lang.reflect.Field;
import java.util.Locale;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.renderer.texture.AbstractTexture;
import net.minecraft.client.renderer.texture.TextureManager;
import net.minecraft.resources.ResourceLocation;

/** The pictures some screens draw themselves, without {@link net.minecraft.client.gui.GuiGraphics}. */
public final class DirectDraws {
    /** Who notes them, while a screen is being recorded. */
    static Recorder to;
    /** What the last picture drawn was set to. */
    private static ResourceLocation texture;
    /** Finds the files behind an atlas; null where a recording leaves those out. */
    static Sprites sprites;
    /** How what is being drawn fills; null for most. */
    private static Recorder.Fill fill;
    /** While one of JEI's frames is drawn, which is noted whole. */
    private static boolean framing;

    private DirectDraws() {}

    public static void texture(int unit, ResourceLocation name) {
        if (to != null && unit == 0) {
            texture = name;
        }
    }

    /** Whether a recording wants one of JEI's moving pictures whole. */
    public static boolean animated(Object drawable, Object timer) {
        if (to == null || sprites == null) {
            return false;
        }
        try {
            String from = field(drawable, "startDirection").toString().toLowerCase(Locale.ROOT);
            // Counting down uncovers the picture, up covers it.
            fill = new Recorder.Fill(from, (Integer) field(timer, "msPerCycle"), (Boolean) field(timer, "countDown"));
        } catch (ReflectiveOperationException | RuntimeException e) {
            // A mod's own timer. Its picture stays whole.
            fill = null;
        }
        return true;
    }

    public static void frame(Object look, GuiGraphics graphics, int x, int y, int w, int h) {
        if (to == null || sprites == null || graphics != to) {
            return;
        }
        try {
            float[] edges = new float[6];
            String[] names = {"sliceLeft", "sliceRight", "sliceTop", "sliceBottom", "width", "height"};
            for (int i = 0; i < names.length; i++) {
                edges[i] = (Integer) field(look, names[i]);
            }
            ResourceLocation name = (ResourceLocation) field(look, "location");
            to.frame(name.withPath(path -> "textures/gui/sprites/" + path + ".png"), x, y, w, h, edges);
            framing = true;
        } catch (ReflectiveOperationException | RuntimeException e) {
            // Another JEI's: tile by tile.
            framing = false;
        }
    }

    public static void framed() {
        framing = false;
    }

    public static void still() {
        fill = null;
    }

    private static Object field(Object of, String name) throws ReflectiveOperationException {
        Field field = of.getClass().getDeclaredField(name);
        field.setAccessible(true);
        return field.get(of);
    }

    public static void draw(BufferBuilder.RenderedBuffer buffer) {
        if (to == null || texture == null || framing) {
            return;
        }
        BufferBuilder.DrawState state = buffer.drawState();
        VertexFormat format = state.format();
        boolean last = format == DefaultVertexFormat.POSITION_COLOR_TEX;
        boolean flat = last || format == DefaultVertexFormat.POSITION_TEX || format == DefaultVertexFormat.POSITION_TEX_COLOR;
        if (!flat || state.mode() != VertexFormat.Mode.QUADS || !isSet()) {
            return;
        }
        ByteBuffer data = buffer.vertexBuffer().duplicate().order(ByteOrder.nativeOrder());
        int start = data.position();
        int size = format.getVertexSize();
        for (int i = 0; i + 4 <= state.vertexCount(); i += 4) {
            int first = 0;
            int other = 0;
            float[][] corners = new float[4][];
            for (int k = 0; k < 4; k++) {
                int at = start + (i + k) * size;
                int uv = at + (last ? 16 : 12);
                corners[k] = new float[] {data.getFloat(at), data.getFloat(at + 4), data.getFloat(uv), data.getFloat(uv + 4)};
                first = sum(corners[k]) < sum(corners[first]) ? k : first;
                other = sum(corners[k]) > sum(corners[other]) ? k : other;
            }
            float[] a = corners[first];
            float[] b = corners[other];
            if (b[0] > a[0] && b[1] > a[1]) {
                note(a, b);
            }
        }
    }

    private static void note(float[] a, float[] b) {
        float w = b[0] - a[0];
        float h = b[1] - a[1];
        float[] uv = {a[2], a[3], b[2], b[3]};
        // The shimmer of a mob's armour, drawn in a recipe, is no picture.
        if (sprites != null && texture.getPath().contains("glint")) {
            return;
        }
        if (sprites == null || !sprites.isAtlas(texture.toString())) {
            to.direct(texture, a[0], a[1], w, h, uv, fill);
            return;
        }
        sprites.at(texture.toString(), (a[2] + b[2]) / 2, (a[3] + b[3]) / 2).ifPresent(from -> {
            float[] own = {from.u(uv[0]), from.v(uv[1]), from.u(uv[2]), from.v(uv[3])};
            to.direct(new ResourceLocation(from.texture()), a[0], a[1], w, h, own, fill);
        });
    }

    private static float sum(float[] corner) {
        return corner[0] + corner[1];
    }

    /** Whether the texture noted is still the one in use, and a file of its own. */
    private static boolean isSet() {
        TextureManager textures = Minecraft.getInstance().getTextureManager();
        AbstractTexture used = textures.getTexture(texture, null);
        return used != null && used.getId() == RenderSystem.getShaderTexture(0)
                && (sprites != null && sprites.isAtlas(texture.toString())
                        || Minecraft.getInstance().getResourceManager().getResource(texture).isPresent());
    }
}
