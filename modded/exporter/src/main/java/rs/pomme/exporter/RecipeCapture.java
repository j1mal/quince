package rs.pomme.exporter;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import java.io.IOException;
import java.io.Writer;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeSet;
import java.util.function.Consumer;
import mezz.jei.api.IModPlugin;
import mezz.jei.api.JeiPlugin;
import mezz.jei.api.constants.VanillaTypes;
import mezz.jei.api.gui.IRecipeLayoutDrawable;
import mezz.jei.api.gui.drawable.IDrawable;
import mezz.jei.api.gui.ingredient.IRecipeSlotDrawable;
import mezz.jei.api.gui.ingredient.IRecipeSlotView;
import mezz.jei.api.ingredients.IIngredientHelper;
import mezz.jei.api.ingredients.ITypedIngredient;
import mezz.jei.api.recipe.IRecipeManager;
import mezz.jei.api.recipe.category.IRecipeCategory;
import mezz.jei.api.runtime.IJeiRuntime;
import net.minecraft.client.Minecraft;
import net.minecraft.client.renderer.Rect2i;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.crafting.AbstractCookingRecipe;
import net.minecraft.world.item.crafting.CookingBookCategory;
import net.minecraft.world.item.crafting.CraftingRecipe;
import net.minecraft.world.item.crafting.Recipe;
import net.minecraft.world.item.crafting.RecipeType;

/**
 * Records every recipe the pack's JEI can show: its category, its slots and what the category
 * draws around them. Only JEI loads this class. docs/modded/pack-format.md has the format.
 */
@JeiPlugin
public final class RecipeCapture implements IModPlugin {
    /** Ingredients kept per slot. Big packs have hundreds of planks, and any of them must fit. */
    private static final int ALTERNATIVES = 4096;

    private static IJeiRuntime runtime;

    private final Minecraft game;
    private final VanillaTextures vanilla;
    private final IRecipeManager recipes;
    private final Sprites sprites;
    /** Lists and drawings many recipes share, by their JSON, each written once. */
    private final Map<String, Integer> ingredients = new LinkedHashMap<>();
    private final Map<String, Integer> drawings = new LinkedHashMap<>();
    /** The pictures in them, which the client wants before it reads the rest. */
    private final Set<String> pictures = new TreeSet<>();

    public RecipeCapture() {
        this(null, null, null);
    }

    private RecipeCapture(Minecraft game, VanillaTextures vanilla, IRecipeManager recipes) {
        this.game = game;
        this.vanilla = vanilla;
        this.recipes = recipes;
        this.sprites = new Sprites(game);
    }

    @Override
    public ResourceLocation getPluginUid() {
        return new ResourceLocation(ExporterMod.ID, "recipes");
    }

    @Override
    public void onRuntimeAvailable(IJeiRuntime available) {
        runtime = available;
    }

    @Override
    public void onRuntimeUnavailable() {
        runtime = null;
    }

    /** JEI, or null before it has started. */
    static IJeiRuntime runtime() {
        return runtime;
    }

    static void write(Minecraft game, Path file, Consumer<String> warn, VanillaTextures vanilla) throws IOException {
        if (runtime == null) {
            warn.accept("recipes: JEI hasn't started");
            return;
        }
        new RecipeCapture(game, vanilla, runtime.getRecipeManager()).run(file, warn);
    }

    private void run(Path file, Consumer<String> warn) throws IOException {
        JsonArray categories = new JsonArray();
        int count = 0;
        for (IRecipeCategory<?> category : recipes.createRecipeCategoryLookup().get().toList()) {
            JsonObject row = new JsonObject();
            try {
                count += record(category, row, warn);
                categories.add(row);
            } catch (Throwable e) {
                warn.accept("recipe category " + category.getRecipeType().getUid() + ": " + e);
            }
        }
        // By hand: one tree of everything would hold each shared list twice.
        try (Writer out = Files.newBufferedWriter(file)) {
            out.write("{\"categories\":");
            ClientExport.JSON.toJson(categories, out);
            list(out, "ingredients", ingredients);
            list(out, "drawings", drawings);
            out.write(",\"book\":");
            ClientExport.JSON.toJson(book(), out);
            out.write("}");
        }
        Files.writeString(file.resolveSibling("recipe_pictures.json"), ClientExport.JSON.toJson(pictures));
        ExporterMod.LOG.info("Captured {} recipes in {} categories", count, categories.size());
    }

    /** The recipes a recipe book has, by name: its tab, a number of 26's recipe_book_category, and its group. */
    private JsonObject book() {
        JsonObject rows = new JsonObject();
        for (Recipe<?> recipe : game.level.getRecipeManager().getRecipes()) {
            int tab = tab(recipe);
            if (tab < 0 || recipe.isSpecial() || recipe.isIncomplete()) {
                continue;
            }
            JsonArray row = new JsonArray();
            row.add(tab);
            row.add(recipe.getGroup());
            rows.add(recipe.getId().toString(), row);
        }
        return rows;
    }

    private static int tab(Recipe<?> recipe) {
        if (recipe instanceof CraftingRecipe crafting && recipe.getType() == RecipeType.CRAFTING) {
            return switch (crafting.category()) {
                case BUILDING -> 0;
                case REDSTONE -> 1;
                case EQUIPMENT -> 2;
                case MISC -> 3;
            };
        }
        if (!(recipe instanceof AbstractCookingRecipe cooking)) {
            return -1;
        }
        int kind = cooking.category().ordinal();
        if (recipe.getType() == RecipeType.SMELTING) {
            return 4 + kind;
        }
        if (recipe.getType() == RecipeType.BLASTING) {
            return cooking.category() == CookingBookCategory.BLOCKS ? 7 : 8;
        }
        return recipe.getType() == RecipeType.SMOKING ? 9 : -1;
    }

