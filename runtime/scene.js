/*
 * This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
 * If a copy of the MPL was not distributed with this file, You can obtain one at
 * https://mozilla.org/MPL/2.0/.
 */

/** Animate one model: a canvas for light and motion, and real buttons for artwork and labels. */

import { artworkOf, drawIcon, nodeAccent, resolveIcon } from './icons.js';
import { countUnits } from './providers.js';
import { FOCAL, TURN, basis, clamp, discPlane, discPoint, project } from './scene-camera.js';
import { GOLDEN, depthLevel, memberRadius } from './scene-depth.js';
import { HEADINGS, layoutScene } from './scene-layout.js';
import { createRenderer, waveRadius } from './scene-renderer.js';
import { COLLAPSE, NOVA } from './scene-shaders.js';

/** Personal first, then organizations in profile order. The second color tints the outer arms. */
const OWNERS = [
    [{ dark: '#4de7c2', light: '#087d69' }, '#7acfff'], [{ dark: '#a898ff', light: '#6248b5' }, '#f472b6'],
    [{ dark: '#7acfff', light: '#03699b' }, '#a898ff'], [{ dark: '#ffbd7a', light: '#9a4809' }, '#f472b6'],
    [{ dark: '#f472b6', light: '#be185d' }, '#ffbd7a'],
];
const ROLE_COLORS = {
    built: { dark: '#7acfff', light: '#03699b' }, integrates: { dark: '#ffbd7a', light: '#9a4809' },
    supports: { dark: '#f472b6', light: '#be185d' },
};
/** One color per layer of technologies, for its nebula, its stars and their connections. */
const LAYER_COLORS = [
    { dark: '#58c4ff', light: '#0b6fae' }, { dark: '#a68bff', light: '#5b3fc4' }, { dark: '#ffb35c', light: '#a85a00' },
    { dark: '#45e0b8', light: '#007a5e' }, { dark: '#ff6b78', light: '#bd2338' }, { dark: '#f37bd3', light: '#a82a86' },
    { dark: '#cfe465', light: '#5f7300' },
];
const UNNAMED_COLORS = { open: '#86e6ff', sealed: '#a982ff' };
const BELT_COLORS = { open: [.5, .9, 1], sealed: [.66, .5, 1] };
const STYLES = { built: 0, integrates: 1, supports: 2 };
/** Seconds before the first burst of a cluster, and at least between two bursts of the same one. */
const FIRST_BURST = 90;
const BURST_PAUSE = 180;
/** Seconds that the camera takes its time after the depth changed. */
const FLIGHT = 3.2;
/** Milliseconds between two decisions about crossing names. */
const CULL_PAUSE = 90;
/** Names with a higher rank stay when two of them cross. */
const RANKS = { domain: 3, heading: 2.5, repository: 2.2, project: 2, publication: 2, technology: 1 };

const rgb = hex => [1, 3, 5].map(index => Number.parseInt(hex.slice(index, index + 2), 16) / 255);

/** Join package counts by source for a heading. */
function headingText(owner, providers) {
    const shown = owner.satellites.length;
    const sources = [...new Set(owner.packages.map(member => providers[member.provider] ?? member.provider))];
    const parts = [
        owner.components.length && `${owner.components.length} component${owner.components.length === 1 ? '' : 's'}`,
        sources.length === 1 && countUnits(owner.packages[0].provider, owner.packages.length),
        sources.length > 1 && `${owner.packages.length} on ${
            sources.length > 3 ? `${sources.length} registries` : sources.join(', ')}`,
    ].filter(Boolean).join(' / ');

    return shown < owner.members.length ? `${parts} (${shown} shown)` : parts;
}

/** Seconds until a new entry has reached its place, and the kinds that fly there. */
const ARRIVAL = 1.5;
const ARRIVING = ['project', 'publication', 'package', 'component', 'repository'];
const TRAIL = 26;
/** Milliseconds of the matching animations in the style sheet. */
const LEAVING = 800;
const NOTE = 2200;
const linkKey = link => `${link.from}>${link.to}`;

/** Cut a curve, so a connection can grow from its start. */
export function cutCurve(curve, share) {
    if (share >= 1) return curve;

    const mix = (from, to) => from.map((value, axis) => value + (to[axis] - value) * share);
    const { start, first, second, end } = curve;
    const [a, b, c] = [mix(start, first), mix(first, second), mix(second, end)];
    const [d, e] = [mix(a, b), mix(b, c)];

    return { start, first: a, second: d, end: mix(d, e) };
}

/**
 * Follow a narrowing spiral around a hub to a goal.
 * @param {number[]} goal Place at the end.
 * @param {number[]} hub Center of the spiral.
 * @param {number} share Part of the way that is done, from 0 to 1.
 * @returns {number[]} Place on the way.
 */
export function arrivalPoint(goal, hub, share) {
    const rest = (1 - share) ** 2.4;
    const [x, z] = [goal[0] - hub[0], goal[2] - hub[2]];
    const angle = Math.atan2(z, x) - rest * 1.2;
    const radius = Math.hypot(x, z) * (1 + rest * .7) + rest * 4.5;

    return [hub[0] + Math.cos(angle) * radius, goal[1] + rest * 4.5, hub[2] + Math.sin(angle) * radius];
}

export class Scene {
    /**
     * @param {object} options Stage elements, provider labels and callbacks.
     */
    constructor({ stage, canvas, host, dock, providers, onChange = () => {} }) {
        Object.assign(this, { stage, host, dock, providers, onChange });
        Object.assign(this, createRenderer(canvas));
        this.view = { form: 'field', domain: null, role: 'all', focus: null, depth: 0 };
        this.reduced = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
        this.running = !this.reduced;
        this.immersive = false;
        this.hold = false;
        this.light = false;
        this.panel = () => ({});
        this.entries = new Map();
        this.hubs = [];
        this.links = [];
        this.discs = new Map();
        this.clouds = new Map();
        this.level = 0;
        this.stand = null;
        // How far the view is out on the way to the galaxies, and to the nebulae around them.
        this.far = 0;
        this.wide = 0;
        this.flight = 0;
        this.culled = 0;
        this.clusters = new Map();
        this.size = { width: 1, height: 1 };
        this.density = 1;
        this.camera = { target: [0, 0, 0], yaw: 0, pitch: .9, distance: 30, shift: [0, 0] };
        this.goal = this.camera;
        this.user = { yaw: 0, pitch: 0, x: 0, y: 0 };
        this.zoom = 1;
        this.mix = 1;
        this.time = 0;
        this.last = 0;
        this.slow = 0;
        this.quiet = 0;
        this.turn = 0;
        this.visible = true;
        this.dirty = true;
        this.frames = 0;
        // During a replay, new entries arrive and new connections grow instead of being there at once.
        this.staged = null;
        this.growth = new Map();

        if (this.renderer) this.renderer.onRestore = () => { this.dirty = true; };

        this.bindPointer();
        new IntersectionObserver(([entry]) => {
            this.visible = entry.isIntersecting;
            this.dirty = true;
        }).observe(stage);

        const observer = new ResizeObserver(() => this.resize());
        observer.observe(stage);
        observer.observe(host);
        observer.observe(dock);
        requestAnimationFrame(now => this.step(now));
    }

