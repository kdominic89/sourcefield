/*
 * This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
 * If a copy of the MPL was not distributed with this file, You can obtain one at
 * https://mozilla.org/MPL/2.0/.
 */

/** Place one model in three formations. Pure geometry, so it runs without a browser. */

import { LAYERS, SIDES } from './model.js';
import { FOCAL, TURN, basis, clamp, fit, project } from './scene-camera.js';
import { depthLevel, placeGalaxies, placeNebulae } from './scene-depth.js';

const UNIT = 1 / 70;
/** Families above this size use two sides or two rings. */
const LARGE = 12;
/** Least distance in pixels between entries of a ring that show their names. */
const NAME_ROOM = 48;
/** Hubs are placed around this point, so a single hub stands exactly on it. */
const CENTER = [0, 0, 0];
/** Distance of a name from its artwork, its height and the air around it in pixels. */
const [NAME_TOP, NAME_HEIGHT, HUB_NAME_HEIGHT, NAME_AIR] = [4, 17, 24, 3];
/** Rows below this height in pixels use smaller artwork. */
const TIGHT = 25;

/** Split a large family by its two groups, or into equal halves. */
function halves(members) {
    const groups = [...new Set(members.map(member => member.group ?? ''))];
    const middle = Math.ceil(members.length / 2);

    return groups.length === 2 ? groups.map(group => members.filter(member => (member.group ?? '') === group)) :
        [members.slice(0, middle), members.slice(middle)];
}

/** Collect placements of one layout pass. */
class Plan {
    constructor(model, view) {
        this.model = model;
        this.view = view;
        this.size = { width: view.width, height: view.height };
        this.items = new Map();
        this.boxes = [];
        this.hubs = [];
        this.discs = [];
        this.clouds = [];
        this.level = depthLevel(view, model);
        this.repositories = model.repositories.filter(entry => this.shows(entry.domain));
        this.owners = model.owners.filter(owner => this.shows(owner.domain));
        this.narrow = view.width < 720 || (view.width <= 860 && view.height > view.width);
        this.rows = this.narrow || view.width <
            [1000, 1240, 1440][Math.min(2, this.owners.filter(owner => owner.satellites.length > LARGE).length)];
        this.scale = iconScale(this);
        this.artwork = this.scale;
    }

    shows(domain) {
        return this.view.domain === null || domain === this.view.domain;
    }

    /** Place an entry and reserve room for its label. */
    place(id, point, size, mode = 'below', reserve = undefined) {
        const label = this.view.labels.get(id) ?? 40;
        const side = reserve ?? (mode === 'below' ? Math.max(size / 2, label) : size / 2);

        this.items.set(id, { point, size, mode, dim: 1 });
        this.boxes.push({
            id, point, top: size / 2 + 4,
            left: mode === 'left' ? size / 2 + 2 * label : side,
            right: mode === 'right' ? size / 2 + 2 * label + 8 : side,
            bottom: mode === 'below' ? size / 2 + (this.narrow ? 24 : 46) : size / 2,
        });
    }

    fit(free, yaw = 0, pitch = 0, { boxes = this.boxes, pivot = null } = {}) {
        this.camera = fit(boxes, yaw, pitch, free, this.size, pivot);
    }
}

/** Shrink artwork with the free area, so rings never collide in small windows. */
function iconScale({ view: { width, height, insets }, narrow }) {
    const free = height - insets.top - insets.bottom;

    return narrow ? clamp(Math.min(width / 390, free / 440), .7, 1.4) :
        clamp(Math.min(width / 1400, free / 570), .56, 1.2);
}

/** Shapes of the rings that a phone tries: size of the artwork, distance of the hubs, width and height curve. */
const PHONE_SHAPES = [1, .92, .84, .76, .68, .6].flatMap(artwork => [.9, 1, 1.15, 1.3].flatMap(gap =>
    [.85, 1, 1.2, 1.45, 1.7].flatMap(stretch => [.3, .5, .7, 1].map(curve => ({ artwork, gap, stretch, curve })))));

