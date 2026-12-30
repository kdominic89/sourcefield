/*
 * This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
 * If a copy of the MPL was not distributed with this file, You can obtain one at
 * https://mozilla.org/MPL/2.0/.
 */

const NAMESPACE = 'http://www.w3.org/2000/svg';
const ROLL_TIME = 700;

/** Apply attributes. Custom properties go through the style object, which the content policy allows. */
function apply(element, { vars = {}, data = {}, on = {}, ...attributes }) {
    for (const [name, value] of Object.entries(attributes)) {
        if (value === true) element.setAttribute(name, '');
        else if (value !== null && value !== undefined && value !== false) element.setAttribute(name, value);
    }

    for (const [name, value] of Object.entries(vars)) element.style.setProperty(name, value);
    for (const [name, value] of Object.entries(data)) element.dataset[name] = value;
    for (const [name, handler] of Object.entries(on)) element.addEventListener(name, handler);
}

/**
 * Create an element. Strings become text nodes, so published text can never turn into markup.
 * @param {string} tag Element name.
 * @param {object} options Attributes, plus `vars`, `data` and `on` for properties, data and listeners.
 * @param {...(Node|string|number|null|false|Array)} children Content; empty values are left out.
 * @returns {HTMLElement} Detached element.
 */
export function h(tag, options = {}, ...children) {
    const element = document.createElement(tag);
    apply(element, options);
    element.append(...children.flat(3).filter(child => child || child === 0));

    return element;
}

/** Create an SVG element in the same way. */
export function svg(tag, options = {}, ...children) {
    const element = document.createElementNS(NAMESPACE, tag);
    apply(element, options);
    element.append(...children.flat(3).filter(child => child || child === 0));

    return element;
}

/** Draw a symbol of the page. */
export function glyph(name, extra = '') {
    return svg('svg', { class: `glyph ${extra}`.trim(), 'aria-hidden': 'true' }, svg('use', { href: `#i-${name}` }));
}

export const number = value => value.toLocaleString('en-US');
export const plural = (count, word) => `${number(count)} ${word}${count === 1 ? '' : 's'}`;

/** Shorten a large count for a label. */
export function short(value) {
    if (value >= 1e6) return `${(value / 1e6).toFixed(1)}M`;
    if (value >= 1e4) return `${(value / 1e3).toFixed(0)}K`;

    return value >= 1e3 ? `${(value / 1e3).toFixed(1)}K` : String(value);
}

/** Write a calendar day or a point in time. Days stay the same in every time zone. */
export function formatDate(value, options = { day: 'numeric', month: 'short', year: 'numeric' }) {
    const day = value.length === 10;
    const time = new Date(day ? `${value}T12:00:00Z` : value);

    return time.toLocaleDateString('en-GB', { ...options, ...(day && { timeZone: 'UTC' }) });
}

/** Count up to a number. A newer call on the same element replaces the older one. */
export function roll(element, value, animate) {
    const from = Number(element.dataset.value ?? 0);
    const start = performance.now();
    element.dataset.value = value;

    const step = now => {
        if (Number(element.dataset.value) !== value) return;

        const time = animate ? Math.min(1, Math.max(0, now - start) / ROLL_TIME) : 1;
        element.textContent = number(Math.round(from + (value - from) * (1 - (1 - time) ** 3)));
        if (time < 1) requestAnimationFrame(step);
    };

    step(start);
}

/** Offer line breaks after the dots and slashes of a long package name. */
export function breakable(name) {
    return name.split(/(?<=[./])/).flatMap((part, index) => index ? [document.createElement('wbr'), part] : [part]);
}

/** Place a label above a point and keep it inside its host. */
export function placeTip(tip, x, y, width, margin) {
    const half = tip.offsetWidth / 2;
    const center = Math.max(margin + half, Math.min(width - margin - half, x));

    tip.style.setProperty('left', `${center}px`);
    tip.style.setProperty('top', `${y}px`);
    tip.style.setProperty('--tip', `${Math.max(16 - half, Math.min(half - 16, x - center))}px`);
}