    get engine() {
        return this.renderer?.name ?? 'Labels only';
    }

    /** Return the color of an owner by its position in the profile. */
    ownerColor(domain, theme = this.theme) {
        return this.seat(domain)[0][theme];
    }

    get theme() {
        return this.light ? 'light' : 'dark';
    }

    seat(domain) {
        const index = this.model?.domains.findIndex(item => item.domain === domain) ?? 0;

        if (this.model?.domains[index]?.scope !== 'organization') return OWNERS[0];

        const organizations = this.model.domains.filter(item => item.scope === 'organization');

        return OWNERS[1 + organizations.findIndex(item => item.domain === domain) % (OWNERS.length - 1)];
    }

    /**
     * Replace the content and keep entries that exist in both models at their place.
     * @returns {number} Seconds until all entries have arrived during a replay, otherwise 0.
     */
    setModel(model, catalog) {
        this.model = model;
        this.catalog = catalog;
        if (!model.byId.has(this.view.focus)) this.view.focus = null;
        if (!model.domains.some(domain => domain.domain === this.view.domain)) this.view.domain = null;

        const headings = [
            ...HEADINGS, { id: 'heading:owners', kind: 'heading', name: 'Projects' },
            { id: 'heading:satellites', kind: 'heading', name: 'Packages and components' },
            ...model.owners.filter(owner => owner.satellites.length).map(owner => ({
                id: `heading:${owner.id}`, kind: 'heading', name: headingText(owner, this.providers),
            })),
        ];
        const drawn = [...model.domains, ...model.owners, ...model.owners.flatMap(owner => owner.satellites),
            ...model.repositories, ...model.unnamed, ...model.technologies, ...headings];
        const previous = this.entries;
        const linked = new Set(this.links.map(linkKey));
        const order = new Map();
        this.entries = new Map();

        for (const item of drawn) {
            const known = previous.get(item.id);
            const entry = known ?? this.createEntry(item);
            entry.arrival = null;
            if (this.staged && (!known || this.staged.first) && ARRIVING.includes(item.kind)) {
                this.stageArrival(entry, item, order);
            }

            previous.delete(item.id);
            entry.item = item;
            this.entries.set(item.id, entry);
            this.paintEntry(entry);
        }

        for (const entry of previous.values()) {
            if (this.staged && entry.shown) {
                entry.element.classList.add('leaving');
                setTimeout(() => entry.element.remove(), LEAVING);
            } else entry.element.remove();
        }

        this.clusters = new Map(model.domains.map((domain, index) => [domain.domain, this.clusters.get(domain.domain) ??
            { age: 0, nova: -1, due: FIRST_BURST * (index + 1) }]));
        this.measure();
        this.layout();

        if (!this.staged) {
            this.growth.clear();
            return 0;
        }

        for (const link of this.links) {
            if (!linked.has(linkKey(link)) || this.staged.first) this.growth.set(linkKey(link), 0);
        }

        return Math.max(0, ...[...this.entries.values()].map(({ arrival }) => arrival ? ARRIVAL - arrival.age : 0));
    }

    /** Let an entry start after the ones before it. Packages wait until their project has its place. */
    stageArrival(entry, item, order) {
        const { parent } = item;
        const turn = parent?.satellites.findIndex(({ id }) => id === item.id) ?? 0;
        const start = order.has(parent?.id) ? order.get(parent.id) + .5 : 0;
        const delay = parent ? start + turn * .12 : order.size * .17;
        if (!parent) order.set(item.id, delay);

        entry.arrival = { age: -delay, trail: [] };
        entry.alpha = 0;
    }

    /** Light up entries and name their new version beside them. */
    mark(marks) {
        for (const [id, text] of marks) {
            const entry = this.entries.get(id);
            if (!entry) continue;

            entry.flash = 0;
            // Rows of packages leave no room for a label, so their project carries it.
            if (entry.item.kind === 'package' && this.view.form !== 'field') continue;

            const note = document.createElement('em');
            note.className = 'news';
            note.textContent = text;
            entry.element.querySelector('.news')?.remove();
            entry.element.append(note);
            setTimeout(() => note.remove(), NOTE);
        }

        this.dirty = true;
    }

    setTheme(light) {
        this.light = light;
        for (const entry of this.entries.values()) this.paintEntry(entry);

        this.measure();
        this.layout();
    }

    createEntry(item) {
        const silent = ['heading', 'unnamed'].includes(item.kind);
        const element = document.createElement(silent ? 'div' : 'button');
        if (!silent) element.type = 'button';

        element.dataset.id = item.id;
        // Without a place, the entry would be painted in the corner and jump from there.
        element.style.setProperty('visibility', 'hidden');
        this.host.append(element);

        return {
            element, position: [0, 0, 0], goal: [0, 0, 0], size: 20, pixels: null, alpha: 0, dim: 0,
            mode: 'below', active: false, born: false, shown: null, half: 40, scale: 70, fog: 1, orbit: null,
        };
    }

    /** Members share the color of their project. */
    entryColor(item, catalog = this.catalog) {
        if (item.kind === 'domain') return this.ownerColor(item.domain);
        if (item.kind === 'technology') return this.light ? '#3f5680' : '#9fb4da';
        if (item.kind === 'heading') return '#8c9bb9';
        if (item.kind === 'unnamed') return UNNAMED_COLORS[item.sealed ? 'sealed' : 'open'];

        const family = item.parent ?? item;

        return nodeAccent(family, artworkOf(catalog, family), this.theme);
    }

    /** Draw the artwork of an entry for lists outside the field, or a dot in its color. */
    artwork(item, catalog = this.catalog) {
        const definition = artworkOf(catalog, item);
        const color = this.entryColor(item, catalog);
        const dotted = ['technology', 'component'].includes(item.kind) || (item.kind === 'package' && !definition);
        if (!dotted) return drawIcon(definition, this.theme, color);

        const bead = document.createElement('i');
        bead.className = 'bead';
        bead.style.setProperty('--color', color);

        return bead;
    }