/** Hubs with their projects clockwise on a ring. More than two hubs continue in further rows. */
function arrangeField(plan, shape) {
    const { model, view, narrow } = plan;
    const domains = model.domains.filter(domain => plan.shows(domain.domain));
    const free = Math.max(1, view.height - view.insets.top - view.insets.bottom);
    const columns = narrow ? 1 : domains.length <= 2 ? domains.length :
        clamp(Math.round(Math.sqrt(domains.length * view.width / free)), 2, domains.length);
    const lines = Math.ceil(domains.length / Math.max(1, columns));
    const radius = narrow ? 3.1 : 4.25;
    const gap = (narrow ? 4.15 : 5.85) * shape.gap;
    const stretch = (narrow ? clamp((view.width - 130) / free * 2.25, 1.35, 2.7) : 1.1) * shape.stretch;
    const artwork = shape.artwork * plan.scale *
        Math.min(1, 2 / Math.max(narrow ? lines : columns, narrow ? 1 : 2 * lines - 1));
    const rings = [];

    plan.artwork = artwork;
    plan.items.clear();
    plan.boxes = [];
    plan.hubs = [];
    domains.forEach((domain, index) => {
        const inLine = Math.min(columns, domains.length - Math.floor(index / columns) * columns);
        const center = [(index % columns - (inLine - 1) / 2) * 2 * gap, 0,
            (Math.floor(index / columns) - (lines - 1) / 2) * 2 * gap];
        const owners = model.owners.filter(owner => owner.domain === domain.domain);
        const count = owners.length;
        const organization = domain.scope === 'organization';
        const facing = Math.PI / count + Math.round((count / 2 - 1) / 2) * TURN / count;
        // The first ring leaves a gap towards the next hub, so the line between owners has a free way.
        const start = organization ? Math.PI / 2 + (count % 2 || !narrow ? 0 : Math.PI / count) :
            !narrow && domains.length > 1 ? facing : Math.PI / 2;

        plan.hubs.push({ id: domain.id, domain: domain.domain, center, radius, tilt: [0, 0] });
        plan.place(domain.id, center, artwork * (narrow ? 66 : 124));
        rings.push({ owners, count });

        owners.forEach((owner, position) => {
            const base = (start - position / count * TURN + 2 * TURN) % TURN;
            const angle = !narrow && index && Math.abs(base - Math.PI) < .2 ? base + .08 : base;
            const depth = Math.sin(angle);
            const spread = narrow ? Math.sign(depth) * Math.abs(depth) ** shape.curve : depth;

            plan.place(owner.id, [
                center[0] + Math.cos(angle) * radius * stretch, Math.sin(angle * 2 + index) * .22,
                center[2] - spread * radius,
            ], artwork * (narrow ? 42 : 80));
        });
    });

    plan.fit(view.insets, 0, narrow ? 1.02 : .98, { pivot: CENTER });

    return { rings, radius };
}

/** Measure in pixels how far artwork and names cover each other. An open hub hides the names of its projects. */
function crowding({ items, camera, size, view }, near = null) {
    const axes = basis(camera);
    const placed = [...items].filter(([id]) => !near || near.has(id)).map(([id, item]) => {
        const [x, y, , depth] = project(item.point, camera, axes, size);
        const half = item.size * clamp(camera.distance / depth, .5, 2.2) / 2;
        const label = view.labels.get(id) ?? 40;
        const hub = id.startsWith('domain:');
        const artwork = [x - half, x + half, y - half, y + half];

        return near && !hub ? [artwork] : [artwork,
            [x - label, x + label, y + half + NAME_TOP, y + half + NAME_TOP + (hub ? HUB_NAME_HEIGHT : NAME_HEIGHT)]];
    });
    let sum = 0;

    placed.forEach((first, index) => {
        for (const second of placed.slice(index + 1)) {
            for (const [left, right, top, bottom] of first) {
                for (const other of second) {
                    const width = Math.min(right, other[1]) - Math.max(left, other[0]) + NAME_AIR;
                    const height = Math.min(bottom, other[3]) - Math.max(top, other[2]) + NAME_AIR;
                    if (width > 0 && height > 0) sum += Math.min(width, height);
                }
            }
        }
    });

    return sum;
}

/** Place the field. A phone has little room, so it takes the largest shape that leaves every name readable. */
function placeField(plan) {
    const usual = { artwork: 1, gap: 1, stretch: 1, curve: .7 };
    let shape = usual;

    if (plan.narrow) {
        let least = Infinity;

        for (const candidate of [usual, ...PHONE_SHAPES]) {
            const loss = (1 - candidate.artwork) * 12;
            // Later shapes have smaller artwork, so none of them can win any more.
            if (loss >= least - .5) break;

            arrangeField(plan, candidate);
            const covered = crowding(plan) + loss;
            if (covered < least - .5) [least, shape] = [covered, candidate];
        }
    }

    const { rings, radius } = arrangeField(plan, shape);
    // A crowded ring keeps its artwork apart instead of stacking it.
    const pixels = FOCAL * plan.view.height / 2 / plan.camera.distance;

    for (const { owners, count } of rings) {
        const room = Math.max(12, TURN * radius * pixels / Math.max(1, count) * .72);

        for (const owner of owners) {
            const item = plan.items.get(owner.id);
            item.size = Math.min(item.size, room);
            if (room < 34) item.mode = 'dot';
        }
    }
}

