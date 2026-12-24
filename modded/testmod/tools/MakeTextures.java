import java.awt.image.BufferedImage;
import java.io.File;
import java.util.function.IntBinaryOperator;
import javax.imageio.ImageIO;

/** Draws the test mod's textures: `java tools/MakeTextures.java` from modded/testmod. */
public final class MakeTextures {
    private static final String DIR = "src/main/resources/assets/pommetest/textures/";

    public static void main(String[] args) throws Exception {
        write("block/cube", (x, y) -> edge(x, y) ? 0xFF7A1F5C : (x / 4 + y / 4) % 2 == 0 ? 0xFFD94FA8 : 0xFFC23A92);
        write("block/panel_side", (x, y) -> edge(x, y) ? 0xFF2B3A4A : 0xFF4A6178);
        write("block/panel_front", (x, y) -> front(x, y, 0xFF33404D));
        write("block/panel_front_active", (x, y) -> front(x, y, 0xFF43E06A));
        write("block/pedestal", (x, y) -> y % 4 == 3 ? 0xFF9C8B5E : 0xFFD8C78E);
        write("block/glow", (x, y) -> edge(x, y) ? 0xFFFFB020 : 0xFFFFF0A0);
        write("block/crate", (x, y) -> edge(x, y) || x == y || x == 15 - y ? 0xFF1F6B6B : 0xFF39A3A3);
        write("item/gear", (x, y) -> {
            double dx = x - 7.5;
            double dy = y - 7.5;
            double r = Math.hypot(dx, dy);
            boolean tooth = Math.cos(8 * Math.atan2(dy, dx)) > 0;
            return r < 2 || r > (tooth ? 7.6 : 5.6) ? 0 : 0xFFE07A2F;
        });
    }

    private static boolean edge(int x, int y) {
        return x == 0 || y == 0 || x == 15 || y == 15;
    }

    /** An up arrow, so a wrong rotation shows. */
    private static int front(int x, int y, int arrow) {
        int half = y < 9 ? y - 3 : 2;
        boolean inside = y >= 3 && y < 13 && Math.abs(x - 7.5) < half + 0.6;
        return edge(x, y) ? 0xFF2B3A4A : inside ? arrow : 0xFF93A9BE;
    }

    private static void write(String name, IntBinaryOperator pixel) throws Exception {
        BufferedImage image = new BufferedImage(16, 16, BufferedImage.TYPE_INT_ARGB);
        for (int y = 0; y < 16; y++) {
            for (int x = 0; x < 16; x++) {
                image.setRGB(x, y, pixel.applyAsInt(x, y));
            }
        }
        File file = new File(DIR + name + ".png");
        file.getParentFile().mkdirs();
        ImageIO.write(image, "png", file);
    }
}
