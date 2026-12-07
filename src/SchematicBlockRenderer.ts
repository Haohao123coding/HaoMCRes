type Vector = readonly [number, number, number];

export type SchematicMesh = {
  dimensions: Vector;
  faces: [normal: number, plane: number, u: number, v: number, width: number, height: number][];
};

const vertexSource = `#version 300 es
layout(location = 0) in vec3 face;
layout(location = 1) in vec3 bounds;
uniform mat3 projection;
uniform vec3 center;
uniform float verticalOffset;
flat out float light;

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

  // Minecraft-style directional shading for full block faces.
  light = axis == 1 ? (face.x > 0.0 ? 1.0 : 0.5) : (axis == 0 ? 0.6 : 0.8);
}
`;

const fragmentSource = `#version 300 es
precision mediump float;
flat in float light;
out vec4 color;
void main() {
  const vec3 textureColor = vec3(1.0); // #ffffff
  color = vec4(textureColor * light, 1.0);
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

export function createBlockRenderer(canvas: HTMLCanvasElement, mesh: SchematicMesh) {
  const gl = canvas.getContext("webgl2", { alpha: true, depth: true });
  if (!gl) return null;

  const program = gl.createProgram();
  const vertices = compileShader(gl, gl.VERTEX_SHADER, vertexSource);
  const fragments = compileShader(gl, gl.FRAGMENT_SHADER, fragmentSource);
  const buffer = gl.createBuffer();
  const dispose = () => {
    gl.deleteShader(vertices);
    gl.deleteShader(fragments);
    gl.deleteProgram(program);
    gl.deleteBuffer(buffer);
  };
  if (!program || !vertices || !fragments || !buffer) {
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

  const faces = new Float32Array(mesh.faces.length * 6);
  mesh.faces.forEach((face, index) => faces.set(face, index * 6));
  gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
  gl.bufferData(gl.ARRAY_BUFFER, faces, gl.STATIC_DRAW);
  for (const index of [0, 1]) {
    gl.enableVertexAttribArray(index);
    gl.vertexAttribPointer(index, 3, gl.FLOAT, false, 24, index * 12);
    gl.vertexAttribDivisor(index, 1);
  }
  gl.useProgram(program);
  const projection = gl.getUniformLocation(program, "projection");
  const verticalOffset = gl.getUniformLocation(program, "verticalOffset");
  const [x, y, z] = mesh.dimensions;
  gl.uniform3f(gl.getUniformLocation(program, "center"), x / 2, y / 2, z / 2);
  gl.enable(gl.DEPTH_TEST);
  gl.enable(gl.CULL_FACE);

  return {
    draw(matrix: number[], offset: number) {
      gl.viewport(0, 0, gl.drawingBufferWidth, gl.drawingBufferHeight);
      gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
      gl.uniformMatrix3fv(projection, false, matrix);
      gl.uniform1f(verticalOffset, offset);
      gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, mesh.faces.length);
    },
    dispose,
  };
}
