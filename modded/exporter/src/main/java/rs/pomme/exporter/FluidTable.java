package rs.pomme.exporter;

import com.google.gson.JsonObject;
import java.lang.reflect.Field;
import java.nio.file.Files;
import java.util.Collection;
import java.util.TreeMap;
import java.util.function.Consumer;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.world.level.material.Fluid;
import net.minecraft.world.level.material.Fluids;
import net.minecraftforge.client.extensions.common.IClientFluidTypeExtensions;
import net.minecraftforge.fluids.FluidType;
import net.minecraftforge.fml.ModList;
import net.minecraftforge.registries.ForgeRegistries;

/** How each fluid looks in a tank: its still texture and colour, and its name. */
final class FluidTable {
    private static final String GREGTECH = "com.gregtechceu.gtceu.api.";
    /** What GregTech says on a server, where it can't look for its textures. */
    private static final String NO_TEXTURE = "gtceu:block/void";

    private final Consumer<String> warn;

    FluidTable(Consumer<String> warn) {
        this.warn = warn;
    }

    JsonObject write() {
        TreeMap<String, JsonObject> rows = new TreeMap<>();
        for (Fluid fluid : ForgeRegistries.FLUIDS) {
            ResourceLocation id = ForgeRegistries.FLUIDS.getKey(fluid);
            // A tank only ever holds the source.
            if (id == null || fluid == Fluids.EMPTY || !fluid.isSource(fluid.defaultFluidState())) {
                continue;
            }
            try {
                rows.put(id.toString(), row(fluid));
            } catch (Exception | LinkageError e) {
                warn.accept(id + ": fluid's look: " + e);
            }
        }
        JsonObject table = new JsonObject();
        rows.forEach(table::add);
        return table;
    }

    private static JsonObject row(Fluid fluid) throws ReflectiveOperationException {
        FluidType type = fluid.getFluidType();
        JsonObject row = new JsonObject();
        row.add("name", Component.Serializer.toJsonTree(type.getDescription()));
        // Forge only asks for this on a client, but a mod's answer is plain data.
        IClientFluidTypeExtensions[] look = new IClientFluidTypeExtensions[1];
        type.initializeClient(given -> look[0] = given);
        if (look[0] != null) {
            ResourceLocation texture = look[0].getStillTexture();
            if (texture != null && texture.toString().equals(NO_TEXTURE)) {
                texture = ofMaterial(fluid);
            }
            if (texture != null) {
                row.addProperty("texture", texture.toString());
            }
            row.addProperty("color", look[0].getTintColor());
        }
        return row;
    }

    /**
     * The texture of a GregTech material's fluid, found as its client does (`MaterialIconType`):
     * that of its kind in the material's icon set, or in the nearest parent set that has one.
     */
    private static ResourceLocation ofMaterial(Fluid fluid) throws ReflectiveOperationException {
        Object material = Class.forName(GREGTECH + "data.chemical.ChemicalHelper")
                .getMethod("getMaterial", Fluid.class).invoke(null, fluid);
        if (material == null) {
            return null;
        }
        Class<?> storage = Class.forName(GREGTECH + "fluids.store.FluidStorageKey");
        Class<?> property = Class.forName(GREGTECH + "data.chemical.material.properties.PropertyKey");
        Object fluids = material.getClass().getMethod("getProperty", property)
                .invoke(material, property.getField("FLUID").get(null));
        if (fluids == null) {
            return null;
        }
        for (Object key : (Collection<?>) storage.getMethod("allKeys").invoke(null)) {
            if (fluids.getClass().getMethod("get", storage).invoke(fluids, key) != fluid) {
                continue;
            }
            Object icon = read(storage.getMethod("getIconType").invoke(key), "name");
            Object set = material.getClass().getMethod("getMaterialIconSet").invoke(material);
            for (int step = 0; set != null && step < 32; step++) {
                String path = "block/material_sets/" + read(set, "name") + "/" + icon;
                if (Files.exists(ModList.get().getModFileById("gtceu").getFile()
                        .findResource("assets", "gtceu", "textures", path + ".png"))) {
                    return new ResourceLocation("gtceu", path);
                }
                set = read(set, "parentIconset");
            }
        }
        return null;
    }

    private static Object read(Object of, String name) throws ReflectiveOperationException {
        Field field = of.getClass().getDeclaredField(name);
        field.setAccessible(true);
        return field.get(of);
    }
}