/** Repositories without a place in the ring follow the last project of their owner. */
function withRepositories({ owners, repositories }) {
    const result = [...owners];

    for (const entry of repositories) {
        const last = result.findLastIndex(({ domain }) => domain === entry.domain);
        result.splice(last < 0 ? result.length : last + 1, 0, entry);
    }

    return result;
}

/** One row per project for phones and small windows. Many packages wrap onto further lines. */
function placeRows(plan, free) {
    const { view } = plan;
    const owners = withRepositories(plan);
    const available = view.height - free.top - free.bottom;
    const lines = (owner, most) => clamp(Math.ceil(owner.satellites.length / 9), 1, most);
    const share = (owner, most) => Math.max(1, lines(owner, most) * .55);
    const heightFor = most => available / (owners.reduce((sum, owner) => sum + share(owner, most), 0) + 1);
    // Further lines must not squeeze the rows of the other projects.
    const most = [6, 5, 4, 3].find(count => heightFor(count) >= 26) ?? 2;
    const height = clamp(heightFor(most), 6, 46);
    let y = owners.reduce((sum, owner) => sum + share(owner, most), 1) / 2 * height;

    plan.place('heading:owners', [-165 * UNIT, y * UNIT, 0], 34, 'right');
    if (owners.some(owner => owner.satellites.length)) {
        plan.place('heading:satellites', [8 * UNIT, y * UNIT, 0], 6, 'right', 120);
    }

    y -= height / 2;

    for (const owner of owners) {
        const members = owner.satellites;
        const count = lines(owner, most);
        const own = share(owner, most) * height;
        const gap = own / count;
        const perLine = Math.ceil(members.length / count);
        const step = Math.min(19.5, 176 / Math.max(1, perLine));
        const middle = y - own / 2;

        plan.place(owner.id, [-165 * UNIT, middle * UNIT, 0],
            owner.kind === 'repository' ? Math.min(25, height * .72) : Math.min(34, height), 'right');
        members.forEach((member, position) => plan.place(member.id, [
            (8 + position % perLine * step) * UNIT,
            (middle + ((count - 1) / 2 - Math.floor(position / perLine)) * gap) * UNIT, 0,
        ], Math.min(19, gap * (count > 1 ? .9 : 1), step), 'dot'));
        y -= own;
    }

    plan.fit(free);

    // Wide windows enlarge the distances, so the packages grow with them.
    const growth = clamp(FOCAL * view.height / 2 / plan.camera.distance * UNIT, 1, 1.8);
    for (const item of plan.items.values()) if (item.mode === 'dot') item.size *= growth;
}

/** Limit names beside artwork to the room before the next entry. Returns whether any name is too long. */
function limitNames(plan) {
    const { items, camera, size, view } = plan;
    const axes = basis(camera);
    const placed = [...items].map(([id, item]) => {
        const [x, y] = project(item.point, camera, axes, size);

        return { item, x, y, half: item.size / 2, label: view.labels.get(id) ?? 40 };
    });
    let tight = false;

    for (const { item, x, y, half, label } of placed) {
        if (item.mode !== 'right') continue;

        const start = x + half + 8;
        let end = Infinity;

        for (const other of placed) {
            if (other.x <= x + half) continue;

            const beside = Math.abs(other.y - y) < other.half + 9;
            const name = other.item.mode === 'below' && Math.abs(other.y + other.half + 17 - y) < 20;
            const reach = Math.max(beside ? other.half : 0, name ? other.label + 12 : 0,
                beside && other.item.mode === 'left' ? other.half + 9 + 2 * other.label : 0);
            if (reach) end = Math.min(end, other.x - reach - 8);
        }

        item.room = end - start < 2 * label ? Math.max(24, end - start) : null;
        tight ||= item.room !== null;
    }

    return tight;
}

