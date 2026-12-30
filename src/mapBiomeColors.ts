// Inspired by the Amidst palette credited by Chunkbase, with distinct End biomes
// and additional colors for newer biomes.
// https://github.com/toolbox4minecraft/amidst/wiki/Biome-Color-Table
const colors = new Map<string, number>([
  ["minecraft:plains", 0x8db360],
  ["minecraft:sunflower_plains", 0xb5db88],
  ["minecraft:meadow", 0x83bb85],
  ["minecraft:forest", 0x056621],
  ["minecraft:flower_forest", 0x2d8e49],
  ["minecraft:birch_forest", 0x307444],
  ["minecraft:old_growth_birch_forest", 0x589c6c],
  ["minecraft:dark_forest", 0x40511a],
  ["minecraft:pale_garden", 0x9da59a],
  ["minecraft:dappled_forest", 0x6c934c],
  ["minecraft:cherry_grove", 0xf6a6ca],
  ["minecraft:taiga", 0x0b6659],
  ["minecraft:snowy_taiga", 0x31554a],
  ["minecraft:old_growth_pine_taiga", 0x596651],
  ["minecraft:old_growth_spruce_taiga", 0x818e79],
  ["minecraft:jungle", 0x537b09],
  ["minecraft:sparse_jungle", 0x739b27],
  ["minecraft:bamboo_jungle", 0x768e14],
  ["minecraft:swamp", 0x07f9b2],
  ["minecraft:mangrove_swamp", 0x288765],
  ["minecraft:mushroom_fields", 0xff00ff],
  ["minecraft:desert", 0xfa9418],
  ["minecraft:savanna", 0xbdb25f],
  ["minecraft:savanna_plateau", 0xa79d64],
  ["minecraft:windswept_savanna", 0xe5da87],
  ["minecraft:badlands", 0xd94515],
  ["minecraft:eroded_badlands", 0xff6d3d],
  ["minecraft:wooded_badlands", 0xb09765],

  ["minecraft:windswept_hills", 0x606060],
  ["minecraft:windswept_gravelly_hills", 0x888888],
  ["minecraft:windswept_forest", 0x507050],
  ["minecraft:stony_peaks", 0xb4aca0],
  ["minecraft:jagged_peaks", 0xc8d1dc],
  ["minecraft:frozen_peaks", 0xa2c7ff],
  ["minecraft:grove", 0x729a8d],
  ["minecraft:snowy_slopes", 0xe0ebf7],
  ["minecraft:snowy_plains", 0xffffff],
  ["minecraft:ice_spikes", 0xb4dcdc],

  ["minecraft:beach", 0xfade55],
  ["minecraft:snowy_beach", 0xfaf0c0],
  ["minecraft:stony_shore", 0xa2a284],
  ["minecraft:river", 0x0000ff],
  ["minecraft:frozen_river", 0xa0a0ff],
  ["minecraft:ocean", 0x000070],
  ["minecraft:deep_ocean", 0x000030],
  ["minecraft:warm_ocean", 0x008bd3],
  ["minecraft:lukewarm_ocean", 0x0042b4],
  ["minecraft:deep_lukewarm_ocean", 0x002562],
  ["minecraft:cold_ocean", 0x333886],
  ["minecraft:deep_cold_ocean", 0x202046],
  ["minecraft:frozen_ocean", 0x7070d6],
  ["minecraft:deep_frozen_ocean", 0x404090],

  ["minecraft:lush_caves", 0x67ba39],
  ["minecraft:dripstone_caves", 0x956a56],
  ["minecraft:deep_dark", 0x0e3947],
  ["minecraft:sulfur_caves", 0xd5c536],
  ["minecraft:ice_caves", 0x76d5ed],
  ["minecraft:nether_wastes", 0xbf3b3b],
  ["minecraft:soul_sand_valley", 0x5e3830],
  ["minecraft:crimson_forest", 0xdd0808],
  ["minecraft:warped_forest", 0x49907b],
  ["minecraft:basalt_deltas", 0x403636],
  ["minecraft:the_end", 0x8080ff],
  ["minecraft:end_highlands", 0xe3dc99],
  ["minecraft:end_midlands", 0xb1a0d4],
  ["minecraft:end_barrens", 0x756595],
  ["minecraft:small_end_islands", 0x43375e],
  ["minecraft:the_void", 0x24232f],
]);

export function biomeColor(id: string) {
  const color = colors.get(id);
  if (color !== undefined) return color;

  // Use the full ID so custom biomes keep the same color across saves and zoom levels.
  let hash = 0x811c9dc5;
  for (let i = 0; i < id.length; i++) {
    hash = Math.imul(hash ^ id.charCodeAt(i), 0x01000193);
  }
  return 0x505050 + ((hash ^ (hash >>> 16)) & 0x7f7f7f);
}
