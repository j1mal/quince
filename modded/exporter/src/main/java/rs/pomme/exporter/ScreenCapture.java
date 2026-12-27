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

/**
 * Records each modded menu's screen as it opens, by menu type: what it looks like, then what its
 * buttons send and change ({@link ScreenSession}). A type that comes in several sizes has a
 * recording of each. docs/modded/pack-format.md has the format.
 */
final class ScreenCapture {
    /** The longest a menu may take to open again, in ticks. */
    private static final int PATIENCE = 60;

    private final Map<String, JsonObject> screens = new TreeMap<>();
    private final Consumer<String> warn;
    private final VanillaTextures vanilla;
    final PacketTap tap = new PacketTap();
    private ScreenSession session;
    private int waiting;
    private int idle;
    /** Called after each, as a mod's screen may yet end the game. */
    Runnable save = () -> {};

    ScreenCapture(Consumer<String> warn, VanillaTextures vanilla) {
        this.vanilla = vanilla;
        this.warn = warn;
    }

    /** The type of a mod's menu; null for others. */
    static String name(AbstractContainerScreen<?> screen) {
        try {
            String name = Export.name(BuiltInRegistries.MENU.getKey(screen.getMenu().getType()));
            return name.contains(":") ? name : null;
        } catch (UnsupportedOperationException e) {
            return null; // the player's own inventory has no type
        }
    }

    /** Called when a screen has been laid out. */
    void laidOut(Minecraft game, AbstractContainerScreen<?> screen) {
        String name = name(screen);
        if (name == null || session != null && session.shows(screen)) {
            return;
        }
        int slots = screen.getMenu().slots.size();
        if (session != null && session.wants(name, slots)) {
            session.opened(screen);
            return;
        }
        if (session != null && session.pressing()) {
            return;
        }
        finish();
        JsonObject known = screens.get(name);
        boolean wanted = !"tooltips".equals(System.getProperty("pomme.export.only"));
        if (!wanted || known != null && sizes(known).contains(slots)) {
            if (wanted && known.has("choices")) {
                new ChoiceCapture(game, screen, tap, MenuTour.spot(game.player), warn)
                        .another(known.getAsJsonObject("choices"));
                save.run();
            }
            ask(game, TourLink.NEXT, screen.getMenu().containerId);
            return;
        }
        tap.listen(game);
        session = new ScreenSession(game, name, screen, vanilla, tap, warn);
    }

    private static java.util.Set<Integer> sizes(JsonObject row) {
        java.util.Set<Integer> sizes = new java.util.HashSet<>();
        if (row.has("slots")) {
            sizes.add(row.getAsJsonArray("slots").size());
        }
        if (row.has("sizes")) {
            row.getAsJsonArray("sizes").forEach(size -> sizes.addAll(sizes(size.getAsJsonObject())));
        }
        return sizes;
    }

    /** Whether something is being recorded. */
    boolean busy() {
        return session != null;
    }

    void tick(Minecraft game) {
        if (session == null) {
            // The server may have opened something that isn't recorded.
            if (++idle % PATIENCE == 0) {
                ask(game, TourLink.IDLE, 0);
            }
            return;
        }
        idle = 0;
        boolean done;
        try {
            waiting = session.open() ? 0 : waiting + 1;
            done = waiting > PATIENCE || session.tick();
        } catch (Throwable e) {
            warn.accept("screen " + session.name + ": " + e);
            ExporterMod.LOG.warn("Screen {}", session.name, e);
            done = true;
        }
        if (done) {
            int menu = session.menu();
            finish();
            ask(game, TourLink.NEXT, menu);
        }
    }

    private static void ask(Minecraft game, TourLink what, int menu) {
        if (game.getConnection() != null) {
            game.getConnection().send(what.packet(menu));
        }
    }

    private void finish() {
        if (session == null) {
            return;
        }
        try {
            JsonObject row = session.row();
            if (!row.has("slots")) {
                warn.accept("screen " + session.name + ": it didn't stay open");
                session = null;
                waiting = 0;
                return;
            }
            JsonObject known = screens.putIfAbsent(session.name, row);
            if (known != null) {
                if (!known.has("sizes")) {
                    known.add("sizes", new JsonArray());
                }
                known.getAsJsonArray("sizes").add(row);
            }
        } catch (Throwable e) {
            warn.accept("screen " + session.name + ": " + e);
        }
        session = null;
        waiting = 0;
        save.run();
    }

    void write(Path file) throws IOException {
        Files.writeString(file, ClientExport.JSON.toJson(screens));
        ExporterMod.LOG.info("Captured {} screens", screens.size());
    }
}
