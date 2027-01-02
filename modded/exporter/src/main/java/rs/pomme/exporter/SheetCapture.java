package rs.pomme.exporter;

import java.awt.image.BufferedImage;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.function.Consumer;
import javax.imageio.ImageIO;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.packs.resources.Resource;
import net.minecraft.server.packs.resources.ResourceManager;

/**
 * The pictures 1.20.1 draws from parts of a larger one, such as the hotbar from {@code widgets.png}.
 * Newer clients have a file for each, under {@code gui/sprites}. A resource pack made for both holds
 * both, and not always alike, so the ones this game shows are cut out here to replace the pack's.
 */
final class SheetCapture {
    /** A part's place, in the units the game draws it with; {@code bottom} rows it lacks are added clear. */
    private record Part(String sprite, int x, int y, int width, int height, int bottom) {
        Part(String sprite, int x, int y, int width, int height) {
            this(sprite, x, y, width, height, 0);
        }
    }

    private record Sheet(String name, int width, int height, List<Part> parts) {}

    private static final String[] BOSS_COLORS = {"pink", "blue", "red", "green", "yellow", "purple", "white"};
    private static final String[] BOSS_NOTCHES = {"notched_6", "notched_10", "notched_12", "notched_20"};

    private static final List<Sheet> SHEETS = List.of(
            new Sheet("widgets", 256, 256, List.of(
                    new Part("hud/hotbar", 0, 0, 182, 22),
                    // Later versions draw one row more.
                    new Part("hud/hotbar_selection", 0, 22, 24, 22, 1),
                    new Part("hud/hotbar_offhand_left", 24, 22, 29, 24),
                    new Part("hud/hotbar_offhand_right", 53, 22, 29, 24),
                    new Part("widget/button_disabled", 0, 46, 200, 20),
                    new Part("widget/button", 0, 66, 200, 20),
                    new Part("widget/button_highlighted", 0, 86, 200, 20))),
            new Sheet("icons", 256, 256, icons()),
            new Sheet("bars", 256, 256, bars()),
            new Sheet("container/inventory", 256, 256, List.of(
                    new Part("hud/effect_background", 141, 166, 24, 24),
                    new Part("hud/effect_background_ambient", 165, 166, 24, 24))),
            new Sheet("container/creative_inventory/tabs", 256, 256, creative()),
            furnace("furnace"), furnace("blast_furnace"), furnace("smoker"),
            new Sheet("container/brewing_stand", 256, 256, List.of(
                    new Part("container/brewing_stand/fuel_length", 176, 29, 18, 4),
                    new Part("container/brewing_stand/brew_progress", 176, 0, 9, 28),
                    new Part("container/brewing_stand/bubbles", 185, 0, 12, 29))),
            // VanillaBackport's, of a later version's feature.
            new Sheet("hud/locator_bar_background", 256, 256, List.of(
                    new Part("hud/locator_bar_background", 0, 0, 12, 5))),
            locator("arrow_up", 7, 10), locator("arrow_down", 7, 10),
            locator("dot/default_0", 9, 9), locator("dot/default_1", 9, 9), locator("dot/default_2", 9, 9),
            locator("dot/default_3", 9, 9), locator("dot/bowtie", 9, 9));

    private SheetCapture() {}

    private static Sheet furnace(String name) {
        return new Sheet("container/" + name, 256, 256, List.of(
                new Part("container/" + name + "/lit_progress", 176, 0, 14, 14),
                new Part("container/" + name + "/burn_progress", 176, 14, 24, 16)));
    }

    private static Sheet locator(String name, int width, int height) {
        String path = "hud/locator_bar_" + name;
        return new Sheet(path, width, height, List.of(new Part(path, 0, 0, width, height)));
    }

    private static List<Part> creative() {
        String folder = "container/creative_inventory/";
        List<Part> parts = new ArrayList<>(List.of(
                new Part(folder + "scroller", 232, 0, 12, 15),
                new Part(folder + "scroller_disabled", 244, 0, 12, 15)));
        String[] rows = {"top_unselected", "top_selected", "bottom_unselected", "bottom_selected"};
        for (int row = 0; row < rows.length; row++) {
            for (int column = 0; column < 7; column++) {
                String name = folder + "tab_" + rows[row] + "_" + (column + 1);
                parts.add(new Part(name, column * 26, row * 32, 26, 32));
            }
        }
        return parts;
    }