/** Give each column the width that its names need, keeping the width of the whole arrangement. */
function spreadColumns(plan, stacks) {
    const scale = FOCAL * plan.size.height / 2 / plan.camera.distance;
    const label = id => plan.view.labels.get(id) ?? 40;
    const edges = stacks.map(stack => {
        const own = stack.blocks.flatMap(({ owner }) =>
            [owner.id, `heading:${owner.id}`, ...owner.satellites.map(entry => entry.id)])
            .concat(stack.late.map(entry => entry.id)).filter(id => plan.items.has(id));
        const middle = plan.items.get(stack.blocks[0].owner.id).point[0] * scale;
        const left = Math.max(...stack.blocks.map(({ owner }) => {
            const { size, mode } = plan.items.get(owner.id);
            return mode === 'below' ? Math.max(size / 2, label(owner.id) + 12) : size / 2;
        }));
        const right = Math.max(...own.map(id => {
            const { point, size, mode } = plan.items.get(id);
            return point[0] * scale - middle + (mode === 'right' ? size / 2 + 8 + 2 * label(id) : label(id));
        }));

        return { own, middle, left, right };
    });
    const needs = edges.slice(1).map((edge, index) => edges[index].right + edge.left + 12);
    const total = edges.at(-1).middle - edges[0].middle;
    const spare = (total - needs.reduce((sum, need) => sum + need, 0)) / needs.length;
    // Without enough room, packages first move closer to their project.
    const closer = clamp(-spare, 0, 24);
    let position = edges[0].middle;

    edges.forEach(({ own, middle }, index) => {
        if (index) position += needs[index - 1] + spare;
        // Items and boxes share their points, so the camera sees the new positions as well.
        for (const id of own) {
            const { point } = plan.items.get(id);
            const member = point[0] * scale - middle > 1;
            point[0] += (position - middle - (member ? closer : 0)) / scale;
        }
    });
}

/** Split blocks into columns that read from top to bottom and then to the right, as even as their order allows. */
function readingColumns(blocks, count) {
    const sums = [0];
    for (const { height } of blocks) sums.push(sums.at(-1) + height);

    // High powers punish tall columns most, and still even out the others.
    const cost = (from, to) => (sums[to] - sums[from]) ** 4;
    let best = blocks.map((_, from) => ({ cost: cost(from, blocks.length), ends: [blocks.length] }));

    for (let columns = 2; columns <= count; columns += 1) {
        best = blocks.map((_, from) => {
            let found = best[from];

            for (let to = from + 1; to < blocks.length; to += 1) {
                const sum = cost(from, to) + best[to].cost;
                if (sum < found.cost) found = { cost: sum, ends: [to, ...best[to].ends] };
            }

            return found;
        });
    }

    return (best[0]?.ends ?? []).map((end, index, ends) => blocks.slice(ends[index - 1] ?? 0, end));
}

/** Distribute all projects over columns for one height of a row in pixels. */
function stackColumns({ others, sides, tallest, lanes, late, line }, pixels) {
    // Low windows use smaller artwork, so no name ends up below the next entry.
    const tight = pixels < TIGHT;
    const blocks = others.map(owner => {
        const count = owner.satellites.length;

        return { owner, height: count ? Math.max(count + 1.5, clamp((tight ? 126 : 146) / pixels, 4, 8)) :
            clamp((tight ? 36 : 48) / pixels, 1.6, 2.8) };
    });
    const plain = Math.max(sides.length ? 0 : 1, Math.min(lanes - sides.length, blocks.length));
    const stacks = Array.from({ length: plain + sides.length }, (_, index) => ({
        height: index < sides.length ? tallest : 0, wide: index < sides.length, blocks: [], late: [],
    }));
    const lowest = candidates => candidates.reduce((left, right) => right.height < left.height ? right : left);

    for (const block of blocks.toSorted((left, right) => right.height - left.height)) {
        const stack = lowest(stacks.filter(candidate => !candidate.wide || !block.owner.satellites.length));
        stack.blocks.push(block);
        stack.height += block.height;
    }

    // Balance decides only what stands below the largest family. The columns themselves keep the order.
    for (const wide of sides.length ? [true, false] : [false]) {
        const group = stacks.filter(stack => stack.wide === wide);
        const members = new Set(group.flatMap(stack => stack.blocks));
        const columns = readingColumns(blocks.filter(block => members.has(block)), group.length);

        group.forEach((stack, index) => {
            stack.blocks = columns[index] ?? [];
            stack.height = stack.blocks.reduce((sum, block) => sum + block.height, wide ? tallest : 0);
        });
    }

    // The lower line only adds height if the columns above it leave none.
    const above = Math.max(0, ...stacks.slice(0, late.length).map(stack => stack.height));
    const lower = Math.ceil(late.length / stacks.length);

    late.forEach((entry, index) => stacks[index % stacks.length].late.push(entry));

    return {
        stacks, tight, lower,
        top: Math.max(...stacks.map(stack => stack.height), late.length ? above + lower * line / pixels : 0),
    };
}

