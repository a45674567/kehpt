// GLSL adaptation of Kehpt's mixer, based on LightCraft b752b5f and craft-libs b2d2a1e.
// Copyright (c) 2026 ArtCraft Team and the LightCraft and craft-libs contributors.
// MIT license. See LICENSES-THIRD-PARTY.md for notices and modifications.
// Keep this stage in step with kehpt_render::colour::Mixer. The CPU
// mixer consumes encoded bytes. Apply it to each texel before filtering.
uniform vec4 bands[8]; // hue, saturation, luminance, centre in radians
uniform vec2 vibranceSkin;
const float PI = 3.141592653589793;
const float TAU = 2.0 * PI;

vec3 decodeSrgb(vec3 v) {
    return mix(pow((v + 0.055) / 1.055, vec3(2.4)), v / 12.92,
               lessThanEqual(v, vec3(0.04045)));
}

vec3 toLab(vec3 v) {
    vec3 lms = pow(vec3(
        dot(v, vec3(0.41222146, 0.53633255, 0.051445995)),
        dot(v, vec3(0.2119035, 0.6806995, 0.10739696)),
        dot(v, vec3(0.08830246, 0.28171885, 0.6299787))
    ), vec3(1.0 / 3.0));
    return vec3(
        dot(lms, vec3(0.21045426, 0.7936178, -0.004072047)),
        dot(lms, vec3(1.9779985, -2.4285922, 0.4505937)),
        dot(lms, vec3(0.025904037, 0.78277177, -0.80867577))
    );
}

vec3 fromLab(vec3 lab) {
    vec3 root = vec3(
        dot(lab, vec3(1.0, 0.39633778, 0.21580376)),
        dot(lab, vec3(1.0, -0.105561346, -0.06385417)),
        dot(lab, vec3(1.0, -0.08948418, -1.2914855))
    );
    vec3 lms = root * root * root;
    return clamp(vec3(
        dot(lms, vec3(4.0767417, -3.3077116, 0.23096994)),
        dot(lms, vec3(-1.268438, 2.6097574, -0.34131938)),
        dot(lms, vec3(-0.0041960863, -0.7034186, 1.7076147))
    ), 0.0, 1.0);
}

vec3 adjustment(float angle) {
    float h = mod(angle, TAU);
    if (h < bands[0].w) h += TAU;
    int left = 0;
    for (int i = 1; i < 8; i++) {
        if (bands[i].w <= h) left = i;
    }
    int right = (left + 1) % 8;
    float endHue = bands[right].w + (right == 0 ? TAU : 0.0);
    float t = (h - bands[left].w) / (endHue - bands[left].w);
    return mix(bands[left].rgb, bands[right].rgb, 0.5 - 0.5 * cos(t * PI));
}

vec3 mixColour(vec3 encoded) {
    if (encoded.r == encoded.g && encoded.g == encoded.b) return encoded;
    vec3 lab = toLab(decodeSrgb(encoded));
    float c = length(lab.yz);
    float h = atan(lab.z, lab.y);
    vec3 trim = adjustment(h);
    float vibrance = vibranceSkin.x;
    if (vibrance == 0.0 && all(equal(trim, vec3(0.0)))) return encoded;
    float amount = min(c / 0.12, 1.0);
    h += trim.x * amount;
    c *= max(1.0 + trim.y, 0.0);
    float l = lab.x + trim.z * amount * sqrt(max(lab.x, 0.05));
    if (vibrance != 0.0) {
        float low = 1.0 - clamp(c / 0.22, 0.0, 1.0);
        float d = (mod(h - vibranceSkin.y + PI, TAU) - PI) / 0.35;
        float skin = vibrance > 0.0 ? 1.0 - 0.6 * exp(-d*d) : 1.0;
        c *= max(1.0 + vibrance * low * low * skin * 1.2, 0.0);
    }
    vec3 rgb = fromLab(vec3(clamp(l, 0.0, 1.0), c * cos(h), c * sin(h)));
    return floor(srgb(rgb) * 255.0 + 0.5) / 255.0;
}
