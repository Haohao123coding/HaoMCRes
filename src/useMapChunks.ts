import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";

export type MapChunk = { x: number; z: number; key: string };
export type MapChunkSurface = { biomes: (string | null)[]; colors: (number | null)[] };
export type MapChunkResult = MapChunkSurface | null | "error";
export const chunkSide = 16;

const concurrentReads = 3;
const maxCachedChunks = 1024;

export function useMapChunks(
  instancePath: string,
  saveFolder: string,
  open: boolean,
  visible: MapChunk[],
  clientJarPath: string | null | undefined,
) {
  const cache = useRef(new Map<string, MapChunkResult>());
  const pending = useRef(new Map<string, Promise<MapChunkResult>>());
  const [chunks, setChunks] = useState<ReadonlyMap<string, MapChunkResult>>(() => new Map());

  useEffect(() => {
    const cached = cache.current;
    const requests = pending.current;
    if (!open) {
      for (const [key, data] of cached) {
        if (data === null || data === "error") cached.delete(key);
      }
      return;
    }
    if (clientJarPath === undefined) return;

    let active = true;
    const timer = window.setTimeout(() => {
      const visibleKeys = new Set(visible.map((chunk) => chunk.key));
      const cacheLimit = Math.max(visible.length, maxCachedChunks);
      for (const [key, data] of cached) {
        if (!visibleKeys.has(key) && (data === null || data === "error" || cached.size > cacheLimit)) {
          cached.delete(key);
        }
      }
      const queue = visible.filter((chunk) => !cached.has(chunk.key));
      setChunks(new Map(cached));
      let next = 0;

      async function loadVisibleChunks() {
        while (active && next < queue.length) {
          if (requests.size >= concurrentReads) {
            await Promise.race(requests.values());
            continue;
          }

          const chunk = queue[next++];
          if (cached.has(chunk.key)) {
            setChunks(new Map(cached));
            continue;
          }
          let request = requests.get(chunk.key);
          if (!request) {
            request = invoke<MapChunkSurface | null>("read_map_surface", {
              instancePath,
              saveFolder,
              chunkX: chunk.x,
              chunkZ: chunk.z,
              clientJarPath,
            }).then((data) => {
              // Keep successful reads even if the viewport moved before they finished.
              if (data) cached.set(chunk.key, data);
              return data;
            }).catch(() => "error" as const).finally(() => {
              requests.delete(chunk.key);
            });
            requests.set(chunk.key, request);
          }

          const data = await request;
          if (!active) return;
          cached.set(chunk.key, data);
          setChunks(new Map(cached));
        }
      }

      for (let worker = 0; worker < Math.min(concurrentReads, queue.length); worker++) {
        void loadVisibleChunks();
      }
    }, 40);

    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [instancePath, saveFolder, open, visible, clientJarPath]);

  return chunks;
}
