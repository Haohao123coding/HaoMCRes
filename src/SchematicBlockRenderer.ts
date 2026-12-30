type Vector = readonly [number, number, number];
type Face = [normal: number, plane: number, u: number, v: number, width: number, height: number, material: number];
type ModelFace = {
  origin: Vector;
  u: Vector;
  v: Vector;
  material: number;
  light: number;
  bend?: number;
  uv?: "repeat" | "flowSurface" | "flowSide";
};
type RenderFace = [...Vector, ...Vector, ...Vector, material: number, light: number, uvMapping: number, bend: number];

export type SchematicEntity = {
  id: string;
  name: string | null;
  customName: string | null;
  item: string | null;
  region: string | null;
  position: Vector;
  yaw: number;
  pitch: number;
  passenger: boolean;
  modeled: boolean;
};

export type SchematicMesh = {
  dimensions: Vector;
  faces: Face[];
  halfFaces: Face[];
  modelFaces: ModelFace[];
  entities: SchematicEntity[];
  entityFaces: ModelFace[];
  skippedEntities: number;
  hasMissingTextures: boolean;
  textures: { pixels: number[]; modes: number[] };
  textureSource: { version: string; fallback: boolean } | null;
};

const faceSize = 13;
const tileSize = 16;
const uvMappings = { repeat: -3, flowSurface: -1, flowSide: -2 };

const vertexSource = `#version 300 es
layout(location = 0) in vec3 origin;
layout(location = 1) in vec3 edgeU;
layout(location = 2) in vec3 edgeV;
layout(location = 3) in vec3 material;
layout(location = 4) in float bend;
uniform mat3 projection;
uniform vec3 center;
uniform vec2 offset;
flat out float light;
flat out highp int layer;
out highp vec2 tileUv;

void main() {
  vec2 corner = vec2(float(gl_VertexID & 1), float(gl_VertexID >> 1));
  if (material.y < 0.0) corner = corner.yx;

  vec3 point = origin + corner.x * edgeU + corner.y * edgeV;
  point.y += corner.x * corner.y * bend;
  vec3 projected = projection * (point - center);
  gl_Position = vec4(projected.xy + offset, projected.z, 1.0);
  // A water face can coincide with a fence end or a trapdoor. Resolve
  // depth ties in favor of the solid face without separating water cells.
  if (material.z < 0.0) {
    float depthPerBlock = length(vec3(projection[0].z, projection[1].z, projection[2].z));
    gl_Position.z += max(0.0000005, 0.0002 * depthPerBlock);
  }
  // Keep clipped water faces in the original block's texture coordinates.
  if (material.z == ${uvMappings.repeat}.0) {
    tileUv = fract(origin.xz) + corner * vec2(edgeU.x, edgeV.z);
  } else if (material.z == ${uvMappings.flowSurface}.0) {
    vec2 span = vec2(edgeU.x, edgeV.z);
    vec2 slope = -(vec2(edgeU.y, edgeV.y) + vec2(0.5 * bend)) / span;
    vec2 downhill = dot(slope, slope) > 0.000001 ? normalize(slope) : vec2(0.0, 1.0);
    vec2 across = vec2(downhill.y, -downhill.x);
    vec2 centered = fract(origin.xz) + corner * span - 0.5;
    tileUv = 0.5 + 0.5 * vec2(dot(centered, across), dot(centered, downhill));
  } else if (material.z == ${uvMappings.flowSide}.0) {
    float along = fract(origin.x) + fract(origin.z) + corner.x * (edgeU.x + edgeU.z);
    tileUv = 0.5 * vec2(along, 1.0 - (point.y - floor(origin.y)));
  } else {
    tileUv = material.z == 0.0 ? corner : corner * vec2(length(edgeU), length(edgeV)) * material.z;
  }
  layer = int(material.x);
  light = abs(material.y);
}
`;

