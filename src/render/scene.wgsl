// Scene shader: sky, lit vertex-coloured meshes, water and glowing effects, all finished
// with distance fog and an ordered-dither posterise for the chunky pixel-art look.

struct Globals {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    // xyz: camera position, w: seconds since start.
    camera: vec4<f32>,
    // xyz: unit vector toward the sun.
    sun_dir: vec4<f32>,
    sun_color: vec4<f32>,
    ambient: vec4<f32>,
    // rgb: fog colour at the horizon, a: fog density per metre.
    fog: vec4<f32>,
    sky_zenith: vec4<f32>,
    sky_horizon: vec4<f32>,
    // x, y: target size in pixels, z: posterise levels, w: distance fog starts at (the
    // orthographic camera sits far back, so its fog must not count that stand-off).
    screen: vec4<f32>,
};

@group(0) @binding(0) var<uniform> g: Globals;

struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) m0: vec4<f32>,
    @location(4) m1: vec4<f32>,
    @location(5) m2: vec4<f32>,
    @location(6) m3: vec4<f32>,
    @location(7) tint: vec4<f32>,
    // x: emissive amount, y: material id, z: per-instance random, w: unused.
    @location(8) extra: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) @interpolate(flat) extra: vec4<f32>,
};

const MAT_LIT: u32 = 0u;
const MAT_BUILDING: u32 = 1u;
const MAT_WATER: u32 = 2u;
const MAT_GLOW: u32 = 3u;
const MAT_TERRAIN: u32 = 4u;

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    return pow(max(c, vec3<f32>(0.0)), vec3<f32>(2.2));
}

fn to_srgb(c: vec3<f32>) -> vec3<f32> {
    return pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
}

fn hash2(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(123.34, 456.21));
    let r = q + dot(q, q + 45.32);
    return fract(r.x * r.y);
}

