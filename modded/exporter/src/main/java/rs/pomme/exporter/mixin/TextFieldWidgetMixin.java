package rs.pomme.exporter.mixin;

import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Pseudo;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;
import rs.pomme.exporter.PictureTexts;

/** LDLib's text fields have a border unless told otherwise, which a server's own copies don't know. */
@Pseudo
@Mixin(targets = "com.lowdragmc.lowdraglib.gui.widget.TextFieldWidget", remap = false)
abstract class TextFieldWidgetMixin {
    @Inject(method = "setBordered(Z)Lcom/lowdragmc/lowdraglib/gui/widget/TextFieldWidget;", at = @At("HEAD"),
            remap = false, require = 0)
    private void pomme$bordered(boolean bordered, CallbackInfoReturnable<Object> info) {
        PictureTexts.border(this, bordered);
    }
}
