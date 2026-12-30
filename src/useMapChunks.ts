import { invoke } from "@tauri-apps/api/core";
import { useEffect, useMemo, useRef, useState } from "react";

export type MapChunk = { x: number; z: number; key: string };
export type MapChunkSurface = {
  slimeChunk: boolean | null;
  biomes: (string | null)[];
  colors: (number | null)[];
  surfaceHeights: (number | null)[];
  northHeightDeltas: number[];
  northwestHeightDeltas: number[];
  water?: ({ color: number; depth: number; plant?: { color: number; depth: number } } | null)[];
};
export type MapChunkResult = MapChunkSurface | null | "error";
type MapChunkResponse = { Ok: MapChunkSurface | null } | { Err: string };
export const chunkSide = 16;
export const predictionSamples = 64;
type Prediction = { seed: string; version: string; y: number | null; scale: number };
type PredictionResponse = { palette: string[]; tiles: number[][] };

async function predictTiles(prediction: Prediction, dimension: string, tiles: number[][]): Promise<MapChunkResponse[]> {
  const result = await invoke<PredictionResponse>("predict_biomes", { ...prediction, dimension, tiles });
  return result.tiles.map(tile => ({
    Ok: {
      biomes: tile.map(index => result.palette[index]),
      slimeChunk: null, colors: [], surfaceHeights: [], northHeightDeltas: [], northwestHeightDeltas: [],
    },
  }));
}

const concurrentBatches = 3;
const detailedCacheLimit = 2048;
const overviewCacheLimit = 16384;
const emptyChunks: ReadonlyMap<string, MapChunkResult> = new Map();
type ChunkLevel = {
  cache: Map<string, MapChunkSurface>;
  pending: Set<string>;
};
type ChunkScope = {
  detailed: ChunkLevel;
  overview: ChunkLevel;
  unavailable: Map<string, null | "error">;
};

function createChunkScope(): ChunkScope {
  return {
    detailed: { cache: new Map(), pending: new Set() },
    overview: { cache: new Map(), pending: new Set() },
    unavailable: new Map(),
  };
}

function retainRecentChunks<T>(cache: Map<string, T>, visibleKeys: Set<string>, limit: number) {
  if (cache.size <= limit) return;
  for (const key of cache.keys()) {
    if (!visibleKeys.has(key)) cache.delete(key);
    if (cache.size <= limit) break;
  }
}

export function useMapChunks(
  instancePath: string,
  saveFolder: string,
  dimension: string,
  sampleStep: number,
  open: boolean,
  visible: MapChunk[],
  clientJarPath: string | null | undefined,
  biomeY: number | null,
  prediction: Prediction | null,
) {
  // Keep the surface cache when viewing a slice, but only retain one fixed Y.
  const surfaceScope = useMemo(createChunkScope, [instancePath, saveFolder, dimension, clientJarPath]);
  const sliceScope = useMemo(() => biomeY === null ? surfaceScope : createChunkScope(), [surfaceScope, biomeY]);
  const predictionScope = useMemo(createChunkScope, [prediction, dimension]);
  const scope = prediction ? predictionScope : sliceScope;
  const inFlight = useRef(new Set<Promise<void>>());
  const [snapshot, setSnapshot] = useState<{ scope: ChunkScope; chunks: ReadonlyMap<string, MapChunkResult> }>();

  useEffect(() => {
    const { detailed, overview, unavailable } = scope;
    const useOverview = sampleStep > 1;
    const { cache, pending } = useOverview ? overview : detailed;
    const batches = inFlight.current;
    if (!open) {
      unavailable.clear();
      return;
    }
    if (!prediction && clientJarPath === undefined) return;

    let active = true;
    const timer = window.setTimeout(async () => {
      const visibleKeys = new Set(visible.map((chunk) => chunk.key));
      for (const entries of [detailed.cache, overview.cache]) {
        for (const { key } of visible) {
          const surface = entries.get(key);
          if (!surface) continue;
          entries.delete(key);
          entries.set(key, surface);
        }
      }
      const queue = visible.filter(({ key }) =>
        !cache.has(key) && !pending.has(key) && !unavailable.has(key)
        && (!useOverview || (!detailed.cache.has(key) && !detailed.pending.has(key)))
      );
      const batchSize = prediction ? 4 : sampleStep === 1 ? 16 : 48;
      let next = 0;

      function publish() {
        retainRecentChunks(detailed.cache, visibleKeys, detailedCacheLimit);
        retainRecentChunks(overview.cache, visibleKeys, prediction ? 256 : overviewCacheLimit);
        retainRecentChunks(unavailable, visibleKeys, overviewCacheLimit);
        const chunks = new Map<string, MapChunkResult>(unavailable);
        for (const [key, surface] of overview.cache) chunks.set(key, surface);
        for (const [key, surface] of detailed.cache) chunks.set(key, surface);
        setSnapshot({ scope, chunks });
      }

      function loadBatch(batch: MapChunk[]) {
        for (const tile of batch) pending.add(tile.key);
        const chunks = batch.map(({ x, z }) => [x, z]);
        const load = prediction ? predictTiles(prediction, dimension, chunks) : invoke<MapChunkResponse[]>("read_map_surfaces", {
          instancePath,
          saveFolder,
          dimension,
          chunks,
          sampleStep,
          biomeY,
          clientJarPath: biomeY === null ? clientJarPath : null,
        });
        const request = load.then((results) => {
          batch.forEach(({ key }, index) => {
            const result = results[index];
            const surface = result && "Ok" in result ? result.Ok : "error";
            if (surface && surface !== "error") {
              unavailable.delete(key);
              cache.set(key, surface);
            } else {
              unavailable.set(key, surface);
            }
          });
        }).catch(() => {
          for (const { key } of batch) unavailable.set(key, "error");
        }).finally(() => {
          batches.delete(request);
          for (const { key } of batch) pending.delete(key);
        });
        batches.add(request);
      }

      publish();
      while (active) {
        while (batches.size < concurrentBatches && next < queue.length) {
          loadBatch(queue.slice(next, next + batchSize));
          next += batchSize;
        }
        if (batches.size === 0) break;
        await Promise.race(batches);
        if (active) publish();
      }
    }, 40);

    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [scope, instancePath, saveFolder, dimension, sampleStep, open, visible, clientJarPath, biomeY, prediction]);

  return snapshot?.scope === scope ? snapshot.chunks : emptyChunks;
}