    /** Draw artwork and label. Text reaches the page through text nodes only. */
    paintEntry(entry) {
        const { item, element } = entry;
        const own = resolveIcon(this.catalog, item.icon);
        const definition = artworkOf(this.catalog, item);
        const color = this.entryColor(item);
        const orb = document.createElement('span');
        const label = document.createElement('span');
        const name = document.createElement('b');
        const note = item.kind === 'domain' ? item.repository_caption ?? item.text : item.text;

        entry.color = rgb(color);
        entry.tint = null;
        element.className = `node node-${item.kind === 'publication' ? 'project' : item.kind}`;
        element.classList.toggle('personal', Boolean(item.personal));
        element.classList.toggle('own-icon', item.kind === 'repository' && Boolean(own));
        element.style.setProperty('--color', color);

        if (item.layer !== undefined) {
            const shade = LAYER_COLORS[item.layer][this.theme];
            entry.tint = rgb(shade);
            element.style.setProperty('--layer', shade);
        }

        if (item.domain && item.kind !== 'technology') {
            element.style.setProperty('--owner', this.ownerColor(item.domain));
        }

        orb.className = 'orb';
        label.className = 'tag';
        name.textContent = item.name;
        label.append(name);

        if (item.kind === 'component' || (item.kind === 'package' && !definition)) {
            const bead = document.createElement('i');
            bead.className = 'bead';
            orb.append(bead);
        } else if (!['technology', 'heading', 'unnamed'].includes(item.kind) && !this.isCrystal(item)) {
            orb.append(drawIcon(definition, this.theme, color));
        }

        if (note && ['project', 'publication', 'domain', 'repository', 'unnamed'].includes(item.kind)) {
            const small = document.createElement('small');
            small.textContent = note;
            label.append(' ', small);
        }

        if (['project', 'repository'].includes(item.kind)) {
            const visibility = document.createElement('small');
            visibility.className = 'visibility';
            visibility.textContent = item.visibility === 'public' ? 'Public repo' : 'Private repo';
            label.append(' ', visibility);
        }

        element.replaceChildren(orb, label);
        if (!['heading', 'unnamed'].includes(item.kind)) {
            const described = [item.label ?? item.name, label.querySelector('small') && note].filter(Boolean);
            element.setAttribute('aria-label', described.join(', '));
        }
    }

    /** Solids are drawn with WebGL2. Without it, a repository keeps the flat artwork. */
    isCrystal(item) {
        return item.kind === 'repository' && this.renderer?.name === 'WebGL2' && !resolveIcon(this.catalog, item.icon);
    }

    measure() {
        for (const entry of this.entries.values()) {
            entry.element.hidden = false;
            entry.shown = null;
            entry.element.classList.remove('cut');
        }

        for (const entry of this.entries.values()) {
            entry.half = entry.element.querySelector('b').offsetWidth / 2 || 40;
        }
    }

    /** Read the stage and reserve the room that the header and the controls cover. */
    resize(reset = true) {
        // The mobile graph can scroll independently. Controls stay relative to the visible stage.
        const { width, height, top } = this.host.getBoundingClientRect();
        if (!width || !height) return;

        this.size = { width, height };
        if (reset) this.density = Math.min(window.devicePixelRatio || 1, 2);

        this.canvas.width = Math.round(width * this.density);
        this.canvas.height = Math.round(height * this.density);

        const narrow = width < 720 || (width <= 860 && height > width);
        const head = this.stage.querySelector('.stage-head').getBoundingClientRect().bottom - top;
        const bottom = this.stage.getBoundingClientRect().bottom;
        const dock = Math.round(bottom - this.dock.getBoundingClientRect().top + 8);
        const side = narrow ? 14 : Math.max(40, width * .045);

        // The title and figures are hidden in immersive mode.
        const needed = { top: this.immersive ? 32 : head + (narrow ? 30 : 48), bottom: dock + (narrow ? 8 : 24) };

        this.insets = {
            left: side, right: side, top: this.immersive ? needed.top : Math.min(height * .3, needed.top),
            bottom: Math.min(height * .45, needed.bottom), dock, needed,
        };
        this.stage.style.setProperty('--dock', `${dock}px`);
        if (reset && this.model) {
            this.measure();
            this.layout();
        }

        this.dirty = true;
    }

    layout(measured = false) {
        if (!this.model || !this.insets) return;

        const level = depthLevel(this.view, this.model);

        if (level !== this.level) {
            this.level = level;
            this.stage.classList.toggle('far', level > 0);
            this.stage.classList.toggle('wide', level > 1);
            // Names have another size far out, and every position depends on their width.
            this.measure();
        }

        const labels = new Map([...this.entries].map(([id, entry]) => [id, entry.half]));
        const points = new Map([...this.entries].filter(([, entry]) => entry.born)
            .map(([id, entry]) => [id, entry.position]));
        const plan = layoutScene(this.model, {
            ...this.view, ...this.size, insets: this.insets, panel: this.panel(), labels, points,
        });

        // A crowded stage has smaller names, which the plan could not know before.
        const resized = plan.compact !== this.stage.classList.contains('compact');
        this.stage.classList.toggle('compact', plan.compact);

        if (resized && !measured) {
            this.measure();
            this.layout(true);
            return;
        }

        // A change of depth is one slow flight. Everything else keeps its usual pace.
        const stand = level ? `${level} ${this.view.form}` : 'near';
        if (this.stand !== null && stand !== this.stand) {
            this.flight = this.view.form === 'systems' ? 0 : FLIGHT;
            this.recenter();
        }

        this.stand = stand;
        this.goal = plan.camera;
        this.links = plan.links;
        this.placeBackground(plan);
        this.stage.dataset.form = this.view.form;
        this.stage.style.setProperty('--cap-height', `${plan.minimumHeight ?? 0}px`);
        this.stage.classList.toggle('rows', plan.rows);
        this.stage.classList.toggle('focused', Boolean(this.view.focus));
        this.stage.classList.toggle('hub-open', this.model.byId.get(this.view.focus)?.kind === 'domain');
        if (plan.pill) this.stage.style.setProperty('--pill', `${plan.pill.toFixed(1)}px`);

        for (const [id, entry] of this.entries) {
            const item = plan.items.get(id);
            const parent = entry.item.parent && this.entries.get(entry.item.parent.id);

            entry.active = Boolean(item);
            entry.dim = item?.dim ?? 0;
            entry.orbit = item?.orbit ? { ...item.orbit, disc: this.discs.get(item.orbit.disc) } : null;

            if (item) {
                Object.assign(entry, { goal: item.point, size: item.size, mode: item.mode });
                if (!entry.born) {
                    entry.position = [...(parent?.born ? parent.position : item.point)];
                    entry.born = true;
                }
            } else if (parent) {
                entry.goal = parent.goal;
            }

            const reachable = entry.active && entry.dim > .1 && entry.item.kind !== 'unnamed';
            entry.element.dataset.mode = entry.mode;
            entry.element.classList.toggle('cut', Boolean(item?.room));
            if (item?.room) entry.element.style.setProperty('--room', `${item.room.toFixed(1)}px`);
            entry.element.setAttribute('aria-hidden', String(!reachable));
            if (entry.element.localName === 'button') entry.element.tabIndex = reachable ? 0 : -1;
        }

        this.dirty = true;
        this.onChange();
    }

