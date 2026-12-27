package rs.pomme.exporter.mixin;

import com.mojang.blaze3d.vertex.BufferBuilder;
import com.mojang.blaze3d.vertex.BufferUploader;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;
import rs.pomme.exporter.DirectDraws;

/** {@code drawWithShader}, by the name a real game has. */
@Mixin(BufferUploader.class)
abstract class BufferUploaderMixin {
    @Inject(method = "m_231202_", at = @At("HEAD"), remap = false, require = 0)
    private static void pomme$draw(BufferBuilder.RenderedBuffer buffer, CallbackInfo info) {
        DirectDraws.draw(buffer);
    }
}
