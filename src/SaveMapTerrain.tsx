import { useLayoutEffect, useMemo, useRef } from "react";
import { biomeColor } from "./mapBiomeColors";
import { type MapChunkResult, type MapChunkSurface } from "./useMapChunks";

export type MapDisplayMode = "blocks" | "height" | "biomes" | "prediction";
export type HeightRange = { min: number; max: number };
export type TerrainSlopeMode = 0 | 1 | 2;

const heightColorSteps = 1024;
// Sweep the hue from red (0°) to violet (270°) once for all tiles.
const heightColors = Array.from({ length: heightColorSteps + 1 }, (_, step) => {
  const hue = 270 * step / heightColorSteps;
  const rising = 255 * (hue % 60) / 60;
  if (hue < 60) return [255, rising, 0];
  if (hue < 120) return [255 - rising, 255, 0];
  if (hue < 180) return [0, 255, rising];
  if (hue < 240) return [0, 255 - rising, 255];
  return [rising, 0, 255];
});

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

function tileImage(surface: MapChunkSurface, displayMode: MapDisplayMode, heightRange: HeightRange, slopeMode: TerrainSlopeMode) {
  const samples = displayMode === "biomes" || displayMode === "prediction" ? surface.biomes
    : displayMode === "height" ? surface.surfaceHeights : surface.colors;
  const waterLayer = displayMode === "blocks" ? surface.water : undefined;
  if (!waterLayer && samples.every((sample) => sample === null)) return null;
  const sampleSide = Math.sqrt(samples.length);
  const image = document.createElement("canvas");
  image.width = image.height = sampleSide;
  const tileContext = image.getContext("2d");
  if (!tileContext) return null;
  const pixels = tileContext.createImageData(sampleSide, sampleSide);
  samples.forEach((sample, column) => {
    const water = waterLayer?.[column];
    if (sample === null && !water) return;
    const offset = column * 4;
    const brightness = slopeMode === 0 ? 1 : terrainBrightness(
      surface.northHeightDeltas[column],
      slopeMode === 2 ? surface.northwestHeightDeltas[column] : undefined,
    );
    pixels.data[offset + 3] = 255;
    if (typeof sample === "string") {
      const color = biomeColor(sample);
      pixels.data[offset] = (color >> 16) * brightness;
      pixels.data[offset + 1] = ((color >> 8) & 0xff) * brightness;
      pixels.data[offset + 2] = (color & 0xff) * brightness;
      return;
    }
    if (displayMode === "height" && sample !== null) {
      const fraction = (sample - heightRange.min) / (heightRange.max - heightRange.min);
      const rgb = heightColors[Math.round(Math.max(0, Math.min(1, fraction)) * heightColorSteps)];
      // Keep the hue stable when slope lighting would clip a saturated channel.
      const shade = Math.min(1, brightness);
      for (let channel = 0; channel < 3; channel++) {
        pixels.data[offset + channel] = rgb[channel] * shade;
      }
      return;
    }

    const transmission = water && sample !== null ? 0.84 ** (water.depth - 1) : 0;
    const groundWeight = water ? 0.42 * transmission : 1;
    const waterBrightness = 0.58 + 0.24 * transmission;
    const groundColor = sample ?? 0;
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
  });
  tileContext.putImageData(pixels, 0, 0);
  return image;
}

type TerrainBuffer = {
  image: HTMLCanvasElement;
  left: number;
  top: number;
  scale: number;
  images: WeakMap<MapChunkSurface, HTMLCanvasElement | null>;
  showSlimeChunks: boolean;
  painted: Map<string, MapChunkSurface>;
  chunks: ReadonlyMap<string, MapChunkResult>;
  viewLeft: number;
  viewTop: number;
};

export default function SaveMapTerrain({
  width, height, blockSize, tileSide, worldX, worldZ, chunks, displayMode, heightRange, showSlimeChunks, slopeMode,
}: {
  width: number;
  height: number;
  blockSize: number;
  tileSide: number;
  worldX: number;
  worldZ: number;
  chunks: ReadonlyMap<string, MapChunkResult>;
  displayMode: MapDisplayMode;
  heightRange: HeightRange;
  showSlimeChunks: boolean;
  slopeMode: TerrainSlopeMode;
}) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const images = useMemo<TerrainBuffer["images"]>(() => new WeakMap(), [displayMode, heightRange, slopeMode]);
  const pixelRatio = window.devicePixelRatio;

  const bufferRef = useRef<TerrainBuffer | null>(null);

  useLayoutEffect(() => {
    const target = canvas.current;
    const context = target?.getContext("2d");
    if (!target || !context || !target.width || !target.height) return;

    // Anchor tile edges in device pixels so adjacent tiles always meet at fractional zoom.
    const scale = blockSize * pixelRatio;
    const tileSize = tileSide * scale;
    const viewLeft = Math.round(worldX * scale - target.width / 2);
    const viewTop = Math.round(worldZ * scale - target.height / 2);
    const padding = Math.ceil(64 * pixelRatio);
    const bufferWidth = target.width + 2 * padding;
    const bufferHeight = target.height + 2 * padding;
    const previous = bufferRef.current;
    const compatible = previous && previous.scale === scale && previous.images === images
      && previous.showSlimeChunks === showSlimeChunks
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
        image, left: viewLeft - padding, top: viewTop - padding, scale, images, showSlimeChunks,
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
      const border = scale; // One block in device pixels.
      if (showSlimeChunks) {
        layer.fillStyle = "rgba(64, 255, 64, 0.38)";
        layer.strokeStyle = "rgba(0, 95, 30, 0.5)";
        layer.lineWidth = border;
      }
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
            if (!images.has(surface)) images.set(surface, tileImage(surface, displayMode, heightRange, slopeMode));
            const image = images.get(surface);
            if (image) layer.drawImage(image, dx, dy, w, h);
            if (showSlimeChunks && surface.slimeChunk) {
              // Keep the fill out of the border so the two opacities don't stack.
              layer.fillRect(dx + border, dy + border, w - 2 * border, h - 2 * border);
              layer.strokeRect(dx + border / 2, dy + border / 2, w - border, h - border);
            }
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
  }, [width, height, pixelRatio, blockSize, tileSide, worldX, worldZ, chunks, displayMode, heightRange, showSlimeChunks, slopeMode, images]);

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
