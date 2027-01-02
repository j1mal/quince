package rs.pomme.exporter;

import com.mojang.blaze3d.vertex.PoseStack;
import java.util.LinkedHashMap;
import java.util.Map;
import net.minecraft.client.model.HumanoidModel;
import net.minecraft.client.model.geom.ModelPart;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.world.item.ItemDisplayContext;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import org.joml.Matrix4f;
import org.joml.Vector3f;
import rs.pomme.exporter.EntityCapture.Key;
import rs.pomme.exporter.EntityCapture.Part;

/**
 * Where an entity's hands and limbs are while {@link EntityCapture} draws it: each is a quad nobody
 * sees, whose corners are the place's origin and one block along each of its axes.
 */
public final class Marks {
    /** Before a mark's name, where a part has its texture. */
    static final String PREFIX = "pomme:mark/";
    private static final String TAG = "PommeMark";
    /** What is being drawn now; null outside of a recording that wants marks. */
    private static Map<Key, Part> into;
    /** The way a marked item was drawn that isn't the usual one in a hand. */
    static String oddContext;

    private Marks() {}

    static void begin() {
        into = new LinkedHashMap<>();
    }

    static Map<Key, Part> end() {
        Map<Key, Part> found = into;
        into = null;
        return found;
    }

    /** Something to hold that draws nothing but its mark. */
    static ItemStack item() {
        ItemStack stack = new ItemStack(Items.IRON_SWORD);
        CompoundTag tag = new CompoundTag();
        tag.putBoolean(TAG, true);
        stack.setTag(tag);
        return stack;
    }

    /** An item about to be drawn; whether it was one of ours. */
    public static boolean held(ItemStack stack, ItemDisplayContext context, boolean left, PoseStack pose) {
        if (stack.getTag() == null || !stack.getTag().contains(TAG)) {
            return false;
        }
        if (into != null) {
            if (context != ItemDisplayContext.THIRD_PERSON_RIGHT_HAND && context != ItemDisplayContext.THIRD_PERSON_LEFT_HAND) {
                oddContext = context.getSerializedName();
            }
            add("hand", pose);
        }
        return true;
    }

    /** The limbs armour goes on, as the layer that draws it is about to. */
    public static void limbs(Object model, PoseStack pose) {
        if (into == null || !(model instanceof HumanoidModel<?> body)) {
            return;
        }
        limb("head", body.head, pose);
        limb("body", body.body, pose);
        limb("right_arm", body.rightArm, pose);
        limb("left_arm", body.leftArm, pose);
        limb("right_leg", body.rightLeg, pose);
        limb("left_leg", body.leftLeg, pose);
    }

    private static void limb(String name, ModelPart part, PoseStack pose) {
        pose.pushPose();
        part.translateAndRotate(pose);
        add(name, pose);
        pose.popPose();
    }

    private static void add(String name, PoseStack pose) {
        Matrix4f at = pose.last().pose();
        Part part = new Part();
        for (Vector3f corner : new Vector3f[] {new Vector3f(), new Vector3f(1, 0, 0), new Vector3f(0, 1, 0), new Vector3f(0, 0, 1)}) {
            Vector3f place = at.transformPosition(corner);
            part.vertex(place.x, place.y, place.z);
            part.endVertex();
        }
        // The first is the one that counts: some draw a second item for a glow.
        into.putIfAbsent(new Key(PREFIX + name, "cutout"), part);
    }
}
