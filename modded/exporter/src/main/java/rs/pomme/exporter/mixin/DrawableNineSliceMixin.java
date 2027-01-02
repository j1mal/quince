package rs.pomme.exporter.mixin;

import net.minecraft.client.gui.GuiGraphics;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Pseudo;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;
import rs.pomme.exporter.DirectDraws;

/** JEI's stretched frames: noted as one picture with edges, not tile by tile. */
@Pseudo
@Mixin(targets = "mezz.jei.common.gui.elements.DrawableNineSliceTexture", remap = false)
abstract class DrawableNineSliceMixin {
    @Inject(method = "draw(Lnet/minecraft/client/gui/GuiGraphics;IIII)V", at = @At("HEAD"), remap = false, require = 0)
    private void pomme$frame(GuiGraphics graphics, int x, int y, int w, int h, CallbackInfo info) {
        DirectDraws.frame(this, graphics, x, y, w, h);
    }

    @Inject(method = "draw(Lnet/minecraft/client/gui/GuiGraphics;IIII)V", at = @At("RETURN"), remap = false, require = 0)
    private void pomme$done(GuiGraphics graphics, int x, int y, int w, int h, CallbackInfo info) {
        DirectDraws.framed();
    }
}