/** Balanced columns. The largest family stands between two sides of its own packages. */
function placeColumns(plan, free) {
    const { owners, view } = plan;
    const available = Math.max(1, view.height - free.top - free.bottom);
    const count = owner => owner.satellites.length;
    const large = owners.filter(owner => count(owner) > LARGE).sort((left, right) => count(right) - count(left))[0];
    const sides = large ? halves(large.satellites) : [];
    const tallest = large ? Math.max(...sides.map(side => side.length)) + 2 : 0;
    const others = owners.filter(owner => owner !== large);
    const lanes = large ? 5 : 4;
    const line = clamp(view.height * .056, 38, 50);
    const late = plan.model.domains.flatMap(({ domain }) =>
        plan.repositories.filter(entry => entry.domain === domain));
    // Labels keep their size while rows shrink, so low windows reserve more rows for them.
    const demand = others.reduce((sum, owner) => sum + (count(owner) ? count(owner) + 1.5 : 2), 0) + 2 * tallest;
    const rough = Math.max(1, demand / Math.min(lanes, others.length + 2 * sides.length || 1));
    const parts = { others, sides, tallest, lanes, late, line };
    let pixels = clamp(available / rough * (large ? .84 : 1), 14, 37);
    let columns = stackColumns(parts, pixels);

    // Names need the same pixels in every window, so the rows are measured again with their real height.
    for (let pass = 1; pass < 5; pass += 1) {
        const next = clamp(available / columns.top, 14, 37);
        if (Math.abs(next - pixels) < .2) break;

        pixels = next;
        columns = stackColumns(parts, pixels);
    }

    const { stacks, top, tight, lower } = columns;
    const row = 37;
    const column = clamp((view.width - free.left - free.right) / available * top * row /
        (stacks.length - (large ? .3 : 0)) * (large ? 1 : .94), large ? 270 : 300, 460);
    const small = view.width < 1100;
    const compact = small || tight;
    const gap = large ? clamp(2300 / pixels, 92, 124) : 104;
    const lane = index => (index - (stacks.length - 1) / 2 + (large ? (index ? -.15 : .15) : 0)) * column;
    const size = small ? 23 : tight ? 22 : 32;
    const member = large ? Math.min(size, Math.max(17, available / top * 1.2)) : size;

    if (large) {
        const x = (lane(0) + lane(1)) / 2;
        const level = (top / 2 - tallest / 2) * row;

        plan.place(large.id, [x * UNIT, level * UNIT, 0], small ? 56 : 84);
        plan.place(`heading:${large.id}`, [x * UNIT, (level + (tallest / 2 - .3) * row) * UNIT, 0], 2);
        sides.forEach((side, index) => side.forEach((entry, position) => {
            const offset = (side.length - 1) / 2 - position;
            const curve = (1 - (offset / (side.length / 2)) ** 2) * 26;

            plan.place(entry.id, [
                (x + (index ? 1 : -1) * (Math.min(118, column * .4) + curve)) * UNIT,
                (level + (offset - .6) * row) * UNIT, 0,
            ], member, index ? 'right' : 'left');
        }));
    }

    stacks.forEach((stack, index) => {
        let y = stack.wide ? tallest : 0;
        const x = lane(index) - 84;

        for (const { owner, height } of stack.blocks) {
            const middle = y + height / 2;
            const members = owner.satellites;
            const artwork = members.length ? (compact ? 44 : 62) : (compact ? 34 : 48);
            const at = offset => [(x + gap) * UNIT, (top / 2 - middle + offset) * row * UNIT, 0];

            plan.place(owner.id, [x * UNIT, (top / 2 - middle) * row * UNIT, 0], artwork,
                members.length ? 'below' : 'right');
            if (members.length) plan.place(`heading:${owner.id}`, at(members.length / 2), member, 'right');

            members.forEach((entry, position) =>
                plan.place(entry.id, at((members.length - 1) / 2 - position - .5), member, 'right'));
            y += height;
        }

        stack.late.forEach((entry, position) => plan.place(entry.id, [
            x * UNIT, (-top / 2 + (lower - position - .5) * line / pixels) * row * UNIT, 0,
        ], compact ? 25 : 31, 'right'));
    });

    plan.fit(free);

    const filled = stacks.filter(stack => stack.blocks.length);

    if (limitNames(plan) && !large && filled.length > 1) {
        spreadColumns(plan, filled);
        plan.fit(free);
        limitNames(plan);
    }
}

