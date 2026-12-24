package rs.pomme.exporter;

import java.io.IOException;
import java.net.URI;
import java.nio.file.FileSystem;
import java.nio.file.FileSystems;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.Map;

/**
 * The client's assets, in one archive. A big pack has hundreds of thousands of files, which
 * take minutes to write or open one by one.
 */
final class ResourceZip {
    interface Writer {
        void write(Path root) throws IOException;
    }

    private ResourceZip() {}

    static Path of(Path export) {
        return export.resolve("resources.zip");
    }

    /** Fills a new archive in the export; an earlier one stays until it is complete. */
    static void write(Path export, Writer writer) throws IOException {
        Path partial = export.resolve("resources.zip.part");
        Files.deleteIfExists(partial);
        try (FileSystem zip = FileSystems.newFileSystem(URI.create("jar:" + partial.toUri()), Map.of("create", "true"))) {
            writer.write(zip.getPath("/"));
        }
        Files.move(partial, of(export), StandardCopyOption.REPLACE_EXISTING);
    }
}