const fragmentSource = `#version 300 es
precision mediump float;
uniform sampler2D textures;
flat in float light;
flat in highp int layer;
in highp vec2 tileUv;
out vec4 color;
void main() {
  ivec2 pixel = ivec2(fract(tileUv) * ${tileSize}.0);
  vec4 texel = texelFetch(textures, ivec2(pixel.x + ${tileSize} * pixel.y, layer), 0);
  if (texel.a == 0.0) discard;
  color = vec4(texel.rgb * light, texel.a);
}
`;

function compileShader(gl: WebGL2RenderingContext, type: number, source: string) {
  const shader = gl.createShader(type);
  if (!shader) return null;
  gl.shaderSource(shader, source);
  gl.compileShader(shader);
  if (gl.getShaderParameter(shader, gl.COMPILE_STATUS)) return shader;
  gl.deleteShader(shader);
  return null;
}

function rectangle([normal, plane, u, v, width, height, material]: Face, subdivisions: number): RenderFace {
  const axis = Math.abs(normal) - 1;
  const uAxis = (axis + 1) % 3;
  const vAxis = (axis + 2) % 3;
  const origin: [number, number, number] = [0, 0, 0];
  const edgeU: [number, number, number] = [0, 0, 0];
  const edgeV: [number, number, number] = [0, 0, 0];
  origin[axis] = plane / subdivisions;
  origin[uAxis] = u / subdivisions;
  origin[vAxis] = v / subdivisions;
  edgeU[uAxis] = width / subdivisions;
  edgeV[vAxis] = height / subdivisions;
  const light = axis === 1 ? (normal > 0 ? 1 : 0.5) : (axis === 0 ? 0.6 : 0.8);
  return [...origin, ...edgeU, ...edgeV, material, light * Math.sign(normal), subdivisions, 0];
}

function faceCenter(face: RenderFace): Vector {
  const [x, y, z, ux, uy, uz, vx, vy, vz] = face;
  return [x + (ux + vx) / 2, y + (uy + vy) / 2 + face[12] / 4, z + (uz + vz) / 2];
}

