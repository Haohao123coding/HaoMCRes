// Maintainer utility, run manually with Node 20+ to update the offline Java
// block-state catalog. Only identifiers, valid values and defaults are retained.
// Source: https://github.com/misode/mcmeta (release data generator summaries).
import { writeFileSync } from "node:fs";

async function summary(path) {
  const response = await fetch("https://raw.githubusercontent.com/misode/mcmeta/" + path);
  if (!response.ok) throw Error(path + ": " + response.status);
  return response.json();
}

// Index identical schemas once and encode only registry changes between releases.
function encode(releases) {
  const schemas = [];
  const ids = new Map();
  const versions = [];
  const previous = new Map();
  for (const [version, dataVersion, blocks] of releases) {
    const changes = {};
    for (const name of Object.keys(blocks).sort()) {
      const state = blocks[name];
      const key = JSON.stringify(state);
      if (!ids.has(key)) {
        ids.set(key, schemas.length);
        schemas.push(state);
      }
      const index = ids.get(key);
      if (previous.get(name) !== index) changes[name] = index;
      previous.set(name, index);
    }
    for (const name of previous.keys()) {
      if (!Object.hasOwn(blocks, name)) {
        previous.delete(name);
        changes[name] = null;
      }
    }
    versions.push([dataVersion, version, changes]);
  }
  const rows = entries => entries.map(row => JSON.stringify(row)).join(",\n");
  return '{"schemas":[\n' + rows(schemas) + '\n],"versions":[\n' + rows(versions) + '\n]}\n';
}

const releases = [];
const versions = await summary("summary/versions/data.json");
for (const { id, type, data_version } of versions.reverse()) {
  if (type !== "release" || data_version < 1952) continue;
  const blocks = await summary(id + "-summary/blocks/data.json");
  // Before 1.20.5, the summary omits blocks with no state properties.
  if (!blocks.air) {
    const registry = await summary(id + "-registries/block/data.json");
    for (const name of registry) blocks[name] ??= [{}, {}];
  }
  if (!blocks.air || !blocks.stone) throw Error("Incomplete block list for " + id);
  releases.push([id, data_version, blocks]);
}
writeFileSync(new URL("../src-tauri/src/schematics/blocks.json", import.meta.url), encode(releases));
