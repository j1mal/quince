// Checks an export's vanilla blocks against Pomme's own 1.20.1 tables.
// Usage: node compare.mjs <export folder>
import { readFileSync } from "node:fs";
import { isDeepStrictEqual } from "node:util";

const dir = process.argv[2];
const data = new URL("../pomme-client/src/world/block/data/", import.meta.url);
const read = (path) => JSON.parse(readFileSync(path, "utf8"));
const theirs = (name) => read(`${dir}/${name}.json`);
const ours = (name) => read(new URL(`${name}.json`, data));

const report = (label, differences) => {
  console.log(`${label}: ${differences.length} differences`);
  for (const line of differences.slice(0, 40)) console.log(`  ${line}`);
};
const compare = (a, b, path, out) => {
  for (const key of new Set([...Object.keys(a ?? {}), ...Object.keys(b ?? {})])) {
    if (!isDeepStrictEqual(a?.[key], b?.[key])) {
      out.push(`${path}.${key}: vanilla ${JSON.stringify(a?.[key])?.slice(0, 120)}, export ${JSON.stringify(b?.[key])?.slice(0, 120)}`);
    }
  }
};

const blocks = theirs("blocks");
const vanilla = ours("blocks-1.20.1");
let next = 0;
const problems = [];
for (const block of blocks.blocks) {
  if (block.first_id !== next) problems.push(`${block.name} starts at ${block.first_id}, expected ${next}`);
  next += (block.props ?? []).reduce((n, [, values]) => n * values.length, 1);
}
if (next !== blocks.state_count) problems.push(`${next} states, header says ${blocks.state_count}`);
report("dense ids", problems);
const count = vanilla.blocks.length;
const blockDifferences = [];
vanilla.blocks.forEach((b, i) => compare(b, blocks.blocks[i], b.name, blockDifferences));
report("blocks", blockDifferences);
console.log(`modded blocks: ${blocks.blocks.slice(count).map((b) => `${b.name}@${b.first_id}`).slice(0, 20).join(" ")}`);

// Dictionary indices depend on order, so compare what they point at.
const resolve = (file, row) => {
  const each = (value, f) => (Array.isArray(value) ? value.map(f) : f(value));
  const faces = (tuple) => tuple && tuple.map((i) => file.masks[i]);
  const out = { ...row, s: each(row.s, (i) => file.shapes[i]), r: each(row.r, (i) => file.shapes[i]) };
  if (row.f) out.f = Array.isArray(row.f[0]) || row.f.some((v) => v === null) ? row.f.map(faces) : faces(row.f);
  return out;
};
const [state, vanillaState] = [theirs("state"), ours("state-1.20.1")];
const stateDifferences = [];
vanillaState.blocks.forEach((row, i) =>
  compare(resolve(vanillaState, row), resolve(state, state.blocks[i]), row.name, stateDifferences));
report("state", stateDifferences);

const known = new Set(vanilla.blocks.map((b) => b.name));
const vanillaOnly = (table) => Object.fromEntries(Object.entries(table).filter(([name]) => known.has(name)));
for (const [name, file] of [["piston", "piston-1.20.1"], ["behavior", "block_behavior"]]) {
  const differences = [];
  const [a, b] = [vanillaOnly(ours(file)), vanillaOnly(theirs(name))];
  for (const key of new Set([...Object.keys(a), ...Object.keys(b)])) compare(a[key], b[key], key, differences);
  report(name, differences);
}