    /** Let galaxies and nebulae fade on their own, and hubs travel during a flight. */
    placeBackground(plan) {
        const before = new Map(this.hubs.map(hub => [hub.id, hub]));
        this.hubs = plan.hubs.map(hub => {
            const { center, radius, tilt } = hub;
            const from = this.flight > 0 && before.get(hub.id);

            return { ...hub, goal: { center, radius, tilt },
                ...(from && { center: from.center, radius: from.radius, tilt: from.tilt }) };
        });

        const keep = (list, entries, keyOf, create) => {
            for (const entry of list.values()) entry.wanted = false;

            for (const entry of entries) {
                const known = list.get(keyOf(entry)) ?? { alpha: 0, ...create(entry, list.size) };
                list.set(keyOf(entry), Object.assign(known, entry, { wanted: true }));
            }
        };

        keep(this.discs, plan.discs, disc => disc.id, (_, index) => ({ turn: index * GOLDEN % TURN }));
        keep(this.clouds, plan.clouds.map(({ layer, center, radius }) => ({ layer, goal: { center, radius } })),
            cloud => cloud.layer, ({ goal }) => ({
                center: goal.center.map(value => value * .5), radius: goal.radius * .4, live: 1,
            }));
    }

    /** Change formation, filter or focus. Each of them starts from a neutral camera. */
    set(change) {
        const { form, domain } = this.view;
        const { level } = this;
        Object.assign(this.view, change);
        // Going through technologies far out keeps the view that the visitor turned to.
        const stays = level && form === this.view.form && domain === this.view.domain && this.depthIsFree();
        if (!stays) this.reset();
        this.layout();
    }

    reset() {
        this.recenter();
        this.dirty = true;
        this.onChange();
    }

    /** Forget all manual movement, and turn back the short way after several rounds. */
    recenter() {
        this.camera.yaw -= Math.round((this.camera.yaw - this.goal.yaw) / TURN) * TURN;
        this.user = { yaw: 0, pitch: 0, x: 0, y: 0 };
        this.zoom = 1;
    }

    /** Return how many steps the formation can go out. Systems has only its usual picture. */
    get depths() {
        return { field: 2, capabilities: 1 }[this.view.form] ?? 0;
    }

    /** Return the step that the formation shows, without the detour over an open project. */
    get depth() {
        return Math.min(this.view.depth, this.depths);
    }

    /** Details of a project have a picture of their own, so the depth waits until they close. */
    depthIsFree() {
        const kind = this.model?.byId.get(this.view.focus)?.kind;

        return this.depths > 0 && (!kind || kind === 'technology');
    }

    setDepth(depth) {
        const next = clamp(depth, 0, this.depths);
        if (!this.depthIsFree() || next === this.view.depth) return;

        this.view.depth = next;
        this.dirty = true;
        this.layout();
    }

    zoomBy(factor) {
        this.zoom = clamp(this.zoom * factor, .5, 4);
        this.dirty = true;
        this.onChange();
    }

    pan(x, y) {
        const { user } = this;

        if (this.level) {
            user.yaw -= x * .005;
            user.pitch = clamp(user.pitch + y * .005, -1.9, 1.2);
        } else if (this.view.form === 'field' && !this.view.focus) {
            user.yaw -= x * .004;
            user.pitch = clamp(user.pitch + y * .004, -.75, .55);
        } else {
            user.x += x;
            user.y += y;
        }

        this.dirty = true;
    }

    setHover(id) {
        this.hover = id;
        this.dirty = true;
    }

    setMotion({ running = this.running, reduced = this.reduced }) {
        this.reduced = reduced;
        this.running = running && !reduced;
        this.dirty = true;
    }

    bindPointer() {
        const { stage, host } = this;
        const pointers = new Map();
        let travel = 0;
        let spread = 0;

        const scrollable = () => !this.immersive ||
            (this.view.form === 'capabilities' && !this.level && this.size.width < 720);

        stage.addEventListener('pointerdown', event => {
            // A swipe that scrolls ends without a click, so its distance must not swallow the next tap.
            if (!pointers.size) travel = 0;
            if (event.target.closest('.controls, a')) return;

            pointers.set(event.pointerId, [event.clientX, event.clientY]);
        });
        window.addEventListener('pointermove', event => {
            const point = pointers.get(event.pointerId);
            if (!point) return;

            const [x, y] = [event.clientX - point[0], event.clientY - point[1]];
            pointers.set(event.pointerId, [event.clientX, event.clientY]);

            if (pointers.size === 2) {
                const [first, second] = [...pointers.values()];
                const distance = Math.hypot(first[0] - second[0], first[1] - second[1]);
                if (spread && distance) this.zoomBy(distance / spread);

                spread = distance;
                travel = Infinity;

                return;
            }

            travel += Math.abs(x) + Math.abs(y);
            if (travel <= 6) return;

            stage.classList.add('dragging');
            // Vertical touch movement scrolls the page.
            this.pan(x, event.pointerType === 'touch' && scrollable() ? 0 : y);
        });

        for (const type of ['pointerup', 'pointercancel']) {
            window.addEventListener(type, event => {
                pointers.delete(event.pointerId);
                spread = 0;
                if (!pointers.size) stage.classList.remove('dragging');
            });
        }

        stage.addEventListener('click', event => {
            // The keyboard also clicks. Only a real drag suppresses the selection below it.
            if (travel > 6 && event.detail) {
                event.stopPropagation();
                event.preventDefault();
            }

            travel = 0;
        }, true);
        stage.addEventListener('wheel', event => {
            // The page scrolls normally until the visitor chooses to zoom.
            if (!event.ctrlKey && !event.metaKey && scrollable()) return;

            event.preventDefault();
            this.zoomBy(Math.exp(-event.deltaY * (event.ctrlKey ? .01 : .0016)));
        }, { passive: false });

        const nodeId = event => event.target.closest?.('.node')?.dataset.id ?? null;
        host.addEventListener('pointerover', event => {
            if (event.pointerType !== 'touch') this.setHover(nodeId(event));
        });
        host.addEventListener('focusin', event => this.setHover(nodeId(event)));
        for (const type of ['pointerleave', 'focusout']) host.addEventListener(type, () => this.setHover(null));
    }

    canBurst() {
        return Boolean(this.renderer?.name === 'WebGL2' && !this.renderer.lost && !this.reduced && this.running &&
            this.view.form === 'field' && !this.view.focus && this.hubs.length &&
            [...this.clusters.values()].every(cluster => cluster.nova < 0));
    }