    private static void list(Writer out, String name, Map<String, Integer> rows) throws IOException {
        out.write(",\"" + name + "\":[");
        out.write(String.join(",", rows.keySet()));
        out.write("]");
    }

    private static int intern(Map<String, Integer> rows, JsonElement row) {
        return rows.computeIfAbsent(ClientExport.JSON.toJson(row), key -> rows.size());
    }

    private <T> int record(IRecipeCategory<T> category, JsonObject row, Consumer<String> warn) {
        row.addProperty("id", category.getRecipeType().getUid().toString());
        row.addProperty("title", category.getTitle().getString());
        row.addProperty("width", category.getWidth());
        row.addProperty("height", category.getHeight());
        JsonArray catalysts = new JsonArray();
        recipes.createRecipeCatalystLookup(category.getRecipeType()).get()
                .forEach(catalyst -> catalysts.add(ingredient(catalyst)));
        row.add("catalysts", catalysts);
        icon(category, row);
        JsonArray rows = new JsonArray();
        String failed = null;
        int failures = 0;
        for (T recipe : recipes.createRecipeLookup(category.getRecipeType()).get().toList()) {
            try {
                recipes.createRecipeLayoutDrawable(category, recipe, runtime.getJeiHelpers().getFocusFactory().getEmptyFocusGroup())
                        .ifPresent(layout -> rows.add(record(category, recipe, layout)));
            } catch (Throwable e) {
                failures++;
                failed = e.toString();
            }
        }
        if (failures > 0) {
            warn.accept("recipe category " + category.getRecipeType().getUid() + ": " + failures + " recipes, the last: " + failed);
        }
        row.add("recipes", rows);
        return rows.size();
    }

    /** Notes what {@code draw} draws, pictures past GuiGraphics too. */
    private JsonObject drawing(Recorder recorder, Runnable draw) {
        DirectDraws.to = recorder;
        DirectDraws.sprites = sprites;
        try {
            draw.run();
        } finally {
            DirectDraws.to = null;
            DirectDraws.sprites = null;
            DirectDraws.still();
        }
        recorder.images.forEach(image -> pictures.add(image.getAsJsonObject().get("texture").getAsString()));
        JsonObject drawing = new JsonObject();
        drawing.add("images", recorder.images);
        drawing.add("texts", recorder.texts);
        return drawing;
    }

    /** What is on a category's tab, unless it is its first catalyst. */
    private void icon(IRecipeCategory<?> category, JsonObject row) {
        IDrawable icon = category.getIcon();
        if (icon == null) {
            return;
        }
        Recorder recorder = new Recorder(game, 0, 0, vanilla).ofJei();
        JsonObject drawn = drawing(recorder, () -> icon.draw(recorder, 0, 0));
        drawn.addProperty("width", icon.getWidth());
        drawn.addProperty("height", icon.getHeight());
        if (!recorder.items.isEmpty()) {
            drawn.add("item", ingredient(recorder.items.get(0).stack()));
        }
        row.add("icon", drawn);
    }

    /** A recipe: its name or null, its drawing and its slots, each x, y, role and ingredients. */
    private <T> JsonArray record(IRecipeCategory<T> category, T recipe, IRecipeLayoutDrawable<T> layout) {
        layout.setPosition(0, 0);
        JsonArray slots = new JsonArray();
        for (IRecipeSlotView view : layout.getRecipeSlotsView().getSlotViews()) {
            JsonArray all = new JsonArray();
            view.getAllIngredientsList().stream().limit(ALTERNATIVES).forEach(one -> all.add(ingredient(one)));
            JsonArray slot = new JsonArray();
            Rect2i at = view instanceof IRecipeSlotDrawable drawable ? drawable.getRect() : new Rect2i(0, 0, 16, 16);
            slot.add(at.getX());
            slot.add(at.getY());
            slot.add(view.getRole().name().toLowerCase(java.util.Locale.ROOT));
            slot.add(intern(ingredients, all));
            slots.add(slot);
        }
        Recorder recorder = new Recorder(game, 0, 0, vanilla).ofJei();
        JsonObject drawing = drawing(recorder, () -> layout.drawRecipe(recorder, -4096, -4096));
        JsonArray row = new JsonArray();
        List<ResourceLocation> names = layout.getSourceRecipeIds();
        row.add(names.isEmpty() ? null : names.get(0).toString());
        row.add(intern(drawings, drawing));
        row.add(slots);
        return row;
    }

    /** {@code [item, count, tag]}, the tag only if it has one; {@code {type, id, name}} for anything else. */
    private <V> JsonElement ingredient(ITypedIngredient<V> typed) {
        ItemStack stack = typed.getIngredient(VanillaTypes.ITEM_STACK).orElse(null);
        if (stack != null) {
            return ingredient(stack);
        }
        IIngredientHelper<V> helper = runtime.getIngredientManager().getIngredientHelper(typed.getType());
        JsonObject row = new JsonObject();
        row.addProperty("type", typed.getType().getUid());
        row.addProperty("id", helper.getResourceLocation(typed.getIngredient()).toString());
        row.addProperty("name", helper.getDisplayName(typed.getIngredient()));
        return row;
    }

    private static JsonArray ingredient(ItemStack stack) {
        JsonArray row = new JsonArray();
        row.add(BuiltInRegistries.ITEM.getKey(stack.getItem()).toString());
        row.add(stack.getCount());
        if (stack.getTag() != null) {
            row.add(stack.getTag().toString());
        }
        return row;
    }
}
