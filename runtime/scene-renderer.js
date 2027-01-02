/*
 * This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
 * If a copy of the MPL was not distributed with this file, You can obtain one at
 * https://mozilla.org/MPL/2.0/.
 */

/** Draw one prepared frame with WebGL2, or the same frame with a plain 2D canvas. */

import { FOCAL, TURN, discPlane, project } from './scene-camera.js';
import { COLLAPSE, SHADERS } from './scene-shaders.js';
import { PUFFS, SOLID_FLOATS, grains, particles, solids } from './scene-shapes.js';

const SEGMENTS = 40;
const LINE_FLOATS = 26;
const GLOW_FLOATS = 8;
/** Nebulae are soft, so a small picture of them keeps the frame rate on every machine. */
const FOG_WIDTH = 800;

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

/** Order points from the far side of the view to the near one. */
const toward = (point, { back }) => point.reduce((sum, value, axis) => sum + value * back[axis], 0);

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
        this.dustArray = this.fixed(this.dust.data, [[0, 4], [1, 4]], 8);
        this.grains = grains();
        this.grainArray = this.fixed(this.grains.data, [[0, 4], [1, 4]], 8);
        this.solids = solids();
        this.solidArray = this.fixed(this.solids.data, [[0, 3], [1, 3], [2, 3], [3, 2]], SOLID_FLOATS);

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

        this.image = this.picture(384, 240);
        // The size of the stage decides about this picture once it is needed.
        this.fog = null;
        gl.disable(gl.DEPTH_TEST);
    }

    /** Keep vertices that never change. */
    fixed(data, layout, floats) {
        const { gl } = this;

        return this.array(() => {
            gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
            gl.bufferData(gl.ARRAY_BUFFER, data, gl.STATIC_DRAW);
            this.attributes(layout, floats);
        });
    }

    /** Create a small picture to draw into before it is stretched over the stage. */
    picture(width, height) {
        const { gl } = this;
        const texture = gl.createTexture();
        const target = gl.createFramebuffer();
        gl.bindTexture(gl.TEXTURE_2D, texture);
        gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, width, height, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);

        for (const [key, value] of [[gl.TEXTURE_MIN_FILTER, gl.LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR],
            [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]]) {
            gl.texParameteri(gl.TEXTURE_2D, key, value);
        }

        gl.bindFramebuffer(gl.FRAMEBUFFER, target);
        gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, texture, 0);
        gl.bindFramebuffer(gl.FRAMEBUFFER, null);

        return { texture, target, width, height };
    }

    /** Draw into a picture, then return to the whole canvas. */
    into({ target, width, height }, draw) {
        const { gl, canvas } = this;
        gl.bindFramebuffer(gl.FRAMEBUFFER, target);
        gl.viewport(0, 0, width, height);
        draw();
        gl.bindFramebuffer(gl.FRAMEBUFFER, null);
        gl.viewport(0, 0, canvas.width, canvas.height);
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
            uShift: [camera.shift[0] * 2 / size.width, -camera.shift[1] * 2 / size.height],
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
        if (frame.clouds.length) this.drawNebulae(frame);
        this.drawDiscs(frame);

        this.lines.upload(frame.lines.map(line => [
            ...line.start, ...line.first, ...line.end, ...line.startColor, line.alpha, ...line.endColor, line.alpha,
            line.width, line.phase, line.pulses, ...line.second, line.style, line.length, line.lit,
        ]));
        this.use('line', frame);
        gl.bindVertexArray(this.lineArray);
        gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 2 * SEGMENTS + 2, frame.lines.length);

        this.drawLights('glow', frame, frame.glows);
        if (frame.flares.length) this.drawLights('flare', frame, frame.flares);
        if (frame.solids.length) this.drawSolids(frame);
    }

    drawLights(program, frame, lights) {
        const { gl, canvas } = this;
        this.glows.upload(lights);
        this.use(program, frame, { uDensity: canvas.width / frame.size.width });
        gl.bindVertexArray(this.glowArray);
        gl.drawArrays(gl.POINTS, 0, lights.length);
    }

    /** Two sheets of every nebula at different depths shift against each other while the view turns. */
    drawNebulae(frame) {
        const { gl, canvas } = this;
        const { axes, camera, light } = frame;
        const width = Math.max(2, Math.min(FOG_WIDTH, Math.round(frame.size.width / 2)));
        const height = Math.max(2, Math.round(width * canvas.height / canvas.width));
        const sheets = frame.clouds.flatMap(cloud => [-1, 1].map(side => ({
            ...cloud, side, center: cloud.center.map((value, axis) => value + cloud.radius * .42 * side *
                [Math.sin(cloud.layer * 2.1), .35, Math.cos(cloud.layer * 2.1)][axis]),
        }))).sort((left, right) => toward(left.center, axes) - toward(right.center, axes));

        if (this.fog?.width !== width || this.fog.height !== height) {
            if (this.fog) {
                gl.deleteTexture(this.fog.texture);
                gl.deleteFramebuffer(this.fog.target);
            }

            this.fog = this.picture(width, height);
        }

        gl.bindVertexArray(this.empty);
        this.into(this.fog, () => {
            gl.clearColor(0, 0, 0, 0);
            gl.clear(gl.COLOR_BUFFER_BIT);

            for (const { center, side, radius, layer, color: [red, green, blue], alpha, live } of sheets) {
                this.use('nebula', frame, {
                    uPlace: [...center, radius * (side > 0 ? 2.05 : 2.35)],
                    uShade: [red, green, blue, alpha * alpha * Math.min(1, live * .7)],
                    uPartner: light ? [red * .8, green * .75, Math.min(1, blue * 1.15 + .1)] :
                        [red * .55 + blue * .28, green * .42 + .06, blue * .55 + .36],
                    uSeed: layer * 7.31 + side * 2.3, uTurn: camera.yaw * .12 * side + layer,
                });
                gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
            }
        });
        this.use('veil', frame);
        gl.bindTexture(gl.TEXTURE_2D, this.fog.texture);
        gl.drawArrays(gl.TRIANGLES, 0, 3);
    }

    /** Small galaxies around projects, belts of repositories and the sparkle inside nebulae. */
    drawDiscs(frame) {
        const { gl } = this;
        const pixels = FOCAL * frame.size.height / 2 * this.canvas.width / frame.size.width;
        const draw = (name, kind, { center, radius, color, alpha, tilt, turn, mirrored = false }) => {
            const [first, second] = discPlane(tilt, turn);
            this.use('swirl', frame, {
                uKind: kind, uPixels: pixels, uPlace: [...center, radius], uShade: [...color, alpha],
                // Arms trail behind the turn, so a disc that turns the other way is mirrored.
                uFirst: first, uSecond: mirrored ? second.map(value => -value) : second,
            });
            gl.drawArrays(gl.POINTS, ...this.grains.ranges[name]);
        };

        gl.bindVertexArray(this.grainArray);
        for (const disc of frame.discs) draw(disc.belt ? 'belt' : `disc${disc.arms}`, disc.belt ? 1 : 0, disc);

        for (const { layer, center, radius, color, alpha, live } of frame.clouds) {
            draw(`puff${layer % PUFFS}`, 2, {
                center, radius: radius * 1.12, color, alpha: alpha * Math.min(1, live),
                tilt: [.2 * Math.sin(layer * 2), .2 * Math.cos(layer * 3)],
                turn: frame.time * .03 * (layer % 2 ? -1 : 1),
            });
        }
    }

    /** Crystals show their far side through the near one. Safes are opaque. */
    drawSolids(frame) {
        const { gl } = this;
        const { right, up, back } = frame.axes;
        const sun = back.map((value, axis) => value * .45 + up[axis] * .72 - right[axis] * .53);

        gl.bindVertexArray(this.solidArray);
        gl.enable(gl.CULL_FACE);

        for (const { center, size, angles: [turn, tip], tint, sealed, seed, alpha } of frame.solids) {
            const [ct, st, cp, sp] = [Math.cos(turn), Math.sin(turn), Math.cos(tip), Math.sin(tip)];

            for (const behind of sealed ? [0] : [1, 0]) {
                gl.cullFace(behind ? gl.FRONT : gl.BACK);
                this.use('solid', frame, {
                    uPlace: [...center, size], uAcross: [ct, sp * st, -cp * st], uUpward: [0, cp, sp],
                    uToward: [st, -sp * ct, cp * ct], uSun: sun, uTint: tint ? [...tint, .8] : [0, 0, 0, 0],
                    uSealed: sealed ? 1 : 0, uAlpha: alpha, uBehind: behind, uSeed: seed * 7,
                });
                gl.drawArrays(gl.TRIANGLES, ...this.solids.ranges[sealed ? 'sealed' : 'open']);
            }
        }

        gl.disable(gl.CULL_FACE);
    }

    drawSky(frame) {
        const { gl } = this;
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
        this.into(this.image, () => {
            this.use('sky', frame,
                { uFirst: this.spots[0], uSecond: this.spots[1], uSize: [size.width, size.height] });
            gl.drawArrays(gl.TRIANGLES, 0, 3);
        });
        this.use('copy', frame);
        gl.bindTexture(gl.TEXTURE_2D, this.image.texture);
        gl.drawArrays(gl.TRIANGLES, 0, 3);
    }

    drawDust(frame) {
        const { gl } = this;
        const { cluster, stream, stars } = this.dust;
        const { hubs } = frame;
        // Several owners share the same number of particles.
        const share = Math.min(1, 2 / Math.max(1, hubs.length));
        const density = this.canvas.width / frame.size.width;
        const common = {
            uMix: frame.mix, uPixels: FOCAL * frame.size.height / 2 * density,
            uFar: 1 + .9 * frame.far + 2 * frame.wide,
        };
        gl.bindVertexArray(this.dustArray);

        for (const [index, hub] of hubs.entries()) {
            const colors = { uInner: hub.color, uOuter: hub.accent, uCore: hub.color.map(value => .6 + .4 * value) };
            this.use('dust', frame, {
                ...common, ...colors, uKind: 0, uHub: [...hub.center, hub.radius],
                uTilt: hub.tilt, uSpin: hub.organization ? -1 : 1, uAge: hub.age, uNova: hub.nova,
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
                    uHub: [...hub.center, hub.radius], uTilt: hub.tilt, uColor: hub.color, uFace: face, uSize: extent,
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
