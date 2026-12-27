package rs.pomme.exporter;

import com.mojang.blaze3d.systems.RenderSystem;
import com.mojang.blaze3d.vertex.BufferBuilder;
import com.mojang.blaze3d.vertex.DefaultVertexFormat;
import com.mojang.blaze3d.vertex.VertexFormat;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import net.minecraft.client.Minecraft;
import net.minecraft.client.renderer.texture.AbstractTexture;
import net.minecraft.client.renderer.texture.TextureManager;
import net.minecraft.resources.ResourceLocation;

/** The pictures some screens draw themselves, without {@link net.minecraft.client.gui.GuiGraphics}. */
public final class DirectDraws {
    /** Who notes them, while a screen is being recorded. */
    static Recorder to;
    /** What the last picture drawn was set to. */
    private static ResourceLocation texture;

    private DirectDraws() {}

    public static void texture(int unit, ResourceLocation name) {
        if (to != null && unit == 0) {
            texture = name;
        }
    }

    public static void draw(BufferBuilder.RenderedBuffer buffer) {
        if (to == null || texture == null) {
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
                to.direct(texture, a[0], a[1], b[0] - a[0], b[1] - a[1], new float[] {a[2], a[3], b[2], b[3]});
            }
        }
    }

    private static float sum(float[] corner) {
        return corner[0] + corner[1];
    }

    /** Whether the texture noted is still the one in use, and a file of its own. */
    private static boolean isSet() {
        TextureManager textures = Minecraft.getInstance().getTextureManager();
        AbstractTexture used = textures.getTexture(texture, null);
        return used != null && used.getId() == RenderSystem.getShaderTexture(0)
                && Minecraft.getInstance().getResourceManager().getResource(texture).isPresent();
    }
}
