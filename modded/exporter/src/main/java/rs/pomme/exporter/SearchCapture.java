package rs.pomme.exporter;

import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import java.io.IOException;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.Collection;
import java.util.IdentityHashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.stream.Stream;
import mezz.jei.api.ingredients.ITypedIngredient;
import mezz.jei.api.runtime.IJeiRuntime;
import net.minecraft.world.item.CreativeModeTab;
import net.minecraft.world.item.ItemStack;
import net.minecraftforge.common.CreativeModeTabRegistry;

/**
 * What JEI's own search looks in, for a pack whose ModernFix gives the creative inventory that search:
 * {@code jei} in {@code creative_tabs.json}. JEI has no public way to ask, so this goes through its insides.
 */
final class SearchCapture {
    private static final String TREES = "org.embeddedt.modernfix.searchtree.";

    private final Map<String, Integer> words = new LinkedHashMap<>();

    /** Finds or adds a stack among the exported ones. */
    interface Places {
        int of(ItemStack stack) throws IOException;
    }

    /** Whether the creative inventory searches with JEI. */
    static boolean used() {
        try {
            Method current = Class.forName(TREES + "SearchTreeProviderRegistry").getMethod("getSearchTreeProvider");
            Object provider = open(current).invoke(null);
            return "JEI".equals(call(provider, "getName"));
        } catch (ReflectiveOperationException | LinkageError e) {
            return false;
        }
    }

    JsonObject write(IJeiRuntime runtime, Places places) throws ReflectiveOperationException, IOException {
        Object api = runtime.getIngredientFilter();
        Field inside = api.getClass().getDeclaredField("ingredientFilter");
        inside.setAccessible(true);
        Object filter = inside.get(api);

        JsonArray prefixes = new JsonArray();
        List<Object> kinds = new ArrayList<>();
        for (Object kind : (Collection<?>) call(filter, "getAllPrefixInfos")) {
            String mode = call(kind, "getMode").toString();
            if (mode.equals("DISABLED")) {
                continue;
            }
            char prefix = (char) call(kind, "getPrefix");
            JsonObject row = new JsonObject();
            row.addProperty("prefix", prefix == 0 ? "" : String.valueOf(prefix));
            row.addProperty("needed", mode.equals("REQUIRE_PREFIX"));
            prefixes.add(row);
            kinds.add(kind);
        }

        Map<Object, Object> infos = new IdentityHashMap<>();
        for (Object info : (Collection<?>) call(filter, "getAllElementInfos")) {
            infos.put(call(info, "getTypedIngredient"), info);
        }
        Method search = filter.getClass().getDeclaredMethod("getIngredientListUncached", String.class);
        JsonArray stacks = new JsonArray();
        JsonArray strings = new JsonArray();
        for (Object found : ((Stream<?>) open(search).invoke(filter, "")).toList()) {
            Object info = infos.get(found);
            if (info == null || !(((ITypedIngredient<?>) found).getIngredient() instanceof ItemStack stack)) {
                continue;
            }
            stacks.add(places.of(stack));
            JsonArray row = new JsonArray();
            for (Object kind : kinds) {
                JsonArray in = new JsonArray();
                Method getStrings = kind.getClass().getMethod("getStrings", Object.class);
                for (Object text : (Collection<?>) open(getStrings).invoke(kind, info)) {
                    in.add(words.computeIfAbsent(text.toString(), key -> words.size()));
                }
                row.add(in);
            }
            strings.add(row);
        }

        JsonArray tabs = new JsonArray();
        Method represented = Class.forName(TREES + "JEIRuntimeCapturer").getMethod("getRepresentedTabs");
        for (Object tab : (Collection<?>) open(represented).invoke(null)) {
            tabs.add(CreativeModeTabRegistry.getName((CreativeModeTab) tab).toString());
        }
        JsonArray texts = new JsonArray();
        words.keySet().forEach(texts::add);
        JsonObject root = new JsonObject();
        // What ModernFix's JEIBackedSearchTree puts in place of the game's # for tags.
        root.addProperty("tag_prefix", "$");
        root.add("prefixes", prefixes);
        root.add("tabs", tabs);
        root.add("words", texts);
        root.add("stacks", stacks);
        root.add("strings", strings);
        return root;
    }

    private static Method open(Method method) {
        method.setAccessible(true);
        return method;
    }

    private static Object call(Object on, String name) throws ReflectiveOperationException {
        return open(on.getClass().getMethod(name)).invoke(on);
    }
}
