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
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.MenuProvider;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.MobCategory;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.inventory.Slot;
import net.minecraft.world.item.BlockItem;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.item.SpawnEggItem;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.Vec3;
import net.minecraftforge.common.MinecraftForge;
import net.minecraftforge.event.TickEvent;
import net.minecraftforge.network.NetworkHooks;
import net.minecraftforge.registries.ForgeRegistries;

/**
 * Opens a menu of every modded type for a player, so that a client export can record its
 * screen: from blocks, then from items in the hand, then from mobs and vehicles. Each stays
 * open until the client is done with it ({@link TourLink}). A server does this for the player
 * named in {@code -Dpomme.export.menus=<name>}, using a spot next to them, and an
 * {@link OwnWorld} for its only one.
 */
final class MenuTour {
    /** The longest a client may take over one menu, in ticks. */
    private static final int LONGEST = 8000;
    /** Ticks after joining, to let the client finish loading. */
    private static final int START = 40;
    /** The most slots {@link TourLink#FILL} fills. */
    private static final int MOST_FILLED = 64;

    /** Nanoseconds in which a client hears of a new menu, or says itself that it did. */
    private static final long HEARD = 5_000_000_000L;

    /** Something that may open a menu. */
    private interface Attempt {
        /** Opens it if it can. */
        void open(ServerPlayer visitor, ServerLevel level, BlockPos spot) throws Exception;
    }

    private record Candidate(String name, Attempt attempt) {}

    /** The menu types to open, as a pattern: {@code -Dpomme.export.menu=curios:.*}. */
    private static final java.util.regex.Pattern WANTED =
            java.util.regex.Pattern.compile(System.getProperty("pomme.export.menu", ".*"));

    private final String player;
    private final Set<String> seen = new HashSet<>();
    /** Classes of blocks without a block entity that opened a menu. */
    private final Set<Class<?>> opening = new HashSet<>();
    private Deque<Candidate> left;
    private Candidate open;
    private int wait = START;
    private long opened;
    private Vec3 home;

    private MenuTour(String player) {
        this.player = player;
    }

    static void register() {
        String player = System.getProperty("pomme.export.menus");
        if (player != null || ExporterMod.ownWorld()) {
            MenuTour tour = new MenuTour(player);
            MinecraftForge.EVENT_BUS.addListener(tour::tick);
            TourLink.register(tour::hear);
        }
    }

    private void hear(ServerPlayer from, TourLink asked) {
        if (open == null || player != null && !from.getScoreboardName().equals(player)) {
            return;
        }
        switch (asked) {
            case NEXT -> {
                open = null;
                wait = 1;
            }
            case IDLE -> {
                // It may have been sent before the menu got there, as opening some takes long.
                if (System.nanoTime() - opened > HEARD) {
                    open = null;
                    wait = 1;
                }
            }
            case AGAIN -> {
                clean(from);
                if (!open(from, open, true)) {
                    open = null;
                }
            }
            case FILL -> fill(from);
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
            open = null;
            seen.clear();
            wait = START;
            return;
        }
        if (--wait > 0) {
            return;
        }
        if (left == null) {
            left = new ArrayDeque<>(blocks());
            left.addAll(items());
            left.addAll(entities());
            left.addAll(types());
            home = visitor.position();
            ExporterMod.LOG.info("Trying {} things for menus", left.size());
        }
        open = null;
        long until = System.nanoTime() + 40_000_000;
        while (!left.isEmpty() && System.nanoTime() < until) {
            clean(visitor);
            Candidate next = left.poll();
            if (open(visitor, next, false)) {
                open = next;
                opened = System.nanoTime();
                wait = LONGEST;
                ExporterMod.LOG.info("Menu of {}", next.name);
                return;
            }
        }
        clean(visitor);
        if (left.isEmpty() && wait > Integer.MIN_VALUE / 2) {
            wait = Integer.MAX_VALUE;
            visitor.sendSystemMessage(net.minecraft.network.chat.Component.literal(ExporterMod.MENUS_DONE));
            ExporterMod.LOG.info("Opened {} menus", seen.size());
        }
    }