    /** Return the owners whose clusters are bursting. */
    bursting() {
        return [...this.clusters].filter(([, cluster]) => cluster.nova >= 0).map(([domain]) => domain);
    }

    /** By hand the visible clusters take turns, and then burst together. */
    burst(domains) {
        if (!this.canBurst()) return [];

        if (!domains) {
            const all = this.hubs.map(hub => hub.domain);
            const choices = all.length > 1 ? [...all.map(domain => [domain]), all] : [all];
            domains = choices[this.turn % choices.length];
            this.turn += 1;
        }

        const pause = Math.max(BURST_PAUSE, FIRST_BURST * this.clusters.size);
        let order = 0;

        for (const [domain, cluster] of this.clusters) {
            if (domains.includes(domain)) {
                cluster.nova = 0;
                cluster.due = this.time + pause + FIRST_BURST * order;
                order += 1;
            } else {
                cluster.due = Math.max(cluster.due, this.time + 45);
            }
        }

        this.onChange();

        return domains;
    }

    evolve(delta) {
        let ended = false;

        for (const cluster of this.clusters.values()) {
            cluster.age += delta;
            if (cluster.nova < 0) continue;

            const before = cluster.nova;
            cluster.nova += delta;
            if (before < COLLAPSE && cluster.nova >= COLLAPSE) cluster.age = cluster.nova - COLLAPSE;

            if (cluster.nova >= NOVA) {
                cluster.nova = -1;
                ended = true;
            }
        }

        if (ended) this.onChange();

        // Visitors who drag the field or just returned to it are left alone.
        const calm = !this.hold && this.canBurst() && this.mix > .97 && !this.stage.classList.contains('dragging');
        this.quiet = calm ? this.quiet + delta : 0;
        if (this.quiet <= 5) return;

        const due = this.hubs.find(hub => this.time >= this.clusters.get(hub.domain).due);
        if (due) this.burst([due.domain]);
    }

    /** How strongly a passing wave lights a point at this distance from its hub. */
    waveLight(domain, distance) {
        const nova = this.clusters.get(domain)?.nova ?? -1;
        const hub = this.hubs.find(item => item.domain === domain);
        if (nova < COLLAPSE || !hub) return 0;

        return Math.exp(-((distance - waveRadius(nova, hub.radius)) ** 2) * 1.6) *
            Math.exp(-(nova - COLLAPSE) * .5) * this.mix;
    }

    step(now) {
        requestAnimationFrame(next => this.step(next));
        const elapsed = Math.max(0, (now - this.last) / 1000);
        const delta = Math.min(elapsed, .05);
        this.last = now;
        if (!this.visible || document.hidden || !this.model || !this.insets) return;

        if (this.running) {
            this.time += delta;
            this.evolve(delta);
        } else if (!this.dirty) {
            return;
        }

        const moving = this.advance(delta);
        this.dirty = moving > .002;

        if ((this.level || this.culled) && (now - this.culled > CULL_PAUSE || !this.dirty)) {
            this.culled = this.level ? now : 0;
            this.cullNames();
        }

        this.renderer?.draw(this.frame());
        this.frames += 1;

        // Trade resolution for smooth motion on slow devices.
        this.slow = this.running && elapsed > .028 ? this.slow + 1 : Math.max(0, this.slow - .5);
        if (this.slow > 45 && this.density > 1) {
            this.density = Math.max(1, this.density * .75);
            this.slow = 0;
            this.resize(false);
        }
    }

    /** Ease the camera and all entries. The result is the largest remaining distance. */
    advance(delta) {
        const { camera, goal, user, view, level } = this;
        const field = view.form === 'field';
        const sway = this.running && !view.focus && field ? 1 : 0;
        // A flight starts gently. Everything that moves with the camera shares its pace.
        const pace = this.flight > 0 ? .5 * clamp((FLIGHT + .05 - this.flight) / .8, .06, 1) : 1;
        const ease = rate => this.reduced ? 1 : 1 - Math.exp(-delta * rate);
        let moving = 0;
        const move = (value, target, rate) => {
            moving = Math.max(moving, Math.abs(target - value));

            return value + (target - value) * ease(rate);
        };
        const travel = (values, targets, rate) => values.map((value, axis) => move(value, targets[axis], rate));

        this.far = move(this.far, level ? 1 : 0, 2.2);
        this.wide = move(this.wide, level > 1 ? 1 : 0, this.flight > 0 ? pace * 4 : 2);
        this.flight = Math.max(0, this.flight - delta);
        this.advanceBackground(delta, pace, move, travel);

        const resting = this.flight <= 0 && !this.hover && !this.stage.classList.contains('dragging');
        if (level && this.running && !view.focus && resting) user.yaw += delta * .035;

        const axes = basis(goal);
        const unit = goal.distance / (this.size.height / 2 * FOCAL);
        const pitch = clamp(goal.pitch + user.pitch + Math.sin(this.time * .17) * .03 * sway,
            level ? -1.45 : field ? .12 : -.7, 1.45);

        this.camera = {
            target: camera.target.map((value, axis) => move(value,
                goal.target[axis] - axes.right[axis] * user.x * unit + axes.up[axis] * user.y * unit, 4.2 * pace)),
            yaw: move(camera.yaw,
                goal.yaw + user.yaw + Math.sin(this.time * .13) * .13 * sway * (1 - this.far), 4.2 * pace),
            pitch: move(camera.pitch, pitch, 4.2 * pace),
            distance: move(camera.distance, goal.distance / this.zoom, 4.2 * pace),
            shift: travel(camera.shift, goal.shift, 4.2 * pace),
        };
        this.mix = move(this.mix, field ? (view.focus && !level ? .8 : 1) : 0, 2.2);
        this.axes = basis(this.camera);

        const active = this.activeId();
        const near = new Set(this.links.flatMap(link =>
            link.from === active ? [link.to] : link.to === active ? [link.from] : []));

        // Orbits follow their center, which therefore has to move first.
        const entries = [...this.entries].sort(([, left], [, right]) => Boolean(left.orbit) - Boolean(right.orbit));

        for (const [key, value] of this.growth) {
            const ends = key.split('>').map(id => this.entries.get(id)?.arrival);
            if (ends.some(Boolean)) continue;
            if (value >= 1 || this.reduced) this.growth.delete(key);
            else this.growth.set(key, value + delta / .7);
            moving = 1;
        }

        for (const [id, entry] of entries) {
            const unrelated = active && !view.focus && id !== active && !near.has(id) && view.form !== 'systems';
            const fade = (field && level < 2) || entry.item.kind === 'heading' ? .5 : .2;
            const { orbit } = entry;

            entry.position = orbit ? discPoint(this.entries.get(orbit.disc.around).position,
                discPlane(orbit.disc.tilt, orbit.disc.turn), orbit.angle, orbit.radius * this.far) :
                travel(entry.position, entry.goal, 4.6 * pace);
            if (entry.arrival) this.arrive(entry, delta);
            if (entry.flash >= 0) entry.flash = entry.flash < 1 ? entry.flash + delta / 1.5 : undefined;
            entry.alpha = move(entry.alpha, entry.arrival?.age < 0 ? 0 : entry.dim * (unrelated ? fade : 1), 7);
            if (entry.arrival || entry.flash >= 0) moving = 1;
            this.placeEntry(entry, id, move, pace);
        }

        return moving;
    }

