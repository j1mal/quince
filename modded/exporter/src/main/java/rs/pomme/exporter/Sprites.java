package rs.pomme.exporter;

import com.mojang.blaze3d.platform.NativeImage;
import java.io.InputStream;
import java.lang.reflect.Field;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import net.minecraft.client.Minecraft;
import net.minecraft.client.renderer.texture.TextureAtlas;
import net.minecraft.client.renderer.texture.TextureAtlasSprite;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.packs.resources.Resource;

/** Finds the image file behind a place in an atlas the game stitched, which exists nowhere else. */
final class Sprites {
    /** An image file, and how much of its height the sprite's first frame takes. */
    record Source(String texture, TextureAtlasSprite sprite, float frame) {
        float u(float u) {
            return (u - sprite.getU0()) / (sprite.getU1() - sprite.getU0());
        }

        float v(float v) {
            return (v - sprite.getV0()) / (sprite.getV1() - sprite.getV0()) * frame;
        }
    }

    private final Minecraft game;
    private final Map<String, List<TextureAtlasSprite>> atlases = new HashMap<>();
    private final Map<String, Optional<Source>> found = new HashMap<>();

    Sprites(Minecraft game) {
        this.game = game;
    }

    boolean isAtlas(String texture) {
        return !atlases.computeIfAbsent(texture, this::list).isEmpty();
    }

    /** The image at a point of an atlas; empty for one a mod made up at run time. */
    Optional<Source> at(String atlas, float u, float v) {
        return found.computeIfAbsent(atlas + ' ' + u + ' ' + v, key -> {
            for (TextureAtlasSprite sprite : atlases.computeIfAbsent(atlas, this::list)) {
                if (u >= sprite.getU0() && u <= sprite.getU1() && v >= sprite.getV0() && v <= sprite.getV1()) {
                    return source(sprite);
                }
            }
            return Optional.empty();
        });
    }

    private Optional<Source> source(TextureAtlasSprite sprite) {
        ResourceLocation block = sprite.contents().name().withPath(path -> "textures/" + path + ".png");
        // JEI's own atlas is made of these.
        ResourceLocation gui = sprite.contents().name().withPath(path -> "textures/gui/sprites/" + path + ".png");
        Optional<Resource> resource = game.getResourceManager().getResource(block);
        ResourceLocation file = resource.isPresent() ? block : gui;
        resource = resource.or(() -> game.getResourceManager().getResource(gui));
        if (resource.isEmpty()) {
            return Optional.empty();
        }
        try (InputStream in = resource.get().open(); NativeImage image = NativeImage.read(in)) {
            float frame = (float) sprite.contents().height() * image.getWidth()
                    / sprite.contents().width() / image.getHeight();
            return Optional.of(new Source(file.toString(), sprite, Math.min(1, frame)));
        } catch (Exception e) {
            return Optional.empty();
        }
    }

    /** An atlas's sprites; it only hands them out by name, so its map is found by what it holds. */
    private List<TextureAtlasSprite> list(String texture) {
        List<TextureAtlasSprite> sprites = new ArrayList<>();
        ResourceLocation name = ResourceLocation.tryParse(texture);
        if (name == null || !(game.getTextureManager().getTexture(name, null) instanceof TextureAtlas atlas)) {
            return sprites;
        }
        for (Field field : TextureAtlas.class.getDeclaredFields()) {
            if (field.getType() != Map.class) {
                continue;
            }
            try {
                field.setAccessible(true);
                if (field.get(atlas) instanceof Map<?, ?> map) {
                    for (Object value : map.values()) {
                        if (value instanceof TextureAtlasSprite sprite) {
                            sprites.add(sprite);
                        }
                    }
                }
            } catch (ReflectiveOperationException | RuntimeException e) {
                ExporterMod.LOG.warn("Atlas {}: {}", texture, e.toString());
            }
        }
        return sprites;
    }
}
