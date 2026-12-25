package rs.pomme.exporter;

import java.util.Set;
import java.util.concurrent.ConcurrentSkipListSet;
import net.minecraft.client.Minecraft;
import net.minecraft.resources.ResourceLocation;

/**
 * The game's own images that recordings draw. The client is a newer Minecraft, which has moved
 * or redrawn some, so they are exported under a namespace of their own.
 */
final class VanillaTextures {
    static final String NAMESPACE = "vanilla-1.20.1";

    /** With what {@code item/template_spawn_egg} draws, which every mod's spawn egg builds on. */
    final Set<ResourceLocation> used = new ConcurrentSkipListSet<>(Set.of(
            new ResourceLocation("textures/item/spawn_egg.png"),
            new ResourceLocation("textures/item/spawn_egg_overlay.png")));

    /** The name a recording gives {@code texture}. */
    String name(ResourceLocation texture) {
        boolean vanilla = Minecraft.getInstance().getResourceManager().getResource(texture)
                .filter(resource -> resource.sourcePackId().equals("vanilla")).isPresent();
        if (!vanilla) {
            return texture.toString();
        }
        used.add(texture);
        return NAMESPACE + ":" + texture.getPath();
    }
}
