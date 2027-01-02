/*
 * This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
 * If a copy of the MPL was not distributed with this file, You can obtain one at
 * https://mozilla.org/MPL/2.0/.
 */

/** GLSL sources of the field. */

/** Seconds until a contracting cluster bursts, and until its new arms are complete. */
export const COLLAPSE = 3;
export const NOVA = 12;

const HEAD = `#version 300 es
precision highp float;`;
const CAMERA = `
uniform vec3 uTarget, uRight, uUp, uBack;
uniform vec4 uView; // distance, focal length, aspect ratio, height
uniform vec2 uShift; // middle of the picture, as a part of half the stage

vec4 view(vec3 point) {
    vec3 offset = point - uTarget;
    float depth = uView.x - dot(offset, uBack);
    vec2 place = vec2(dot(offset, uRight) / uView.z, dot(offset, uUp)) * uView.y + uShift * depth;
    return vec4(place, depth * .5 - .5, depth);
}`;
const LEAN = `
vec3 lean(vec3 v, vec2 tilt) {
    float height = v.y * cos(tilt.x) - v.z * sin(tilt.x), depth = v.y * sin(tilt.x) + v.z * cos(tilt.x);
    return vec3(v.x * cos(tilt.y) - height * sin(tilt.y), v.x * sin(tilt.y) + height * cos(tilt.y), depth);
}`;
const NOISE = `
float hash(vec2 p) { p = fract(p * vec2(123.34, 345.45)); p += dot(p, p + 34.345); return fract(p.x * p.y); }

float noise(vec2 p) {
    vec2 cell = floor(p), f = fract(p);
    f = f * f * (3. - 2. * f);
    return mix(mix(hash(cell), hash(cell + vec2(1, 0)), f.x),
        mix(hash(cell + vec2(0, 1)), hash(cell + 1.), f.x), f.y);
}`;
const FULLSCREEN = `${HEAD}
out vec2 at;

void main() {
    vec2 corner = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
    at = corner;
    gl_Position = vec4(corner * 2. - 1., 0, 1);
}`;
const POINT = `${HEAD}${CAMERA}
layout(location=0) in vec4 place;
layout(location=1) in vec4 shade;
uniform float uDensity;
out vec4 tint;

void main() {
    gl_Position = view(place.xyz);
    gl_PointSize = place.w * uDensity;
    tint = shade;
}`;