    private static List<Part> icons() {
        List<Part> parts = new ArrayList<>(List.of(
                new Part("hud/crosshair", 0, 0, 15, 15),
                new Part("hud/crosshair_attack_indicator_background", 36, 94, 16, 4),
                new Part("hud/crosshair_attack_indicator_progress", 52, 94, 16, 4),
                new Part("hud/crosshair_attack_indicator_full", 68, 94, 16, 16),
                new Part("hud/hotbar_attack_indicator_background", 0, 94, 18, 18),
                new Part("hud/hotbar_attack_indicator_progress", 18, 94, 18, 18),
                new Part("hud/experience_bar_background", 0, 64, 182, 5),
                new Part("hud/experience_bar_progress", 0, 69, 182, 5),
                new Part("hud/jump_bar_cooldown", 0, 74, 182, 5),
                new Part("hud/jump_bar_background", 0, 84, 182, 5),
                new Part("hud/jump_bar_progress", 0, 89, 182, 5),
                icon("armor_empty", 16, 9), icon("armor_half", 25, 9), icon("armor_full", 34, 9),
                icon("heart/vehicle_container", 52, 9), icon("heart/vehicle_full", 88, 9),
                icon("heart/vehicle_half", 97, 9),
                icon("air", 16, 18), icon("air_bursting", 25, 18),
                // This game draws nothing for lost air.
                new Part("hud/air_empty", 0, 0, 9, 0, 9),
                icon("food_empty", 16, 27), icon("food_full", 52, 27), icon("food_half", 61, 27),
                icon("food_empty_hunger", 133, 27), icon("food_full_hunger", 88, 27),
                icon("food_half_hunger", 97, 27)));
        for (String hardcore : new String[] {"", "hardcore_"}) {
            int y = hardcore.isEmpty() ? 0 : 45;
            String container = hardcore.isEmpty() ? "heart/container" : "heart/container_hardcore";
            parts.add(icon(container, 16, y));
            parts.add(icon(container + "_blinking", 25, y));
            // Gui.HeartType: three with a blinking pair each, then two without.
            String[] blinking = {"", "poisoned_", "withered_"};
            for (int i = 0; i < blinking.length; i++) {
                String name = "heart/" + blinking[i] + hardcore;
                parts.add(icon(name + "full", 52 + i * 36, y));
                parts.add(icon(name + "half", 61 + i * 36, y));
                parts.add(icon(name + "full_blinking", 70 + i * 36, y));
                parts.add(icon(name + "half_blinking", 79 + i * 36, y));
            }
            String[] steady = {"absorbing_", "frozen_"};
            for (int i = 0; i < steady.length; i++) {
                String name = "heart/" + steady[i] + hardcore;
                for (String blink : new String[] {"", "_blinking"}) {
                    parts.add(icon(name + "full" + blink, 160 + i * 18, y));
                    parts.add(icon(name + "half" + blink, 169 + i * 18, y));
                }
            }
        }
        return parts;
    }

    private static Part icon(String name, int x, int y) {
        return new Part("hud/" + name, x, y, 9, 9);
    }

    private static List<Part> bars() {
        List<Part> parts = new ArrayList<>();
        for (int i = 0; i < BOSS_COLORS.length; i++) {
            bar(parts, BOSS_COLORS[i], i * 10);
        }
        for (int i = 0; i < BOSS_NOTCHES.length; i++) {
            bar(parts, BOSS_NOTCHES[i], 80 + i * 10);
        }
        return parts;
    }

    private static void bar(List<Part> parts, String name, int y) {
        parts.add(new Part("boss_bar/" + name + "_background", 0, y, 182, 5));
        parts.add(new Part("boss_bar/" + name + "_progress", 0, y + 5, 182, 5));
    }

    /** Adds the parts to {@code files}, by their path in the resources. */
    static void run(ResourceManager resources, Consumer<String> warn, Map<String, byte[]> files) {
        for (Sheet sheet : SHEETS) {
            ResourceLocation id = new ResourceLocation("textures/gui/" + sheet.name + ".png");
            Resource file = resources.getResource(id).orElse(null);
            if (file == null) {
                continue;
            }
            try (InputStream in = file.open()) {
                BufferedImage image = ImageIO.read(in);
                if (image == null || image.getWidth() < sheet.width || image.getHeight() < sheet.height) {
                    warn.accept("sheet " + id + ": not a picture of its size");
                    continue;
                }
                for (Part part : sheet.parts) {
                    String path = "textures/gui/sprites/" + part.sprite + ".png";
                    files.put("minecraft/" + path, cut(image, sheet, part));
                    keep(resources, path, files);
                }
            } catch (IOException | RuntimeException e) {
                warn.accept("sheet " + id + ": " + e);
            }
        }
    }

    /** A mod may draw the pack's own picture of that name, so it stays under ours. */
    private static void keep(ResourceManager resources, String path, Map<String, byte[]> files) throws IOException {
        Resource own = resources.getResource(new ResourceLocation(path)).orElse(null);
        if (own != null) {
            try (InputStream in = own.open()) {
                files.put(ExporterMod.ID + "/" + path, in.readAllBytes());
            }
        }
    }

    private static byte[] cut(BufferedImage image, Sheet sheet, Part part) throws IOException {
        int across = image.getWidth() / sheet.width;
        int down = image.getHeight() / sheet.height;
        BufferedImage out = new BufferedImage(part.width * across, (part.height + part.bottom) * down,
                BufferedImage.TYPE_INT_ARGB);
        for (int y = 0; y < part.height * down; y++) {
            for (int x = 0; x < part.width * across; x++) {
                out.setRGB(x, y, image.getRGB(part.x * across + x, part.y * down + y));
            }
        }
        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        ImageIO.write(out, "png", bytes);
        return bytes.toByteArray();
    }
}
