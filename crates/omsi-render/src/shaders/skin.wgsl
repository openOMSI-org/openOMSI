// Linear blend skinning for a human's mesh, on the GPU: `HumanMesh::skin`'s influences
// applied to the mesh's rest vertices, written into the vertex buffer the passes draw from
// (see `Renderer::pose_skinned_mesh`). The CPU used to deform every vertex and upload the
// whole mesh each frame - 4.4 MB of host->GPU traffic a frame with a dozen people in sight.
//
// The buffers are plain arrays of the bytes the renderer uses: a vertex is the eight f32 of
// `Vertex` (position, normal, uv), an influence is the four bone slots and the four weights
// (bit-cast f32), and a bone is its 4x4 matrix in the mesh's frame.

struct Bone {
    m: mat4x4<f32>,
};

@group(0) @binding(0) var<storage, read> rest: array<f32>;
@group(0) @binding(1) var<storage, read> influences: array<u32>;
@group(0) @binding(2) var<storage, read> bones: array<Bone>;
@group(0) @binding(3) var<storage, read_write> posed: array<f32>;

@compute @workgroup_size(64)
fn skin_vertices(@builtin(global_invocation_id) id: vec3<u32>) {
    let v = id.x;
    if (v >= arrayLength(&rest) / 8u) {
        return;
    }
    let at = v * 8u;
    let p = vec3<f32>(rest[at], rest[at + 1u], rest[at + 2u]);
    let n = vec3<f32>(rest[at + 3u], rest[at + 4u], rest[at + 5u]);
    let iw = v * 8u;
    let slot = vec4<u32>(influences[iw], influences[iw + 1u], influences[iw + 2u], influences[iw + 3u]);
    let weight = vec4<f32>(
        bitcast<f32>(influences[iw + 4u]),
        bitcast<f32>(influences[iw + 5u]),
        bitcast<f32>(influences[iw + 6u]),
        bitcast<f32>(influences[iw + 7u]),
    );
    // the sums `omsi_sim::human::skin` makes: a weighted matrix and translation
    var m = mat3x3<f32>(vec3<f32>(0.0), vec3<f32>(0.0), vec3<f32>(0.0));
    var t = vec3<f32>(0.0);
    for (var k = 0u; k < 4u; k = k + 1u) {
        let b = bones[slot[k]].m;
        m = m + mat3x3<f32>(b[0].xyz, b[1].xyz, b[2].xyz) * weight[k];
        t = t + b[3].xyz * weight[k];
    }
    let pos = m * p + t;
    var normal = m * n;
    let len = length(normal);
    normal = select(vec3<f32>(0.0), normal / len, len > 1e-8);
    posed[at] = pos.x;
    posed[at + 1u] = pos.y;
    posed[at + 2u] = pos.z;
    posed[at + 3u] = normal.x;
    posed[at + 4u] = normal.y;
    posed[at + 5u] = normal.z;
    // the texture coordinates do not move
    posed[at + 6u] = rest[at + 6u];
    posed[at + 7u] = rest[at + 7u];
}
