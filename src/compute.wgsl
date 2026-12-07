struct CameraUniform {
    inv_view: mat4x4<f32>,
};

@group(0) @binding(0)
var<storage, read_write> ints: array<i32>;

@group(0) @binding(1)
var output_tex: texture_storage_2d<rgba16float, write>;

@group(0) @binding(2) 
var<uniform> camera: CameraUniform;

const GRID_SIZE: i32 = 128;

// Helper: 3D to 1D index matching Rust's x -> z -> y loop order
fn get_voxel(p: vec3<i32>) -> i32 {
    if (any(p < vec3<i32>(0)) || any(p >= vec3<i32>(GRID_SIZE))) {
        return 0;
    }
    let idx = (p.x * GRID_SIZE * GRID_SIZE) + (p.z * GRID_SIZE) + p.y;
    return ints[idx];
}

// Helper: Ray-AABB intersection to find entry/exit distances for [0, GRID_SIZE]
fn intersect_box(ro: vec3<f32>, rd: vec3<f32>, box_min: vec3<f32>, box_max: vec3<f32>) -> vec2<f32> {
    let inv_rd = 1.0 / rd;
    let t0 = (box_min - ro) * inv_rd;
    let t1 = (box_max - ro) * inv_rd;
    let tmin = min(t0, t1);
    let tmax = max(t0, t1);
    let t_enter = max(max(tmin.x, tmin.y), tmin.z);
    let t_exit = min(min(tmax.x, tmax.y), tmax.z);
    return vec2<f32>(t_enter, t_exit);
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let dims = textureDimensions(output_tex);
    if (id.x >= dims.x || id.y >= dims.y) {
        return;
    }

    // UV -1.0 <-> 1.0
    let uv = (vec2<f32>(id.xy) + 0.5) / vec2<f32>(dims) * 2.0 - 1.0;
    let aspect = f32(dims.x) / f32(dims.y);

    // ray
    let local_dir = normalize(vec3<f32>(uv.x * aspect, -uv.y, -1.0));
    let ray_origin = (camera.inv_view * vec4<f32>(0.0, 0.0, 0.0, 1.0)).xyz;
    let ray_dir = normalize((camera.inv_view * vec4<f32>(local_dir, 0.0)).xyz);

    // intersect
    let bounds = intersect_box(ray_origin, ray_dir, vec3<f32>(0.0), vec3<f32>(f32(GRID_SIZE)));
    
    // miss if exit is behind camera or entry is past exit
    if (bounds.y < 0.0 || bounds.x > bounds.y) {
        textureStore(output_tex, id.xy, vec4<f32>(0.05, 0.05, 0.08, 1.0));
        return;
    }
    
    let t_start = max(bounds.x, 0.0) + 0.0001;
    let start_pos = ray_origin + ray_dir * t_start;

    var map_pos = vec3<i32>(floor(start_pos));
    let step_dir = vec3<i32>(sign(ray_dir));
    let delta_dist = abs(vec3<f32>(1.0) / ray_dir);

    var side_dist = (sign(ray_dir) * (vec3<f32>(map_pos) - start_pos) + (sign(ray_dir) * 0.5) + 0.5) * delta_dist;
    var mask = vec3<bool>(false);

    var hit = false;
    
    // step?
    for (var i = 0; i < 1024; i++) {
        if (any(map_pos < vec3<i32>(0)) || any(map_pos >= vec3<i32>(GRID_SIZE))) {
            break;
        }

        if (get_voxel(map_pos) > 0) {
            hit = true;
            break;
        }

        // step nearest voxel
        mask = side_dist.xyz <= min(side_dist.yzx, side_dist.zxy);
        side_dist += vec3<f32>(mask) * delta_dist;
        map_pos += vec3<i32>(mask) * step_dir;
    }

    // background color
    var color = vec3<f32>(0.05, 0.05, 0.08);
    if (hit) {
        let normal = -vec3<f32>(mask) * vec3<f32>(step_dir);
        let light_dir = normalize(vec3<f32>(0.6, 1.0, 0.4));
        let diff = max(dot(normal, light_dir), 0.25);
        
        // grid colorx
        let base_color = vec3<f32>(map_pos) / f32(GRID_SIZE);
        color = base_color * diff;
    }

    textureStore(output_tex, id.xy, vec4<f32>(color, 1.0));
}
