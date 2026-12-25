package rs.pomme.exporter;

import java.io.IOException;
import java.nio.file.Path;
import net.minecraft.client.Minecraft;
import net.minecraft.core.registries.Registries;
import net.minecraft.server.MinecraftServer;
import net.minecraft.world.Difficulty;
import net.minecraft.world.level.GameRules;
import net.minecraft.world.level.GameType;
import net.minecraft.world.level.LevelSettings;
import net.minecraft.world.level.WorldDataConfiguration;
import net.minecraft.world.level.levelgen.WorldOptions;
import net.minecraft.world.level.levelgen.presets.WorldPresets;

/**
 * A whole export from one start of the game, with {@code -Dpomme.export.world=true}: instead of
 * joining a server the client opens a new flat world, whose built-in server writes the
 * server's part.
 */
final class OwnWorld {
    /** The server's part, once its tables are written. */
    private static volatile Export tables;
    private static volatile Throwable failure;

    private OwnWorld() {}

    static void open(Minecraft game) {
        // Losing the window's focus would pause the world, and with it the export.
        game.options.pauseOnLostFocus = false;
        String name = "pomme-export-" + System.currentTimeMillis();
        LevelSettings settings = new LevelSettings(name, GameType.CREATIVE, false, Difficulty.PEACEFUL, true,
                new GameRules(), WorldDataConfiguration.DEFAULT);
        game.createWorldOpenFlows().createFreshLevel(name, settings, new WorldOptions(1, false, false),
                registries -> registries.registryOrThrow(Registries.WORLD_PRESET).getHolderOrThrow(WorldPresets.FLAT)
                        .value().createWorldDimensions());
    }

    /** Writes the server's tables. The assets come from the client, which knows them better. */
    static void started(MinecraftServer server) {
        Export export = new Export(Path.of(System.getProperty("pomme.export.client")).toAbsolutePath());
        try {
            export.tables();
            tables = export;
        } catch (Throwable e) {
            ExporterMod.LOG.error("Pack export failed", e);
            failure = e;
        }
    }

    /** Whether the server's part is written; throws if it can't be. */
    static boolean ready() throws IOException {
        if (failure != null) {
            throw new IOException("the server's part failed", failure);
        }
        return tables != null;
    }

    /** Marks the export as finished. Call it last. */
    static void finish() throws IOException {
        tables.manifest();
    }
}
