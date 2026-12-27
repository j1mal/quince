package rs.pomme.exporter;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import io.netty.buffer.ByteBuf;
import io.netty.buffer.ByteBufUtil;
import io.netty.buffer.Unpooled;
import io.netty.channel.Channel;
import io.netty.channel.ChannelDuplexHandler;
import io.netty.channel.ChannelHandlerContext;
import io.netty.channel.ChannelPromise;
import java.nio.ByteBuffer;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HexFormat;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.function.Consumer;
import net.minecraft.client.Minecraft;
import net.minecraft.core.BlockPos;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.network.protocol.game.ClientboundAwardStatsPacket;
import net.minecraft.network.protocol.game.ClientboundBlockEntityDataPacket;
import net.minecraft.network.protocol.game.ServerboundClientCommandPacket;
import net.minecraft.network.protocol.game.ServerboundContainerButtonClickPacket;
import net.minecraft.network.protocol.game.ServerboundCustomPayloadPacket;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;

/** Listens to what the client sends, and writes it down so that another client can send the same. */
final class PacketTap extends ChannelDuplexHandler {
    private static final String NAME = "pomme_tap";
    /** The number a {@link MenuTour} gives its menus: one that stands out in a message. */
    static final int MENU = 29;
    private static final int MAX_PAYLOAD = 4096;

    /** One message: a vanilla button's number, or bytes on a mod's channel. */
    record Sent(String channel, byte[] data, int button) {
        boolean same(Sent other) {
            return channel.equals(other.channel) && button == other.button && Arrays.equals(data, other.data);
        }
    }

    private final List<Sent> sent = new ArrayList<>();
    /** What the server last told of each block entity. */
    final Map<BlockPos, CompoundTag> blocks = new ConcurrentHashMap<>();

    private volatile boolean answered = true;

    /** Has the server answer, which it does once it has dealt with all sent before. */
    void ask(Minecraft game) {
        answered = false;
        game.getConnection().send(new ServerboundClientCommandPacket(ServerboundClientCommandPacket.Action.REQUEST_STATS));
    }

    boolean answered() {
        return answered;
    }

    /** Listens to the present connection, if it doesn't already. */
    void listen(Minecraft game) {
        Channel channel = game.getConnection().getConnection().channel();
        if (channel.pipeline().get(NAME) == null) {
            channel.pipeline().addBefore("packet_handler", NAME, this);
        }
    }

    @Override
    public boolean isSharable() {
        return true;
    }

    @Override
    public void channelRead(ChannelHandlerContext context, Object message) throws Exception {
        if (message instanceof ClientboundBlockEntityDataPacket block && block.getTag() != null) {
            blocks.put(block.getPos(), block.getTag().copy());
        }
        super.channelRead(context, message);
        if (message instanceof ClientboundAwardStatsPacket) {
            answered = true;
        }
    }

    @Override
    public void write(ChannelHandlerContext context, Object message, ChannelPromise promise) throws Exception {
        Sent row = null;
        if (message instanceof ServerboundCustomPayloadPacket payload && !TourLink.is(payload.getIdentifier())) {
            ByteBuf data = payload.getData();
            row = new Sent(payload.getIdentifier().toString(),
                    ByteBufUtil.getBytes(data, data.readerIndex(), Math.min(data.readableBytes(), MAX_PAYLOAD)), -1);
        } else if (message instanceof ServerboundContainerButtonClickPacket click) {
            row = new Sent("", new byte[0], click.getButtonId());
        }
        if (row != null) {
            synchronized (sent) {
                sent.add(row);
            }
        }
        super.write(context, message, promise);
    }

    /** What was sent since the last call. */
    List<Sent> take(Minecraft game) {
        try {
            // Messages leave on the connection's own thread, in order.
            game.getConnection().getConnection().channel().eventLoop().submit(() -> {}).get();
        } catch (Exception e) {
            return new ArrayList<>();
        }
        synchronized (sent) {
            List<Sent> all = new ArrayList<>(sent);
            sent.clear();
            return all;
        }
    }

