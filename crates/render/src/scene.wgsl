// Draws a whole video frame in one pass: background, shadow, screen, cursor.
// Positions are in output pixels.

struct Scene {
    // Where the recording is drawn: left, top, width, height.
    frame: vec4f,
    // Visible part of the recording, 0 to 1: left, top, width, height.
    view: vec4f,
    // Cursor tip x, y; output pixels per cursor unit; 1 if visible.
    cursor: vec4f,
    background_from: vec4f,
    background_to: vec4f,
    // Output width, height; corner radius; screen pixels per output pixel.
    output: vec4f,
}

@group(0) @binding(0) var<uniform> scene: Scene;
@group(0) @binding(1) var screen: texture_2d<f32>;
@group(0) @binding(2) var screen_sampler: sampler;

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    // One triangle that covers the whole image.
    let corner = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4f(corner * 2.0 - 1.0, 0.0, 1.0);
}

// Distance to a rounded rectangle; negative inside.
fn rounded(p: vec2f, rect: vec4f, radius: f32) -> f32 {
    let half = rect.zw * 0.5;
    let q = abs(p - rect.xy - half) - half + radius;
    return length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - radius;
}

const ARROW = array<vec2f, 7>(
    vec2f(0.0, 0.0), vec2f(0.0, 16.0), vec2f(3.7, 12.6), vec2f(6.1, 18.2),
    vec2f(8.4, 17.2), vec2f(6.0, 11.8), vec2f(11.3, 11.8),
);

// Distance to the arrow outline; negative inside.
fn arrow(p: vec2f) -> f32 {
    var points = ARROW;
    var distance = dot(p - points[0], p - points[0]);
    var side = 1.0;
    var j = 6u;
    for (var i = 0u; i < 7u; i++) {
        let edge = points[j] - points[i];
        let w = p - points[i];
        let near = w - edge * clamp(dot(w, edge) / dot(edge, edge), 0.0, 1.0);
        distance = min(distance, dot(near, near));
        let c = vec3<bool>(p.y >= points[i].y, points[j].y > p.y, edge.x * w.y > edge.y * w.x);
        if all(c) || !any(c) {
            side = -side;
        }
        j = i;
    }
    return side * sqrt(distance);
}

fn sample_screen(p: vec2f) -> vec3f {
    let at = scene.view.xy + (p - scene.frame.xy) / scene.frame.zw * scene.view.zw;
    return textureSampleLevel(screen, screen_sampler, at, 0.0).rgb;
}

@fragment
fn fragment(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let p = position.xy;
    let size = scene.output.xy;
    var color = mix(scene.background_from.rgb, scene.background_to.rgb,
        dot(p / size, vec2f(0.5)));

    // Soft shadow, slightly below the recording.
    let blur = size.y * 0.035;
    let lowered = rounded(p - vec2f(0.0, blur * 0.4), scene.frame, scene.output.z);
    color *= 1.0 - 0.4 * (1.0 - smoothstep(-blur, blur, lowered));

    let inside = clamp(0.5 - rounded(p, scene.frame, scene.output.z), 0.0, 1.0);
    if inside > 0.0 {
        // When shrinking, average four points so thin lines do not vanish.
        let spread = select(0.0, 0.25, scene.output.w > 1.0);
        var pixel = 0.25 * (sample_screen(p + vec2f(-spread, -spread))
            + sample_screen(p + vec2f(spread, -spread))
            + sample_screen(p + vec2f(-spread, spread))
            + sample_screen(p + vec2f(spread, spread)));
        if scene.cursor.w > 0.0 {
            let unit = scene.cursor.z;
            let q = (p - scene.cursor.xy) / unit;
            let shade = arrow(q - vec2f(0.6, 1.6));
            pixel *= 1.0 - 0.35 * (1.0 - smoothstep(-0.5, 3.5, shade));
            let distance = arrow(q) * unit;
            pixel = mix(pixel, vec3f(1.0), clamp(0.5 + 1.2 * unit - distance, 0.0, 1.0));
            pixel = mix(pixel, vec3f(0.05), clamp(0.5 - distance, 0.0, 1.0));
        }
        color = mix(color, pixel, inside);
    }
    return vec4f(color, 1.0);
}
