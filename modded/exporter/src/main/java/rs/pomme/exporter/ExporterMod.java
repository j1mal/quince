package rs.pomme.exporter;

import com.mojang.logging.LogUtils;
import java.nio.file.Path;
import net.minecraft.server.MinecraftServer;
import net.minecraftforge.common.MinecraftForge;
import net.minecraftforge.event.server.ServerStartedEvent;
import net.minecraftforge.fml.common.Mod;
import org.slf4j.Logger;

/**
 * Writes a pack export (docs/modded/pack-format.md) once the server has started.
 *
 * <p>{@code -Dpomme.export.dir=<folder>} sets where (default {@code pomme-export});
 * {@code -Dpomme.export.exit=true} stops the server afterwards.
 */
@Mod(ExporterMod.ID)
public final class ExporterMod {
    static final String ID = "pommeexport";
    static final Logger LOG = LogUtils.getLogger();

    public ExporterMod() {
        MinecraftForge.EVENT_BUS.addListener(ExporterMod::onStarted);
    }

    private static void onStarted(ServerStartedEvent event) {
        Path out = Path.of(System.getProperty("pomme.export.dir", "pomme-export")).toAbsolutePath();
        MinecraftServer server = event.getServer();
        long start = System.nanoTime();
        Export export = new Export(out);
        try {
            export.tables();
        } catch (Throwable e) {
            LOG.error("Pack export failed", e);
            finish(server);
            return;
        }
        // A big pack's files take longer than the server watchdog lets a tick last.
        Thread files = new Thread(() -> {
            try {
                export.resources();
                LOG.info("Pack export written to {} in {} ms", out, (System.nanoTime() - start) / 1_000_000);
            } catch (Throwable e) {
                LOG.error("Pack export failed", e);
            }
            finish(server);
        }, "pack-export");
        files.start();
    }

    private static void finish(MinecraftServer server) {
        if (Boolean.getBoolean("pomme.export.exit")) {
            server.halt(false);
        }
    }
}