    /** What {@code messages} are, with what belongs to this one menu left to be filled in. */
    static JsonArray describe(Minecraft game, List<Sent> messages, BlockPos block, ItemStack chosen) {
        JsonArray rows = new JsonArray();
        for (Sent message : messages) {
            JsonObject row = new JsonObject();
            if (message.button >= 0 || message.channel.isEmpty()) {
                row.addProperty("button", message.button);
            } else {
                row.addProperty("channel", message.channel);
                row.add("data", parts(message.data, fillers(game, block, chosen)));
            }
            rows.add(row);
        }
        return rows;
    }

    private record Filler(String is, String as, byte[] bytes) {}

    private static List<Filler> fillers(Minecraft game, BlockPos block, ItemStack chosen) {
        List<Filler> all = new ArrayList<>();
        ItemStack carried = game.player.containerMenu.getCarried();
        for (ItemStack stack : new ItemStack[] {chosen, carried}) {
            if (!stack.isEmpty()) {
                String is = stack == carried ? "cursor" : "choice";
                all.add(new Filler(is, "tag", bytes(buffer -> buffer.writeNbt(stack.save(new CompoundTag())))));
                all.add(new Filler(is, "item", bytes(buffer -> buffer.writeItem(stack))));
                byte[] kind = bytes(buffer -> buffer.writeVarInt(Item.getId(stack.getItem())));
                if (kind.length > 1) {
                    all.add(new Filler(is, "kind", kind));
                }
            }
        }
        if (block != null) {
            all.add(new Filler("block", "long", bytes(buffer -> buffer.writeBlockPos(block))));
            all.add(new Filler("block", "ints", ByteBuffer.allocate(12).putInt(block.getX()).putInt(block.getY())
                    .putInt(block.getZ()).array()));
        }
        all.add(new Filler("player", "uuid", bytes(buffer -> buffer.writeUUID(game.player.getUUID()))));
        all.add(new Filler("player", "name", bytes(buffer -> buffer.writeUtf(game.player.getScoreboardName()))));
        for (Entity entity : game.level.entitiesForRendering()) {
            if (entity != game.player && entity.distanceTo(game.player) < 12 && entity.getId() > 127) {
                all.add(new Filler("entity", "int", ByteBuffer.allocate(4).putInt(entity.getId()).array()));
                all.add(new Filler("entity", "varint", bytes(buffer -> buffer.writeVarInt(entity.getId()))));
            }
        }
        all.add(new Filler("menu", "int", ByteBuffer.allocate(4).putInt(MENU).array()));
        all.add(new Filler("menu", "byte", new byte[] {MENU}));
        return all;
    }

    private static byte[] bytes(Consumer<FriendlyByteBuf> write) {
        FriendlyByteBuf buffer = new FriendlyByteBuf(Unpooled.buffer());
        write.accept(buffer);
        return ByteBufUtil.getBytes(buffer);
    }

    /** Splits a message into hexadecimal text and fillers. */
    private static JsonArray parts(byte[] data, List<Filler> fillers) {
        JsonArray parts = new JsonArray();
        int from = 0;
        int at = 0;
        while (at < data.length) {
            Filler found = null;
            for (Filler filler : fillers) {
                int end = at + filler.bytes.length;
                // The first byte is the message's own number.
                if (at > 0 && end <= data.length && Arrays.equals(data, at, end, filler.bytes, 0, filler.bytes.length)) {
                    found = filler;
                    break;
                }
            }
            if (found == null) {
                at++;
                continue;
            }
            if (at > from) {
                parts.add(HexFormat.of().formatHex(data, from, at));
            }
            JsonObject part = new JsonObject();
            part.addProperty("is", found.is);
            part.addProperty("as", found.as);
            parts.add(part);
            at += found.bytes.length;
            from = at;
        }
        if (at > from) {
            parts.add(HexFormat.of().formatHex(data, from, at));
        }
        return parts;
    }
}
