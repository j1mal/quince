package rs.pomme.exporter.mixin;

import com.mojang.blaze3d.platform.InputConstants;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;
import rs.pomme.exporter.HeldKeys;

/** {@code isKeyDown}, for mods that ask for the key itself. */
@Mixin(InputConstants.class)
abstract class InputConstantsMixin {
    @Inject(method = "m_84830_(JI)Z", at = @At("HEAD"), cancellable = true, remap = false, require = 0)
    private static void pomme$key(long window, int key, CallbackInfoReturnable<Boolean> result) {
        if (HeldKeys.isHeld(key)) {
            result.setReturnValue(true);
        }
    }
}
