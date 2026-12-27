package rs.pomme.exporter;

import com.google.gson.JsonObject;
import java.util.TreeMap;
import java.util.function.Consumer;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.world.level.material.Fluid;
import net.minecraft.world.level.material.Fluids;
import net.minecraftforge.client.extensions.common.IClientFluidTypeExtensions;
import net.minecraftforge.fluids.FluidType;
import net.minecraftforge.registries.ForgeRegistries;

/** How each fluid looks in a tank: its still texture and colour, and its name. */
final class FluidTable {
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
                rows.put(id.toString(), row(fluid.getFluidType()));
            } catch (Exception | LinkageError e) {
                warn.accept(id + ": fluid's look: " + e);
            }
        }
        JsonObject table = new JsonObject();
        rows.forEach(table::add);
        return table;
    }

    private static JsonObject row(FluidType type) {
        JsonObject row = new JsonObject();
        row.addProperty("name", type.getDescriptionId());
        // Forge only asks for this on a client, but a mod's answer is plain data.
        IClientFluidTypeExtensions[] look = new IClientFluidTypeExtensions[1];
        type.initializeClient(given -> look[0] = given);
        if (look[0] != null) {
            ResourceLocation texture = look[0].getStillTexture();
            if (texture != null) {
                row.addProperty("texture", texture.toString());
            }
            row.addProperty("color", look[0].getTintColor());
        }
        return row;
    }
}
