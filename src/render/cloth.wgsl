// One shader for everything on the turntable. Colours are linear; targets convert to sRGB.

struct Globals {
    view_proj: mat4x4f,
    light_proj: mat4x4f,
    model: mat4x4f,
    eye: vec4f,      // xyz
    light: vec4f,    // direction to the key light, w = shadow map texel size
    fabric: vec4f,   // product colour, w = heather amount
    backdrop: vec4f, // rgb, w = wall distance
    scale: vec4f,    // size grading xy, centre of the unfolded view zw
    fold: vec4f,     // x = unfold 0..1, y = light radius, z = floor height
    right: vec4f,    // camera axes; w = half extent of the view at distance 1
    up: vec4f,
    ahead: vec4f,
    lamp: vec4f,     // a photograph, one lamp at a time: its light, w = 1
    bounce: vec4f,   // rgb, what comes from there instead where cloth is in the way; w, how much its shadow blurs
    paper: vec4f,    // light from all lamps on a wall, a slope and a floor; a number for this lamp
};

struct Piece {
    offset: vec2f,
    material: u32,
    stitch: u32,
    tint: vec4f,     // replaces the product colour when w = 1
    centre: vec2f,   // artwork centre, pattern cm
    half: vec2f,     // artwork half size, cm
    turn: vec2f,     // cos, sin
    method: u32,
    inside: u32,
    area: vec4f,     // printable rectangle, min xy max zw. Cloth: how much of the piece is shown laid flat
    accent: vec4f,   // guides: their colour, w = 1 when an artwork is selected, 2 while it moves. Cloth and ink: w = how far it has faded into the paper
};

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var shadow_map: texture_depth_2d;
@group(0) @binding(2) var shadow_cmp: sampler_comparison;
@group(0) @binding(3) var shadow_raw: sampler;
@group(1) @binding(0) var<uniform> piece: Piece;
@group(2) @binding(0) var art: texture_2d<f32>;
@group(2) @binding(1) var art_sampler: sampler;

struct In {
    @location(0) pos: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) ao: vec2f,
    @location(4) edge: vec2f,
};

struct Surface {
    @builtin(position) @invariant clip: vec4f,
    @location(0) world: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) ao: vec2f,
    @location(4) edge: vec2f,
};

fn place(v: In) -> vec3f {
    let draped = v.pos * vec3f(g.scale.x, g.scale.y, g.scale.x);
    let flat = vec3f((v.uv + piece.offset) * g.scale.xy - g.scale.zw, 0.0);
    return (g.model * vec4f(mix(draped, flat, g.fold.x), 1.0)).xyz;
}

@vertex
fn vs(v: In) -> Surface {
    var o: Surface;
    let world = place(v);
    o.clip = g.view_proj * vec4f(world, 1.0);
    o.world = world;
    let n = mix(v.normal / vec3f(g.scale.x, g.scale.y, g.scale.x), vec3f(0.0, 0.0, 1.0), g.fold.x);
    o.normal = (g.model * vec4f(n, 0.0)).xyz;
    o.uv = v.uv * g.scale.xy;
    o.ao = mix(v.ao, vec2f(1.0), g.fold.x);
    o.edge = v.edge;
    return o;
}

// --- Shadows -----------------------------------------------------------------------------------

struct Shade {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
};

@vertex
fn vs_shadow(v: In) -> Shade {
    return Shade(g.light_proj * vec4f(place(v), 1.0), v.uv);
}

@fragment
fn fs_shadow(s: Shade) {
    if piece.stitch == 3u && textureSampleLevel(art, art_sampler, sheet(s.uv), 0.0).r < 0.5 { discard; }
}

fn noise(p: vec2f) -> f32 {
    return fract(52.9829189 * fract(dot(p, vec2f(0.06711056, 0.00583715))));
}

