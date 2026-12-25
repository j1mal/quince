package rs.pomme.exporter;

import com.mojang.blaze3d.platform.InputConstants;
import java.util.function.Supplier;
import org.lwjgl.glfw.GLFW;

/** Has the game believe that a key is held, for code that shows more while it is. */
public enum HeldKeys {
    SHIFT("shift", GLFW.GLFW_KEY_LEFT_SHIFT, GLFW.GLFW_KEY_RIGHT_SHIFT),
    CONTROL("control", GLFW.GLFW_KEY_LEFT_CONTROL, GLFW.GLFW_KEY_RIGHT_CONTROL),
    ALT("alt", GLFW.GLFW_KEY_LEFT_ALT, GLFW.GLFW_KEY_RIGHT_ALT);

    private static HeldKeys held;

    final String id;
    private final int left;
    private final int right;

    HeldKeys(String id, int left, int right) {
        this.id = id;
        this.left = left;
        this.right = right;
    }

    /** What {@code ask} gives while this key is held. */
    <T> T during(Supplier<T> ask) {
        held = this;
        try {
            return ask.get();
        } finally {
            held = null;
        }
    }

    public static boolean isHeld(HeldKeys key) {
        return held == key;
    }

    /** {@code code} is one of {@link InputConstants}'s. */
    public static boolean isHeld(int code) {
        return held != null && (code == held.left || code == held.right);
    }
}