/** Technologies that a role and the owner filter leave visible. */
function shownTechnologies({ model, view }, role) {
    const everything = role === 'all' && view.domain === null;

    return model.technologies.filter(technology => role === 'personal' ? technology.personal :
        everything || technology.links.some(link =>
            (view.domain === null || link.owner.domain === view.domain) && (role === 'all' || link.role === role)));
}

/** Projects in the middle and technologies on two arcs, grouped by layer. */
function placeCapabilities(plan, free) {
    const { model, owners, view } = plan;
    const phone = view.width < 720;
    const focused = model.byId.get(view.focus);
    const single = focused?.kind === 'technology' ? focused : null;
    const box = { ...free, bottom: phone ? free.bottom + 42 : Math.max(free.bottom + 56, view.insets.dock + 50),
        ...(single ? view.panel : {}) };
    const width = Math.max(200, view.width - box.left - box.right);
    const height = Math.max(120, view.height - box.top - box.bottom);
    const role = single ? 'all' : view.role;
    const shown = phone && single ? [single] : shownTechnologies(plan, role);
    const sides = (phone ? [SIDES.flat()] : SIDES).map(layers => layers
        .map(layer => [layer, shown.filter(item => item.layer === layer)])
        .filter(([, items]) => items.length));
    const length = (groups, spacing) => groups.reduce((sum, [, items]) => sum + items.length + spacing, 0);
    const rows = spacing => Math.max(1, ...sides.map(groups => length(groups, spacing)));
    // Low windows alternate neighbors between two columns. A heading then stands beside the last name above it.
    const dense = !phone && height / rows(1.7) < 15.5;
    const air = phone ? .6 : dense ? 1.5 : .7;
    const spacing = phone ? air : 1 + air;
    const count = rows(spacing);
    const lineHeight = phone ? 22 : 25;
    const row = Math.min(lineHeight, height / count);
    const pill = Math.min(46, height / Math.max(1, owners.length));
    // The inner column starts behind the longest name of the outer one.
    const zigzag = groups => !dense ? 0 : Math.min(width * .17, Math.max(Math.min(126, width * .135),
        30 + 2 * Math.max(0, ...groups.flatMap(([, items]) =>
            items.filter((_, position) => position % 2 === 0).map(item => view.labels.get(item.id) ?? 40)))));
    const half = Math.min(width / 2 - 132, 500);
    const bend = phone ? 14 : Math.min(70, half * .16);

    plan.pill = Math.max(8, Math.min(36, pill - 6));
    plan.role = role;
    // Mobile has only one technology column. Grow the scrollable stage before labels overlap.
    if (phone && !focused) {
        // Insets shrink on low stages. A height that followed them would settle too late to keep the scroll position.
        const { top, bottom } = view.insets.needed ?? view.insets;
        plan.minimumHeight = Math.ceil(top + (box.top - view.insets.top) +
            Math.max(count * lineHeight, owners.length * 34) + bottom + (box.bottom - view.insets.bottom));
    }

    sides.forEach((groups, side) => {
        const direction = side ? 1 : -1;
        const mode = side ? 'right' : 'left';
        const inset = zigzag(groups);
        let y = (length(groups, spacing) - air - 1) / 2;
        const at = shift => [(phone ? 98 - width / 2 :
            direction * (half - bend * (Math.abs(y) / (count / 2)) ** 2 - shift * inset)) * UNIT, y * row * UNIT, 0];

        for (const [layer, items] of groups) {
            if (!phone) {
                plan.place(`layer:${layer}`, at(0), 6, mode);
                y -= 1;
            }

            items.forEach((item, position) => {
                plan.place(item.id, at((position + 1) % 2), 7 + Math.min(item.uses.length, 10) * .5, mode);
                y -= 1;
            });
            y -= air;
        }
    });

    owners.forEach((owner, index) => plan.place(owner.id, [
        phone ? (width / 2 - 73) * UNIT : 0, ((owners.length - 1) / 2 - index) * pill * UNIT, 0,
    ], Math.max(6, Math.min(phone ? 28 : 32, pill - 6)), 'pill', phone ? 72 : 82));

    plan.fit(box);
}

/** A repository has no place in the normal field, so it opens above the ring of its owner. */
function outside({ hubs }, { domain }) {
    const hub = hubs.find(candidate => candidate.domain === domain);

    return hub ? [hub.center[0], 3, hub.center[2] - hub.radius] : [0, 3, 0];
}