export function createBlockRenderer(canvas: HTMLCanvasElement, mesh: SchematicMesh) {
  const gl = canvas.getContext("webgl2", { alpha: true, depth: true });
  if (!gl) return null;

  const program = gl.createProgram();
  const vertices = compileShader(gl, gl.VERTEX_SHADER, vertexSource);
  const fragments = compileShader(gl, gl.FRAGMENT_SHADER, fragmentSource);
  const solidBuffer = gl.createBuffer();
  const translucentBuffer = gl.createBuffer();
  const atlas = gl.createTexture();
  const dispose = () => {
    gl.deleteShader(vertices);
    gl.deleteShader(fragments);
    gl.deleteProgram(program);
    gl.deleteBuffer(solidBuffer);
    gl.deleteBuffer(translucentBuffer);
    gl.deleteTexture(atlas);
  };
  if (!program || !vertices || !fragments || !solidBuffer || !translucentBuffer || !atlas) {
    dispose();
    return null;
  }
  gl.attachShader(program, vertices);
  gl.attachShader(program, fragments);
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
    dispose();
    return null;
  }

  const { pixels, modes } = mesh.textures;
  const rgba = new Uint8Array(pixels.length * 4);
  for (const [index, pixel] of pixels.entries()) {
    const offset = index * 4;
    rgba[offset] = pixel >>> 24;
    rgba[offset + 1] = pixel >>> 16;
    rgba[offset + 2] = pixel >>> 8;
    rgba[offset + 3] = pixel;
  }
  // Flatten each tile into an atlas row so repeated faces cannot sample neighboring tiles.
  gl.bindTexture(gl.TEXTURE_2D, atlas);
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, tileSize * tileSize, modes.length, 0, gl.RGBA, gl.UNSIGNED_BYTE, rgba);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);

  const solid: RenderFace[] = [];
  const translucent: { face: RenderFace; center: Vector; depth: number }[] = [];
  function addFace(face: RenderFace) {
    if (modes[face[9]] === 2) translucent.push({ face, center: faceCenter(face), depth: 0 });
    else solid.push(face);
  }
  for (const face of mesh.faces) addFace(rectangle(face, 1));
  for (const face of mesh.halfFaces) addFace(rectangle(face, 2));
  const [x, y, z] = mesh.dimensions;
  const extent: [number, number, number] = [x, y, z];
  function modelFace({ origin, u, v, material, light, bend = 0, uv }: ModelFace): RenderFace {
    for (const axis of [0, 1, 2] as const) {
      const farCorner = u[axis] + v[axis] + (axis === 1 ? bend : 0);
      const min = origin[axis] + Math.min(0, u[axis], v[axis], farCorner);
      const max = origin[axis] + Math.max(0, u[axis], v[axis], farCorner);
      extent[axis] = Math.max(extent[axis], mesh.dimensions[axis] - 2 * min, 2 * max - mesh.dimensions[axis]);
    }
    return [...origin, ...u, ...v, material, light, uv ? uvMappings[uv] : 0, bend];
  }
  for (const face of mesh.modelFaces) addFace(modelFace(face));
  // Keep entity quads at the end of the opaque buffer. Hiding them only
  // changes the instance count, without rebuilding the block mesh or atlas.
  const blockCount = solid.length;
  for (const face of mesh.entityFaces) solid.push(modelFace(face));
  const solidFaces = new Float32Array(solid.length * faceSize);
  solid.forEach((face, index) => solidFaces.set(face, index * faceSize));
  const translucentFaces = new Float32Array(translucent.length * faceSize);
  gl.bindBuffer(gl.ARRAY_BUFFER, solidBuffer);
  gl.bufferData(gl.ARRAY_BUFFER, solidFaces, gl.STATIC_DRAW);
  gl.bindBuffer(gl.ARRAY_BUFFER, translucentBuffer);
  gl.bufferData(gl.ARRAY_BUFFER, translucentFaces.byteLength, gl.DYNAMIC_DRAW);

  function drawFaces(context: WebGL2RenderingContext, buffer: WebGLBuffer, count: number) {
    context.bindBuffer(context.ARRAY_BUFFER, buffer);
    for (const index of [0, 1, 2, 3, 4]) {
      context.enableVertexAttribArray(index);
      context.vertexAttribPointer(index, index === 4 ? 1 : 3, context.FLOAT, false, faceSize * 4, index * 12);
      context.vertexAttribDivisor(index, 1);
    }
    context.drawArraysInstanced(context.TRIANGLE_STRIP, 0, 4, count);
  }

  gl.useProgram(program);
  gl.uniform1i(gl.getUniformLocation(program, "textures"), 0);
  const projection = gl.getUniformLocation(program, "projection");
  const offset = gl.getUniformLocation(program, "offset");
  gl.uniform3f(gl.getUniformLocation(program, "center"), x / 2, y / 2, z / 2);
  gl.enable(gl.DEPTH_TEST);
  gl.enable(gl.CULL_FACE);
  gl.blendFuncSeparate(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA, gl.ONE, gl.ONE_MINUS_SRC_ALPHA);

  return {
    extent,
    draw(matrix: number[], offsetX: number, offsetY: number, showEntities: boolean) {
      gl.viewport(0, 0, gl.drawingBufferWidth, gl.drawingBufferHeight);
      gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
      gl.uniformMatrix3fv(projection, false, matrix);
      gl.uniform2f(offset, offsetX, offsetY);
      const count = showEntities ? solid.length : blockCount;
      if (count > 0) drawFaces(gl, solidBuffer, count);
      if (translucent.length === 0) return;

      for (const part of translucent) {
        const [x, y, z] = part.center;
        part.depth = x * matrix[2] + y * matrix[5] + z * matrix[8];
      }
      translucent.sort((a, b) => b.depth - a.depth);
      translucent.forEach(({ face }, index) => translucentFaces.set(face, index * faceSize));
      gl.bindBuffer(gl.ARRAY_BUFFER, translucentBuffer);
      gl.bufferSubData(gl.ARRAY_BUFFER, 0, translucentFaces);
      gl.enable(gl.BLEND);
      gl.depthMask(false);
      drawFaces(gl, translucentBuffer, translucent.length);
      gl.depthMask(true);
      gl.disable(gl.BLEND);
    },
    dispose,
  };
}