    /** Fly in on a narrowing spiral. A package that is a moon of its closed project ends there. */
    arrive(entry, delta) {
        const { arrival } = entry;
        const parent = entry.item.parent && this.entries.get(entry.item.parent.id);
        // Orbits are already at their place of this frame, everything else has a fixed goal.
        const goal = !entry.active && parent ? parent.position : entry.orbit ? entry.position : entry.goal;
        const hub = this.hubs.find(item => item.domain === entry.item.domain)?.center ?? [0, 0, 0];
        arrival.age += delta;

        if (arrival.age >= ARRIVAL || this.reduced) {
            entry.arrival = null;
            entry.flash = 0;
            if (!entry.active && parent) parent.flash = 0;
            return;
        }

        if (arrival.age < 0) return;

        const point = arrivalPoint(goal, hub, arrival.age / ARRIVAL);
        arrival.trail.unshift(point);
        arrival.trail.length = Math.min(arrival.trail.length, TRAIL);
        if (entry.active) entry.position = point;
    }

    /** Ease hubs, discs and nebulae, and forget those that have faded out. */
    advanceBackground(delta, pace, move, travel) {
        for (const hub of this.hubs) {
            hub.center = travel(hub.center, hub.goal.center, 4.6 * pace);
            hub.radius = move(hub.radius, hub.goal.radius, 4.6 * pace);
            hub.tilt = travel(hub.tilt, hub.goal.tilt, 4.6 * pace);
        }

        const active = this.model.byId.get(this.activeId() ?? this.view.focus);

        for (const disc of this.discs.values()) {
            disc.alpha = move(disc.alpha, disc.wanted ? 1 : 0, disc.wanted ? 1.6 : 2.6);
            if (this.running) disc.turn = (disc.turn + delta * disc.spin) % TURN;
        }

        for (const cloud of this.clouds.values()) {
            // A chosen technology lights its own nebula and darkens the others.
            const live = active?.layer === undefined ? 1 : active.layer === cloud.layer ? 1.25 : .3;
            cloud.center = travel(cloud.center, cloud.goal.center, 4.6 * pace);
            cloud.radius = move(cloud.radius, cloud.goal.radius, 4.6 * pace);
            cloud.alpha = move(cloud.alpha, cloud.wanted ? 1 : 0, cloud.wanted ? 1.5 : 2.6);
            cloud.live = move(cloud.live, live, 5);
        }

        for (const list of [this.discs, this.clouds]) {
            for (const [key, entry] of list) if (!entry.wanted && entry.alpha < .01) list.delete(key);
        }
    }

    placeEntry(entry, id, move, pace) {
        const visible = entry.alpha >= .015;
        const { item, element } = entry;

        if (entry.shown !== visible) {
            element.hidden = !visible;
            entry.shown = visible;
        }

        if (!visible) return;

        const { camera, view, level } = this;
        const [x, y, scale, depth] = project(entry.position, camera, this.axes, this.size);
        const pixels = entry.size * clamp(this.goal.distance / depth, .5, 2.2);
        const floats = view.form === 'field' && this.running && item.kind !== 'domain';
        const lift = floats ? Math.sin(this.time * .7 + entry.goal[0] * 3) * 3 : 0;
        const { style } = element;

        if (entry.pixels === null) style.removeProperty('visibility');

        entry.scale = scale;
        entry.pixels = entry.pixels === null || !entry.active ? pixels : move(entry.pixels, pixels, 6 * pace);
        entry.screen = [x, y, depth];
        // Far out, entries behind the middle lie in haze.
        const [haze, strength] = view.form === 'field' ? [26 + 34 * this.wide, .4] : [22, .6];
        entry.fog = level ? 1 - this.far * strength * clamp(.5 - (camera.distance - depth) / haze, 0, 1) : 1;

        const layer = level ? clamp(500 - (depth - camera.distance) * 4, 1, 900) + (item.kind === 'domain' ? 400 : 0) :
            Math.max(1, 500 - depth * 4);

        style.setProperty('transform', `translate3d(${x.toFixed(2)}px, ${(y + lift).toFixed(2)}px, 0)`);
        style.setProperty('--size', `${entry.pixels.toFixed(1)}px`);
        style.setProperty('opacity', Math.min(1, entry.alpha * entry.fog).toFixed(3));
        style.setProperty('z-index', String(Math.round(layer) + (this.hover === id ? 600 : 0)));
    }

    /** Names can cross while the view turns. Near and important ones win, the others wait. */
    cullNames() {
        const active = this.activeId();
        // From far away only the technologies with several connections carry a name.
        const sparse = this.level > 1 && !this.view.focus && this.zoom < 1.5;
        const named = !this.level ? [] : [...this.entries.values()].filter(({ active: placed, alpha, screen, mode, item }) =>
            placed && alpha > .05 && screen && mode !== 'dot' && item.kind !== 'unnamed');
        const icons = named.filter(({ item }) => !['technology', 'heading'].includes(item.kind));
        const taken = [];
        const shown = new Set();

        named.sort((left, right) => (right.item.id === active) - (left.item.id === active) ||
            RANKS[right.item.kind] - RANKS[left.item.kind] || left.screen[2] - right.screen[2]);

        for (const entry of named) {
            const { item, half, pixels, screen: [x, y, depth] } = entry;
            const chosen = item.id === active;
            if (sparse && item.kind === 'technology' && item.uses.length < 4 && !chosen) continue;

            const top = y + pixels / 2 + 7;
            const reach = half * (item.kind === 'domain' ? 1.05 : 1) + 3;
            const bottom = top + ({ domain: 48, heading: 26 }[item.kind] ?? 20);
            const crossed = taken.some(other => x - reach < other.right && x + reach > other.left &&
                top < other.bottom && bottom > other.top);
            const covered = item.kind !== 'domain' && icons.some(({ pixels: size, screen: other }) =>
                other[2] < depth && Math.abs(other[0] - x) < reach + size / 2 &&
                other[1] + size / 2 > top && other[1] - size / 2 < bottom);

            if (chosen || !(crossed || covered)) shown.add(entry);
            if (!crossed && !covered) taken.push({ left: x - reach, right: x + reach, top, bottom });
        }

        const muted = new Set(named.filter(entry => !shown.has(entry)));
        for (const entry of this.entries.values()) entry.element.classList.toggle('mute', muted.has(entry));
    }