fn noise2(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash2(i);
    let b = hash2(i + vec2<f32>(1.0, 0.0));
    let c = hash2(i + vec2<f32>(0.0, 1.0));
    let d = hash2(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn fbm(p: vec2<f32>) -> f32 {
    var s = 0.0;
    var a = 0.5;
    var q = p;
    for (var i = 0; i < 4; i = i + 1) {
        s = s + a * noise2(q);
        q = mat2x2<f32>(1.6, 1.2, -1.2, 1.6) * q;
        a = a * 0.5;
    }
    return s / 0.9375;
}

// 4x4 Bayer threshold in [0, 1) for the pixel at `frag`.
fn bayer(frag: vec2<f32>) -> f32 {
    let x = u32(frag.x) % 4u;
    let y = u32(frag.y) % 4u;
    var m = array<f32, 16>(0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0,
                           3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);
    return m[y * 4u + x] / 16.0;
}

// Quantise a linear colour in sRGB space with ordered dithering, then return it linear.
fn posterize(c: vec3<f32>, frag: vec2<f32>) -> vec3<f32> {
    let levels = g.screen.z;
    if (levels <= 0.0) {
        return c;
    }
    let s = to_srgb(c);
    let d = bayer(frag) - 0.5;
    let q = floor(s * levels + 0.5 + d) / levels;
    return to_linear(clamp(q, vec3<f32>(0.0), vec3<f32>(1.0)));
}

// Sky colour (linear) along the unit direction `dir`, without clouds.
fn sky_gradient(dir: vec3<f32>) -> vec3<f32> {
    let up = clamp(dir.y, -0.2, 1.0);
    let t = pow(clamp(up, 0.0, 1.0), 0.55);
    var c = mix(to_linear(g.sky_horizon.rgb), to_linear(g.sky_zenith.rgb), t);
    let sun = max(dot(dir, g.sun_dir.xyz), 0.0);
    // Wide warm glow around the sun plus the disc itself.
    c = c + to_linear(g.sun_color.rgb) * (pow(sun, 8.0) * 0.55 + pow(sun, 64.0) * 0.6);
    if (sun > 0.9993) {
        c = c + vec3<f32>(2.0, 1.7, 1.2);
    }
    return c;
}

// Fog tint seen along `dir`: the horizon colour, warmed toward the sun.
fn fog_color(dir: vec3<f32>) -> vec3<f32> {
    let sun = max(dot(normalize(vec3<f32>(dir.x, 0.0, dir.z)), normalize(vec3<f32>(g.sun_dir.x, 0.0, g.sun_dir.z))), 0.0);
    return mix(to_linear(g.fog.rgb), to_linear(g.sun_color.rgb) * 0.9, pow(sun, 6.0) * 0.6);
}

// Flat-shaded stylised clouds on a layer 1600 m up; returns colour and coverage.
fn clouds(origin: vec3<f32>, dir: vec3<f32>) -> vec4<f32> {
    if (dir.y < 0.015) {
        return vec4<f32>(0.0);
    }
    let t = (1600.0 - origin.y) / dir.y;
    let p = origin.xz + dir.xz * t;
    let wind = vec2<f32>(g.camera.w * 6.0, g.camera.w * 2.0);
    let n = fbm((p + wind) / 1400.0);
    let detail = fbm((p - wind * 1.7) / 380.0);
    let density = n * 0.8 + detail * 0.35;
    // Hard thresholds give the banded, cel-shaded look.
    let cover = step(0.62, density);
    let core = step(0.72, density);
    let lit = max(dot(normalize(dir.xz + vec2<f32>(0.001)), normalize(g.sun_dir.xz)), 0.0);
    let shadow = to_linear(vec3<f32>(0.46, 0.36, 0.58));
    let bright = to_linear(vec3<f32>(0.98, 0.72, 0.62));
    let edge = to_linear(g.sun_color.rgb);
    var c = mix(shadow, bright, core * 0.7 + lit * 0.3);
    c = mix(c, edge, (1.0 - core) * lit * 0.6);
    let fade = clamp(dir.y * 9.0, 0.0, 1.0) * clamp(1.0 - t / 30000.0, 0.0, 1.0);
    return vec4<f32>(c, cover * fade);
}

struct SkyOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn vs_sky(@builtin(vertex_index) i: u32) -> SkyOut {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    let ndc = uv * 2.0 - 1.0;
    var out: SkyOut;
    out.clip = vec4<f32>(ndc, 0.0, 1.0);
    out.ndc = ndc;
    return out;
}

@fragment
fn fs_sky(in: SkyOut) -> @location(0) vec4<f32> {
    let far = g.inv_view_proj * vec4<f32>(in.ndc, 1.0, 1.0);
    let near = g.inv_view_proj * vec4<f32>(in.ndc, 0.0, 1.0);
    let dir = normalize(far.xyz / far.w - near.xyz / near.w);
    var c = sky_gradient(dir);
    let cl = clouds(g.camera.xyz, dir);
    c = mix(c, cl.rgb, cl.a);
    if (dir.y < 0.0) {
        c = fog_color(dir);
    }
    return vec4<f32>(posterize(c, in.clip.xy), 1.0);
}

@vertex
fn vs_main(in: VsIn) -> VsOut {
    let model = mat4x4<f32>(in.m0, in.m1, in.m2, in.m3);
    let world = model * vec4<f32>(in.pos, 1.0);
    var out: VsOut;
    out.clip = g.view_proj * world;
    out.world = world.xyz;
    out.normal = (model * vec4<f32>(in.normal, 0.0)).xyz;
    out.color = vec4<f32>(to_linear(in.color.rgb * in.tint.rgb), in.color.a * in.tint.a);
    out.extra = in.extra;
    return out;
}

// Windows on building walls: a grid of panes, some lit warm, the rest dark glass.
fn building_windows(world: vec3<f32>, n: vec3<f32>, base: vec3<f32>, seed: f32) -> vec4<f32> {
    if (abs(n.y) > 0.5) {
        return vec4<f32>(base, 0.0);
    }
    let along = select(world.x, world.z, abs(n.x) > abs(n.z));
    let cell = vec2<f32>(along / 3.2, world.y / 3.4);
    let f = fract(cell);
    let pane = step(0.22, f.x) * step(f.x, 0.78) * step(0.3, f.y) * step(f.y, 0.78);
    if (pane < 0.5 || world.y < 2.5) {
        return vec4<f32>(base, 0.0);
    }
    let lit = step(0.52, hash2(floor(cell) + seed * 17.0));
    let warm = to_linear(vec3<f32>(1.0, 0.82, 0.45));
    let glass = to_linear(vec3<f32>(0.16, 0.2, 0.32));
    return vec4<f32>(mix(glass, warm * 1.6, lit), lit);
}

// Animated water: wave normals, sky reflection, depth tint and sparkling sun glints.
fn water(world: vec3<f32>, view: vec3<f32>, base: vec4<f32>, frag: vec2<f32>) -> vec4<f32> {
    let t = g.camera.w;
    let p = world.xz;
    let e = 1.5;
    let h = fbm(p / 18.0 + vec2<f32>(t * 0.3, t * 0.2));
    let hx = fbm((p + vec2<f32>(e, 0.0)) / 18.0 + vec2<f32>(t * 0.3, t * 0.2));
    let hz = fbm((p + vec2<f32>(0.0, e)) / 18.0 + vec2<f32>(t * 0.3, t * 0.2));
    let n = normalize(vec3<f32>((h - hx) * 2.2, 1.0, (h - hz) * 2.2));
    let fresnel = pow(1.0 - max(dot(n, view), 0.0), 4.0);
    let refl = sky_gradient(reflect(-view, n));
    var c = mix(base.rgb, refl, 0.15 + 0.6 * fresnel);
    let spec = pow(max(dot(reflect(-g.sun_dir.xyz, n), view), 0.0), 90.0);
    let sparkle = step(0.35, spec * hash2(floor(frag / 2.0) + floor(t * 6.0)));
    c = c + to_linear(g.sun_color.rgb) * (spec * 0.8 + sparkle * 1.6);
    return vec4<f32>(c, mix(base.a, 1.0, fresnel));
}

fn shade(in: VsOut, front: bool) -> vec4<f32> {
    let material = u32(in.extra.y + 0.5);
    var n = normalize(in.normal);
    if (!front && material != MAT_WATER) {
        n = -n;
    }
    let to_cam = g.camera.xyz - in.world;
    let dist = length(to_cam);
    let view = to_cam / max(dist, 1e-3);
    var base = in.color.rgb;
    var alpha = in.color.a;
    var glow = in.extra.x;

    if (material == MAT_TERRAIN) {
        // Pixel-scale speckle so large flat faces read as textured ground.
        base = base * (0.9 + 0.2 * hash2(floor(in.world.xz / 3.0)));
    } else if (material == MAT_BUILDING) {
        let w = building_windows(in.world, n, base, in.extra.z);
        base = w.rgb;
        glow = max(glow, w.a);
    }

    var c: vec3<f32>;
    if (material == MAT_WATER) {
        let w = water(in.world, view, vec4<f32>(base, alpha), in.clip.xy);
        c = w.rgb;
        alpha = w.a;
    } else if (material == MAT_GLOW) {
        c = base * (1.0 + glow * 2.0);
    } else {
        let ndl = max(dot(n, g.sun_dir.xyz), 0.0);
        let sky = to_linear(g.ambient.rgb) * (0.65 + 0.35 * n.y);
        let light = sky + to_linear(g.sun_color.rgb) * ndl;
        c = mix(base * light, base * 1.5, clamp(glow, 0.0, 1.0));
    }

    let fog = 1.0 - exp(-max(dist - g.screen.w, 0.0) * g.fog.a);
    c = mix(c, fog_color(-view), clamp(fog, 0.0, 1.0));
    return vec4<f32>(posterize(c, in.clip.xy), alpha);
}

@fragment
fn fs_main(in: VsOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    return shade(in, front);
}
