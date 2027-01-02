/*
 * This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
 * If a copy of the MPL was not distributed with this file, You can obtain one at
 * https://mozilla.org/MPL/2.0/.
 */

/** Draw validated icon definitions with DOM calls, so no markup or inline style text is parsed. */

import { BUILTIN_ICONS } from './builtin-icons.js';

const SVG = 'http://www.w3.org/2000/svg';
// Nodes without an authored accent use the color of their declared visual role.
const COLORS = {
    mint: { dark: '#4de7c2', light: '#006c59' }, blue: { dark: '#7acfff', light: '#17628e' },
    purple: { dark: '#a898ff', light: '#6243b5' }, amber: { dark: '#ffbd7a', light: '#92500b' },
};
const VISUALS = {
    spatial: 'blue', dotfiles: 'blue', provider: 'blue', trace: 'purple', theme: 'purple', lab: 'purple',
    organization: 'amber', migrations: 'amber', packages: 'amber',
};
// The variables hold the same palette as the native renderer.
const TOKENS = {
    surface: 'var(--icon-surface)', recess: 'var(--icon-recess)', mint: 'var(--icon-mint)',
    purple: 'var(--icon-purple)', amber: 'var(--icon-amber)', blue: 'var(--icon-blue)',
};
const COMMANDS = {
    move: ({ to }) => `M${to.join(' ')}`,
    line: ({ to }) => `L${to.join(' ')}`,
    horizontal: ({ x }) => `H${x}`,
    vertical: ({ y }) => `V${y}`,
    quadratic: ({ control, to }) => `Q${[...control, ...to].join(' ')}`,
    cubic: ({ control1, control2, to }) => `C${[...control1, ...control2, ...to].join(' ')}`,
    arc: ({ radii, rotation, large_arc, sweep, to }) =>
        `A${[...radii, rotation, Number(large_arc), Number(sweep), ...to].join(' ')}`,
    close: () => 'Z',
};
const SHAPES = {
    path: ({ commands }) => ['path', { d: commands.map(item => COMMANDS[item.command](item)).join('') }],
    circle: ({ center: [cx, cy], radius }) => ['circle', { cx, cy, r: radius }],
    ellipse: ({ center: [cx, cy], radii: [rx, ry] }) => ['ellipse', { cx, cy, rx, ry }],
    rect: ({ origin: [x, y], size: [width, height], corner_radius }) =>
        ['rect', { x, y, width, height, rx: corner_radius ?? 0 }],
};
const ROSE = { dark: '#ff9fb2', light: '#a8324f' };
const CORAL = { dark: '#ffc49a', light: '#9a4a12' };

/** Draw straight lines through points for the crystal below. */
function facet(points, options = {}) {
    return {
        stroke: { gradient: 0 }, stroke_width: 2.2, fill: 'none', ...options,
        geometry: { shape: 'path', commands: [
            ...points.map((to, index) => ({ command: index ? 'line' : 'move', to })),
            ...(options.fill ? [{ command: 'close' }] : []),
        ] },
    };
}

/** Stands for every repository without an icon of its own. */
const CRYSTAL = {
    radius: 42, accent: ROSE,
    gradients: [{ kind: 'linear', start: [0, 0], end: [1, 1],
        stops: [{ offset: 0, color: ROSE }, { offset: 1, color: CORAL }] }],
    layers: [{ elements: [
        facet([[0, -40], [21, -17], [21, 17], [0, 40], [-21, 17], [-21, -17]],
            { fill: { gradient: 0 }, fill_opacity: .22, stroke_width: 3 }),
        facet([[-21, -17], [-7, -11], [21, -17]]), facet([[-21, 17], [-7, 23], [21, 17]]),
        facet([[0, -40], [-7, -11], [-7, 23], [0, 40]]),
    ] }],
};
let serial = 0;

/** Create one SVG element from plain attributes; undefined values keep the SVG default. */
export function svgElement(name, attributes = {}, children = []) {
    const element = document.createElementNS(SVG, name);

    for (const [key, value] of Object.entries(attributes)) {
        if (value !== undefined) element.setAttribute(key, String(value));
    }

    element.append(...children);

    return element;
}

/** Resolve the reserved namespace first, as the generator does. */
export function resolveIcon(catalog, name) {
    if (!name) return null;

    const source = name.startsWith('builtin:') ? BUILTIN_ICONS : catalog ?? {};

    return Object.hasOwn(source, name) ? source[name] : null;
}

/** Resolve the artwork of an entry. A repository has no rings, and gets the crystal without an icon of its own. */
export function artworkOf(catalog, item) {
    const definition = resolveIcon(catalog, item.icon);
    if (item.kind !== 'repository') return definition;

    return !definition ? CRYSTAL :
        definition.layers?.length ? definition : { ...definition, layers: [{ elements: definition.elements }] };
}