// Percentage-closer soft shadows: far-off blockers cast wide, soft edges.
fn shadow(world: vec3f, normal: vec3f, px: vec2f) -> f32 {
    let p = g.light_proj * vec4f(world + normal * 0.5, 1.0);
    let uv = p.xy * vec2f(0.5, -0.5) + 0.5;
    if any(uv < vec2f(0.0)) || any(uv > vec2f(1.0)) { return 1.0; }
    let spin = noise(px) * 6.2832;
    let reach = g.fold.y;
    var blockers = 0.0;
    var depth = 0.0;
    for (var i = 0; i < 16; i++) {
        let a = spin + f32(i) * 2.39996;
        let r = sqrt(f32(i) / 16.0) * reach; // right here first, or the rest could all miss a thin wall
        let d = textureSampleLevel(shadow_map, shadow_raw, uv + vec2f(cos(a), sin(a)) * r, 0u);
        if d < p.z - 0.0008 { blockers += 1.0; depth += d; }
    }
    if blockers == 0.0 { return 1.0; }
    let gap = (p.z - depth / blockers) * 4.0;
    let soft = clamp(gap * reach, g.light.w * 1.5, reach);
    var lit = 0.0;
    for (var i = 0; i < 32; i++) {
        let a = spin + f32(i) * 2.39996;
        let r = sqrt((f32(i) + 0.5) / 32.0) * soft;
        lit += textureSampleCompareLevel(shadow_map, shadow_cmp, uv + vec2f(cos(a), sin(a)) * r, p.z - 0.0008);
    }
    return lit / 32.0;
}

fn photo() -> bool { return g.lamp.w > 0.0; }

// Whether this lamp is seen from here. Many lamps make soft shadows, so one is nearly sharp.
fn seen(world: vec3f, normal: vec3f, px: vec2f, wide: f32) -> f32 {
    if dot(normal, g.light.xyz) < -0.4 { return 0.0; } // no bump of the cloth turns that far
    let p = g.light_proj * vec4f(world + normal * 0.16, 1.0);
    let uv = p.xy * vec2f(0.5, -0.5) + 0.5;
    if any(uv < vec2f(0.0)) || any(uv > vec2f(1.0)) { return 1.0; }
    let spin = noise(px + g.paper.w * 5.588) * 6.2832;
    var lit = 0.0;
    for (var i = 0; i < 4; i++) {
        let a = spin + f32(i) * 2.39996;
        let r = sqrt((f32(i) + 0.5) / 4.0) * g.light.w * wide * g.bounce.w;
        lit += textureSampleCompareLevel(shadow_map, shadow_cmp, uv + vec2f(cos(a), sin(a)) * r, p.z - 0.0004);
    }
    return lit / 4.0;
}

// --- Cloth structure ---------------------------------------------------------------------------

fn hash(p: vec2f) -> f32 {
    var q = fract(vec3f(p.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn smooth_noise(p: vec2f) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2f(1.0, 0.0)), u.x), mix(hash(i + vec2f(0.0, 1.0)), hash(i + vec2f(1.0, 1.0)), u.x), u.y);
}

// Threads per cm across and along, by material.
fn gauge(material: u32) -> vec2f {
    switch material {
        case 0u: { return vec2f(11.0, 14.0); } // jersey
        case 1u: { return vec2f(4.2, 10.0); }  // rib
        case 2u: { return vec2f(8.0, 10.0); }  // fleece face
        case 3u: { return vec2f(9.0, 9.0); }   // canvas
        case 8u: { return vec2f(13.0, 13.0); } // twill
        default: { return vec2f(0.0); }
    }
}

fn weave(material: u32, uv: vec2f) -> f32 {
    let p = uv * gauge(material);
    switch material {
        case 0u, 2u: {
            // Each knit stitch is a V: two slanting loops side by side.
            let x = abs(fract(p.x) - 0.5) * 2.0;
            let y = fract(p.y + x * 0.9);
            return (1.0 - pow(abs(x - 0.5) * 1.8, 2.0)) * (0.45 + 0.55 * sqrt(abs(sin(y * 3.14159))));
        }
        case 1u: {
            let rib = 0.5 + 0.5 * cos(p.x * 6.2832);
            return pow(rib, 0.7) * 1.6 + 0.25 * abs(sin(p.y * 3.14159));
        }
        case 3u: {
            let over = (i32(floor(p.x)) + i32(floor(p.y))) % 2 == 0;
            let f = abs(sin(p * 3.14159));
            return select(sqrt(f.x) * 0.7, sqrt(f.y), over);
        }
        case 8u: { return 0.5 + 0.5 * sin((p.x + p.y) * 4.4); }
        default: { return 0.5; }
    }
}

fn is_cloth(m: u32) -> bool { return m <= 3u || m == 8u; }

// How visible structure of `freq` per cm is at this pixel: 1 near, 0 once it would alias.
fn visible(uv: vec2f, freq: f32) -> f32 {
    // A photograph is drawn hundreds of times, each a little to the side, so it can hold finer things.
    let w = max(length(dpdx(uv)), length(dpdy(uv))) * select(1.0, 0.6, photo());
    return 1.0 - smoothstep(0.18, 0.55, w * freq);
}

