package rs.pomme.exporter.mixin;

import com.mojang.blaze3d.systems.RenderSystem;
import net.minecraft.resources.ResourceLocation;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;
import rs.pomme.exporter.DirectDraws;

@Mixin(RenderSystem.class)
abstract class RenderSystemMixin {
    @Inject(method = "setShaderTexture(ILnet/minecraft/resources/ResourceLocation;)V", at = @At("HEAD"), remap = false,
            require = 0)
    private static void pomme$texture(int unit, ResourceLocation texture, CallbackInfo info) {
        DirectDraws.texture(unit, texture);
    }
}
