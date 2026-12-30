/*
 * This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
 * If a copy of the MPL was not distributed with this file, You can obtain one at
 * https://mozilla.org/MPL/2.0/.
 */

/** Draw one prepared frame with WebGL2, or the same frame with a plain 2D canvas. */

import { project } from './scene-layout.js';

const TURN = Math.PI * 2;
const FOCAL = 1 / Math.tan(15 * Math.PI / 180);
const SEGMENTS = 40;
const LINE_FLOATS = 26;
const GLOW_FLOATS = 8;
/** Seconds until a contracting cluster bursts, and until its new arms are complete. */
export const COLLAPSE = 3;
export const NOVA = 12;

const HEAD = `#version 300 es
precision highp float;`;
const CAMERA = `
uniform vec3 uTarget, uRight, uUp, uBack;
uniform vec4 uView; // distance, focal length, aspect ratio, height

vec4 view(vec3 point) {
    vec3 offset = point - uTarget;
    float depth = uView.x - dot(offset, uBack);
    return vec4(dot(offset, uRight) * uView.y / uView.z, dot(offset, uUp) * uView.y, depth * .5 - .5, depth);
}`;
const FULLSCREEN = `${HEAD}
out vec2 at;

void main() {
    vec2 corner = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
    at = corner;
    gl_Position = vec4(corner * 2. - 1., 0, 1);
}`;

