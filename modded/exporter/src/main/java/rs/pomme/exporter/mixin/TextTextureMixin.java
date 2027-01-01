package rs.pomme.exporter.mixin;

import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Pseudo;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;
import rs.pomme.exporter.PictureTexts;

/** LDLib's written pictures forget their text on a server; this keeps it for the export. */
@Pseudo
@Mixin(targets = "com.lowdragmc.lowdraglib.gui.texture.TextTexture", remap = false)
abstract class TextTextureMixin {
    @Inject(method = "<init>(Ljava/lang/String;I)V", at = @At("RETURN"), remap = false, require = 0)
    private void pomme$made(String text, int color, CallbackInfo info) {
        PictureTexts.keep(this, text);
    }

    @Inject(method = "updateText(Ljava/lang/String;)V", at = @At("HEAD"), remap = false, require = 0)
    private void pomme$changed(String text, CallbackInfo info) {
        PictureTexts.keep(this, text);
    }
}
