package rs.pomme.exporter.mixin;

import mezz.jei.api.gui.ITickTimer;
import net.minecraft.client.gui.GuiGraphics;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Pseudo;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.Redirect;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;
import rs.pomme.exporter.DirectDraws;

/** JEI's arrows and flames that fill: noted whole, with how they move. */
@Pseudo
@Mixin(targets = "mezz.jei.common.gui.elements.DrawableAnimated", remap = false)
abstract class DrawableAnimatedMixin {
    @Redirect(method = "draw", remap = false, require = 0,
            at = @At(value = "INVOKE", target = "Lmezz/jei/api/gui/ITickTimer;getValue()I", remap = false))
    private int pomme$whole(ITickTimer timer) {
        return DirectDraws.animated(this, timer) ? 0 : timer.getValue();
    }

    @Inject(method = "draw", at = @At("RETURN"), remap = false, require = 0)
    private void pomme$done(GuiGraphics graphics, int x, int y, CallbackInfo info) {
        DirectDraws.still();
    }
}
