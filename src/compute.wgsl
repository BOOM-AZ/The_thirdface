struct CameraUniform {
    inv_view: mat4x4<f32>,
};

@group(0) @binding(0)
var<storage, read_write> ints: array<i32>;

@group(0) @binding(1)
var output_tex: texture_storage_2d<rgba16float, write>;

@group(0) @binding(2) 
var<uniform> camera: CameraUniform;

@compute @workgroup_size(1, 1)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let dims = textureDimensions(output_tex);
    if (id.x >= dims.x || id.y >= dims.y) {
        return;
    }

    // touch the array for some reason
    let _unused = ints[0];

    // -------------------------------------

    // UV -1.0 <-> 1.0
    let uv = (vec2<f32>(id.xy) + 0.5) / vec2<f32>(dims) * 2.0 - 1.0;
    let aspect = f32(dims.x) / f32(dims.y);

    // ray pointing -Z
    let local_dir = normalize(vec3<f32>(uv.x * aspect, -uv.y, -1.0));

    // apply mat4 to ray
    let ray_origin = (camera.inv_view * vec4<f32>(0.0, 0.0, 0.0, 1.0)).xyz;
    let ray_dir = normalize((camera.inv_view * vec4<f32>(local_dir, 0.0)).xyz);

    textureStore(output_tex, id.xy, vec4<f32>(abs(ray_dir), 1.0));
}