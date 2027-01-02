/*
 * This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
 * If a copy of the MPL was not distributed with this file, You can obtain one at
 * https://mozilla.org/MPL/2.0/.
 */

/** Place what the zoomed out field shows: owners as galaxies and technologies as nebulae. */

import { LAYERS } from './model.js';
import { TURN, clamp, discPlane, discPoint, lean } from './scene-camera.js';

/** Turn between neighbors that spreads any number of points evenly. */
export const GOLDEN = Math.PI * (3 - Math.sqrt(5));
/** Discs from this number of members on have three arms instead of two. */
const THIRD_ARM = 8;
/** Families above this size show smaller artwork on their disc. */
const CROWDED = 12;

const around = (count, describe) => Array.from({ length: count }, (_, index) => describe(index * TURN / count, index));
const evenly = (left, right, top, bottom) => ({ left, right, top, bottom });

/** Distribute members over the outer part of a disc, the first ones closer to the middle. */
export const memberRadius = (radius, index, count) => radius * (.68 + .36 * Math.sqrt((index + .6) / count));

/** Widen or narrow the free area without leaving the top of the stage. */
function freeArea(plan, { top = 0, bottom = 0, side = 0 }) {
    const { insets } = plan.view;

    return {
        top: Math.max(8, insets.top - top), bottom: Math.max(8, insets.bottom - bottom),
        left: insets.left - side, right: insets.right - side,
    };
}

/** Lean the ring of one owner, and give every project with members a disc of its own. */
function placeProjects(plan, hub, { index, from, grow, shrink }) {
    const { items, artwork } = plan;
    const owners = plan.owners.filter(owner => owner.domain === hub.domain);
    const discs = owners.filter(owner => owner.satellites.length);
    // Many projects share one ring, so their discs must not grow into each other.
    const room = TURN * hub.radius / Math.max(1, owners.length) * .55;

    owners.forEach((owner, position) => {
        const item = items.get(owner.id);
        const members = owner.satellites;
        const ring = lean(item.point.map((value, axis) => (value - from[axis]) * grow), hub.tilt);

        item.point = ring.map((value, axis) => value + hub.center[axis]);
        item.size *= .7 * shrink;

        if (!members.length) {
            plan.boxes.push({ point: item.point, ...evenly(30, 30, 30, 40) });
            return;
        }

        const radius = Math.min(2.05, 1.28 + members.length * .04, room);
        const disc = {
            id: owner.id, around: owner.id, radius, arms: members.length < THIRD_ARM ? 2 : 3, belt: false,
            tilt: [hub.tilt[0] * .5 + .24 + .2 * Math.sin(position * 2.4 + index),
                hub.tilt[1] * .6 + .22 * Math.cos(position * 1.9)],
            // Neighbors turn against each other, counted clockwise around their owner.
            spin: .2 / radius * (discs.indexOf(owner) % 2 ? -1 : 1),
        };

        plan.discs.push(disc);
        plan.boxes.push(...around(8, angle => ({
            point: [item.point[0] + Math.cos(angle) * radius, item.point[1], item.point[2] + Math.sin(angle) * radius],
            ...evenly(12, 12, 12, 12),
        })));

        // From far away members are lights around their project. Closer they show their artwork.
        if (plan.level > 1) return;

        members.forEach((member, place) => items.set(member.id, {
            point: item.point, size: (members.length > CROWDED ? 17 : 23) * artwork, mode: 'dot', dim: 1,
            orbit: { disc: disc.id, angle: place * GOLDEN, radius: memberRadius(radius, place, members.length) },
        }));
    });
}

