package rs.pomme.exporter;

import java.util.Collections;
import java.util.Map;
import java.util.WeakHashMap;

/** What LDLib's written pictures say, by the picture: a server's own copies don't hold it. */
public final class PictureTexts {
    private static final Map<Object, String> TEXTS = Collections.synchronizedMap(new WeakHashMap<>());

    private PictureTexts() {}

    public static void keep(Object picture, String text) {
        TEXTS.put(picture, text == null ? "" : text);
    }

    static String of(Object picture) {
        return TEXTS.get(picture);
    }
}
