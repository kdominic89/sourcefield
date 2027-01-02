/*
 * This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
 * If a copy of the MPL was not distributed with this file, You can obtain one at
 * https://mozilla.org/MPL/2.0/.
 */

/** Point clouds and solids of the field, built once as plain vertex data. */

import { TURN } from './scene-camera.js';

/** Different sparkles, one per layer of technologies. */
export const PUFFS = 7;
const GRAINS = 1500;
const FEW = 1000;
/** Corner, normal, distance to the three edges and place on the side. */
export const SOLID_FLOATS = 11;

/** Return repeatable random numbers, evenly spread and around zero. */
function dice() {
    let seed = 7;
    const random = () => (seed = seed * 16807 % 2147483647) / 2147483647;

    return { random, bell: () => (random() + random() + random()) / 1.5 - 1 };
}

/** Seed all particles once. Their order is random, so a prefix is a thinner cluster. */
export function particles(compact) {
    const { random, bell } = dice();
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

/**
 * Seed the grains of discs with two and three arms, of belts and of the sparkle in nebulae.
 * @returns {{data: Float32Array, ranges: Object<string, [number, number]>}} Vertices with start and count by name.
 */
export function grains() {
    const { random, bell } = dice();
    const rows = [];
    const ranges = {};
    const add = (name, count, describe) => {
        ranges[name] = [rows.length / 8, count];
        for (let index = 0; index < count; index += 1) rows.push(...describe(index));
    };
    const disc = (arms, loose, width) => index => {
        const radius = .1 + .98 * random() ** .72;
        const arm = index % arms / arms * TURN + radius * 4.2 + bell() * width;
        const free = index % loose === loose - 1;

        return [radius, free ? random() * TURN : arm, bell(), random(),
            0, .024 + random() ** 6 * .08, random(), 0];
    };

    add('disc2', GRAINS, disc(2, 5, .46));
    add('disc3', GRAINS, disc(3, 6, .34));
    add('belt', FEW, () => [0, random() * TURN, bell(), random(), 0, .016 + random() ** 5 * .05, random(), 0]);

    for (let layer = 0; layer < PUFFS; layer += 1) {
        const knots = Array.from({ length: 9 }, () =>
            [bell() * .75, bell() * .75, bell() * .6, .16 + random() * .3]);

        add(`puff${layer}`, FEW, index => {
            const [x, y, z, width] = index % 3 ? knots[index % 9] : [0, 0, 0, .75];

            return [x + bell() * width, y + bell() * width, z + bell() * width * .9, random(),
                0, .022 + random() ** 6 * .085, random(), 0];
        });
    }

    return { data: new Float32Array(rows), ranges };
}

/** Add one flat face as triangles. Borders between its triangles stay invisible. */
function addFace(rows, corners, sides) {
    const [first, second, third] = corners;
    const [a, b] = [second, third].map(corner => corner.map((value, axis) => value - first[axis]));
    let normal = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    const middle = [0, 1, 2].map(axis => corners.reduce((sum, corner) => sum + corner[axis], 0));
    const length = Math.hypot(...normal);
    const inward = normal.reduce((sum, value, axis) => sum + value * middle[axis], 0) < 0;

    normal = normal.map(value => (inward ? -value : value) / length);
    if (inward) [corners, sides] = [corners, sides].map(list => list?.toReversed());

    for (let index = 1; index + 1 < corners.length; index += 1) {
        [0, index, index + 1].forEach((corner, position) => {
            const edges = [0, 0, 0];
            edges[position] = 1;
            if (corners.length === 4) edges[index === 1 ? 1 : 2] = 1;

            rows.push(...corners[corner], ...normal, ...edges, ...(sides?.[corner] ?? [9, 9]));
        });
    }
}

function crystal() {
    const rows = [];
    const ring = height => Array.from({ length: 6 }, (_, index) =>
        [Math.cos(index * TURN / 6) * .56, height, Math.sin(index * TURN / 6) * .56]);
    const [upper, lower] = [ring(.42), ring(-.42)];

    for (let index = 0; index < 6; index += 1) {
        const next = (index + 1) % 6;
        addFace(rows, [upper[index], upper[next], lower[next], lower[index]]);
        addFace(rows, [upper[index], upper[next], [0, 1.12, 0]]);
        addFace(rows, [lower[index], lower[next], [0, -1.12, 0]]);
    }

    return rows;
}

/** A cube with cut edges and corners. */
function safe() {
    const rows = [];
    const [outer, inner] = [.66, .56];
    const signs = [-1, 1];
    const sides = [[-1, -1], [1, -1], [1, 1], [-1, 1]];
    const point = (axes, values) => {
        const result = [0, 0, 0];
        axes.forEach((axis, index) => { result[axis] = values[index]; });

        return result;
    };

    for (const axis of [0, 1, 2]) {
        const axes = [axis, axis ? 0 : 2, axis === 1 ? 2 : 1];
        for (const sign of signs) {
            addFace(rows, sides.map(([u, v]) => point(axes, [sign * outer, u * inner, v * inner])), sides);
        }
    }

    for (const axes of [[0, 1, 2], [1, 2, 0], [0, 2, 1]]) {
        for (const a of signs) {
            for (const b of signs) {
                addFace(rows, [[outer, inner, -inner], [inner, outer, -inner], [inner, outer, inner],
                    [outer, inner, inner]].map(([x, y, z]) => point(axes, [a * x, b * y, z])));
            }
        }
    }

    for (const a of signs) {
        for (const b of signs) {
            for (const c of signs) {
                addFace(rows, [[outer, inner, inner], [inner, outer, inner], [inner, inner, outer]]
                    .map(([x, y, z]) => [a * x, b * y, c * z]));
            }
        }
    }

    return rows;
}

/** Return both solids behind each other, with start and count of their vertices. */
export function solids() {
    const [open, sealed] = [crystal(), safe()];
    const count = open.length / SOLID_FLOATS;

    return {
        data: new Float32Array([...open, ...sealed]),
        ranges: { open: [0, count], sealed: [count, sealed.length / SOLID_FLOATS] },
    };
}
