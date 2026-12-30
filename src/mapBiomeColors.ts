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
  ["minecraft:dappled_forest", 0x9a3f35],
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

// The standalone predictor works even when there are no installed language files.
const predictionNames: Record<string, string> = {
  plains: "平原", sunflower_plains: "向日葵平原", meadow: "草甸", forest: "森林",
  flower_forest: "繁花森林", birch_forest: "桦木森林", old_growth_birch_forest: "原始桦木森林",
  dark_forest: "黑森林", pale_garden: "苍白之园", cherry_grove: "樱花树林",
  taiga: "针叶林", snowy_taiga: "积雪针叶林", old_growth_pine_taiga: "原始松木针叶林",
  old_growth_spruce_taiga: "原始云杉针叶林", jungle: "丛林", sparse_jungle: "稀疏丛林",
  bamboo_jungle: "竹林", swamp: "沼泽", mangrove_swamp: "红树林沼泽", mushroom_fields: "蘑菇岛",
  desert: "沙漠", savanna: "热带草原", savanna_plateau: "热带高原", windswept_savanna: "风袭热带草原",
  badlands: "恶地", eroded_badlands: "风蚀恶地", wooded_badlands: "疏林恶地",
  windswept_hills: "风袭丘陵", windswept_gravelly_hills: "风袭沙砾丘陵", windswept_forest: "风袭森林",
  stony_peaks: "裸岩山峰", jagged_peaks: "尖峭山峰", frozen_peaks: "冰封山峰", grove: "雪林",
  snowy_slopes: "积雪山坡", snowy_plains: "积雪平原", ice_spikes: "冰刺之地", beach: "沙滩",
  snowy_beach: "积雪沙滩", stony_shore: "石岸", river: "河流", frozen_river: "冻河",
  ocean: "海洋", deep_ocean: "深海", warm_ocean: "暖水海洋", lukewarm_ocean: "温水海洋",
  deep_lukewarm_ocean: "温水深海", cold_ocean: "冷水海洋", deep_cold_ocean: "冷水深海",
  frozen_ocean: "冻洋", deep_frozen_ocean: "冰冻深海", lush_caves: "繁茂洞穴",
  dripstone_caves: "溶洞", deep_dark: "深暗之域", nether_wastes: "下界荒地",
  soul_sand_valley: "灵魂沙峡谷", crimson_forest: "绯红森林", warped_forest: "诡异森林",
  basalt_deltas: "玄武岩三角洲", the_end: "末地", end_highlands: "末地高地", end_midlands: "末地内陆",
  end_barrens: "末地荒地", small_end_islands: "末地小型岛屿", sulfur_caves: "硫磺洞穴",
  dappled_forest: "斑驳森林", ice_caves: "冰洞",
};

export function predictedBiomeName(id: string) {
  return predictionNames[id.replace(/^minecraft:/, "")] ?? id;
}