/** Fly to one owner and open its satellites in a ring beside the details. */
function focusOwner(plan, owner) {
    const { view, narrow } = plan;
    const item = plan.items.get(owner.id) ?? { point: view.points.get(owner.id) ?? outside(plan, owner) };
    const box = { ...view.insets, ...view.panel };
    const width = view.width - box.left - box.right;
    const height = view.height - box.top - box.bottom;
    const radius = clamp(Math.min(width / 2 - (narrow ? 60 : 96), height / 2 - (narrow ? 30 : 44)), 80, 300);
    const [yaw, pitch, world] = [view.form === 'field' ? .18 : 0, view.form === 'field' ? .5 : 0, 2.1];
    const scale = radius / world;
    const axes = basis({ yaw, pitch });
    const shift = (point, right, up) => point.map((value, axis) =>
        value + axes.right[axis] * right + axes.up[axis] * up);
    const members = owner.satellites;
    const rings = members.length > LARGE ?
        halves(members).sort((left, right) => left.length - right.length) : [members];
    const double = rings.length > 1;

    for (const other of plan.items.values()) other.dim = 0;

    plan.camera = {
        target: item.point, yaw, pitch, distance: FOCAL * view.height / 2 / scale, shift: [
            box.left + width / 2 - view.width / 2, box.top + height / 2 - view.height / 2],
    };
    plan.items.set(owner.id, {
        point: item.point, mode: 'below', dim: 1,
        size: Math.min(radius * (double ? .5 : .95), narrow ? (double ? 52 : 76) : double ? 132 : 190),
    });

    rings.forEach((ring, level) => ring.forEach((member, index) => {
        const offset = !level && double ? .5 : ring.length % 2 ? 0 : .5;
        const angle = (index + offset) / ring.length * TURN - Math.PI / 2;
        const part = double && !level ? .6 : 1;
        const room = TURN * radius * part / ring.length * .8;

        plan.items.set(member.id, {
            point: shift(item.point, Math.cos(angle) * world * part * (narrow ? 1.2 : 1),
                -Math.sin(angle) * world * .92 * part),
            // Without room for its name, an entry shows it on demand only. The details list all of them.
            mode: (narrow && members.length > 10) || room < NAME_ROOM ? 'dot' : 'below', dim: 1,
            size: Math.min(narrow ? (double ? 28 : 32) : double ? 46 : 54, Math.max(10, room)),
        });
    }));
}

/** The details leave a phone a low strip. Widen the ring of the open hub and shrink its artwork until both fit. */
function openHub(plan, entry, near, free) {
    const members = [...plan.items].filter(([id]) => near.has(id)).map(([id, item]) => ({ id, item, ...item }));
    const center = plan.items.get(entry.id).point;
    let least = Infinity;
    let best;

    const arrange = ({ artwork, stretch }) => {
        const boxes = members.map(({ id, item, point, size }) => {
            const half = size * artwork / 2;

            item.size = size * artwork;
            item.point = [center[0] + (point[0] - center[0]) * stretch, point[1], point[2]];

            return { point: item.point, top: half + 4, left: half + 4, right: half + 4,
                bottom: half + (id === entry.id ? 28 : 4) };
        });

        plan.fit(free, plan.camera.yaw, plan.camera.pitch, { boxes, pivot: center });
    };

    for (const artwork of [1, .9, .8, .7, .6, .5]) {
        for (const stretch of [1, 1.25, 1.5, 1.8, 2.2, 2.6]) {
            arrange({ artwork, stretch });
            const covered = crowding(plan, near);
            if (covered < least - .5) [least, best] = [covered, { artwork, stretch }];
        }

        if (least <= 0) break;
    }

    arrange(best);
}

/** Keep one domain or technology and its neighbors bright. */
function highlight(plan, entry) {
    const { view, narrow } = plan;
    const near = new Set(entry.kind === 'domain' ?
        [entry.id, ...plan.owners.filter(owner => owner.domain === entry.domain)
            .flatMap(owner => [owner.id, `heading:${owner.id}`, ...owner.satellites.map(item => item.id)])] :
        [entry.id, `layer:${entry.layer}`, ...entry.uses]);

    for (const [id, item] of plan.items) if (!near.has(id)) item.dim = .16;

    const covered = view.panel.right > view.insets.right || view.panel.bottom > view.insets.bottom;
    if (view.form === 'capabilities' || plan.level || !covered) return;

    const domain = entry.kind === 'domain';
    const air = domain && !narrow ? 28 : 0;
    const box = { ...view.insets, ...view.panel };
    const free = { ...box, left: box.left + air, right: box.right + air };
    // A narrow area looks at the ring from higher up, so it uses the height.
    const steep = domain && !narrow && view.form === 'field' &&
        view.width - box.left - box.right < (view.height - box.top - box.bottom) * 1.35;

    if (domain && narrow && view.form === 'field') {
        openHub(plan, entry, near, free);
        return;
    }

    plan.fit(free, plan.camera.yaw, steep ? 1.3 : plan.camera.pitch,
        domain && view.form === 'field' ? {
            boxes: plan.boxes.filter(({ id }) => near.has(id)), pivot: plan.items.get(entry.id).point,
        } : { boxes: domain ? plan.boxes.filter(({ id }) => near.has(id)) : plan.boxes });
}

