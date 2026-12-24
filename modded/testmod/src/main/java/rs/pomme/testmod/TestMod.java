package rs.pomme.testmod;

import java.util.function.Supplier;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.Registries;
import net.minecraft.network.chat.Component;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.item.BlockItem;
import net.minecraft.world.item.CreativeModeTab;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.SoundType;
import net.minecraft.world.level.block.entity.BlockEntityType;
import net.minecraft.world.level.block.state.BlockBehaviour.Properties;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.material.MapColor;
import net.minecraftforge.common.MinecraftForge;
import net.minecraftforge.event.server.ServerStartedEvent;
import net.minecraftforge.eventbus.api.IEventBus;
import net.minecraftforge.fml.common.Mod;
import net.minecraftforge.fml.javafmlmod.FMLJavaModLoadingContext;
import net.minecraftforge.registries.DeferredRegister;
import net.minecraftforge.registries.ForgeRegistries;
import net.minecraftforge.registries.RegistryObject;

/** A few blocks and an item with known properties. modded/README.md lists what goes where. */
@Mod(TestMod.ID)
public final class TestMod {
    static final String ID = "pommetest";

    private static final DeferredRegister<Block> BLOCKS = DeferredRegister.create(ForgeRegistries.BLOCKS, ID);
    private static final DeferredRegister<Item> ITEMS = DeferredRegister.create(ForgeRegistries.ITEMS, ID);
    private static final DeferredRegister<BlockEntityType<?>> BLOCK_ENTITIES =
            DeferredRegister.create(ForgeRegistries.BLOCK_ENTITY_TYPES, ID);
    private static final DeferredRegister<CreativeModeTab> TABS =
            DeferredRegister.create(Registries.CREATIVE_MODE_TAB, ID);

    static final RegistryObject<Block> CUBE = block("cube", () -> new Block(stone()));
    static final RegistryObject<Block> PANEL = block("panel", () -> new PanelBlock(stone()));
    static final RegistryObject<Block> PEDESTAL = block("pedestal", () -> new PedestalBlock(stone().noOcclusion()));
    static final RegistryObject<Block> GLOW = block("glow", () -> new Block(stone().lightLevel(state -> 12)));
    static final RegistryObject<Block> CRATE = block("crate", () -> new CrateBlock(stone()));
    static final RegistryObject<Block> FUSSY = block("fussy", () -> new FussyBlock(stone().noOcclusion()));
    static final RegistryObject<Item> GEAR = ITEMS.register("gear", () -> new Item(new Item.Properties()));

    static final RegistryObject<BlockEntityType<CrateBlockEntity>> CRATE_ENTITY = BLOCK_ENTITIES.register("crate",
            () -> BlockEntityType.Builder.of(CrateBlockEntity::new, CRATE.get()).build(null));

    static final RegistryObject<CreativeModeTab> TAB = TABS.register("main", () -> CreativeModeTab.builder()
            .title(Component.translatable("itemGroup." + ID))
            .icon(() -> new ItemStack(GEAR.get()))
            .displayItems((parameters, output) -> ITEMS.getEntries().forEach(item -> output.accept(item.get())))
            .build());

    public TestMod() {
        IEventBus bus = FMLJavaModLoadingContext.get().getModEventBus();
        BLOCKS.register(bus);
        ITEMS.register(bus);
        BLOCK_ENTITIES.register(bus);
        TABS.register(bus);
        if (Boolean.getBoolean("pommetest.place")) {
            MinecraftForge.EVENT_BUS.addListener(TestMod::place);
        }
    }

    private static Properties stone() {
        return Properties.of().mapColor(MapColor.STONE).strength(1.5f, 6).sound(SoundType.STONE);
    }

    private static RegistryObject<Block> block(String name, Supplier<Block> block) {
        RegistryObject<Block> registered = BLOCKS.register(name, block);
        ITEMS.register(name, () -> new BlockItem(registered.get(), new Item.Properties()));
        return registered;
    }

    /** Sets the test row out south of spawn, on the default flat world's surface. */
    private static void place(ServerStartedEvent event) {
        ServerLevel level = event.getServer().overworld();
        int y = -60;
        level.setDefaultSpawnPos(new BlockPos(0, y, 0), 0);
        set(level, -6, y, CUBE.get().defaultBlockState());
        int x = -4;
        for (Direction facing : Direction.Plane.HORIZONTAL) {
            BlockState panel = PANEL.get().defaultBlockState().setValue(PanelBlock.FACING, facing);
            set(level, x, y, panel.setValue(PanelBlock.ACTIVE, false));
            set(level, x++, y + 2, panel.setValue(PanelBlock.ACTIVE, true));
        }
        set(level, 2, y, PEDESTAL.get().defaultBlockState());
        set(level, 4, y, GLOW.get().defaultBlockState());
        set(level, 8, y, FUSSY.get().defaultBlockState());
        BlockPos crate = set(level, 6, y, CRATE.get().defaultBlockState());
        if (level.getBlockEntity(crate) instanceof CrateBlockEntity entity && entity.isEmpty()) {
            entity.setItem(0, new ItemStack(GEAR.get(), 5));
            entity.setItem(1, new ItemStack(CUBE.get(), 64));
            entity.setItem(2, new ItemStack(Items.COBBLESTONE, 3));
        }
    }

    private static BlockPos set(ServerLevel level, int x, int y, BlockState state) {
        BlockPos pos = new BlockPos(x, y, 5);
        if (level.getBlockState(pos) != state) {
            level.setBlockAndUpdate(pos, state);
        }
        return pos;
    }
}
