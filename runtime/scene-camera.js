/*
 * This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
 * If a copy of the MPL was not distributed with this file, You can obtain one at
 * https://mozilla.org/MPL/2.0/.
 */

/** Camera and rotation in plain numbers, shared by the layout, the animation and both renderers. */

export const TURN = Math.PI * 2;
export const FOCAL = 1 / Math.tan(15 * Math.PI / 180);

export const clamp = (value, low, high) => Math.max(low, Math.min(high, value));

/** Return the right, up and backward directions of a camera. */
export function basis({ yaw, pitch }) {
    const [cy, sy, cp, sp] = [Math.cos(yaw), Math.sin(yaw), Math.cos(pitch), Math.sin(pitch)];

    return { right: [cy, 0, -sy], up: [-sy * sp, cp, -cy * sp], back: [sy * cp, sp, cy * cp] };
}

const dot = (left, right) => left[0] * right[0] + left[1] * right[1] + left[2] * right[2];

/** Project a point to pixels. The result is x, y, pixels per unit and depth. */
export function project(point, camera, axes, { width, height }) {
    const offset = point.map((value, axis) => value - camera.target[axis]);
    const depth = camera.distance - dot(offset, axes.back);
    const scale = FOCAL * height / 2 / Math.max(depth, .1);

    const [x, y] = camera.shift;

    return [width / 2 + x + dot(offset, axes.right) * scale, height / 2 + y - dot(offset, axes.up) * scale,
        scale, depth];
}

/**
 * Keep a point in the middle of the free width and fit all boxes around it.
 * The camera turns around this point, so it stays where it is during every rotation.
 * Names hang below their artwork and the front is larger, so the point stands a little above the middle height.
 */
function fitAround(point, boxes, { yaw, pitch }, free, size) {
    const width = Math.max(1, size.width - free.left - free.right);
    const height = Math.max(1, size.height - free.top - free.bottom);
    const shift = [free.left + width / 2 - size.width / 2, free.top + height / 2 - size.height / 2];
    const camera = { target: [...point], yaw, pitch, distance: 30, shift };
    const axes = basis(camera);
    const middleX = size.width / 2 + shift[0];
    const middle = free.top + height / 2;

    for (let pass = 0; pass < 26; pass += 1) {
        let [side, above, below] = [0, -Infinity, -Infinity];

        for (const box of boxes) {
            const [x, y] = project(box.point, camera, axes, size);
            side = Math.max(side, middleX - x + box.left, x + box.right - middleX);
            above = Math.max(above, middle - y + box.top);
            below = Math.max(below, y + box.bottom - middle);
        }

        const excess = Math.max(side * 2 / width, (above + below) / height);
        shift[1] += (above - below) / 2;

        camera.distance = clamp(camera.distance * (1 + (excess - 1) * .7), 3, 400);
    }

    return camera;
}

/** Move a camera until all boxes fill the free part of the stage, around a pivot if there is one. */
export function fit(boxes, yaw, pitch, free, size, pivot = null) {
    const camera = { target: [0, 0, 0], yaw, pitch, distance: 30, shift: [0, 0] };
    if (!boxes.length) return camera;
    if (pivot) return fitAround(pivot, boxes, camera, free, size);

    const axes = basis(camera);
    const width = Math.max(1, size.width - free.left - free.right);
    const height = Math.max(1, size.height - free.top - free.bottom);

    for (let pass = 0; pass < 26; pass += 1) {
        let [left, right, top, bottom] = [Infinity, -Infinity, Infinity, -Infinity];

        for (const box of boxes) {
            const [x, y] = project(box.point, camera, axes, size);
            left = Math.min(left, x - box.left);
            right = Math.max(right, x + box.right);
            top = Math.min(top, y - box.top);
            bottom = Math.max(bottom, y + box.bottom);
        }

        const scale = FOCAL * size.height / 2 / camera.distance;
        const excess = Math.max((right - left) / width, (bottom - top) / height);
        const x = ((left + right) / 2 - (free.left + width / 2)) / scale;
        const y = ((top + bottom) / 2 - (free.top + height / 2)) / scale;

        camera.target = camera.target.map((value, axis) => value + axes.right[axis] * x - axes.up[axis] * y);
        camera.distance = clamp(camera.distance * (1 + (excess - 1) * .7), 3, 400);
    }

    return camera;
}

/** Lean a vector, first around the horizontal axis and then around the viewing axis. */
export function lean([x, y, z], [forward, aside]) {
    const [cf, sf, ca, sa] = [Math.cos(forward), Math.sin(forward), Math.cos(aside), Math.sin(aside)];
    const height = y * cf - z * sf;

    return [x * ca - height * sa, x * sa + height * ca, y * sf + z * cf];
}

/** Return the two directions that span a leaning disc after some of its turn. */
export function discPlane(tilt, turn) {
    const [cos, sin] = [Math.cos(turn), Math.sin(turn)];

    return [lean([cos, 0, sin], tilt), lean([-sin, 0, cos], tilt)];
}

/** Find a point on a disc from its center, its two directions and polar coordinates. */
export function discPoint(center, [first, second], angle, radius) {
    const [x, y] = [Math.cos(angle) * radius, Math.sin(angle) * radius];

    return center.map((value, axis) => value + first[axis] * x + second[axis] * y);
}