/** List visible connections. The color key names an entry or a role that owns the color. */
function connect(plan, focused) {
    const { model, view, items } = plan;
    const links = [];
    const add = (from, to, options) => {
        if (items.has(from) && items.has(to)) links.push({ from, to, ...options });
    };

    if (view.form === 'field') {
        for (const owner of plan.owners) {
            add(`domain:${owner.domain}`, owner.id, { color: owner.id, width: 1.7, bow: .2 });
        }

        for (const hub of plan.hubs.slice(1)) {
            add(plan.hubs[0].id, hub.id, { bridge: true, width: 2.6, bow: .3 });
        }
    }

    for (const owner of plan.owners) {
        if (focused !== owner && (view.form !== 'systems' || plan.rows)) continue;

        for (const member of owner.satellites) {
            add(owner.id, member.id, { color: owner.id, width: 1.3, bow: focused === owner ? .12 : 0 });
        }
    }

    if (focused || (view.form !== 'capabilities' && plan.level < 2)) return links;

    const single = model.byId.get(view.focus)?.kind === 'technology';

    for (const technology of model.technologies) {
        const direction = view.width >= 720 && SIDES[1].includes(technology.layer) ? 1 : -1;

        for (const link of technology.links) {
            if (!single && !['all', 'personal', link.role].includes(plan.role)) continue;

            if (plan.level) {
                add(technology.id, link.owner.id, {
                    role: link.role, width: view.form === 'field' ? 1.1 : 1.25, bow: 0,
                    arc: view.form === 'field' ? 'high' : 'core',
                });
                continue;
            }

            const twins = technology.links.filter(other => other.owner === link.owner);
            const offset = (twins.indexOf(link) - (twins.length - 1) / 2) * 5;

            add(technology.id, link.owner.id, {
                role: link.role, width: 1.25, bow: 0,
                offset: [-direction * 7, offset * .4, direction * (view.width < 720 ? 72 : 82), offset],
            });
        }
    }

    return links;
}

/**
 * Compute positions, camera and connections for one view.
 * @param {object} model Result of `buildModel`.
 * @param {object} view Stage size, insets, label widths, formation, filters and focus.
 * @returns {object} Placements by ID, camera, hubs, links and presentation flags.
 */
export function layoutScene(model, view) {
    const plan = new Plan(model, { panel: {}, points: new Map(), ...view });
    const { insets } = plan.view;
    const free = { ...insets, top: insets.top + (plan.narrow ? 6 : 40) };
    const arranged = plan.owners.length + plan.repositories.length > 0;

    if (view.form === 'field') {
        placeField(plan);
        // The role filter belongs to the capabilities, so the field always shows all technologies.
        if (plan.level) placeGalaxies(plan, shownTechnologies(plan, 'all'));
        plan.role = 'all';
    } else if (plan.level) {
        plan.role = view.focus ? 'all' : view.role;
        placeNebulae(plan, shownTechnologies(plan, plan.role));
    } else if (view.form === 'capabilities') placeCapabilities(plan, free);
    else if (plan.rows) placeRows(plan, free);
    else if (arranged) placeColumns(plan, free);
    else plan.fit(free);

    const entry = model.byId.get(view.focus);
    const focused = entry && !['domain', 'technology'].includes(entry.kind) ? entry.parent ?? entry : null;

    if (focused) {
        focusOwner(plan, focused);
        for (const item of plan.items.values()) item.room = null;
    } else if (entry) highlight(plan, entry);

    return {
        items: plan.items, camera: plan.camera, hubs: plan.hubs, links: connect(plan, focused),
        discs: plan.discs, clouds: plan.clouds, level: plan.level, minimumHeight: plan.minimumHeight, focused,
        pill: plan.pill, rows: plan.rows, compact: plan.narrow || plan.scale < .9,
    };
}

export const HEADINGS = LAYERS.map(([name], index) => ({
    id: `layer:${index}`, kind: 'heading', layer: index, name,
}));