    /** Puts everything back as it was before the last attempt. */
    private void clean(ServerPlayer visitor) {
        visitor.closeContainer();
        ServerLevel level = visitor.serverLevel();
        if (visitor.position().distanceToSqr(home) > 1 || visitor.isPassenger()) {
            visitor.stopRiding();
            visitor.teleportTo(home.x, home.y, home.z);
        }
        BlockPos spot = spot(visitor);
        level.setBlock(spot, Blocks.AIR.defaultBlockState(), 2 | 16);
        for (Entity entity : level.getEntities(visitor, new AABB(spot).inflate(24))) {
            if (!(entity instanceof ServerPlayer)) {
                remove(entity);
            }
        }
        visitor.getInventory().clearContent();
        visitor.removeAllEffects();
        visitor.setShiftKeyDown(false);
    }

    /** A chest boat whose mod gave it more slots than room throws when it drops what is in it. */
    private static void remove(Entity entity) {
        try {
            entity.discard();
        } catch (RuntimeException error) {
            ExporterMod.LOG.warn("Removing {} the short way: {}", entity.getType(), error.toString());
            entity.setRemoved(Entity.RemovalReason.DISCARDED);
        }
    }

    static BlockPos spot(net.minecraft.world.entity.player.Player visitor) {
        return visitor.blockPosition().above(3);
    }

    private static boolean modded(net.minecraft.resources.ResourceLocation name) {
        return name != null && !name.getNamespace().equals("minecraft");
    }

    /**
     * Blocks with a block entity, one of each class: the others share its menu. Without one, as
     * workbenches, each may offer something of its own, so all are used once the first opened one.
     */
    private List<Candidate> blocks() {
        Set<Class<?>> classes = new HashSet<>();
        List<Candidate> blocks = new ArrayList<>();
        for (Block block : BuiltInRegistries.BLOCK) {
            // A plain class is shared by unrelated blocks, none of which opens anything.
            if (modded(BuiltInRegistries.BLOCK.getKey(block))
                    && (block.defaultBlockState().hasBlockEntity() || block.getClass() != Block.class)
                    && classes.add(block.getClass())) {
                blocks.add(new Candidate(BuiltInRegistries.BLOCK.getKey(block).toString(),
                        (visitor, level, spot) -> use(visitor, level, spot, block)));
            } else if (classes.contains(block.getClass()) && !block.defaultBlockState().hasBlockEntity()) {
                blocks.add(new Candidate(BuiltInRegistries.BLOCK.getKey(block).toString(), (visitor, level, spot) -> {
                    if (opening.contains(block.getClass())) {
                        use(visitor, level, spot, block);
                    }
                }));
            }
        }
        return blocks;
    }

