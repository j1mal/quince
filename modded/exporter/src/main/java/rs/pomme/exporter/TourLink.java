package rs.pomme.exporter;

import io.netty.buffer.Unpooled;
import java.util.function.BiConsumer;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.network.protocol.game.ServerboundCustomPayloadPacket;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.level.ServerPlayer;
import net.minecraftforge.network.NetworkEvent;
import net.minecraftforge.network.NetworkRegistry;
import net.minecraftforge.network.event.EventNetworkChannel;

/** What a recording client asks of the server's {@link MenuTour}: a byte on a channel that either side may lack. */
enum TourLink {
    /** Done with this menu. */
    NEXT,
    /** Open it anew, with its block as it was. */
    AGAIN,
    /** Put something in each of its slots. */
    FILL,
    /** Nothing is being recorded: go on, unless something was only just opened. */
    IDLE;

    private static final ResourceLocation NAME = new ResourceLocation("pommeexport", "tour");

    static void register(BiConsumer<ServerPlayer, TourLink> hear) {
        EventNetworkChannel channel = NetworkRegistry.newEventChannel(NAME, () -> "1", v -> true, v -> true);
        channel.addListener((NetworkEvent.ClientCustomPayloadEvent event) -> {
            NetworkEvent.Context context = event.getSource().get();
            FriendlyByteBuf data = event.getPayload();
            int asked = data != null && data.isReadable() ? data.readUnsignedByte() : -1;
            int menu = data != null && data.isReadable() ? data.readUnsignedByte() : 0;
            if (asked >= 0 && asked < values().length && context.getSender() != null) {
                context.enqueueWork(() -> {
                    int open = context.getSender().containerMenu.containerId;
                    // One about the menu before may come late.
                    if (menu == 0 || open == 0 || menu == open) {
                        hear.accept(context.getSender(), values()[asked]);
                    }
                });
            }
            context.setPacketHandled(true);
        });
    }

    /** The message to send to the server. */
    ServerboundCustomPayloadPacket packet() {
        return packet(0);
    }

    /** The message about the menu with the id {@code menu}. */
    ServerboundCustomPayloadPacket packet(int menu) {
        FriendlyByteBuf data = new FriendlyByteBuf(Unpooled.buffer().writeByte(ordinal()).writeByte(menu));
        return new ServerboundCustomPayloadPacket(NAME, data);
    }

    static boolean is(ResourceLocation channel) {
        return NAME.equals(channel);
    }
}