struct Relief { slope: vec2f, height: f32, amount: f32 };

fn relief(material: u32, uv: vec2f) -> Relief {
    let f = gauge(material);
    if f.x == 0.0 { return Relief(vec2f(0.0), 0.5, 0.0); }
    let amount = visible(uv, f.x);
    if amount <= 0.0 { return Relief(vec2f(0.0), 0.7, 0.0); }
    let e = 0.12 / f.x;
    let h = weave(material, uv);
    let slope = vec2f(weave(material, uv + vec2f(e, 0.0)) - h, weave(material, uv + vec2f(0.0, e)) - h);
    return Relief(slope * amount, mix(0.7, h, amount), amount);
}

// Cotangent frame: bends a normal by a slope given along the pattern's own axes.
fn bend(n: vec3f, dpx: vec3f, dpy: vec3f, dux: vec2f, duy: vec2f, slope: vec2f) -> vec3f {
    let a = cross(dpy, n);
    let b = cross(n, dpx);
    let t = a * dux.x + b * duy.x;
    let s = a * dux.y + b * duy.y;
    let m = inverseSqrt(max(max(dot(t, t), dot(s, s)), 1e-12));
    return normalize(n - (t * slope.x + s * slope.y) * m);
}

// --- Light -------------------------------------------------------------------------------------

fn softbox(d: vec3f, centre: vec3f, up: vec3f, size: vec2f, blur: f32) -> f32 {
    let z = dot(d, centre);
    if z <= 0.0 { return 0.0; }
    let right = normalize(cross(up, centre));
    let top = cross(centre, right);
    let p = abs(vec2f(dot(d, right), dot(d, top)) / z);
    let e = smoothstep(size + blur, size - blur, p);
    return e.x * e.y;
}

// The studio as a shiny thing sees it: a big window left, a strip right, a pale ceiling.
fn studio(d: vec3f, blur: f32) -> f32 {
    let window = softbox(d, normalize(vec3f(-0.75, 0.35, 0.55)), vec3f(0.0, 1.0, 0.0), vec2f(0.34, 0.62), 0.03 + blur);
    let strip = softbox(d, normalize(vec3f(0.92, 0.15, 0.25)), vec3f(0.0, 1.0, 0.0), vec2f(0.10, 0.8), 0.03 + blur);
    return window * 2.6 + strip * 1.2 + smoothstep(-0.2, 1.0, d.y) * 0.30 + 0.06;
}

struct Finish { gloss: f32, blur: f32, fuzz: f32 };

fn light(albedo: vec3f, n: vec3f, v: vec3f, ao: f32, sun: f32, f: Finish) -> vec3f {
    if photo() { return light_photo(albedo, n, v, ao, sun, f); }
    let l = g.light.xyz;
    let key = clamp((dot(n, l) + 0.12) / 1.12, 0.0, 1.0) * 0.86 * sun;
    let sky = mix(0.22, 0.42, n.y * 0.5 + 0.5) * ao;
    let fill = max(dot(n, normalize(vec3f(0.8, 0.1, 0.6))), 0.0) * 0.12 * ao;
    let nv = clamp(dot(n, v), 0.0, 1.0);
    let rim = pow(1.0 - nv, 4.0);
    var c = albedo * (key + sky + fill);
    // Loose fibres catch light at grazing angles; it is what keeps black cloth from going flat.
    c += (albedo * 0.5 + 0.035) * f.fuzz * rim * (key + sky) ;
    if f.gloss > 0.0 {
        let fresnel = 0.04 + 0.96 * pow(1.0 - nv, 5.0);
        c += vec3f(fresnel * f.gloss * studio(reflect(-v, n), f.blur) * mix(0.4, 1.0, ao));
    }
    return c;
}

// The share of one lamp.
fn light_photo(albedo: vec3f, n: vec3f, v: vec3f, ao: f32, sun: f32, f: Finish) -> vec3f {
    let gets = clamp((dot(n, g.light.xyz) + 0.04) / 1.04, 0.0, 1.0) * mix(g.bounce.rgb, g.lamp.rgb, sun);
    let nv = clamp(dot(n, v), 0.0, 1.0);
    var c = albedo * gets * ao;
    c += (albedo * 0.5 + 0.03) * f.fuzz * pow(1.0 - nv, 3.0) * gets * ao;
    if f.gloss > 0.0 {
        let fresnel = 0.04 + 0.96 * pow(1.0 - nv, 5.0);
        c += vec3f(fresnel * f.gloss * studio(reflect(-v, n), f.blur) * mix(0.4, 1.0, ao));
    }
    return c;
}

