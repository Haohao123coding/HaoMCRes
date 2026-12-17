import { useLayoutEffect, useMemo, useRef } from "react";
import { chunkSide, type MapChunkResult, type MapChunkSurface } from "./useMapChunks";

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

function tileImage(surface: MapChunkSurface, slopeMode: TerrainSlopeMode) {
  if (!surface.water && surface.colors.every((color) => color === null)) return null;
  const sampleSide = Math.sqrt(surface.colors.length);
  const image = document.createElement("canvas");
  image.width = image.height = sampleSide;
  const tileContext = image.getContext("2d");
  if (!tileContext) return null;
  const pixels = tileContext.createImageData(sampleSide, sampleSide);
  surface.colors.forEach((color, column) => {
    const water = surface.water?.[column];
    if (color === null && !water) return;
    const offset = column * 4;
    const brightness = slopeMode === 0 ? 1 : terrainBrightness(
      surface.northHeightDeltas[column],
      slopeMode === 2 ? surface.northwestHeightDeltas[column] : undefined,
    );
    const transmission = water && color !== null ? 0.84 ** (water.depth - 1) : 0;
    const groundWeight = water ? 0.42 * transmission : 1;
    const waterBrightness = 0.58 + 0.24 * transmission;
    const groundColor = color ?? 0;
    const waterColor = water?.color ?? 0;
    const plant = water?.plant;
    const plantWeight = plant ? 0.45 * 0.96 ** (plant.depth - 1) : 0;
    // Light fades with depth faster than the plant's outline does.
    const plantBrightness = plant ? 0.46 + 0.89 * 0.88 ** (plant.depth - 1) : 1;
    const plantColor = plant?.color ?? 0;
    for (let channel = 0; channel < 3; channel++) {
      const shift = (2 - channel) * 8;
      const ground = ((groundColor >> shift) & 0xff) * brightness;
      const tint = (waterColor >> shift) & 0xff;
      // Filter the shaded floor through the water so shallow terrain stays water-colored.
      const filteredGround = Math.min(ground, 255) * (water ? 0.5 + tint / 510 : 1);
      const surfaceColor = filteredGround * groundWeight
        + tint * waterBrightness * (1 - groundWeight);
      const litPlant = Math.min(((plantColor >> shift) & 0xff) * plantBrightness, 255);
      const filteredPlant = litPlant * (0.5 + tint / 510);
      pixels.data[offset + channel] = surfaceColor * (1 - plantWeight) + filteredPlant * plantWeight;
    }
    pixels.data[offset + 3] = 255;
  });
  tileContext.putImageData(pixels, 0, 0);
  return image;
}

type TerrainBuffer = {
  image: HTMLCanvasElement;
  left: number;
  top: number;
  scale: number;
  slopeMode: TerrainSlopeMode;
  painted: Map<string, MapChunkSurface>;
  chunks: ReadonlyMap<string, MapChunkResult>;
  viewLeft: number;
  viewTop: number;
};

export default function SaveMapTerrain({ width, height, blockSize, worldX, worldZ, chunks, slopeMode }: {
  width: number;
  height: number;
  blockSize: number;
  worldX: number;
  worldZ: number;
  chunks: ReadonlyMap<string, MapChunkResult>;
  slopeMode: TerrainSlopeMode;
}) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const images = useMemo(() => new WeakMap<MapChunkSurface, HTMLCanvasElement | null>(), [slopeMode]);
  const pixelRatio = window.devicePixelRatio;

  const bufferRef = useRef<TerrainBuffer | null>(null);

  useLayoutEffect(() => {
    const target = canvas.current;
    const context = target?.getContext("2d");
    if (!target || !context || !target.width || !target.height) return;

    // Anchor tile edges in device pixels so adjacent tiles always meet at fractional zoom.
    const scale = blockSize * pixelRatio;
    const tileSize = chunkSide * scale;
    const viewLeft = Math.round(worldX * scale - target.width / 2);
    const viewTop = Math.round(worldZ * scale - target.height / 2);
    const padding = Math.ceil(64 * pixelRatio);
    const bufferWidth = target.width + 2 * padding;
    const bufferHeight = target.height + 2 * padding;
    const previous = bufferRef.current;
    const compatible = previous && previous.scale === scale && previous.slopeMode === slopeMode
      && previous.image.width === bufferWidth && previous.image.height === bufferHeight;
    const fits = compatible && viewLeft >= previous.left && viewTop >= previous.top
      && viewLeft + target.width <= previous.left + bufferWidth
      && viewTop + target.height <= previous.top + bufferHeight;
    let buffer = previous;
    if (!fits || !buffer) {
      const image = document.createElement("canvas");
      image.width = bufferWidth;
      image.height = bufferHeight;
      buffer = {
        image, left: viewLeft - padding, top: viewTop - padding, scale, slopeMode,
        painted: new Map(), chunks, viewLeft, viewTop,
      };
      if (compatible) {
        image.getContext("2d")?.drawImage(previous.image, previous.left - buffer.left, previous.top - buffer.top);
      }
      bufferRef.current = buffer;
    }
    const moved = !fits || viewLeft !== buffer.viewLeft || viewTop !== buffer.viewTop;
    if (!fits || chunks !== buffer.chunks) {
      const layer = buffer.image.getContext("2d");
      if (!layer) return;
      layer.imageSmoothingEnabled = false;
      const oldPaint = compatible ? previous.painted : undefined;
      for (let z = Math.floor(buffer.top / tileSize); z < Math.ceil((buffer.top + bufferHeight) / tileSize); z++) {
        for (let x = Math.floor(buffer.left / tileSize); x < Math.ceil((buffer.left + bufferWidth) / tileSize); x++) {
          const key = `${x},${z}`;
          const result = chunks.get(key);
          const surface = result && result !== "error" ? result : undefined;
          const old = oldPaint?.get(key);
          if (!surface && !old) continue;

          const left = Math.round(x * tileSize);
          const top = Math.round(z * tileSize);
          const right = Math.round((x + 1) * tileSize);
          const bottom = Math.round((z + 1) * tileSize);
          if (old === surface && (fits || (compatible && left >= previous.left && top >= previous.top
            && right <= previous.left + bufferWidth && bottom <= previous.top + bufferHeight))) {
            if (!fits && surface) buffer.painted.set(key, surface);
            continue;
          }

          const dx = left - buffer.left;
          const dy = top - buffer.top;
          const w = right - left;
          const h = bottom - top;
          layer.clearRect(dx, dy, w, h);
          if (surface) {
            if (!images.has(surface)) images.set(surface, tileImage(surface, slopeMode));
            const image = images.get(surface);
            if (image) layer.drawImage(image, dx, dy, w, h);
            buffer.painted.set(key, surface);
          } else {
            buffer.painted.delete(key);
          }
          if (!moved) {
            context.clearRect(left - viewLeft, top - viewTop, w, h);
            context.drawImage(buffer.image, dx, dy, w, h, left - viewLeft, top - viewTop, w, h);
          }
        }
      }
    }
    if (moved) {
      context.clearRect(0, 0, target.width, target.height);
      context.drawImage(buffer.image, buffer.left - viewLeft, buffer.top - viewTop);
    }
    buffer.viewLeft = viewLeft;
    buffer.viewTop = viewTop;
    buffer.chunks = chunks;
  }, [width, height, pixelRatio, blockSize, worldX, worldZ, chunks, slopeMode, images]);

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