/** Return the identity color that labels, links and light share with the artwork. */
export function nodeAccent(node, definition, theme) {
    const role = node.scope === 'organization' ? node.scope : node.visual;

    return (definition?.accent ?? COLORS[VISUALS[role] ?? 'mint'])[theme];
}

/** Translate one paint. Gradients stay local to the drawn occurrence. */
function paintValue(paint, accent, theme, gradients) {
    if (paint === undefined || paint === 'none') return 'none';

    if (paint === 'accent') return accent;

    if (typeof paint === 'string') return TOKENS[paint];

    return 'gradient' in paint ? `url(#${gradients[paint.gradient]})` : paint[theme];
}

/** Draw one primitive with the defaults of the native renderer. */
function drawElement(element, accent, theme, gradients, inheritedWidth) {
    const [name, geometry] = SHAPES[element.geometry.shape](element.geometry);
    const drawn = svgElement(name, {
        ...geometry,
        fill: paintValue(element.fill, accent, theme, gradients),
        stroke: paintValue(element.stroke ?? 'accent', accent, theme, gradients),
        'stroke-width': inheritedWidth ? undefined : element.stroke_width ?? 1.2,
        opacity: element.opacity ?? 1,
        'fill-opacity': element.fill_opacity,
        'stroke-opacity': element.stroke_opacity,
        'stroke-linecap': element.line_cap ?? 'round',
        'stroke-linejoin': element.line_join ?? 'round',
        'stroke-dasharray': element.dash?.length ? element.dash.join(' ') : undefined,
    });

    if (element.glow) drawn.classList.add('icon-glow');

    if (element.motion?.kind === 'signal') {
        drawn.classList.add('motion', 'motion-signal');
        drawn.style.setProperty('--seconds', '5.4s');
        drawn.style.setProperty('--delay', `${-1.8 * element.motion.phase}s`);
    }

    return drawn;
}

/** Draw a layer and its preset. The animated weight preset owns the stroke width of its children. */
function drawLayer(layer, accent, theme, gradients) {
    const weight = layer.motion?.kind === 'weight';
    const group = svgElement('g', { opacity: layer.opacity ?? 1 },
        layer.elements.map(element => drawElement(element, accent, theme, gradients, weight)));

    if (layer.motion) {
        group.classList.add('motion', `motion-${layer.motion.kind}`);
        group.classList.toggle('reverse', Boolean(layer.motion.reverse));
        group.style.setProperty('--seconds', `${layer.motion.seconds}s`);
        group.style.setProperty('--delay', `${layer.motion.delay ?? 0}s`);
    }

    return group;
}

/** Give insets the two rings that the native renderer draws around them. */
function rings(radius, accent) {
    return [
        svgElement('circle', { r: radius * 1.22, fill: TOKENS.surface, stroke: accent, 'stroke-opacity': .5 }),
        svgElement('circle', {
            r: radius * 1.42, fill: 'none', stroke: accent, 'stroke-opacity': .75, 'stroke-dasharray': '3 7',
        }),
    ];
}

/**
 * Draw one icon. Without a definition the entry keeps a neutral mark in its color.
 * @param {object|null} definition Validated definition from the state or the built-in set.
 * @param {'dark'|'light'} theme Color set to use.
 * @param {string} accent Identity color from `nodeAccent`.
 * @returns {SVGElement} Detached artwork hidden from assistive technology.
 */
export function drawIcon(definition, theme, accent) {
    if (!definition) {
        return svgElement('svg', { class: 'icon', viewBox: '-70 -70 140 140', 'aria-hidden': 'true' }, [
            svgElement('circle', { r: 58, fill: 'none', stroke: accent, 'stroke-width': 3 }),
            svgElement('circle', { r: 16, fill: accent }),
        ]);
    }

    const gradients = (definition.gradients ?? []).map(() => `icon-paint-${++serial}`);
    const resources = (definition.gradients ?? []).map((gradient, index) => svgElement(
        gradient.kind === 'radial' ? 'radialGradient' : 'linearGradient',
        gradient.kind === 'radial' ? { id: gradients[index] } : {
            id: gradients[index], x1: gradient.start[0], y1: gradient.start[1],
            x2: gradient.end[0], y2: gradient.end[1],
        },
        gradient.stops.map(stop => svgElement('stop', {
            offset: stop.offset, 'stop-color': stop.color[theme], 'stop-opacity': stop.opacity ?? 1,
        })),
    ));
    const full = Boolean(definition.layers?.length);
    const extent = full ? definition.radius + 2 : definition.radius * 1.5;

    return svgElement('svg', {
        class: 'icon', viewBox: [-extent, -extent, 2 * extent, 2 * extent].join(' '), 'aria-hidden': 'true',
    }, [
        svgElement('defs', {}, resources),
        ...(full ? definition.layers.map(layer => drawLayer(layer, accent, theme, gradients)) : [
            ...rings(definition.radius, accent),
            ...definition.elements.map(element => drawElement(element, accent, theme, gradients, false)),
        ]),
    ]);
}
