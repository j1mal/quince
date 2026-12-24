package rs.pomme.testmod;

import net.minecraft.core.BlockPos;
import net.minecraft.world.level.BlockGetter;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.phys.shapes.CollisionContext;
import net.minecraft.world.phys.shapes.VoxelShape;

/** Fails to give its shape outside a real level, as some mods' blocks do; tests the export's fallback. */
final class FussyBlock extends Block {
    private static final VoxelShape SHAPE = box(0, 0, 0, 16, 8, 16);

    FussyBlock(Properties properties) {
        super(properties.dynamicShape());
    }

    @Override
    public VoxelShape getShape(BlockState state, BlockGetter level, BlockPos pos, CollisionContext context) {
        if (level instanceof EmptyBlockGetter) {
            throw new IllegalStateException("no block entity here");
        }
        return SHAPE;
    }
}
