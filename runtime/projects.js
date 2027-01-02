/*
 * This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
 * If a copy of the MPL was not distributed with this file, You can obtain one at
 * https://mozilla.org/MPL/2.0/.
 */

import { glyph, h, plural, short } from './dom.js';
import { publishedPackages } from './model.js';
import { PROVIDER_LABELS } from './providers.js';

const ORDERS = {
    name: (left, right) => left.name.localeCompare(right.name, 'en'),
    downloads: (left, right) => (right.downloads ?? 0) - (left.downloads ?? 0),
    packages: (left, right) => right.packages.length - left.packages.length,
};
/** Large cards need enough small ones below them. */
const MIN_FOR_LEADS = 8;
const MAX_LEADS = 3;
const ROW = 4;
const WIDE_ROW = 5;

/** Join technologies so that a line breaks between them and never inside a name. */
const stackText = names => names.map(name => name.replaceAll(' ', '\u00a0')).join('\u00a0/ ');

/** Name the owner of an entry in its color. */
export function ownerTag(view, item) {
    const domain = (item.parent ?? item).domain;
    const label = view.ownerName(domain);

    return label ? h('span', { class: 'owner', vars: { '--owner': view.ownerColor(domain) } }, label) : null;
}

/**
 * Choose and order the projects for the cards.
 * @param {object[]} projects Projects in profile order.
 * @param {{domain: string|null, query: string, order: string, featured: string[]}} options Choices of the reader.
 * @returns {{list: object[], leads: number, row: number}} Projects to show, how many of the first ones get a large
 * card, and how many small ones share a row on a wide screen.
 */
export function arrangeProjects(projects, { domain = null, query = '', order = 'curated', featured = [] }) {
    const text = query.trim().toLowerCase();
    const list = filterEntries(projects, domain, text);

    if (ORDERS[order]) return { list: list.toSorted(ORDERS[order]), leads: 0, row: ROW };

    const leads = featured.map(id => list.find(project => project.id === id)).filter(Boolean);
    const rest = list.filter(project => !leads.includes(project));
    let large = !text && domain === null && list.length >= MIN_FOR_LEADS ? Math.min(leads.length, MAX_LEADS) : 0;

    // A third large card fills the row when the last one would otherwise hold a single project.
    if (large === 2 && leads.length === 2 && rest.length % ROW === 1) large = 3;

    // Five small cards fill one row below three large ones instead of leaving the last one alone.
    const row = large === MAX_LEADS && list.length - large === WIDE_ROW ? WIDE_ROW : ROW;

    return { list: [...leads, ...rest], leads: large, row };
}

/** Keep entries of one owner that mention a lowercase text. */
function filterEntries(entries, domain, text) {
    return entries.filter(entry => (domain === null || entry.domain === domain) &&
        (!text || [entry.label, entry.name, entry.text, ...entry.display_stack ?? [],
            ...entry.packages.map(member => member.label)].join(' ').toLowerCase().includes(text)));
}

/** Filter repositories like projects. Only the name changes their order, because they have no packages. */
export function arrangeRepositories(repositories, { domain = null, query = '', order = 'curated' }) {
    const list = filterEntries(repositories, domain, query.trim().toLowerCase());

    return order === 'name' ? list.toSorted(ORDERS.name) : list;
}

/** State the most useful fact about a project. */
function projectFacts(project) {
    if (!project.packages.length) {
        return project.visibility === 'public' ? [h('span', {}, 'Public')] : [glyph('lock'), h('span', {}, 'Private')];
    }

    const sources = [...new Set(project.packages.map(member => PROVIDER_LABELS[member.provider]))];

    return [
        h('span', {}, plural(publishedPackages(project.packages).length, 'package')),
        h('span', {}, project.downloads === null ? sources.join(', ') : `${short(project.downloads)} downloads`),
    ];
}

/** Show the projects as cards that can be filtered and sorted. */
export class Projects {
    /**
     * @param {HTMLElement} root Section with a text field, a selection and a container for cards.
     * @param {() => void} clearOwner Removes the owner filter of the page.
     */
    constructor(root, clearOwner) {
        Object.assign(this, { root, clearOwner, view: null });
        this.query = root.querySelector('#project-query');
        this.order = root.querySelector('#project-order');
        this.query.addEventListener('input', () => this.draw());
        this.order.addEventListener('change', () => this.draw());
    }

    update(view) {
        this.view = view;
        this.root.hidden = !view.model.owners.some(owner => owner.kind === 'project') &&
            !view.model.repositories.length;
        this.draw();
    }

    draw() {
        const { view } = this;
        const filter = { domain: view.domain, query: this.query.value, order: this.order.value };
        const { list, leads, row } = arrangeProjects(view.model.owners.filter(owner => owner.kind === 'project'),
            { ...filter, featured: view.state.presentation?.featured });
        const more = arrangeRepositories(view.model.repositories, filter);
        const cards = this.root.querySelector('#cards');

        cards.classList.toggle('three', leads === MAX_LEADS);
        cards.classList.toggle('five', row === WIDE_ROW);
        cards.replaceChildren(...list.map((project, index) => this.card(project, index < leads)),
            ...(list.length || more.length ? [] : [this.emptyNote()]));
        this.root.querySelector('#more').hidden = !more.length;
        this.root.querySelector('#more-cards').replaceChildren(...more.map(entry => this.smallCard(entry)));
    }

    smallCard(repository) {
        const { view } = this;
        const own = Boolean(repository.icon);

        return h('article', {
            class: own ? 'small-card own-icon' : 'small-card', vars: { '--color': view.color(repository) },
        },
        h('span', { class: 'art' }, view.artwork(repository)),
        h('div', { class: 'about' }, ownerTag(view, repository),
            h('h4', { class: 'card-name' },
                h('button', { type: 'button', data: { open: repository.id } }, repository.name)),
            h('p', {}, repository.text)),
        h('span', { class: 'facts' }, 'Public'));
    }

    card(project, large) {
        const { view } = this;

        // The button names the card and covers it, so the heading stays a heading for screen readers.
        return h('article', { class: large ? 'card large' : 'card', vars: { '--color': view.color(project) } },
        h('span', { class: 'art' }, view.artwork(project)), ownerTag(view, project),
        h('h3', { class: 'card-name' },
            h('button', { type: 'button', data: { open: project.id } }, project.name)),
        h('span', { class: 'card-text' }, project.text),
        project.display_stack?.length > 0 && h('span', { class: 'stack' }, stackText(project.display_stack)),
        h('span', { class: 'facts' }, projectFacts(project)));
    }

    emptyNote() {
        return h('p', { class: 'empty' }, 'No project matches this filter. ', h('button', {
            type: 'button', class: 'link', on: { click: () => {
                this.query.value = '';
                this.clearOwner();
                this.draw();
                this.query.focus();
            } },
        }, 'Clear filters'));
    }
}