// Straight through for anything a print can hold; only highlights roll off.
fn tone(c: vec3f) -> vec3f {
    if photo() { return c; } // once it is all added up
    let over = max(c - 0.86, vec3f(0.0));
    return min(c, vec3f(0.86)) + 0.14 * (1.0 - exp(-over / 0.14));
}

fn sheet(uv: vec2f) -> vec2f { return vec2f(uv.x / 14.0 + 0.5, 0.5 - uv.y / 14.0); }

// Two rows of thread a set distance in from an edge.
fn stitches(d: f32, along: f32, first: f32, gap: f32, vis: f32) -> vec2f {
    let a = abs(d - first);
    let b = abs(d - first - gap);
    let near = min(a, b);
    let dash = smoothstep(0.12, 0.2, abs(fract(along * 3.0 + select(0.0, 0.5, b < a)) - 0.5));
    let line = smoothstep(0.055, 0.03, near);
    return vec2f(line * dash, smoothstep(0.16, 0.02, near)) * vis;
}

// A number as a colour. Light to dark as well, so that it reads without telling the hues apart.
fn heat(v: f32) -> vec3f {
    let at = clamp(v, 0.0, 1.0) * 4.0;
    var stops = array<vec3f, 5>(
        vec3f(0.80, 0.85, 0.86), vec3f(0.42, 0.72, 0.62), vec3f(0.91, 0.62, 0.10), vec3f(0.80, 0.17, 0.04), vec3f(0.24, 0.01, 0.05)
    );
    let i = min(u32(at), 3u);
    return mix(stops[i], stops[i + 1u], at - f32(i));
}

fn sunlight(s: Surface, n: vec3f) -> f32 {
    if photo() { return seen(s.world, n, s.clip.xy, 3.0); }
    return mix(shadow(s.world, n, s.clip.xy), 1.0, g.fold.x);
}

// --- Whoever wears it --------------------------------------------------------------------------

struct Skin { albedo: vec3f, finish: Finish };

// How far inside the edge of the plain clothes underneath a point is, cm: leggings to the ankles and a top without
// sleeves. It is measured from between the eyes, which are 18.6 above the base of the neck.
fn underneath(p: vec3f) -> f32 {
    let y = p.y + 18.6;
    let neck = (length(vec2f(p.x / 11.5, min(y + 2.0, 0.0) / select(7.0, 11.0, p.z > -12.6))) - 1.0) * 10.0;
    let arm = 16.0 + 4.5 * smoothstep(-10.0, -24.0, y) + 8.0 * smoothstep(-32.0, -44.0, y) - p.x;
    return min(min(neck, arm), y + 129.0);
}

