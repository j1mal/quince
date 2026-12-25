package rs.pomme.exporter.mixin;

import net.minecraft.client.gui.screens.Screen;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;
import rs.pomme.exporter.HeldKeys;

/** {@code hasShiftDown}, {@code hasControlDown} and {@code hasAltDown}, by the names a real game has. */
@Mixin(Screen.class)
abstract class ScreenMixin {
    @Inject(method = "m_96638_()Z", at = @At("HEAD"), cancellable = true, remap = false, require = 0)
    private static void pomme$shift(CallbackInfoReturnable<Boolean> result) {
        if (HeldKeys.isHeld(HeldKeys.SHIFT)) {
            result.setReturnValue(true);
        }
    }

    @Inject(method = "m_96637_()Z", at = @At("HEAD"), cancellable = true, remap = false, require = 0)
    private static void pomme$control(CallbackInfoReturnable<Boolean> result) {
        if (HeldKeys.isHeld(HeldKeys.CONTROL)) {
            result.setReturnValue(true);
        }
    }

    @Inject(method = "m_96639_()Z", at = @At("HEAD"), cancellable = true, remap = false, require = 0)
    private static void pomme$alt(CallbackInfoReturnable<Boolean> result) {
        if (HeldKeys.isHeld(HeldKeys.ALT)) {
            result.setReturnValue(true);
        }
    }
}