    /** Tell whether an entry has a place in the field. */
    shows(id) {
        return this.entries.has(id);
    }

    /** Return the entry whose connections stand out. */
    activeId() {
        if (this.hover) return this.hover;

        return this.model.byId.get(this.view.focus)?.kind === 'technology' ? this.view.focus : null;
    }

    /** Collect everything that both renderers need. */
    frame() {
        const active = this.activeId();
        const lines = this.links.map(link => this.line(link, active)).filter(line => line.alpha >= .01);

        return {
            camera: this.camera, axes: this.axes, size: this.size, time: this.time, light: this.light,
            mix: this.mix, far: this.far, wide: this.wide, field: this.view.form === 'field', still: !this.running,
            lines, flares: this.flares(active), solids: this.solids(active),
            discs: [...this.discs.values()].map(disc => {
                const { position, alpha, color } = this.entries.get(disc.around) ?? { alpha: 0 };

                return {
                    ...disc, center: position, radius: disc.radius * (.3 + .7 * disc.alpha),
                    color: disc.belt ? BELT_COLORS[disc.sealed ? 'sealed' : 'open'] : color,
                    alpha: disc.alpha * alpha * (active && active !== disc.around ? .45 : 1),
                    mirrored: !disc.belt && disc.spin > 0,
                };
            }).filter(disc => disc.alpha > .01),
            clouds: [...this.clouds.values()].filter(cloud => cloud.alpha > .01)
                .map(cloud => ({ ...cloud, color: rgb(LAYER_COLORS[cloud.layer][this.theme]) })),
            hubs: this.hubs.map(hub => {
                const [color, accent] = this.seat(hub.domain);
                const { age, nova } = this.clusters.get(hub.domain);

                return {
                    ...hub, age, nova, organization: this.model.byId.get(hub.id).scope === 'organization',
                    color: rgb(color[this.theme]), accent: rgb(accent),
                };
            }),
            glows: this.glows(active),
            dots: [...this.entries.values()]
                .filter(entry => ['technology', 'unnamed'].includes(entry.item.kind) && entry.alpha > .02)
                .map(({ item, position, alpha, fog, color, tint, pixels }) => ({
                    point: position, alpha: Math.min(1, alpha * fog), color: this.level && tint ? tint : color,
                    size: (pixels ?? 10) * (item.kind === 'unnamed' ? .5 : 1),
                })),
        };
    }

    /** Far out every technology is a star, brighter with more connections, and every hub a small sun. */
    flares(active) {
        const { far, light, time } = this;
        if (far <= .02) return [];

        return [...this.entries.values()].filter(entry => entry.alpha > .05).flatMap(entry => {
            const { item, position, alpha, tint, color, pixels, screen, goal } = entry;

            if (item.kind === 'domain') {
                return [[...position, (pixels ?? 60) * 4.6, ...color, alpha * far * (light ? .25 : .5)]];
            }

            if (item.kind !== 'technology') return [];

            const weight = Math.min(item.uses.length, 10) / 10;
            const blink = .82 + .18 * Math.sin(time * (.9 + weight) + goal[0] * 5);
            const chosen = item.id === active || item.id === this.view.focus;
            const near = clamp(this.goal.distance / (screen?.[2] ?? this.goal.distance), .6, 1.7);

            return [[...position, (26 + 46 * weight) * (chosen ? 1.7 : 1) * near, ...tint,
                alpha * far * blink * (light ? .7 : .55 + .45 * weight)]];
        });
    }

    /** Repositories without artwork are solids: clear crystals, or closed safes for private ones. */
    solids(active) {
        const { back } = this.axes;
        const toward = ({ position }) => position.reduce((sum, value, axis) => sum + value * back[axis], 0);

        return [...this.entries.values()]
            .filter(({ item, alpha, pixels }) => pixels && alpha > .02 &&
                (item.kind === 'unnamed' || this.isCrystal(item)))
            .sort((left, right) => toward(left) - toward(right))
            .map(({ item, position, alpha, fog, color, pixels, scale, orbit }) => {
                const seed = orbit?.angle ?? 0;
                const named = item.kind === 'repository';

                return {
                    center: position, size: pixels * (this.hover === item.id ? .72 : .58) / scale, seed,
                    angles: [this.time * .35 + seed * 3, item.sealed ? .32 :
                        named ? .1 * Math.sin(this.time * .4 + seed) : .42 * Math.sin(seed * 5) + .12],
                    tint: named ? color : null, sealed: Boolean(item.sealed),
                    alpha: Math.min(1, alpha * fog * (active && active !== item.id ? 1.4 : 1)),
                };
            });
    }

    line(link, active) {
        const [from, to] = [this.entries.get(link.from), this.entries.get(link.to)];
        const { right, up } = this.axes;
        const shift = (entry, x, y) => entry.position.map((value, axis) =>
            value + (right[axis] * x + up[axis] * y) / entry.scale);
        // Ends can be moved by pixels, so lines meet the edge of a label instead of its center.
        const start = link.offset ? shift(from, link.offset[0], link.offset[1]) : from.position;
        const end = link.offset ? shift(to, link.offset[2], link.offset[3]) : to.position;
        const [first, second] = this.controls(link, start, end, (from.half + to.half) * .37 % 1);
        const grown = this.growth.get(linkKey(link)) ?? 1;
        const touched = link.from === active || link.to === active;
        const everything = this.view.role === 'all' || this.view.form === 'field';
        const phase = (from.half + to.half) * .37 % 1;
        const span = Math.hypot(...start.map((value, axis) => value - end[axis]));
        let alpha = Math.min(from.alpha, to.alpha);

        if (this.view.form === 'capabilities' && !this.view.focus) {
            alpha *= active ? .5 : everything ? .42 : .62;
        }

        if (active) alpha = touched ? Math.max(alpha, .3) * 1.5 : alpha * .3;
        if (link.arc && !active) alpha *= link.arc === 'high' ? this.wide * .26 : everything ? .8 : 1.5;
        if (!active) alpha *= Math.min(from.fog, to.fog);
        if (link.color && this.view.form === 'field') {
            alpha *= 1 + 1.1 * this.waveLight(to.item.domain, span * .6);
        }

        const role = link.role && rgb(ROLE_COLORS[link.role][this.theme]);
        // Without a choice, the color of the layer says more than the kind of connection.
        const color = link.arc && !active && everything ? from.tint : role ?? this.entries.get(link.color)?.color;
        const pulses = Math.max(1, Math.round(span / 5));
        const straight = link.offset ? span * from.scale * 1.06 : link.arc ? pulses * 5 * from.scale : 1;

        return {
            ...cutCurve({ start, first, second, end }, 1 - (1 - Math.min(1, grown)) ** 2),
            alpha: Math.min(alpha * (grown < 1 ? 1.5 : 1), 1.6) * (grown > 0 ? 1 : 0),
            startColor: color ?? from.color, endColor: color ?? to.color,
            width: touched && link.role ? link.width * 1.35 : link.width, phase, pulses,
            style: STYLES[link.role] ?? 0, length: straight, lit: !link.role || touched ? 1 : 0,
        };
    }

