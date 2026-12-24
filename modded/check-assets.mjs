// Checks that an export's modded blocks can be drawn from its files alone.
// Usage: node check-assets.mjs <export folder> [folder holding vanilla's `assets`]
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";

const [dir, vanillaDir] = process.argv.slice(2);
const roots = [join(dir, "resources"), ...(vanillaDir ? [vanillaDir] : [])];
const invalid = [];
const json = (path) => {
  try {
    // The game reads JSON leniently; the client doesn't.
    return JSON.parse(readFileSync(path, "utf8"));
  } catch (error) {
    invalid.push(`${path}: ${error.message}`);
    return null;
  }
};
const split = (id) => {
  const colon = id.indexOf(":");
  return colon < 0 ? ["minecraft", id] : [id.slice(0, colon), id.slice(colon + 1)];
};
const find = (id, folder, extension) => {
  const [namespace, path] = split(id);
  return roots.map((root) => join(root, "assets", namespace, folder, path + extension)).find(existsSync);
};

const cache = new Map();
/** A model with its parents' textures: loader names, texture references, and whether it has shape. */
const model = (id, seen = []) => {
  const key = split(id).join(":");
  if (cache.has(key)) return cache.get(key);
  const out = { loaders: new Set(), textures: {}, elements: null, missing: [], unknown: [] };
  cache.set(key, out);
  if (key.startsWith("minecraft:builtin/")) return out;
  const path = find(key, "models", ".json");
  if (!path) {
    // Without vanilla's assets, its models can't be told from missing ones.
    (key.startsWith("minecraft:") && !vanillaDir ? out.unknown : out.missing).push(`model ${key}`);
    return out;
  }
  const file = json(path);
  if (!file) return out;
  if (file.parent && !seen.includes(key)) {
    const parent = model(file.parent, [...seen, key]);
    parent.loaders.forEach((l) => out.loaders.add(l));
    Object.assign(out.textures, parent.textures);
    out.elements = parent.elements;
    out.missing.push(...parent.missing);
    out.unknown.push(...parent.unknown);
  }
  if (file.loader) out.loaders.add(typeof file.loader === "string" ? file.loader : file.loader.id);
  Object.assign(out.textures, file.textures ?? {});
  if (file.elements) out.elements = file.elements;
  return out;
};
const textureProblems = (resolved) => {
  const out = [];
  const used = new Set((resolved.elements ?? []).flatMap((e) => Object.values(e.faces ?? {}).map((f) => f.texture)));
  for (const reference of used) {
    let name = reference;
    const plain = (t) => (typeof t === "object" ? t?.sprite : t);
    for (let i = 0; i < 16 && name?.startsWith("#"); i++) name = plain(resolved.textures[name.slice(1)]);
    if (!name || name.startsWith("#")) out.push(`texture slot ${reference}`);
    else if (!find(name, "textures", ".png") && (vanillaDir || !split(name)[0].startsWith("minecraft"))) out.push(`texture ${name}`);
  }
  return out;
};

const tally = () => new Map();
const add = (map, key, block) => map.set(key, [...(map.get(key) ?? []), block]);
const blocks = json(join(dir, "blocks.json")).blocks.filter((b) => b.name.includes(":"));
const [noBlockstate, loaders, missing, empty, custom, drawable, fallback] = [[], tally(), tally(), [], tally(), [], []];
for (const { name } of blocks) {
  const path = find(name, "blockstates", ".json");
  if (!path) {
    noBlockstate.push(name);
    continue;
  }
  const file = json(path);
  if (!file) continue;
  // Some mods replace the whole blockstate format, not just a model.
  const extra = Object.keys(file).filter((k) => !["variants", "multipart"].includes(k));
  extra.forEach((k) => add(custom, k.includes("loader") ? `${k}=${file[k]}` : k, name));
  const applied = [...Object.values(file.variants ?? {}), ...(file.multipart ?? []).map((p) => p.apply)].flat();
  const ids = new Set(applied.map((v) => v?.model).filter(Boolean));
  const models = [...ids].map((id) => model(id));
  const used = new Set(models.flatMap((m) => [...m.loaders]));
  used.forEach((l) => add(loaders, l, name));
  const problems = new Set(models.flatMap((m) => [...m.missing, ...textureProblems(m)]));
  problems.forEach((p) => add(missing, p, name));
  if (!used.size && models.every((m) => !m.elements && !m.unknown.length)) empty.push(name);
  else if (!used.size && !problems.size) (extra.length ? fallback : drawable).push(name);
}
const show = (title, map) => {
  const rows = [...map].sort((a, b) => b[1].length - a[1].length);
  console.log(`\n${title}: ${rows.length}`);
  for (const [key, names] of rows.slice(0, 40)) console.log(`  ${names.length}  ${key}  (${names.slice(0, 3).join(", ")})`);
};
const byMod = (names) => {
  const out = {};
  for (const n of names) out[split(n)[0]] = (out[split(n)[0]] ?? 0) + 1;
  return JSON.stringify(out);
};
console.log(`modded blocks: ${blocks.length} ${byMod(blocks.map((b) => b.name))}`);
console.log(`drawable from plain models: ${drawable.length} ${byMod(drawable)}`);
console.log(`drawable, but without a custom blockstate field's effect: ${fallback.length} ${byMod(fallback)}`);
console.log(`no blockstate file: ${noBlockstate.length} ${noBlockstate.slice(0, 40).join(" ")}`);
console.log(`models without any shape: ${empty.length} ${byMod(empty)}\n  ${empty.slice(0, 60).join(" ")}`);
show("custom model loaders, by blocks", loaders);
show("extra blockstate fields, by blocks", custom);
show("missing models and textures, by blocks", missing);
const walk = (path) => readdirSync(path, { withFileTypes: true, recursive: true })
  .filter((f) => f.isFile() && /\.(json|mcmeta)$/.test(f.name)).map((f) => join(f.parentPath ?? f.path, f.name));
const files = walk(dir);
invalid.length = 0;
files.forEach(json);
console.log(`\ninvalid JSON: ${invalid.length} of ${files.length}`);
invalid.slice(0, 20).forEach((line) => console.log(`  ${line.slice(0, 220)}`));
