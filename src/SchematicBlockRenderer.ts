type Vector = readonly [number, number, number];
type Face = [normal: number, plane: number, u: number, v: number, width: number, height: number, material: number];
type RenderFace = [...Face, tileRepeat: number];

export type SchematicMesh = {
  dimensions: Vector;
  faces: Face[];
  halfFaces: Face[];
  textures: { pixels: number[]; modes: number[] };
  textureSource: { version: string; fallback: boolean } | null;
};

const faceSize = 8;
const tileSize = 16;

const vertexSource = `#version 300 es
layout(location = 0) in vec3 face;
layout(location = 1) in vec3 bounds;
layout(location = 2) in vec2 material;
uniform mat3 projection;
uniform vec3 center;
uniform float verticalOffset;
flat out float light;
flat out highp int layer;
out highp vec2 tileUv;

void main() {
  int axis = int(abs(face.x)) - 1;
  vec2 corner = vec2(float(gl_VertexID & 1), float(gl_VertexID >> 1));
  if (face.x < 0.0) corner = corner.yx;

  vec3 point = vec3(0.0);
  point[axis] = face.y;
  point[(axis + 1) % 3] = face.z + corner.x * bounds.y;
  point[(axis + 2) % 3] = bounds.x + corner.y * bounds.z;
  vec3 projected = projection * (point - center);
  gl_Position = vec4(projected.x, projected.y + verticalOffset, projected.z, 1.0);
  tileUv = corner * bounds.yz * material.y;
  layer = int(material.x);

  // Minecraft-style directional shading for full block faces.
  light = axis == 1 ? (face.x > 0.0 ? 1.0 : 0.5) : (axis == 0 ? 0.6 : 0.8);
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

function faceCenter([normal, plane, u, v, width, height]: RenderFace): [number, number, number] {
  const axis = Math.abs(normal) - 1;
  const center: [number, number, number] = [0, 0, 0];
  center[axis] = plane;
  center[(axis + 1) % 3] = u + width / 2;
  center[(axis + 2) % 3] = v + height / 2;
  return center;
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
    if (modes[face[6]] === 2) translucent.push({ face, center: faceCenter(face), depth: 0 });
    else solid.push(face);
  }
  for (const face of mesh.faces) addFace([...face, 1]);
  for (const [normal, plane, u, v, width, height, material] of mesh.halfFaces) {
    addFace([normal, plane / 2, u / 2, v / 2, width / 2, height / 2, material, 2]);
  }
  const solidFaces = new Float32Array(solid.length * faceSize);
  solid.forEach((face, index) => solidFaces.set(face, index * faceSize));
  const translucentFaces = new Float32Array(translucent.length * faceSize);
  gl.bindBuffer(gl.ARRAY_BUFFER, solidBuffer);
  gl.bufferData(gl.ARRAY_BUFFER, solidFaces, gl.STATIC_DRAW);
  gl.bindBuffer(gl.ARRAY_BUFFER, translucentBuffer);
  gl.bufferData(gl.ARRAY_BUFFER, translucentFaces.byteLength, gl.DYNAMIC_DRAW);

  function drawFaces(context: WebGL2RenderingContext, buffer: WebGLBuffer, count: number) {
    context.bindBuffer(context.ARRAY_BUFFER, buffer);
    for (const index of [0, 1, 2]) {
      context.enableVertexAttribArray(index);
      context.vertexAttribPointer(index, index === 2 ? 2 : 3, context.FLOAT, false, faceSize * 4, index * 12);
      context.vertexAttribDivisor(index, 1);
    }
    context.drawArraysInstanced(context.TRIANGLE_STRIP, 0, 4, count);
  }

  gl.useProgram(program);
  gl.uniform1i(gl.getUniformLocation(program, "textures"), 0);
  const projection = gl.getUniformLocation(program, "projection");
  const verticalOffset = gl.getUniformLocation(program, "verticalOffset");
  const [x, y, z] = mesh.dimensions;
  gl.uniform3f(gl.getUniformLocation(program, "center"), x / 2, y / 2, z / 2);
  gl.enable(gl.DEPTH_TEST);
  gl.enable(gl.CULL_FACE);
  gl.blendFuncSeparate(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA, gl.ONE, gl.ONE_MINUS_SRC_ALPHA);

  return {
    draw(matrix: number[], offset: number) {
      gl.viewport(0, 0, gl.drawingBufferWidth, gl.drawingBufferHeight);
      gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
      gl.uniformMatrix3fv(projection, false, matrix);
      gl.uniform1f(verticalOffset, offset);
      if (solid.length > 0) drawFaces(gl, solidBuffer, solid.length);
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