    /** Curve a connection: an S between hubs, arcs in the field and level tangents in flat formations. */
    controls(link, start, end, phase) {
        const way = end.map((value, axis) => value - start[axis]);
        const field = this.view.form === 'field';

        if (link.bridge && !this.view.focus) {
            return [
                [start[0] + way[0] * .36 - way[2] * .36, start[1], start[2] + way[2] * .36 + way[0] * .36],
                [end[0] - way[0] * .36 + way[2] * .36, end[1], end[2] - way[2] * .36 - way[0] * .36],
            ];
        }

        // Far out, connections rise from their nebula and fall towards the project, or meet in the core.
        if (link.arc === 'high') {
            const rise = 1.6 + 2.4 * Math.abs(phase - .5);

            return [[start[0] * .6 + end[0] * .1, start[1] * .5 + rise, start[2] * .6 + end[2] * .1],
                [end[0] - way[0] * .2, end[1] + rise * .8, end[2] - way[2] * .2]];
        }

        if (link.arc) return [start.map(value => value * .5), end.map(value => value * 1.25)];

        if (!link.bow) {
            return [[start[0] + way[0] / 2, start[1], start[2]], [end[0] - way[0] / 2, end[1], end[2]]];
        }

        const middle = start.map((value, axis) => (value + end[axis]) / 2);
        middle[0] -= (way[2] + (field ? 0 : way[1])) * link.bow;
        middle[1] += field ? .15 : way[0] * link.bow;
        middle[2] += way[0] * link.bow;

        return [start, end].map(point => point.map((value, axis) => value + (middle[axis] - value) * 2 / 3));
    }

    /** Light behind artwork, technology dots and the moons of closed projects. */
    glows(active) {
        const result = [];
        const { light, view } = this;
        const add = (point, size, color, alpha) => result.push([...point, size, ...color, alpha]);

        for (const { arrival, flash, position, pixels, color, active: placed } of this.entries.values()) {
            const bright = color?.map(value => value * .5 + (light ? 0 : .5));
            arrival?.trail.forEach((point, index) => {
                const rest = 1 - index / TRAIL;
                add(point, (index ? 15 : 34) * rest + 3, bright, rest * rest * (index ? .8 : 1.1));
            });
            if (flash >= 0 && placed) add(position, (pixels ?? 40) * (2 + flash * 3.4), bright, (1 - flash) ** 2 * .95);
        }

        for (const [id, { item, position, alpha, pixels, color, tint, mode }] of this.entries) {
            if (alpha <= .02 || item.kind === 'heading') continue;

            const hot = id === active || id === view.focus;

            if (item.kind === 'technology') {
                const shade = this.far > .5 ? tint : item.personal ? (light ? [0, .5, .42] : [.35, .95, .78]) :
                    item.uses.length ? [.62, .74, 1].map(value => light ? value * .5 : value) : [.4, .45, .55];
                add(position, (pixels ?? 10) * 1.6, shade, alpha * 1.3);
                if (hot) add(position, 60, color, .5);
                continue;
            }

            const hub = item.kind !== 'domain' && view.form === 'field' &&
                this.hubs.find(candidate => candidate.domain === item.domain);
            const wave = hub ? this.waveLight(item.domain,
                Math.hypot(position[0] - hub.center[0], position[2] - hub.center[2])) : 0;
            const domain = item.kind === 'domain';

            add(position, (pixels ?? 40) * (mode === 'pill' ? 3.4 : domain ? 3.1 : 2.5 + wave * .5), color,
                alpha * ((hot ? .62 : domain ? .42 : .24) + wave * .8) * (light ? .55 : 1));
        }

        if (view.form === 'field' && this.mix > .5) this.moons(add);
        if (this.far > .05) this.trails(add);

        return result;
    }

    /** Packages and components orbit their closed project as small moons. */
    moons(add) {
        const { right, up } = this.axes;

        for (const owner of this.model.owners) {
            const satellites = owner.satellites.filter(item => !this.entries.get(item.id).arrival);
            const entry = this.entries.get(owner.id);
            if (entry.alpha < .3 || !satellites.length || this.entries.get(satellites[0].id).active ||
                (this.far > .5 && this.wide < .5)) continue;

            const disc = this.wide > .5 && this.discs.get(owner.id);
            if (disc) {
                this.distantMoons(add, entry, disc, satellites.length);
                continue;
            }

            const radius = (entry.pixels ?? 60) * .66 / entry.scale;

            satellites.forEach((_, index) => {
                const angle = index / satellites.length * TURN + this.time * .22;
                const [x, y] = [Math.cos(angle) * radius, Math.sin(angle) * radius];

                add(entry.position.map((value, axis) => value + right[axis] * x + up[axis] * y), 11,
                    entry.color.map(value => value * .5 + (this.light ? 0 : .5)), entry.alpha * 1.2);
            });
        }
    }

    /** From far away members are lights on the disc of their project, with a short tail behind them. */
    distantMoons(add, entry, disc, count) {
        const plane = discPlane(disc.tilt, disc.turn);
        const color = entry.color.map(value => value * .6 + (this.light ? 0 : .4));

        for (let index = 0; index < count; index += 1) {
            for (let tail = 0; tail < 4; tail += 1) {
                const angle = index * GOLDEN - Math.sign(disc.spin) * tail * .11;

                add(discPoint(entry.position, plane, angle, memberRadius(disc.radius, index, count)),
                    10 - tail * 1.8, color, entry.alpha * (1.1 - tail * .28));
            }
        }
    }

    /** A trail of light shows which way a package or a named repository travels. */
    trails(add) {
        for (const { item, orbit, alpha, pixels, scale, color } of this.entries.values()) {
            if (!orbit || alpha <= .05 || item.kind === 'unnamed') continue;

            const { disc, radius, angle } = orbit;
            const [steps, gap] = item.kind === 'repository' ? [16, .016] : [9, .05];
            const center = this.entries.get(disc.around).position;
            const plane = discPlane(disc.tilt, disc.turn);
            const size = pixels ?? 20;

            for (let step = 1; step <= steps; step += 1) {
                const behind = angle - Math.sign(disc.spin) * (step * gap + size * .3 / scale / radius);
                const rest = 1 - step / (steps + 1);

                add(discPoint(center, plane, behind, radius * this.far), size * (.28 + .32 * rest), color,
                    alpha * this.far * rest * rest * (this.light ? .5 : .7));
            }
        }
    }
}
