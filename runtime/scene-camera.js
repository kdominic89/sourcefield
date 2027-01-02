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

    return [width / 2 + dot(offset, axes.right) * scale, height / 2 - dot(offset, axes.up) * scale, scale, depth];
}

/** Move a camera until all boxes fill the free part of the stage. */
export function fit(boxes, yaw, pitch, free, size) {
    const camera = { target: [0, 0, 0], yaw, pitch, distance: 30 };
    if (!boxes.length) return camera;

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