// `s.uv` and `s.edge.x` are where on a face it is, cm from between the eyes; `s.edge.y` tells an
// eyeball; `s.ao.y` is how much hair there is.
fn skin(s: Surface) -> Skin {
    if s.edge.y > 1.0 {
        let r = length(s.uv) + step(s.edge.x, 0.0) * 2.0;
        let iris = mix(vec3f(0.10, 0.045, 0.02), vec3f(0.02, 0.01, 0.008), smoothstep(0.30, 0.37, r));
        let c = mix(vec3f(0.004), iris, smoothstep(0.13, 0.16, r));
        // The upper lid throws a shadow.
        let shade = 1.0 - 0.6 * smoothstep(0.0, 0.32, s.uv.y);
        return Skin(mix(c, vec3f(0.60, 0.54, 0.50), smoothstep(0.36, 0.41, r)) * shade, Finish(1.0, 0.0, 0.0));
    }
    let p = vec3f(abs(s.uv.x), s.uv.y, s.edge.x);
    let plain = underneath(p);
    if plain > 0.0 {
        return Skin(vec3f(0.085, 0.087, 0.095) * (1.0 - 0.35 * smoothstep(0.25, 0.0, plain)), Finish(0.0, 0.0, 0.6));
    }
    let q = vec2f(s.uv.x, p.y);
    var c = piece.tint.rgb * (0.95 + 0.10 * smooth_noise(q * 1.3 + p.z));
    var finish = Finish(0.35, 0.6, 0.1);
    // More blood under thin skin: cheeks, nose and ears.
    let red = exp(-dot((p.xy - vec2f(4.2, -3.6)) / 2.2, (p.xy - vec2f(4.2, -3.6)) / 2.2)) * 0.5
        + exp(-dot((p - vec3f(0.0, -3.9, 4.4)) / 1.5, (p - vec3f(0.0, -3.9, 4.4)) / 1.5)) * 0.4
        + smoothstep(7.4, 8.6, p.x) * 0.4;
    c *= mix(vec3f(1.0), vec3f(1.04, 0.84, 0.80), red);
    if p.z > 0.0 {
        // Lips: two bows over the line of the mouth and one under it.
        let x = p.x / 2.7;
        let top = -7.45 + 0.95 * (1.0 - x * x) - 0.18 * exp(-x * x * 40.0);
        let low = -7.45 - 1.05 * sqrt(max(1.0 - x * x, 0.0));
        let lip = smoothstep(-0.12, 0.12, min(top - p.y, p.y - low)) * smoothstep(1.02, 0.9, x);
        c = mix(c, piece.tint.rgb * vec3f(0.88, 0.60, 0.57), lip * 0.7);
        finish.gloss += lip * 0.25;
    }
    // Brows: short hairs along an arch.
    let arch = 1.85 + 0.45 * sin(clamp((p.x - 1.4) / 4.6, 0.0, 1.0) * 2.7);
    let wide = 0.44 * smoothstep(1.0, 1.9, p.x) * smoothstep(6.4, 3.4, p.x) + 0.01;
    let strand = 0.55 + 0.45 * smooth_noise(vec2f(p.x * 2.0 - p.y * 3.0, p.y * 9.0 + p.x * 4.0));
    let brow = select(0.0, smoothstep(wide, wide * 0.45, abs(p.y - arch)) * strand, p.z > -4.0 && p.x > 1.1 && p.x < 5.7);
    let tuft = smooth_noise(vec2f(atan2(s.uv.x, p.z + 7.0) * 26.0, p.y * 2.2)) * 0.6 + smooth_noise(vec2f(q.x, p.z) * 7.0) * 0.4;
    let hair = smoothstep(0.25, 0.75, s.ao.y + (tuft - 0.5) * 0.9 * step(0.02, s.ao.y));
    let dark = vec3f(0.035, 0.022, 0.016);
    c = mix(c, dark * (0.6 + 0.9 * tuft), hair);
    c = mix(c, dark * 1.3, brow * 0.85);
    // Lashes, as a line along the upper lid.
    let lid = vec2f((p.x - 3.3) / 1.55, p.y / select(0.62, 0.75, p.y > 0.0));
    let lash = smoothstep(0.34, 0.1, abs(length(lid) - 0.95)) * smoothstep(-0.25, 0.3, lid.y) * step(0.0, p.z);
    c = mix(c, dark, lash * 0.75);
    if hair > 0.5 { finish = Finish(0.15, 0.7, 0.5); }
    return Skin(c, finish);
}

