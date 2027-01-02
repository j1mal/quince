package rs.pomme.exporter.mixin;

import com.mojang.blaze3d.vertex.PoseStack;
import net.minecraft.client.renderer.MultiBufferSource;
import net.minecraft.client.renderer.entity.ItemRenderer;
import net.minecraft.client.resources.model.BakedModel;
import net.minecraft.world.item.ItemDisplayContext;
import net.minecraft.world.item.ItemStack;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;
import rs.pomme.exporter.Marks;

/** {@code render}, by the name a real game has. */
@Mixin(ItemRenderer.class)
abstract class ItemRendererMixin {
    @Inject(method = "m_115143_", at = @At("HEAD"), remap = false, require = 0, cancellable = true)
    private void pomme$mark(ItemStack stack, ItemDisplayContext context, boolean left, PoseStack pose,
            MultiBufferSource source, int light, int overlay, BakedModel model, CallbackInfo info) {
        if (Marks.held(stack, context, left, pose)) {
            info.cancel();
        }
    }
}
