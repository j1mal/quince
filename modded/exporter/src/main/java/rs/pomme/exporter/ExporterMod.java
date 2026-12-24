package rs.pomme.exporter;

import com.mojang.logging.LogUtils;
import java.nio.file.Path;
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
        try {
            long start = System.nanoTime();
            new Export(out).run();
            LOG.info("Pack export written to {} in {} ms", out, (System.nanoTime() - start) / 1_000_000);
        } catch (Throwable e) {
            LOG.error("Pack export failed", e);
        }
        if (Boolean.getBoolean("pomme.export.exit")) {
            event.getServer().halt(false);
        }
    }
}
