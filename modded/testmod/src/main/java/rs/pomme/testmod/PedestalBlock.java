package rs.pomme.testmod;

import net.minecraft.core.BlockPos;
import net.minecraft.world.level.BlockGetter;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.phys.shapes.CollisionContext;
import net.minecraft.world.phys.shapes.Shapes;
import net.minecraft.world.phys.shapes.VoxelShape;

/** A base, a column and a top plate: not a full cube, and more than one box. */
final class PedestalBlock extends Block {
    private static final VoxelShape SHAPE =
            Shapes.or(box(1, 0, 1, 15, 3, 15), box(5, 3, 5, 11, 12, 11), box(2, 12, 2, 14, 14, 14));

    PedestalBlock(Properties properties) {
        super(properties);
    }

    @Override
    public VoxelShape getShape(BlockState state, BlockGetter level, BlockPos pos, CollisionContext context) {
        return SHAPE;
    }
}
