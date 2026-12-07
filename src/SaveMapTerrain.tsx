import { useLayoutEffect, useMemo, useRef } from "react";
import { chunkSide, type MapChunk, type MapChunkResult, type MapChunkSurface } from "./useMapChunks";

export type TerrainSlopeMode = 0 | 1 | 2;

function terrainBrightness(north: number, northwest?: number) {
  // Xaero's slope lighting with neutral white scene light for the offline map.
  const ambient = 0.5 + 0.2;
  const direct = 2 / 3;
  if (north < 0) return ambient;
  const lateral = northwest === undefined ? 0 : north - northwest;
  if (north === 1 && lateral === 0) return ambient + direct;

  const light = (1 + north) / Math.sqrt(2 * (1 + north * north + lateral * lateral));
  return ambient + (Math.ceil(light * 10) / 10) * direct * 0.88388;
}

export default function SaveMapTerrain({ width, height, blockSize, worldX, worldZ, visible, chunks, slopeMode }: {
  width: number;
  height: number;
  blockSize: number;
  worldX: number;
  worldZ: number;
  visible: MapChunk[];
  chunks: ReadonlyMap<string, MapChunkResult>;
  slopeMode: TerrainSlopeMode;
}) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const images = useMemo(() => new WeakMap<MapChunkSurface, HTMLCanvasElement | null>(), [slopeMode]);
  const pixelRatio = window.devicePixelRatio;

  useLayoutEffect(() => {
    const target = canvas.current;
    const context = target?.getContext("2d");
    if (!target || !context || !width || !height) return;

    context.setTransform(target.width / width, 0, 0, target.height / height, 0, 0);
    context.clearRect(0, 0, width, height);
    context.imageSmoothingEnabled = false;
    const tileSize = chunkSide * blockSize;

    for (const tile of visible) {
      const surface = chunks.get(tile.key);
      if (!surface || surface === "error") continue;

      let image = images.get(surface);
      if (image === undefined) {
        if (surface.colors.every((color) => color === null)) {
          images.set(surface, null);
          continue;
        }
        const sampleSide = Math.sqrt(surface.colors.length);
        image = document.createElement("canvas");
        image.width = image.height = sampleSide;
        const tileContext = image.getContext("2d");
        if (!tileContext) continue;
        const pixels = tileContext.createImageData(sampleSide, sampleSide);
        surface.colors.forEach((color, column) => {
          if (color === null) return;
          const offset = column * 4;
          const brightness = slopeMode === 0 ? 1 : terrainBrightness(
            surface.northHeightDeltas[column],
            slopeMode === 2 ? surface.northwestHeightDeltas[column] : undefined,
          );
          pixels.data[offset] = (color >> 16) * brightness;
          pixels.data[offset + 1] = ((color >> 8) & 0xff) * brightness;
          pixels.data[offset + 2] = (color & 0xff) * brightness;
          pixels.data[offset + 3] = 255;
        });
        tileContext.putImageData(pixels, 0, 0);
        images.set(surface, image);
      }
      if (!image) continue;

      const left = width / 2 + (tile.x * chunkSide - worldX) * blockSize;
      const top = height / 2 + (tile.z * chunkSide - worldZ) * blockSize;
      context.drawImage(image, left, top, tileSize, tileSize);
    }
  }, [width, height, pixelRatio, blockSize, worldX, worldZ, visible, chunks, slopeMode, images]);

  return (
    <canvas
      ref={canvas}
      className="save-map-terrain"
      width={Math.round(width * pixelRatio)}
      height={Math.round(height * pixelRatio)}
      aria-hidden="true"
    />
  );
}