/** Let repositories without a place in the ring circle outside, public ones apart from private ones. */
function placeBelts(plan, hub, index) {
    const { model, items, artwork, level } = plan;
    const inDomain = entry => entry.domain === hub.domain;

    [false, true].forEach((sealed, order) => {
        const unnamed = model.unnamed.filter(entry => inDomain(entry) && entry.sealed === sealed);
        const named = sealed ? [] : model.repositories.filter(inDomain);
        const entries = [...unnamed];
        const count = unnamed.length + named.length;
        if (!count) return;

        // Evenly spread among the others, so every name has room.
        named.forEach((entry, position) =>
            entries.splice(Math.round((position + .5) * count / named.length), 0, entry));

        const radius = hub.radius * (1.4 + order * .12);
        const disc = {
            id: `${hub.id}:${sealed ? 'private' : 'public'}`, around: hub.id, radius, arms: 0, belt: true, sealed,
            tilt: [hub.tilt[0] + (sealed ? -.3 : .36), hub.tilt[1] + (sealed ? .3 : -.3)], spin: sealed ? -.022 : .03,
        };
        const plane = discPlane(disc.tilt, 0);

        plan.discs.push(disc);
        // Names stand below their artwork and must not reach under the controls.
        plan.boxes.push(...around(12, angle => ({
            point: discPoint(hub.center, plane, angle, radius), ...evenly(20, 20, 20, named.length ? 50 : 20),
        })));
        entries.forEach((entry, position) => {
            const known = entry.kind === 'repository';
            const size = known ? 32 * Math.max(artwork, .8) : (sealed ? 22 : 25) * artwork;

            items.set(entry.id, {
                point: hub.center, size: size * (level > 1 ? known ? .74 : .62 : 1), mode: 'below', dim: 1,
                orbit: {
                    disc: disc.id, radius,
                    angle: (position + .18 * Math.sin(position * 5 + index)) / count * TURN,
                },
            });
        });
    });
}

/**
 * Condense every layer into a nebula on an ellipse, with its technologies evenly inside.
 * @returns {{center: number[], radius: number}[]} The placed nebulae.
 */
function condense(plan, technologies, { width, depth, grow, lift, sizeOf }) {
    const groups = LAYERS.map((_, layer) => ({
        layer, technologies: technologies.filter(technology => technology.layer === layer),
    })).filter(group => group.technologies.length);

    for (const group of groups) group.radius = (.8 + .46 * Math.sqrt(group.technologies.length)) * grow;

    const round = groups.reduce((sum, group) => sum + 2 * group.radius, 0);
    let position = 0;

    groups.forEach((group, index) => {
        const { layer, radius } = group;
        const count = group.technologies.length;
        const angle = (position + radius) / round * TURN;
        const center = [Math.cos(angle) * width, groups.length > 2 ? (index % 2 ? -lift : lift) : 0,
            Math.sin(angle) * depth];

        position += 2 * radius;
        group.center = center;
        plan.clouds.push({ layer, center, radius });
        plan.items.set(`layer:${layer}`, {
            point: [center[0], center[1] + radius + .95 * grow, center[2]], size: 2, mode: 'below', dim: 1,
        });
        group.technologies.forEach((technology, place) => {
            const height = 1 - 2 * (place + .5) / count;
            const ring = Math.sqrt(1 - height * height);
            const turn = place * GOLDEN + layer;
            const distance = count === 1 ? 0 : radius * (.6 + .36 * (place * .618 % 1));

            plan.items.set(technology.id, {
                point: [center[0] + Math.cos(turn) * ring * distance, center[1] + height * distance * .94,
                    center[2] + Math.sin(turn) * ring * distance],
                size: sizeOf(technology), mode: 'below', dim: 1,
            });
        });
    });

    return groups;
}