    private static void use(ServerPlayer visitor, ServerLevel level, BlockPos spot, Block block)
            throws ReflectiveOperationException {
        BlockState state = block.defaultBlockState();
        level.setBlock(spot, state, 2 | 16);
        BlockHitResult hit = new BlockHitResult(Vec3.atCenterOf(spot), Direction.UP, spot, false);
        MenuProvider provider = state.getMenuProvider(level, spot);
        if (!state.hasBlockEntity() && provider == null && !Export.usesItself(block)) {
            return;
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
    }

    /** Items with a use of their own: all of a class, as a bag's size is its item's. */
    private static List<Candidate> items() {
        List<Candidate> items = new ArrayList<>();
        for (Item item : BuiltInRegistries.ITEM) {
            boolean plain = item instanceof BlockItem || item instanceof SpawnEggItem || item.getClass() == Item.class
                    || item.isEdible();
            if (!plain && modded(BuiltInRegistries.ITEM.getKey(item)) && ownUse(item.getClass())) {
                items.add(new Candidate(BuiltInRegistries.ITEM.getKey(item).toString(), (visitor, level, spot) -> {
                    ItemStack stack = new ItemStack(item);
                    visitor.setItemInHand(InteractionHand.MAIN_HAND, stack);
                    visitor.getCooldowns().removeCooldown(item);
                    visitor.inventoryMenu.broadcastChanges();
                    visitor.gameMode.useItem(visitor, level, stack, InteractionHand.MAIN_HAND);
                    if (visitor.containerMenu == visitor.inventoryMenu) {
                        visitor.setShiftKeyDown(true);
                        visitor.gameMode.useItem(visitor, level, stack, InteractionHand.MAIN_HAND);
                    }
                    if (visitor.containerMenu == visitor.inventoryMenu) {
                        openWorn(visitor, visitor.getMainHandItem());
                    }
                }));
            }
        }
        return items;
    }

    /** A bag that opens only while worn has a way to open it for a player and a stack. */
    private static void openWorn(ServerPlayer visitor, ItemStack stack) throws ReflectiveOperationException {
        for (Class<?> at = stack.getItem().getClass(); at != Item.class && at != null; at = at.getSuperclass()) {
            for (java.lang.reflect.Method method : at.getDeclaredMethods()) {
                Class<?>[] takes = method.getParameterTypes();
                if (java.lang.reflect.Modifier.isStatic(method.getModifiers()) && method.getReturnType() == void.class
                        && method.getName().startsWith("open") && takes.length == 2 && takes[0].isInstance(visitor)
                        && takes[1] == ItemStack.class) {
                    method.setAccessible(true);
                    method.invoke(null, visitor, stack);
                    return;
                }
            }
        }
    }

    /** Whether a class below {@link Item} says what using the item does. */
    private static boolean ownUse(Class<?> type) {
        Class<?>[] arguments = {net.minecraft.world.level.Level.class, net.minecraft.world.entity.player.Player.class,
                InteractionHand.class};
        for (Class<?> at = type; at != null && at != Item.class; at = at.getSuperclass()) {
            java.lang.reflect.Method[] methods;
            try {
                methods = at.getDeclaredMethods();
            } catch (Throwable e) {
                return true; // one names a class only a client has, so nothing can be told
            }
            for (java.lang.reflect.Method method : methods) {
                if (java.util.Arrays.equals(method.getParameterTypes(), arguments)
                        && method.getReturnType() == net.minecraft.world.InteractionResultHolder.class) {
                    return !at.getName().startsWith("net.minecraft.");
                }
            }
        }
        return false;
    }

    private static List<Candidate> entities() {
        List<Candidate> entities = new ArrayList<>();
        for (EntityType<?> type : BuiltInRegistries.ENTITY_TYPE) {
            net.minecraft.resources.ResourceLocation name = BuiltInRegistries.ENTITY_TYPE.getKey(type);
            if (modded(name)) {
                entities.add(new Candidate(name.toString(), (visitor, level, spot) -> meet(visitor, level, type)));
            }
        }
        return entities;
    }

    /** Menus that only a key opens, which need no more than the player. */
    private List<Candidate> types() {
        List<Candidate> types = new ArrayList<>();
        for (net.minecraft.world.inventory.MenuType<?> type : BuiltInRegistries.MENU) {
            net.minecraft.resources.ResourceLocation name = BuiltInRegistries.MENU.getKey(type);
            if (modded(name)) {
                types.add(new Candidate(name.toString(), (visitor, level, spot) -> {
                    if (open == null && seen.stream().anyMatch(known -> known.startsWith(name + "/"))) {
                        return;
                    }
                    // One that needs a block or the like fails to read it here, before the client hears of it.
                    NetworkHooks.openScreen(visitor, new net.minecraft.world.SimpleMenuProvider(
                            (id, inventory, player) -> type.create(id, inventory,
                                    new net.minecraft.network.FriendlyByteBuf(io.netty.buffer.Unpooled.buffer())),
                            net.minecraft.network.chat.Component.empty()));
                }));
            }
        }
        return types;
    }

    private static void meet(ServerPlayer visitor, ServerLevel level, EntityType<?> type) {
        Entity entity = type.create(level);
        if (entity == null) {
            return;
        }
        boolean opens = entity instanceof net.minecraft.world.entity.Mob || entity instanceof MenuProvider
                || entity instanceof net.minecraft.world.entity.vehicle.ContainerEntity
                || entity.getType().getCategory() == MobCategory.MISC && entity.isPickable();
        // A painting opens nothing, and one that was never given its picture ends the client's game.
        if (!opens || entity instanceof net.minecraft.world.entity.decoration.HangingEntity) {
            remove(entity);
            return;
        }
        // An id that takes two bytes stands out in a message.
        entity.moveTo(visitor.getX() + 2, visitor.getY(), visitor.getZ(), 0, 0);
        if (entity instanceof net.minecraft.world.entity.Mob mob) {
            mob.setNoAi(true);
            mob.setPersistenceRequired();
            if (mob instanceof net.minecraft.world.entity.TamableAnimal pet) {
                pet.tame(visitor);
            } else if (mob instanceof net.minecraft.world.entity.animal.horse.AbstractHorse horse) {
                horse.tameWithName(visitor);
            }
        }
        if (!level.addFreshEntity(entity)) {
            return;
        }
        greet(visitor, entity);
        // Some only deal with who wears their own kind's mask.
        String mod = EntityType.getKey(type).getNamespace();
        for (Item item : BuiltInRegistries.ITEM) {
            if (visitor.containerMenu != visitor.inventoryMenu) {
                break;
            }
            if (BuiltInRegistries.ITEM.getKey(item).getNamespace().equals(mod)
                    && item instanceof net.minecraft.world.item.ArmorItem armor
                    && armor.getEquipmentSlot() == net.minecraft.world.entity.EquipmentSlot.HEAD) {
                visitor.setItemSlot(net.minecraft.world.entity.EquipmentSlot.HEAD, new ItemStack(item));
                greet(visitor, entity);
            }
        }
    }

    /** Clicks on it, then sneaking. */
    private static void greet(ServerPlayer visitor, Entity entity) {
        for (boolean sneaking : new boolean[] {false, true}) {
            if (visitor.containerMenu == visitor.inventoryMenu && entity.isAlive()) {
                visitor.stopRiding();
                visitor.setShiftKeyDown(sneaking);
                if (entity.interactAt(visitor, new Vec3(0, 1, 0), InteractionHand.MAIN_HAND)
                        == net.minecraft.world.InteractionResult.PASS) {
                    visitor.interactOn(entity, InteractionHand.MAIN_HAND);
                }
            }
        }
    }

    private boolean open(ServerPlayer visitor, Candidate what, boolean again) {
        try {
            for (int i = 0; i < 100 && visitor.containerCounter != PacketTap.MENU - 1; i++) {
                visitor.nextContainerCounter();
            }
            what.attempt.open(visitor, visitor.serverLevel(), spot(visitor));
            if (visitor.containerMenu == visitor.inventoryMenu) {
                return false;
            }
            net.minecraft.resources.ResourceLocation type =
                    BuiltInRegistries.MENU.getKey(visitor.containerMenu.getType());
            // Some come in several sizes.
            // Others offer something else at each block.
            Block block = visitor.serverLevel().getBlockState(spot(visitor)).getBlock();
            boolean own = !block.defaultBlockState().hasBlockEntity() && Export.usesItself(block);
            if (own) {
                opening.add(block.getClass());
            }
            return modded(type) && WANTED.matcher(type.toString()).matches()
                    && (seen.add(type + "/" + visitor.containerMenu.slots.size()
                            + (own ? "/" + BuiltInRegistries.BLOCK.getKey(block) : "")) || again);
        } catch (Throwable e) {
            ExporterMod.LOG.warn("Menu of {}: {}", what.name, e.toString());
            return false;
        }
    }

    /** Puts an item in each empty slot of the menu's own that takes one. */
    private static void fill(ServerPlayer visitor) {
        List<Item> known = new ArrayList<>(List.of(Items.DIAMOND, Items.STICK, Items.COAL, Items.OAK_PLANKS, Items.STONE));
        ForgeRegistries.ITEMS.forEach(known::add);
        int filled = 0;
        for (Slot slot : visitor.containerMenu.slots) {
            if (slot.container instanceof Inventory || slot.hasItem()) {
                continue;
            }
            if (++filled > MOST_FILLED) {
                break;
            }
            try {
                for (Item item : known) {
                    ItemStack stack = new ItemStack(item);
                    if (slot.mayPlace(stack)) {
                        slot.set(stack);
                        break;
                    }
                }
            } catch (RuntimeException e) {
                ExporterMod.LOG.warn("Slot {}: {}", slot.index, e.toString());
            }
        }
        visitor.containerMenu.broadcastChanges();
    }
}
