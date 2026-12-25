package rs.pomme.exporter;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonPrimitive;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import java.util.function.Consumer;
import net.minecraft.client.Minecraft;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.Property;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.EntityHitResult;
import net.minecraft.world.phys.Vec3;

/** The item the pick key gives for each block and entity: {@code picks.json}. */
final class PickCapture {
    private final Consumer<String> warn;

    PickCapture(Consumer<String> warn) {
        this.warn = warn;
    }

    void write(Minecraft game, Path file) throws IOException {
        IdleCapture.Alone level = new IdleCapture.Alone(game);
        Map<String, JsonElement> blocks = new TreeMap<>();
        for (Block block : BuiltInRegistries.BLOCK) {
            String name = Export.name(BuiltInRegistries.BLOCK.getKey(block));
            try {
                JsonElement row = block(game, level, block);
                if (!row.equals(new JsonPrimitive(name))) {
                    blocks.put(name, row);
                }
            } catch (Throwable e) {
                warn.accept("pick " + name + ": " + e);
            }
        }
        Map<String, JsonElement> entities = new TreeMap<>();
        for (EntityType<?> type : BuiltInRegistries.ENTITY_TYPE) {
            String name = Export.name(BuiltInRegistries.ENTITY_TYPE.getKey(type));
            try {
                Entity entity = EntityCapture.create(game, type, List.of());
                ItemStack stack = entity == null ? null : entity.getPickedResult(new EntityHitResult(entity));
                if (stack != null && !stack.isEmpty()) {
                    entities.put(name, CreativeCapture.stack(stack));
                }
            } catch (Throwable e) {
                warn.accept("pick entity " + name + ": " + e);
            }
        }
        JsonObject root = new JsonObject();
        root.add("blocks", ClientExport.JSON.toJsonTree(blocks));
        root.add("entities", ClientExport.JSON.toJsonTree(entities));
        Files.writeString(file, ClientExport.JSON.toJson(root));
    }

    /** One stack, empty text for none, or the properties that decide it with a stack for each. */
    private JsonElement block(Minecraft game, IdleCapture.Alone level, Block block) throws IOException {
        Map<BlockState, JsonElement> found = new LinkedHashMap<>();
        for (BlockState state : block.getStateDefinition().getPossibleStates()) {
            BlockEntity entity = block instanceof EntityBlock made ? made.newBlockEntity(IdleCapture.AT, state) : null;
            if (entity != null) {
                entity.setLevel(level);
            }
            level.set(state, true, entity);
            BlockHitResult hit = new BlockHitResult(Vec3.atCenterOf(IdleCapture.AT), Direction.UP, IdleCapture.AT, false);
            ItemStack stack = state.getCloneItemStack(hit, level, IdleCapture.AT, game.player);
            found.put(state, stack == null || stack.isEmpty() ? new JsonPrimitive("") : CreativeCapture.stack(stack));
        }
        List<Property<?>> telling = new ArrayList<>();
        for (Property<?> property : block.getStateDefinition().getProperties()) {
            if (found.keySet().stream().anyMatch(state -> IdleCapture.tells(found, state, property))) {
                telling.add(property);
            }
        }
        if (telling.isEmpty()) {
            return found.values().iterator().next();
        }
        Map<JsonObject, JsonElement> unique = new LinkedHashMap<>();
        found.forEach((state, stack) -> {
            JsonObject when = new JsonObject();
            telling.forEach(property -> when.addProperty(property.getName(), IdleCapture.value(state, property)));
            unique.putIfAbsent(when, stack);
        });
        JsonArray rows = new JsonArray();
        unique.forEach((when, stack) -> {
            JsonObject row = new JsonObject();
            row.add("when", when);
            row.add("item", stack);
            rows.add(row);
        });
        return rows;
    }
}
