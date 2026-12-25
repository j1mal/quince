package rs.pomme.exporter;

import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Deque;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.protocol.Packet;
import net.minecraft.network.protocol.game.ClientboundBlockUpdatePacket;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.MenuProvider;
import net.minecraft.world.inventory.MenuType;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.Vec3;
import net.minecraftforge.common.MinecraftForge;
import net.minecraftforge.event.TickEvent;
import net.minecraftforge.network.NetworkHooks;

/**
 * Opens a menu of every modded type for a player, a few ticks each, so that a client export
 * can record its screen. A server does this for the player named in
 * {@code -Dpomme.export.menus=<name>}, using a spot next to them, and an {@link OwnWorld} for
 * its only one.
 */
final class MenuTour {
    private static final int TICKS_OPEN = 6;
    /** Ticks after joining, to let the client finish loading. */
    private static final int START = 40;

    private final String player;
    private final Set<MenuType<?>> seen = new HashSet<>();
    private Deque<Block> left;
    private int wait = START;

    private MenuTour(String player) {
        this.player = player;
    }

    static void register() {
        String player = System.getProperty("pomme.export.menus");
        if (player != null || ExporterMod.ownWorld()) {
            MinecraftForge.EVENT_BUS.addListener(new MenuTour(player)::tick);
        }
    }

    private void tick(TickEvent.ServerTickEvent event) {
        if (event.phase != TickEvent.Phase.END) {
            return;
        }
        List<ServerPlayer> players = event.getServer().getPlayerList().getPlayers();
        ServerPlayer visitor = player != null ? event.getServer().getPlayerList().getPlayerByName(player)
                : players.isEmpty() ? null : players.get(0);
        if (visitor == null) {
            left = null;
            seen.clear();
            wait = START;
            return;
        }
        if (--wait > 0) {
            return;
        }
        if (left == null) {
            left = new ArrayDeque<>(candidates());
            ExporterMod.LOG.info("Trying {} blocks for menus", left.size());
        }
        ServerLevel level = visitor.serverLevel();
        BlockPos spot = visitor.blockPosition().above(3);
        visitor.closeContainer();
        level.setBlock(spot, Blocks.AIR.defaultBlockState(), 2 | 16);
        while (!left.isEmpty()) {
            Block block = left.poll();
            if (open(visitor, level, spot, block)) {
                wait = TICKS_OPEN;
                return;
            }
            level.setBlock(spot, Blocks.AIR.defaultBlockState(), 2 | 16);
        }
        if (wait > Integer.MIN_VALUE / 2) {
            wait = Integer.MAX_VALUE;
            visitor.sendSystemMessage(net.minecraft.network.chat.Component.literal(ExporterMod.MENUS_DONE));
            ExporterMod.LOG.info("Opened {} menu types", seen.size());
        }
    }

    /** Blocks with a block entity, one of each class: the others share its menu. */
    private static List<Block> candidates() {
        Set<Class<?>> classes = new HashSet<>();
        List<Block> blocks = new ArrayList<>();
        for (Block block : BuiltInRegistries.BLOCK) {
            boolean modded = !BuiltInRegistries.BLOCK.getKey(block).getNamespace().equals("minecraft");
            // A plain class is shared by unrelated blocks, none of which opens anything.
            if (modded && (block.defaultBlockState().hasBlockEntity() || block.getClass() != Block.class)
                    && classes.add(block.getClass())) {
                blocks.add(block);
            }
        }
        return blocks;
    }

    private boolean open(ServerPlayer visitor, ServerLevel level, BlockPos spot, Block block) {
        ResourceLocation name = BuiltInRegistries.BLOCK.getKey(block);
        try {
            BlockState state = block.defaultBlockState();
            level.setBlock(spot, state, 2 | 16);
            BlockHitResult hit = new BlockHitResult(Vec3.atCenterOf(spot), Direction.UP, spot, false);
            MenuProvider provider = state.getMenuProvider(level, spot);
            if (!state.hasBlockEntity() && provider == null) {
                return false;
            }
            // The client's side of the menu may look for the block, which is otherwise sent later.
            visitor.connection.send(new ClientboundBlockUpdatePacket(level, spot));
            BlockEntity entity = level.getBlockEntity(spot);
            Packet<?> data = entity == null ? null : entity.getUpdatePacket();
            if (data != null) {
                visitor.connection.send(data);
            }
            state.use(level, visitor, InteractionHand.MAIN_HAND, hit);
            if (visitor.containerMenu == visitor.inventoryMenu && provider != null) {
                // Most mods' menus read their block's position from the packet.
                NetworkHooks.openScreen(visitor, provider, spot);
            }
            if (visitor.containerMenu == visitor.inventoryMenu) {
                return false;
            }
            MenuType<?> type = visitor.containerMenu.getType();
            if (!seen.add(type)) {
                visitor.closeContainer();
                return false;
            }
            return true;
        } catch (Throwable e) {
            ExporterMod.LOG.warn("Menu of {}: {}", name, e.toString());
            return visitor.containerMenu != visitor.inventoryMenu;
        }
    }
}
