// Lays every block of a mod out in a flat world and pictures it page by page.
// Usage: node gallery.mjs <export folder> <mod id> <out folder> [ground block...]
// The ground blocks are tried in turn under plants that don't keep on grass.
// Writes commands.txt, for the server's console (Tester has to be an operator),
// gallery.toml, for run-client.sh, and pages.txt, which names what each page shows.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const [dir, mod, out, ...grounds] = process.argv.slice(2);
if (!out) throw new Error("usage: node gallery.mjs <export folder> <mod id> <out folder>");
const [columns, rows, spacing] = [8, 4, 2];
const [originX, originZ, pageDepth, ground] = [200, 200, 32, -61];

const blocks = JSON.parse(readFileSync(join(dir, "blocks.json"), "utf8")).blocks.filter((block) =>
  block.name.startsWith(`${mod}:`),
);

const known = new Set(blocks.map((block) => block.name));

/** The block's default property values. */
const defaults = ({ props = [], first_id, default_id }) => {
  let offset = default_id - first_id;
  const values = {};
  for (const [name, options] of props.toReversed()) {
    values[name] = options[offset % options.length];
    offset = Math.floor(offset / options.length);
  }
  return values;
};

const commands = ["gamerule randomTickSpeed 0", "gamerule doDaylightCycle false", "time set noon", "weather clear"];
/** Sets the parts, each a place and its property values, and says which didn't stay. */
const place = (block, parts) => {
  const each = (command) =>
    parts.forEach(([[x, y, z], values]) => {
      const state = Object.entries(values).map(([k, v]) => `${k}=${v}`);
      commands.push(command(`${x} ${y} ${z}`, `${block.name}[${state}]`));
    });
  each((at, state) => {
    // Some only root under water.
    if (state.includes("waterlogged=true")) commands.push(`setblock ${at} water`);
    return `setblock ${at} ${state}`;
  });
  const [[x, y, z]] = parts[0];
  for (const under of parts.length > 1 ? grounds : []) {
    commands.push(`execute unless block ${x} ${y} ${z} ${block.name} run setblock ${x} ${y - 1} ${z} ${under}`);
    each((at, state) => `execute unless block ${at} ${block.name} run setblock ${at} ${state}`);
  }
  each((at) => `execute unless block ${at} ${block.name} run say MISSING ${block.name}`);
};

const pages = [];
const perPage = columns * rows;
const steps = [{ wait_ms: 4000 }, { chat: "/gamemode spectator" }];
for (let page = 0; page * perPage < blocks.length; page++) {
  const z0 = originZ + page * pageDepth;
  const [x1, z1] = [originX + columns * spacing, z0 + rows * spacing];
  commands.push(`forceload add ${originX} ${z0} ${x1} ${z1}`);
  commands.push(`fill ${originX - 3} ${ground + 1} ${z0 - 3} ${x1} ${ground + 4} ${z1} air`);
  commands.push(`fill ${originX - 3} ${ground} ${z0 - 3} ${x1} ${ground} ${z1} grass_block`);
  const names = [];
  blocks.slice(page * perPage, (page + 1) * perPage).forEach((block, i) => {
    const [column, row] = [i % columns, Math.floor(i / columns)];
    const [x, z] = [originX + column * spacing, z0 + row * spacing];
    const options = Object.fromEntries(block.props ?? []);
    const values = defaults(block);
    const isFluid = Object.keys(options).join() === "level";
    // What stands in water, and the fluids, go in a hole.
    const y = isFluid || values.waterlogged === "true" ? ground : ground + 1;
    const stem = /_(strand|plant)$/.test(block.name) && known.has(block.name.replace(/_(strand|plant)$/, ""));
    if (options.quarter) {
      commands.push(`fill ${x} ${ground} ${z} ${x + 1} ${ground} ${z + 1} water`);
      const quarters = options.quarter.map((quarter) => [
        [x + Number(quarter.includes("east")), y, z + Number(quarter.includes("south"))],
        { ...values, quarter },
      ]);
      place(block, quarters);
    } else if (options.half?.includes("upper")) {
      const upper = { ...values, half: "upper", ...(values.waterlogged && { waterlogged: "false" }) };
      place(block, [[[x, y, z], { ...values, half: "lower" }], [[x, y + 1, z], upper]]);
    } else if (stem) {
      // The stem of a hanging or climbing plant turns into its tip unless it has one.
      commands.push(`setblock ${x} ${y + 3} ${z} stone`);
      place(block, [[[x, y + 2, z], values], [[x, y + 1, z], values], [[x, y, z], values]]);
    } else if (options.down && !Object.values(values).some((value) => value === "true")) {
      // A block of faces shows nothing without one.
      place(block, [[[x, y, z], { ...values, down: "true", north: "true" }]]);
    } else {
      if (known.has(`${block.name}_strand`) || known.has(`${block.name}_plant`)) {
        commands.push(`setblock ${x} ${y + 1} ${z} stone`);
      }
      place(block, [[[x, y, z], values]]);
    }
    names.push(`${row + 1}.${column + 1} ${block.name}`);
  });
  pages.push(`page ${page + 1}\n  ${names.join("\n  ")}`);
  const [cx, cz] = [originX + ((columns - 1) * spacing) / 2 + 0.5, z0 + ((rows - 1) * spacing) / 2 + 0.5];
  steps.push(
    { chat: `/tp @s ${cx} ${ground + 6} ${cz + 8}` },
    { wait_ms: 2500 },
    { expect: { terrain: "settled" }, timeout_ms: 30000 },
    { look_at: [cx, ground + 1, cz + 0.5] },
    { wait_ms: 500 },
    { screenshot: `page_${String(page + 1).padStart(2, "0")}` },
  );
}

const toml = (value) =>
  Array.isArray(value)
    ? `[${value.map((n) => (Number.isInteger(n) ? n.toFixed(1) : n)).join(", ")}]`
    : typeof value === "object"
      ? `{ ${Object.entries(value).map(([k, v]) => `${k} = ${toml(v)}`).join(", ")} }`
      : JSON.stringify(value);
const script = steps.map((step) => ["[[step]]", ...Object.entries(step).map(([k, v]) => `${k} = ${toml(v)}`)].join("\n"));

mkdirSync(out, { recursive: true });
writeFileSync(join(out, "commands.txt"), commands.join("\n") + "\n");
writeFileSync(join(out, "gallery.toml"), script.join("\n\n") + "\n");
writeFileSync(join(out, "pages.txt"), pages.join("\n") + "\n");
console.log(`${blocks.length} blocks on ${pages.length} pages`);