const SHADERS = {
    sky: [FULLSCREEN, `${HEAD}
in vec2 at;
out vec4 color;
uniform vec4 uFirst, uSecond;
uniform vec2 uSize;
uniform float uTime, uLight;

float hash(vec2 p) { p = fract(p * vec2(123.34, 345.45)); p += dot(p, p + 34.345); return fract(p.x * p.y); }

float noise(vec2 p) {
    vec2 cell = floor(p), f = fract(p);
    f = f * f * (3. - 2. * f);
    return mix(mix(hash(cell), hash(cell + vec2(1, 0)), f.x),
        mix(hash(cell + vec2(0, 1)), hash(cell + 1.), f.x), f.y);
}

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
    dust: [`${HEAD}${CAMERA}
layout(location=0) in vec4 a;
layout(location=1) in vec4 b;
uniform vec4 uHub;
uniform vec3 uFrom, uInner, uOuter, uCore, uLeft;
uniform float uKind, uSpin, uAge, uNova, uTime, uMix, uPixels, uLight;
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

        point = uHub.xyz + vec3(cos(angle) * radius, height, sin(angle) * radius);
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
        point = a.xyz;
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
    gl_PointSize = clamp(b.y * uPixels / depth, 1., 9. * uPixels / uView.w * 30.);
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
    blast: [`${HEAD}${CAMERA}
uniform vec4 uHub;
uniform float uSize, uFace;
out vec2 at;

void main() {
    at = vec2(gl_VertexID & 1, gl_VertexID >> 1) * 2. - 1.;
    vec2 s = at * uSize;
    gl_Position = view(uHub.xyz + (uFace > .5 ? uRight * s.x + uUp * s.y : vec3(s.x, 0, s.y)));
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
    glow: [`${HEAD}${CAMERA}
layout(location=0) in vec4 place;
layout(location=1) in vec4 shade;
uniform float uDensity;
out vec4 tint;

void main() {
    gl_Position = view(place.xyz);
    gl_PointSize = place.w * uDensity;
    tint = shade;
}`, `${HEAD}
in vec4 tint;
out vec4 color;
uniform float uLight;

void main() {
    float a = pow(max(0., 1. - length(gl_PointCoord - .5) * 2.), 2.4) * tint.a;
    color = vec4(tint.rgb * a, uLight > .5 ? a * .85 : a * .15);
}`],
};

/** Compile one program and collect its uniform locations. */
function compile(gl, [vertex, fragment]) {
    const program = gl.createProgram();

    for (const [type, source] of [[gl.VERTEX_SHADER, vertex], [gl.FRAGMENT_SHADER, fragment]]) {
        const shader = gl.createShader(type);
        gl.shaderSource(shader, source);
        gl.compileShader(shader);
        gl.attachShader(program, shader);
        gl.deleteShader(shader);
    }

    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw new Error('Field shader unavailable');

    const uniforms = {};

    for (let index = gl.getProgramParameter(program, gl.ACTIVE_UNIFORMS); index > 0; index -= 1) {
        const { name } = gl.getActiveUniform(program, index - 1);
        uniforms[name] = gl.getUniformLocation(program, name);
    }

    return { program, uniforms };
}

/** Seed all particles once. Their order is random, so a prefix is a thinner cluster. */
function particles(compact) {
    let seed = 7;
    const random = () => (seed = seed * 16807 % 2147483647) / 2147483647;
    const bell = () => (random() + random() + random()) / 1.5 - 1;
    const cluster = compact ? 7000 : 19000;
    const rows = [];

    for (let index = 0; index < cluster; index += 1) {
        const radius = random() ** .62 * 1.42;
        const arm = Math.floor(random() * 3) / 3 * TURN;
        const spread = bell() * (.32 + .35 * random());

        rows.push(radius, arm + spread / (radius + .35) * .9, bell() * .55 * Math.exp(-radius * 1.1), random(),
            0, .018 + random() ** 7 * .075, random(), random());
    }

    const stream = Math.floor(cluster * .22);

    for (let index = 0; index < stream; index += 1) {
        rows.push(random(), bell(), bell() * .5, random(), 0, .018 + random() ** 6 * .06, random(), random());
    }

    const stars = 1500;

    for (let index = 0; index < stars; index += 1) {
        const angle = random() * TURN;
        const polar = Math.acos(random() * 2 - 1);
        const distance = 52 + random() * 30;

        rows.push(Math.sin(polar) * Math.cos(angle) * distance, Math.cos(polar) * distance,
            Math.sin(polar) * Math.sin(angle) * distance, 0,
            0, .09 + random() ** 8 * .3, random(), random());
    }

    return { data: new Float32Array(rows), cluster, stream, stars };
}

/** Hold instance data in a buffer that grows with the model. */
class Instances {
    constructor(gl, floats) {
        this.gl = gl;
        this.floats = floats;
        this.buffer = gl.createBuffer();
        this.data = new Float32Array(64 * floats);
    }

    bind() {
        this.gl.bindBuffer(this.gl.ARRAY_BUFFER, this.buffer);
    }

    upload(rows) {
        const { gl } = this;
        const length = rows.length * this.floats;

        if (this.data.length < length) this.data = new Float32Array(length * 2);

        rows.forEach((row, index) => this.data.set(row, index * this.floats));
        this.bind();
        gl.bufferData(gl.ARRAY_BUFFER, this.data.subarray(0, length), gl.DYNAMIC_DRAW);
    }
}

/** Distance of the blast wave from its hub. */
export const waveRadius = (nova, radius) =>
    radius * (.3 + 1.22 * (1 - Math.exp(-(nova - COLLAPSE) * 1.25)));

/** Brightness of the burst itself. */
const flash = nova => nova < 0 ? 0 : nova < COLLAPSE ? Math.max(0, (nova - COLLAPSE + .5) / .5) ** 2 :
    Math.exp(-(nova - COLLAPSE) * 1.5);

class WebGLRenderer {
    constructor(canvas, gl) {
        this.canvas = canvas;
        this.gl = gl;
        this.name = 'WebGL2';
        this.lost = false;
        this.build();
        canvas.addEventListener('webglcontextlost', event => {
            event.preventDefault();
            this.lost = true;
        });
        canvas.addEventListener('webglcontextrestored', () => {
            this.build();
            this.lost = false;
            this.onRestore?.();
        });
    }

    build() {
        const { gl } = this;
        this.programs = Object.fromEntries(
            Object.entries(SHADERS).map(([name, source]) => [name, compile(gl, source)]));
        this.dust = particles(window.matchMedia('(max-width: 720px)').matches);
        this.empty = gl.createVertexArray();
        this.dustArray = this.array(() => {
            gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
            gl.bufferData(gl.ARRAY_BUFFER, this.dust.data, gl.STATIC_DRAW);
            this.attributes([[0, 4], [1, 4]], 8);
        });

        this.lines = new Instances(gl, LINE_FLOATS);
        this.lineArray = this.array(() => {
            const strip = Array.from({ length: SEGMENTS + 1 }, (_, index) =>
                [index / SEGMENTS, -1, index / SEGMENTS, 1]).flat();
            gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
            gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(strip), gl.STATIC_DRAW);
            this.attributes([[0, 2]], 2);
            this.lines.bind();
            this.attributes([[1, 3], [2, 3], [3, 3], [4, 4], [5, 4], [6, 3], [7, 3], [8, 3]], LINE_FLOATS, 1);
        });

        this.glows = new Instances(gl, GLOW_FLOATS);
        this.glowArray = this.array(() => {
            this.glows.bind();
            this.attributes([[0, 4], [1, 4]], GLOW_FLOATS);
        });

        this.image = gl.createTexture();
        gl.bindTexture(gl.TEXTURE_2D, this.image);
        gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, 384, 240, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);

        for (const [key, value] of [[gl.TEXTURE_MIN_FILTER, gl.LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR],
            [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]]) {
            gl.texParameteri(gl.TEXTURE_2D, key, value);
        }

        this.target = gl.createFramebuffer();
        gl.bindFramebuffer(gl.FRAMEBUFFER, this.target);
        gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, this.image, 0);
        gl.bindFramebuffer(gl.FRAMEBUFFER, null);
        gl.disable(gl.DEPTH_TEST);
    }

    array(describe) {
        const { gl } = this;
        const result = gl.createVertexArray();
        gl.bindVertexArray(result);
        describe();
        gl.bindVertexArray(null);

        return result;
    }

    attributes(list, floats, divisor = 0) {
        const { gl } = this;
        let offset = 0;

        for (const [index, size] of list) {
            gl.enableVertexAttribArray(index);
            gl.vertexAttribPointer(index, size, gl.FLOAT, false, floats * 4, offset * 4);
            gl.vertexAttribDivisor(index, divisor);
            offset += size;
        }
    }

    /** Select a program and pass scalars and vectors by their length. */
    use(name, frame, values = {}) {
        const { gl } = this;
        const { program, uniforms } = this.programs[name];
        const { camera, axes, size } = frame;
        const shared = {
            uTarget: camera.target, uRight: axes.right, uUp: axes.up, uBack: axes.back,
            uView: [camera.distance, FOCAL, size.width / size.height, size.height],
            uTime: frame.time, uLight: frame.light ? 1 : 0,
        };

        gl.useProgram(program);

        for (const [key, value] of Object.entries({ ...shared, ...values })) {
            if (!uniforms[key]) continue;

            if (Array.isArray(value)) gl[`uniform${value.length}fv`](uniforms[key], value);
            else gl.uniform1f(uniforms[key], value);
        }
    }

    draw(frame) {
        if (this.lost) return;

        const { gl, canvas } = this;
        this.drawSky(frame);
        gl.enable(gl.BLEND);
        gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
        this.drawDust(frame);
        this.drawBlasts(frame);

        this.lines.upload(frame.lines.map(line => [
            ...line.start, ...line.first, ...line.end, ...line.startColor, line.alpha, ...line.endColor, line.alpha,
            line.width, line.phase, line.pulses, ...line.second, line.style, line.length, line.lit,
        ]));
        this.use('line', frame);
        gl.bindVertexArray(this.lineArray);
        gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 2 * SEGMENTS + 2, frame.lines.length);

        this.glows.upload(frame.glows);
        this.use('glow', frame, { uDensity: canvas.width / frame.size.width });
        gl.bindVertexArray(this.glowArray);
        gl.drawArrays(gl.POINTS, 0, frame.glows.length);
    }

    drawSky(frame) {
        const { gl, canvas } = this;
        const { size } = frame;
        const away = [2, 2, .01, 0];
        const place = organization => {
            const hub = frame.hubs.find(candidate => candidate.organization === organization);

            if (!frame.field) return organization ? [size.width / size.height * .84, .4, .55, .55] :
                [size.width / size.height * .2, .62, .55, .62];

            if (!hub) return away;

            const [x, y, scale] = project(hub.center, frame.camera, frame.axes, size);

            return [x / size.height, 1 - y / size.height, Math.max(.28, hub.radius * scale / size.height * 1.15),
                1 + .75 * flash(hub.nova) * frame.mix];
        };
        const targets = [place(false), place(true)];

        this.spots = this.spots?.map((spot, index) =>
            spot.map((value, axis) => value + (targets[index][axis] - value) * (frame.still ? 1 : .08))) ?? targets;
        gl.disable(gl.BLEND);
        gl.bindVertexArray(this.empty);
        gl.bindFramebuffer(gl.FRAMEBUFFER, this.target);
        gl.viewport(0, 0, 384, 240);
        this.use('sky', frame, { uFirst: this.spots[0], uSecond: this.spots[1], uSize: [size.width, size.height] });
        gl.drawArrays(gl.TRIANGLES, 0, 3);
        gl.bindFramebuffer(gl.FRAMEBUFFER, null);
        gl.viewport(0, 0, canvas.width, canvas.height);
        this.use('copy', frame);
        gl.bindTexture(gl.TEXTURE_2D, this.image);
        gl.drawArrays(gl.TRIANGLES, 0, 3);
    }

    drawDust(frame) {
        const { gl } = this;
        const { cluster, stream, stars } = this.dust;
        const { hubs } = frame;
        // Several owners share the same number of particles.
        const share = Math.min(1, 2 / Math.max(1, hubs.length));
        const density = this.canvas.width / frame.size.width;
        const common = { uMix: frame.mix, uPixels: FOCAL * frame.size.height / 2 * density };
        gl.bindVertexArray(this.dustArray);

        for (const [index, hub] of hubs.entries()) {
            const colors = { uInner: hub.color, uOuter: hub.accent, uCore: hub.color.map(value => .6 + .4 * value) };
            this.use('dust', frame, {
                ...common, ...colors, uKind: 0, uHub: [...hub.center, hub.radius],
                uSpin: hub.organization ? -1 : 1, uAge: hub.age, uNova: hub.nova,
            });
            gl.drawArrays(gl.POINTS, 0, Math.floor(cluster * share));

            if (!index) continue;

            this.use('dust', frame, {
                ...common, ...colors, uKind: 1, uHub: [...hub.center, hub.radius],
                uFrom: hubs[0].center, uLeft: hubs[0].color,
            });
            gl.drawArrays(gl.POINTS, cluster, Math.floor(stream * share));
        }

        this.use('dust', frame, { ...common, uKind: 2 });
        gl.drawArrays(gl.POINTS, cluster + stream, stars);
    }

    drawBlasts(frame) {
        const { gl } = this;
        gl.bindVertexArray(this.empty);

        for (const hub of frame.hubs) {
            if (hub.nova < COLLAPSE - .5) continue;

            const size = hub.radius * 1.6;
            const wave = waveRadius(hub.nova, hub.radius);
            const edge = Math.max(0, Math.min(1, (size * .985 - wave) / (hub.radius * .3)));
            const fade = hub.nova < COLLAPSE ? 0 : edge * Math.exp(-(hub.nova - COLLAPSE) * .42);

            for (const [face, extent, alpha] of [
                [1, hub.radius * 1.25, flash(hub.nova) * (frame.light ? .6 : .8)],
                [0, size, fade * (frame.light ? .62 : .72)],
            ]) {
                this.use('blast', frame, {
                    uHub: [...hub.center, hub.radius], uColor: hub.color, uFace: face, uSize: extent,
                    uWave: wave / size, uAlpha: alpha * frame.mix,
                });
                gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
            }
        }
    }
}

/** Keep the same frame usable without WebGL2. */
class FlatRenderer {
    constructor(canvas, context) {
        this.canvas = canvas;
        this.context = context;
        this.name = 'Canvas 2D';
    }

    draw(frame) {
        const { context } = this;
        const { width, height } = frame.size;
        const density = this.canvas.width / width;
        const css = color => color.map(value => Math.round(value * 255)).join(' ');
        const at = point => project(point, frame.camera, frame.axes, frame.size);

        context.setTransform(density, 0, 0, density, 0, 0);
        context.globalAlpha = 1;
        context.fillStyle = frame.light ? '#f3f6fc' : '#050911';
        context.fillRect(0, 0, width, height);

        for (const hub of frame.hubs) {
            const [x, y, scale] = at(hub.center);
            const radius = hub.radius * scale * 1.3;
            const gradient = context.createRadialGradient(x, y, 0, x, y, radius);
            gradient.addColorStop(0, `rgb(${css(hub.color)} / .22)`);
            gradient.addColorStop(1, `rgb(${css(hub.color)} / 0)`);
            context.fillStyle = gradient;
            context.fillRect(x - radius, y - radius, 2 * radius, 2 * radius);
        }

        for (const line of frame.lines) {
            const [start, first, second, end] = [line.start, line.first, line.second, line.end].map(at);
            context.setLineDash([[], [8, 5], [2, 5]][line.style]);
            context.globalAlpha = Math.min(1, line.alpha * .6);
            context.strokeStyle = `rgb(${css(line.endColor)})`;
            context.lineWidth = line.width;
            context.beginPath();
            context.moveTo(start[0], start[1]);
            context.bezierCurveTo(first[0], first[1], second[0], second[1], end[0], end[1]);
            context.stroke();
        }

        for (const dot of frame.dots) {
            const [x, y] = at(dot.point);
            context.globalAlpha = dot.alpha;
            context.fillStyle = `rgb(${css(dot.color)})`;
            context.beginPath();
            context.arc(x, y, dot.size / 2, 0, TURN);
            context.fill();
        }
    }
}

/**
 * Create the best available renderer. A canvas keeps its first context type, so a failed WebGL
 * setup continues on a fresh canvas.
 * @returns {{canvas: HTMLCanvasElement, renderer: object|null}} The canvas in use and its renderer.
 */
export function createRenderer(canvas) {
    const gl = canvas.getContext('webgl2', { alpha: false, antialias: true, powerPreference: 'high-performance' });

    if (gl) {
        try {
            return { canvas, renderer: new WebGLRenderer(canvas, gl) };
        } catch {
            const fresh = canvas.cloneNode();
            canvas.replaceWith(fresh);
            canvas = fresh;
        }
    }

    const context = canvas.getContext('2d');

    return { canvas, renderer: context ? new FlatRenderer(canvas, context) : null };
}