@fragment
fn fs_cloth(s: Surface, @builtin(front_facing) front: bool) -> @location(0) vec4f {
    // Cloth ends where its piece does. The surface of a solid goes on, so it is trimmed to a label.
    let off = any(s.uv < piece.area.xy - 0.01) || any(s.uv > piece.area.zw + 0.01);
    let cut = textureSample(art, art_sampler, sheet(s.uv)).r;
    let m = piece.material;
    let n0 = normalize(s.normal) * select(-1.0, 1.0, front);
    let r = relief(m, s.uv);
    var slope = r.slope * select(0.55, 0.9, m == 1u);
    var ao = select(select(s.ao.y, s.ao.x, front), 1.0, photo()); // the lamps find every fold themselves
    var albedo = mix(g.fabric.rgb, piece.tint.rgb, piece.tint.w);

    if is_cloth(m) {
        albedo *= mix(1.0, 0.72 + 0.4 * r.height, r.amount);
        if g.fabric.w > 0.0 {
            // Heather: undyed and dark fibres spun into one yarn, running up the wales.
            let f = smooth_noise(s.uv * vec2f(9.0, 2.2)) * 0.6 + smooth_noise(s.uv * vec2f(21.0, 5.0) + 7.0) * 0.4;
            let k = (f - 0.5) * 2.0 * visible(s.uv, 5.0) * g.fabric.w;
            albedo = albedo * (1.0 + k * 0.5) + vec3f(0.06) * max(k, 0.0);
        }
        let vis = visible(s.uv, 2.6) * (1.0 - g.fold.x * 0.3);
        let along = s.uv.x + s.uv.y;
        var sewn = vec2f(0.0);
        if piece.stitch == 1u { sewn = stitches(s.edge.x, along, 2.0, 0.5, vis); }
        if piece.stitch == 2u {
            let row = fract(s.edge.x / 0.85) * 0.85;
            if s.edge.x < 4.9 { sewn = stitches(row, along, 0.42, 9.0, vis); }
        }
        if m == 8u || piece.stitch == 4u { sewn = max(sewn, stitches(s.edge.y, along, 0.28, 0.45, vis)); }
        // Thread is a touch lighter than the cloth and pulls it down around itself.
        albedo = mix(albedo * (1.0 - 0.22 * sewn.y), albedo * 1.12 + 0.02, sewn.x);
        let seam = smoothstep(0.22, 0.0, s.edge.y) * (1.0 - g.fold.x);
        ao *= 1.0 - 0.38 * seam;
        if !front { albedo *= 0.94; }
    }
    if piece.stitch == 5u { albedo = heat(s.edge.x); }
    if off && g.fold.x > 0.0 { discard; }
    if m == 6u {
        let grain = smooth_noise(vec2f(s.uv.x * 0.5, s.uv.y * 9.0)) * 0.6 + smooth_noise(vec2f(s.uv.x * 1.5, s.uv.y * 30.0)) * 0.4;
        albedo *= 0.86 + 0.28 * grain;
    }

    let n = bend(n0, dpdx(s.world), dpdy(s.world), dpdx(s.uv), dpdy(s.uv), slope);
    let v = normalize(g.eye.xyz - s.world);
    var finish = Finish(0.0, 0.0, 1.0);
    if m == 10u {
        let who = skin(s);
        albedo = who.albedo;
        finish = who.finish;
        ao = s.ao.x;
    }
    if m == 4u { finish = Finish(1.0, 0.0, 0.0); }
    if m == 5u { finish = Finish(0.12, 0.5, 0.0); }
    if m == 6u { finish = Finish(0.45, 0.25, 0.0); }
    if m == 7u { finish = Finish(0.6, 0.1, 0.0); }
    let sun = sunlight(s, n0);
    let c = light(albedo, n, v, ao, sun, finish);
    var alpha = 1.0;
    if piece.stitch == 3u {
        let w = max(fwidth(cut), 1e-4);
        alpha = clamp((cut - 0.5) / w + 0.5, 0.0, 1.0);
        if photo() { alpha = step(0.5, alpha); }
        if alpha <= 0.0 { discard; }
    }
    let at = g.view_proj * vec4f(s.world, 1.0);
    return vec4f(mix(tone(c), g.backdrop.rgb * falloff(at.xy / at.w), piece.accent.w), alpha);
}

// The paper darkens a little towards the edges of the picture.
fn falloff(ndc: vec2f) -> f32 {
    return 1.0 - 0.10 * smoothstep(0.5, 1.7, length(ndc));
}

// --- Ink ---------------------------------------------------------------------------------------

struct Thread { slope: vec2f, dir: vec2f, shade: f32 };

// Fill stitches: rows of thread laid at an angle that changes with colour, as digitisers do.
fn thread(uv: vec2f, colour: vec3f) -> Thread {
    let q = floor(colour * 3.0 + 0.5);
    let a = 0.5 + 1.05 * floor(hash(q.xy + q.z * 3.7) * 3.0);
    let d = vec2f(cos(a), sin(a));
    let p = vec2f(dot(uv, d), dot(uv, vec2f(-d.y, d.x)));
    let row = p.y / 0.062;
    let vis = visible(uv, 12.0);
    let x = fract(row) * 2.0 - 1.0;
    let along = fract(p.x / 0.42 + hash(vec2f(floor(row), 3.0)) * 0.9 + floor(row) * 0.33);
    let dip = smoothstep(0.12, 0.0, along) + smoothstep(0.88, 1.0, along);
    let across = -x * 1.1 * vis;
    return Thread(vec2f(-d.y, d.x) * across + d * (smoothstep(0.88, 1.0, along) - smoothstep(0.12, 0.0, along)) * 0.5 * vis,
        d, mix(0.86, 1.0 - 0.45 * pow(abs(x), 3.0) - 0.25 * dip, vis));
}