/** Turn the placed field into galaxies. The second level adds the nebulae of all technologies. */
export function placeGalaxies(plan, technologies) {
    const { model, view, items, hubs, narrow } = plan;
    const wide = plan.level > 1;
    const several = hubs.length > 1;

    plan.boxes = [];
    hubs.forEach((hub, index) => {
        const from = hub.center;
        const grow = narrow ? 1.7 : 1.5;
        const spread = several ? 1.72 : 1;
        const organization = model.byId.get(hub.id).scope === 'organization';

        Object.assign(hub, {
            center: [from[0] * spread, several ? (index % 2 ? -.9 : .9) : 0, from[2] * spread],
            radius: hub.radius * grow, tilt: organization ? [-.16, -.26] : [.1, .2],
        });

        const item = items.get(hub.id);
        item.point = hub.center;
        item.size *= .74 * (wide ? .74 : 1);
        placeProjects(plan, hub, { index, from, grow, shrink: wide ? .7 : 1 });
        placeBelts(plan, hub, index);
    });

    if (!wide) {
        // A phone has no margin beside the stage that a galaxy could reach into.
        plan.fit(freeArea(plan, { top: narrow ? 10 : 52, bottom: 16, side: narrow ? 0 : 30 }),
            narrow ? .2 : .3, narrow ? .8 : .56, { pivot: [0, 0, 0] });
        return;
    }

    // The ellipse is longer where the galaxies need the room. Further rows of owners widen it.
    const reach = axis => Math.max(0, ...hubs.map(hub => Math.abs(hub.center[axis])));
    const long = several ? 24 : 15.5;
    const short = several ? 17 : 15.5;
    const [width, depth] = narrow ? [short * .78, Math.max(long, reach(2) + 15)] :
        [Math.max(long, reach(0) + 13), Math.max(short, reach(2) + 15)];
    const clouds = condense(plan, technologies, {
        width, depth, grow: 1.85, lift: 3.4, sizeOf: ({ uses }) => 6 + Math.min(uses.length, 10) * .6,
    });

    for (const { center, radius } of clouds) {
        plan.boxes.push(...around(8, (angle, index) => ({
            point: [center[0] + Math.cos(angle) * radius * 1.1, center[1] + (index % 2 ? .5 : -.5) * radius,
                center[2] + Math.sin(angle) * radius * 1.1],
            ...(narrow ? evenly(44, 44, 40, 20) : evenly(14, 14, 12, 20)),
        })));
    }

    plan.fit({
        ...freeArea(plan, { top: narrow ? 0 : 66, bottom: 14, side: narrow ? 6 : 30 }), ...view.panel,
    }, .3, narrow ? .86 : .6, { pivot: [0, 0, 0] });
}

/** Gather the projects in the middle and surround them with the nebulae of their technologies. */
export function placeNebulae(plan, technologies) {
    const { owners, view, narrow, scale } = plan;
    const core = owners.length > 4 ? 3.3 : 1.6;

    owners.forEach((owner, index) => {
        const height = 1 - 2 * (index + .5) / owners.length;
        const ring = Math.sqrt(1 - height * height) * core;
        const angle = index * GOLDEN;

        plan.items.set(owner.id, {
            point: [Math.cos(angle) * ring, height * core * .84, Math.sin(angle) * ring],
            size: (narrow ? 28 : 42) * Math.max(scale, .8), mode: 'below', dim: 1,
        });
    });

    const counts = LAYERS.map((_, layer) => technologies.filter(technology => technology.layer === layer).length);
    const round = counts.reduce((sum, count) => sum + (count ? 2 * (.8 + .46 * Math.sqrt(count)) : 0), 0);
    const distance = Math.max(7.6, round * 1.42 / TURN);
    const groups = condense(plan, technologies, {
        width: distance, depth: distance, grow: 1, lift: .9,
        sizeOf: ({ uses }) => 10 + Math.min(uses.length, 10) * .5,
    });
    const reach = distance + Math.max(0, ...groups.map(group => group.radius));
    const side = narrow ? 40 : 10;

    plan.boxes = around(10, angle => [-1.9, 2.6].map(height => ({
        point: [Math.cos(angle) * reach * .86, height, Math.sin(angle) * reach * .88], ...evenly(side, side, 4, 26),
    }))).flat();
    plan.fit({
        ...freeArea(plan, { top: narrow ? 0 : 44, side: 20 }),
        bottom: Math.max(view.insets.bottom + 42, view.insets.dock + 46), ...view.panel,
    }, .35, narrow ? .8 : .66, { pivot: [0, 0, 0] });
}

/** Tell how far out a view really is. Details of a project always use the normal picture. */
export function depthLevel({ form, depth = 0, focus }, model) {
    const kind = model.byId.get(focus)?.kind;
    const near = kind && (kind !== 'technology' || (form === 'field' && depth < 2));
    if (!depth || form === 'systems' || near) return 0;

    return form === 'field' ? clamp(depth, 1, 2) : 1;
}