/** Vertex and fragment source of every program. */
export const SHADERS = {
    sky: [FULLSCREEN, `${HEAD}
in vec2 at;
out vec4 color;
uniform vec4 uFirst, uSecond;
uniform vec2 uSize;
uniform float uTime, uLight;
${NOISE}

float cloud(vec2 p) {
    float weight = .5, sum = 0.;
    for (int octave = 0; octave < 5; octave++) {
        sum += weight * noise(p);
        p = mat2(1.6, 1.2, -1.2, 1.6) * p;
        weight *= .5;
    }
    return sum;
}

float spot(vec2 p, vec4 place) { vec2 d = (p - place.xy) / place.z; return exp(-dot(d, d)); }

void main() {
    vec2 p = vec2(at.x * uSize.x / uSize.y, at.y);
    vec2 warp = vec2(cloud(p * 2.2 + uTime * .012), cloud(p * 2.2 + 7.3 - uTime * .009));
    float density = cloud(p * 2.6 + warp * 1.9);
    float first = spot(p, uFirst), second = spot(p, uSecond);
    float band = exp(-pow((p.y - .52 + (warp.x - .5) * .35) * 2.6, 2.));
    vec3 mint = vec3(.10, .62, .54), violet = vec3(.36, .27, .86);
    vec3 sky = vec3(.10, .38, .74), pink = vec3(.66, .18, .60);
    float k = smoothstep(.30, .85, density);
    vec3 dark = vec3(.012, .018, .040);
    dark += mix(mint, sky, smoothstep(.35, .8, warp.y)) * first * (.05 + .42 * k) * uFirst.w;
    dark += mix(violet, pink, smoothstep(.35, .8, warp.x)) * second * (.045 + .36 * k) * uSecond.w;
    dark += violet * band * k * .13;
    vec3 light = vec3(.955, .967, .988);
    light -= (1. - mix(vec3(.55, .93, .86), vec3(.66, .86, 1.), warp.y)) * first * (.10 + .62 * k) * uFirst.w;
    light -= (1. - mix(vec3(.80, .74, 1.), vec3(1., .78, .93), warp.x)) * second * (.10 + .62 * k) * uSecond.w;
    color = vec4(mix(dark, light, uLight), 1);
}`],
    copy: [FULLSCREEN, `${HEAD}
in vec2 at;
out vec4 color;
uniform sampler2D uImage;

void main() {
    float grain = fract(sin(dot(gl_FragCoord.xy, vec2(12.9898, 78.233))) * 43758.5453);
    color = vec4(texture(uImage, at).rgb + (grain - .5) / 170., 1);
}`],
    // Kinds: 0 cluster of one owner, 1 stream between two owners, 2 distant stars.
    dust: [`${HEAD}${CAMERA}${LEAN}
layout(location=0) in vec4 a;
layout(location=1) in vec4 b;
uniform vec4 uHub;
uniform vec2 uTilt;
uniform vec3 uFrom, uInner, uOuter, uCore, uLeft;
uniform float uKind, uSpin, uAge, uNova, uTime, uMix, uPixels, uLight, uFar;
out vec4 tint;

void main() {
    vec3 point, color;
    float alpha = 1.;

    if (uKind < .5) {
        float radius = a.x * uHub.w, height = a.z * (.5 + .5 * a.x), hot = 0.;
        float angle = a.x * 2.7 * uSpin + a.y - uAge * .085 / (.35 + a.x);

        if (uNova >= 0.) {
            float since = uNova - ${COLLAPSE}., core = (.24 + .2 * b.w) * uHub.w;

            if (since < 0.) {
                float k = smoothstep(0., 1., uNova / ${COLLAPSE}.);
                k *= k;
                radius = mix(radius, core, k);
                height *= 1. - .6 * k;
                angle -= k * 2.6;
                hot = k * .5;
                alpha *= 1. - .45 * k;
            } else {
                float grow = smoothstep(.8 + a.w, 6.8 + 2. * a.w, since), spread = 1. - exp(-since * 1.5);
                radius = mix(mix(core, (.45 + 1.1 * sqrt(b.w)) * uHub.w, spread), radius, grow);
                height = mix(a.z * 1.5 * spread, height, grow);
                angle += (fract(a.w * 7.13 + b.z * 3.7) - .5) * 6.2832 * (1. - grow);
                hot = .75 * exp(-since * .9);
                alpha *= mix(.55, 1., smoothstep(0., 1.5, since));
            }
        }

        point = uHub.xyz + lean(vec3(cos(angle) * radius, height, sin(angle) * radius), uTilt);
        color = mix(uCore, mix(uInner, uOuter, smoothstep(.45, 1.4, a.x)), smoothstep(0., .45, a.x));
        if (b.z > .86) color = mix(color, uOuter, .8);
        color = mix(color, vec3(1), uLight > .5 ? 0. : hot);
    } else if (uKind < 1.5) {
        float along = fract(a.x + uTime * .012);
        vec3 way = uHub.xyz - uFrom, side = normalize(cross(way, vec3(0, 1, 0)) + 1e-5);
        point = uFrom + way * along + side * sin(along * 6.2832) * 1.5 +
            vec3(a.y, a.z, a.w - .5) * .8 * (.35 + sin(along * 3.1416));
        alpha = sin(along * 3.1416) * .9;
        color = mix(uLeft, uInner, smoothstep(.1, .9, along));
    } else {
        point = a.xyz * uFar;
        color = mix(vec3(.75, .84, 1.), vec3(1., .9, .8), b.z);
        alpha = .45 + .4 * sin(uTime * (.4 + b.w) + b.z * 40.);
    }

    if (uKind < 1.5) {
        vec3 loose = uTarget + uRight * (b.z - .5) * uView.x * 1.5 + uUp * (b.w - .5) * uView.x * .8 -
            uBack * (4. + a.w * 9.);
        point = mix(loose, point, uMix);
        alpha *= mix(.30, 1., uMix);
    }

    gl_Position = view(point);
    float depth = max(gl_Position.w, .2);
    gl_PointSize = clamp(b.y * (uKind > 1.5 ? uFar : 1.) * uPixels / depth, 1., 9. * uPixels / uView.w * 30.);
    alpha *= smoothstep(.6, 3., depth);
    if (uLight > .5) { color = color * color * .62; alpha *= .8; }
    tint = vec4(color, alpha);
}`, `${HEAD}
in vec4 tint;
out vec4 color;
uniform float uLight;

void main() {
    float a = smoothstep(1., 0., length(gl_PointCoord - .5) * 2.);
    a *= a * tint.a * (uLight > .5 ? .75 : .62);
    color = vec4(tint.rgb * a, uLight > .5 ? a : 0.);
}`],
    line: [`${HEAD}${CAMERA}
layout(location=0) in vec2 strip;
layout(location=1) in vec3 start;
layout(location=2) in vec3 first;
layout(location=3) in vec3 end;
layout(location=4) in vec4 startColor;
layout(location=5) in vec4 endColor;
layout(location=6) in vec3 shape; // width, phase, pulses
layout(location=7) in vec3 second;
layout(location=8) in vec3 dash; // style, length in pixels, pulse strength
out vec4 tint;
out vec2 at;
flat out vec3 form;
flat out vec3 pattern;

vec3 curve(float t) {
    float i = 1. - t;
    return start * i * i * i + first * 3. * i * i * t + second * 3. * i * t * t + end * t * t * t;
}

void main() {
    float t = strip.x;
    vec4 here = view(curve(t)), next = view(curve(t + .01));
    vec2 way = next.xy / next.w - here.xy / here.w;
    way.x *= uView.z;
    way = normalize(way + 1e-6);
    float reach = strip.y * (shape.x + 5.);
    here.xy += vec2(-way.y / uView.z, way.x) * reach * 2. / uView.w * here.w;
    gl_Position = here;
    tint = mix(startColor, endColor, t);
    at = vec2(reach, t);
    form = shape;
    pattern = dash;
}`, `${HEAD}
in vec4 tint;
in vec2 at;
flat in vec3 form;
flat in vec3 pattern;
out vec4 color;
uniform float uTime, uLight;

void main() {
    float d = abs(at.x);
    float core = smoothstep(form.x * .5 + .7, form.x * .5 - .5, d), halo = exp(-d * d * .10) * .20;
    float phase = fract(at.y * form.z - uTime * .16 + form.y);
    float pulse = smoothstep(.72, .985, phase) * smoothstep(1., .985, phase) * pattern.z;

    if (pattern.x > .5) {
        float period = pattern.x < 1.5 ? 14. : 7.;
        float g = fract((at.y * pattern.y - uTime * 7.) / period);
        if (pattern.x < 1.5) core *= smoothstep(0., .1, g) * smoothstep(.66, .56, g);
        else core = smoothstep(1.9, .9, length(vec2((g - .5) * period, d))) * 1.25;
        halo *= .6;
    }

    float a = (core * (.34 + pulse * .95) + halo * (.5 + pulse * 2.4)) * tint.a;
    a *= smoothstep(0., .02, at.y) * smoothstep(1., .98, at.y);
    vec3 c = mix(tint.rgb, uLight > .5 ? tint.rgb * .8 : vec3(1), pulse * core * .55);
    color = vec4(c * a, uLight > .5 ? a : a * .35);
}`],
    // A wave in the plane of the cluster, and a soft light that faces the camera.
    blast: [`${HEAD}${CAMERA}${LEAN}
uniform vec4 uHub;
uniform vec2 uTilt;
uniform float uSize, uFace;
out vec2 at;

void main() {
    at = vec2(gl_VertexID & 1, gl_VertexID >> 1) * 2. - 1.;
    vec2 s = at * uSize;
    gl_Position = view(uHub.xyz + (uFace > .5 ? uRight * s.x + uUp * s.y : lean(vec3(s.x, 0, s.y), uTilt)));
}`, `${HEAD}
in vec2 at;
out vec4 color;
uniform vec3 uColor;
uniform float uFace, uAlpha, uWave, uSize, uLight;

void main() {
    float d = length(at), a;
    vec3 c = uColor;

    if (uFace > .5) {
        float g = max(0., 1. - d);
        a = (g * g * .5 + pow(g, 6.) * .8) * uAlpha;
        c = mix(c, vec3(1), uLight > .5 ? 0. : pow(g, 3.) * .8);
    } else {
        float x = (d - uWave) * uSize, t = atan(at.y, at.x);
        float ripple = .8 + .2 * sin(t * 5. + uWave * 4.) * sin(t * 3. - 1.7);
        a = (exp(-x * x * (x > 0. ? 26. : 7.)) * ripple + .3 * exp(x * 1.1) * step(x, 0.)) * uAlpha *
            smoothstep(1., .9, d);
        c = mix(c, vec3(1), uLight > .5 ? 0. : exp(-x * x * 30.) * .55);
    }

    color = vec4(c * a, uLight > .5 ? a : a * .2);
}`],
    glow: [POINT, `${HEAD}
in vec4 tint;
out vec4 color;
uniform float uLight;

void main() {
    float a = pow(max(0., 1. - length(gl_PointCoord - .5) * 2.), 2.4) * tint.a;
    color = vec4(tint.rgb * a, uLight > .5 ? a * .85 : a * .15);
}`],
    // A disc around one project, a thin belt of repositories, or the sparkle inside a nebula.
    swirl: [`${HEAD}${CAMERA}
layout(location=0) in vec4 a;
layout(location=1) in vec4 b;
uniform vec4 uPlace, uShade; // center and radius, color and alpha
uniform vec3 uFirst, uSecond;
uniform float uKind, uPixels, uLight; // kinds: 0 disc, 1 belt, 2 sparkle
out vec4 tint;

void main() {
    vec3 normal = cross(uSecond, uFirst), offset;

    if (uKind > 1.5) {
        offset = uFirst * a.x + uSecond * a.y + normal * a.z;
    } else {
        bool belt = uKind > .5;
        float radius = belt ? 1. + a.z * .035 : a.x;
        float height = belt ? (a.w - .5) * .02 : a.z * .16 * (1.15 - a.x);
        offset = uFirst * cos(a.y) * radius + uSecond * sin(a.y) * radius + normal * height;
    }

    gl_Position = view(uPlace.xyz + offset * uPlace.w);
    gl_PointSize = clamp(b.y * uPixels / max(gl_Position.w, .2), 1., 9.);
    vec3 color = uShade.rgb;
    if (uKind < .5) color = mix(mix(vec3(1), color, .45), color, smoothstep(.1, .6, a.x));
    if (uKind > 1.5) color = mix(color, vec3(1), b.z > .86 ? .7 : .12);
    if (uLight > .5) color = color * color * .6;
    tint = vec4(color, uShade.a * (uKind > .5 && uKind < 1.5 ? .34 : 1.) * (.45 + .55 * a.w));
}`, `${HEAD}
in vec4 tint;
out vec4 color;
uniform float uLight;

void main() {
    float a = smoothstep(1., 0., length(gl_PointCoord - .5) * 2.);
    a *= a * tint.a;
    color = vec4(tint.rgb * a, uLight > .5 ? a : 0.);
}`],
    // A soft cloud that always faces the camera. Noise gives every layer a shape of its own.
    nebula: [`${HEAD}${CAMERA}
uniform vec4 uPlace;
out vec2 at;

void main() {
    at = vec2(gl_VertexID & 1, gl_VertexID >> 1) * 2. - 1.;
    gl_Position = view(uPlace.xyz + (uRight * at.x + uUp * at.y) * uPlace.w);
}`, `${HEAD}
in vec2 at;
out vec4 color;
uniform vec4 uShade;
uniform vec3 uPartner;
uniform float uTime, uSeed, uLight, uTurn;
${NOISE}

float cloud(vec2 p) {
    float weight = .5, sum = 0.;
    for (int octave = 0; octave < 6; octave++) {
        sum += weight * noise(p);
        p = mat2(1.6, 1.2, -1.2, 1.6) * p + 3.1;
        weight *= .5;
    }
    return sum;
}

float ridges(vec2 p) {
    float weight = .5, sum = 0.;
    for (int octave = 0; octave < 5; octave++) {
        float n = 1. - abs(noise(p) * 2. - 1.);
        sum += weight * n * n;
        p = mat2(1.6, 1.2, -1.2, 1.6) * p + 1.7;
        weight *= .5;
    }
    return sum;
}

void main() {
    float c = cos(uTurn), s = sin(uTurn);
    vec2 p = mat2(c, s, -s, c) * at * 1.55 + uSeed;
    vec2 warp = vec2(cloud(p + uTime * .014), cloud(p + 5.2 - uTime * .011));
    vec2 eddy = vec2(cloud(p * 1.2 + warp * 2.1 + 1.7), cloud(p * 1.2 + warp * 2.1 + 8.3));
    float lane = smoothstep(.50, .78, cloud(p * 1.9 + eddy * 1.3 + 4.4));
    float d = length(at + (warp - .5) * .95);
    float body = smoothstep(1.02, .05, d) * smoothstep(1., .72, length(at));
    float gas = smoothstep(.28, .80, cloud(p * 1.1 + eddy * 2.3));
    float thread = pow(ridges(p * 1.5 + warp * 1.6), 2.4) * 1.5, hot = exp(-d * d * 7.);
    float a = body * (.06 + .56 * gas * gas + .42 * thread * gas + .20 * hot) * (1. - .68 * lane * (1. - .6 * hot));
    vec3 shade = mix(uPartner, uShade.rgb, smoothstep(.25, .68, eddy.x + .12 * hot));
    shade = mix(shade * .72, shade * 1.18, gas);
    shade = mix(shade, vec3(1., .97, .93), clamp(hot * .26 * gas + thread * gas * .24, 0., .42));

    if (uLight > .5) {
        a *= .62;
        shade = mix(uPartner, uShade.rgb, smoothstep(.2, .7, eddy.x));
    }

    a = clamp(a * 1.15, 0., .86) * uShade.a;
    color = vec4(shade * a, a * (uLight > .5 ? 1. : .55));
}`],
    veil: [FULLSCREEN, `${HEAD}
in vec2 at;
out vec4 color;
uniform sampler2D uImage;

void main() {
    float grain = fract(sin(dot(gl_FragCoord.xy, vec2(12.9898, 78.233))) * 43758.5453);
    vec4 fog = texture(uImage, at);
    color = fog + vec4(vec3((grain - .5) / 110.) * step(.004, fog.a), 0.);
}`],
    // Bright stars with a small cross of light, as a telescope shows them.
    flare: [POINT, `${HEAD}
in vec4 tint;
out vec4 color;
uniform float uLight;

void main() {
    vec2 p = (gl_PointCoord - .5) * 2.;
    float d = length(p), core = exp(-d * d * 90.);
    float star = exp(-abs(p.x) * 34.) * exp(-abs(p.y) * 3.6) + exp(-abs(p.y) * 34.) * exp(-abs(p.x) * 3.6);
    float a = (star * .62 + core * 1.3 + exp(-d * 7.) * .34) * smoothstep(1., .25, d) * tint.a;
    vec3 c = mix(tint.rgb, vec3(1), uLight > .5 ? 0. : clamp(core * 1.1 + star * .45, 0., .95));
    color = vec4(c * a, uLight > .5 ? a : a * .1);
}`],
    // Public repositories are clear crystals with light inside, private ones dark safes with a glowing seam.
    solid: [`${HEAD}${CAMERA}
layout(location=0) in vec3 corner;
layout(location=1) in vec3 normal;
layout(location=2) in vec3 edges;
layout(location=3) in vec2 side;
uniform vec4 uPlace;
uniform vec3 uAcross, uUpward, uToward;
out vec3 facing, border, inside;
out vec2 face;

void main() {
    mat3 turn = mat3(uAcross, uUpward, uToward);
    facing = turn * normal;
    border = edges;
    face = side;
    inside = corner;
    gl_Position = view(uPlace.xyz + turn * corner * uPlace.w);
}`, `${HEAD}
in vec3 facing, border, inside;
in vec2 face;
out vec4 color;
uniform vec3 uBack, uSun;
uniform vec4 uTint;
uniform float uSealed, uAlpha, uBehind, uTime, uSeed, uLight;

void main() {
    vec3 normal = normalize(facing);
    if (uBehind > .5) normal = -normal;
    float rim = pow(1. - clamp(dot(normal, uBack), 0., 1.), 2.2), sun = max(dot(normal, uSun), 0.);
    float shine = pow(max(dot(normal, normalize(uSun + uBack)), 0.), 38.);
    vec3 near = smoothstep(vec3(0), fwidth(border) * 1.7 + .012, border);
    float edge = 1. - min(near.x, min(near.y, near.z));
    float beat = .75 + .25 * sin(uTime * 1.3 + uSeed);

    if (uSealed < .5) {
        float core = exp(-dot(inside, inside) * 2.6) * beat;
        vec3 c = mix(vec3(.10, .46, .66), vec3(.55, .93, 1.), rim + sun * .45) +
            vec3(.8, .98, 1.) * core * .75 + shine * 1.2;
        float a = max(mix(.30, .62, rim) + core * .3 + shine * .6, edge * .95);
        c = mix(c, vec3(.88, 1., 1.), edge * .85);
        if (uBehind > .5) { a *= .5; c *= .75; }

        if (uLight > .5) {
            c = mix(vec3(.16, .56, .76), vec3(.70, .90, .97), rim * .5 + sun * .6 + core * .5);
            c = mix(c, vec3(.03, .34, .50), edge * .8);
            a = min(1., a + .25);
        }

        float shade = dot(c, vec3(.33));
        c = mix(c, uTint.rgb * (uLight > .5 ? .35 + shade : .25 + shade * 1.25), uTint.a);
        if (uTint.a > 0. && edge < .5) a *= .62;
        a = min(a, 1.) * uAlpha;
        color = vec4(c * a, a);
        return;
    }

    float seam = smoothstep(.10, .03, abs(face.y)) * step(.30, abs(face.x));
    float hole = max(smoothstep(.20, .15, length(face - vec2(0, .10))),
        smoothstep(.09, .05, abs(face.x)) * step(-.34, face.y) * step(face.y, .1));
    float plate = smoothstep(.34, .30, length(face)) * smoothstep(.26, .29, length(face));
    vec3 c = vec3(.050, .040, .105) + vec3(.20, .16, .38) * sun + vec3(.24, .17, .50) * rim + shine * .5;
    c += vec3(.42, .33, .72) * edge * .75 + vec3(.30, .24, .52) * plate * .6;
    c = mix(c, vec3(.80, .64, 1.) + .25 * hole, clamp(seam + hole, 0., 1.) * beat);
    color = vec4(c * uAlpha, uAlpha);
}`],
};