@fragment
fn fs_ink(s: Surface, @builtin(front_facing) front: bool) -> @location(0) vec4f {
    let uv = s.uv;
    var p = uv - piece.centre;
    p = vec2f(p.x * piece.turn.x + p.y * piece.turn.y, p.y * piece.turn.x - p.x * piece.turn.y) / piece.half;
    // From inside the garment the pattern is seen mirrored; a label must not be.
    if piece.inside == 1u { p.x = -p.x; }
    let tc = vec2f(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    let fine = select(1.0, 0.5, photo());
    let dx = dpdx(tc) * fine;
    let dy = dpdy(tc) * fine;
    let ink = textureSampleGrad(art, art_sampler, tc, dx, dy);
    let size = 2.0 * piece.half;
    let step = 0.05 / size;
    let edge = vec2f(
        textureSampleGrad(art, art_sampler, tc + vec2f(step.x, 0.0), dx, dy).a - textureSampleGrad(art, art_sampler, tc - vec2f(step.x, 0.0), dx, dy).a,
        textureSampleGrad(art, art_sampler, tc - vec2f(0.0, step.y), dx, dy).a - textureSampleGrad(art, art_sampler, tc + vec2f(0.0, step.y), dx, dy).a);
    let soft = textureSampleLevel(art, art_sampler, tc, max(log2(f32(textureDimensions(art).x) * 0.10 / size.x), 0.0));
    let r = relief(piece.material, uv);
    let dpx = dpdx(s.world);
    let dpy = dpdy(s.world);
    let dux = dpdx(uv);
    let duy = dpdy(uv);
    let out = any(abs(p) > vec2f(1.0)) || any(uv < piece.area.xy) || any(uv > piece.area.zw);
    if out || ink.a < 0.004 || (piece.inside == 1u) == front { discard; }

    let n0 = normalize(s.normal) * select(-1.0, 1.0, front);
    let v = normalize(g.eye.xyz - s.world);
    let ao = select(select(s.ao.y, s.ao.x, front), 1.0, photo());
    var colour = ink.rgb / ink.a;
    var alpha = ink.a;
    var slope = vec2f(0.0);
    var finish = Finish(0.0, 0.0, 0.0);
    var extra = vec3f(0.0);
    let sun = sunlight(s, n0);
    switch piece.method {
        case 0u: { // DTG: the knit still shows through
            slope = r.slope * 0.5;
            colour *= mix(0.985, 0.78 + 0.3 * r.height, r.amount);
            finish.fuzz = 0.5;
        }
        case 1u: { // DTF: a smooth film with a faint raised lip
            slope = r.slope * 0.10 - edge * 0.5;
            finish = Finish(0.22, 0.45, 0.0);
        }
        case 2u: { // Screen: flat, matte plastisol
            slope = r.slope * 0.24 - edge * 0.25;
            finish = Finish(0.08, 0.6, 0.0);
        }
        case 3u: { // Embroidery
            alpha = smoothstep(0.35, 0.65, ink.a);
            let flat_colour = soft.rgb / max(soft.a, 0.01);
            let t = thread(uv, flat_colour);
            slope = t.slope - edge * 1.6;
            colour *= t.shade;
            let along = normalize(dpx * t.dir.x + dpy * t.dir.y + vec3f(1e-6));
            let h = normalize(v + g.light.xyz);
            let glint = pow(max(1.0 - pow(dot(along, h), 2.0), 0.0), 24.0);
            extra = (colour * 0.7 + 0.1) * glint * 0.22 * sun * ao * select(vec3f(1.0), g.lamp.rgb, photo());
        }
        default: { // On a smooth blank the surface keeps its own shine
            if piece.material == 4u { finish = Finish(1.0, 0.0, 0.0); }
            if piece.material == 5u { finish = Finish(0.12, 0.5, 0.0); }
            if piece.material == 7u { finish = Finish(0.6, 0.1, 0.0); }
        }
    }
    let n = bend(n0, dpx, dpy, dux, duy, slope);
    let c = tone(light(colour, n, v, ao, sun, finish) + extra);
    return vec4f(c * alpha, alpha) * (1.0 - piece.accent.w);
}

// --- Guides ------------------------------------------------------------------------------------

fn box_line(p: vec2f, half: vec2f, px: f32) -> f32 {
    let d = abs(p) - half;
    let outside = length(max(d, vec2f(0.0))) + min(max(d.x, d.y), 0.0);
    return 1.0 - smoothstep(0.6, 1.4, abs(outside) / px);
}

@fragment
fn fs_guides(s: Surface, @builtin(front_facing) front: bool) -> @location(0) vec4f {
    let uv = s.uv;
    let px = max(length(vec2f(dpdx(uv.x), dpdy(uv.x))), length(vec2f(dpdx(uv.y), dpdy(uv.y))));
    // Cloth seen edge-on fits many centimetres in a pixel, so every guide would seem to pass through it.
    let facing = abs(dot(normalize(cross(dpdx(s.world), dpdy(s.world))), normalize(g.eye.xyz - s.world)));
    if (piece.inside == 1u) == front || facing < 0.12 { discard; }
    let mid = (piece.area.xy + piece.area.zw) * 0.5;
    let half = (piece.area.zw - piece.area.xy) * 0.5;
    let q = uv - mid;
    let dash = step(0.45, fract((q.x + q.y) / (px * 9.0)));
    var a = box_line(q, half, px) * dash * 0.75;
    var d = uv - piece.centre;
    d = vec2f(d.x * piece.turn.x + d.y * piece.turn.y, d.y * piece.turn.x - d.x * piece.turn.y);
    if piece.accent.w > 0.0 {
        a = max(a, box_line(d, piece.half, px));
        let corner = max(abs(abs(d.x) - piece.half.x), abs(abs(d.y) - piece.half.y)) / px;
        a = max(a, 1.0 - smoothstep(4.0, 5.0, corner));
        // Dead centre: show the axis it has snapped to.
        if piece.accent.w > 1.5 && abs(piece.centre.x - mid.x) < 0.02 && abs(q.y) < half.y {
            a = max(a, (1.0 - smoothstep(0.5, 1.2, abs(q.x) / px)) * 0.8);
        }
        if corner < 3.2 { return vec4f(1.0); }
    }
    if a < 0.01 { discard; }
    return vec4f(piece.accent.rgb * a, a);
}

// --- Backdrop ----------------------------------------------------------------------------------

struct Wall {
    @builtin(position) clip: vec4f,
    @location(0) ndc: vec2f,
};

@vertex
fn vs_wall(@builtin(vertex_index) i: u32) -> Wall {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0;
    return Wall(vec4f(p, 0.9999, 1.0), p);
}

@fragment
fn fs_wall(w: Wall) -> @location(0) vec4f {
    // Where this pixel's ray meets the paper sweep: a wall behind, a floor below, no hard corner.
    let eye = g.eye.xyz;
    let ray = normalize(g.ahead.xyz + g.right.xyz * (w.ndc.x * g.right.w) + g.up.xyz * (w.ndc.y * g.up.w));
    let tw = (-g.backdrop.w - eye.z) / min(ray.z, -1e-4);
    var t = tw;
    var n = vec3f(0.0, 0.0, 1.0);
    if ray.y < -1e-4 {
        let tf = (g.fold.z - eye.y) / ray.y;
        let k = clamp(0.5 + 0.5 * (tw - tf) / 18.0, 0.0, 1.0);
        t = mix(tw, tf, k) - 18.0 * k * (1.0 - k);
        n = normalize(mix(n, vec3f(0.0, 1.0, 0.0), k));
    }
    let at = eye + ray * t;
    // A breath of grain hides banding in the wide, smooth gradient.
    let grain = (hash(w.clip.xy) - 0.5) / 255.0;
    if photo() {
        if dot(n, g.light.xyz) <= 0.0 { return vec4f(vec3f(grain), 0.0); }
        let back = mix(vec3f(dot(g.bounce.rgb, vec3f(1.0 / 3.0))), g.bounce.rgb, 0.2); // a print hides most of the cloth's colour
        let gets = dot(n, g.light.xyz) * mix(back, vec3f(dot(g.lamp.rgb, vec3f(1.0 / 3.0))), seen(at, n, w.clip.xy, 22.0));
        // No cloth here, so none in the alpha: paper keeps its colour when the highlights are rolled off.
        let t = atan2(n.y, n.z) / 1.5708;
        let all = g.paper.x * (1.0 - t) * (1.0 - 2.0 * t) + g.paper.y * 4.0 * t * (1.0 - t) + g.paper.z * t * (2.0 * t - 1.0);
        return vec4f(g.backdrop.rgb * gets / all * falloff(w.ndc) + grain, 0.0);
    }
    let lit = mix(shadow(at, n, w.clip.xy), 1.0, g.fold.x);
    let c = g.backdrop.rgb * mix(0.62, 1.0, lit) * falloff(w.ndc) + grain;
    return vec4f(c, 1.0);
}
