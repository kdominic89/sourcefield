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
const MIN_FOR_LEADS = 10;
const MAX_LEADS = 3;
const ROW = 4;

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
 * @returns {{list: object[], leads: number}} Projects to show, and how many of the first ones get a large card.
 */
export function arrangeProjects(projects, { domain = null, query = '', order = 'curated', featured = [] }) {
    const text = query.trim().toLowerCase();
    const list = projects.filter(project => (domain === null || project.domain === domain) &&
        (!text || [project.label, project.name, project.text, ...project.display_stack ?? [],
            ...project.packages.map(member => member.label)].join(' ').toLowerCase().includes(text)));

    if (ORDERS[order]) return { list: list.toSorted(ORDERS[order]), leads: 0 };

    const leads = featured.map(id => list.find(project => project.id === id)).filter(Boolean);
    const rest = list.filter(project => !leads.includes(project));
    const large = !text && domain === null && list.length >= MIN_FOR_LEADS ? Math.min(leads.length, MAX_LEADS) : 0;

    // A third large card fills the row when the last one would otherwise hold a single project.
    if (large === 2 && leads.length === 2 && rest.length % ROW === 1) {
        const third = rest.reduce((most, project) => project.packages.length > most.packages.length ? project : most);

        return { list: [...leads, third, ...rest.filter(project => project !== third)], leads: 3 };
    }

    return { list: [...leads, ...rest], leads: large };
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
        this.root.hidden = !view.model.owners.some(owner => owner.kind === 'project');
        this.draw();
    }

    draw() {
        const { view } = this;
        const { list, leads } = arrangeProjects(view.model.owners.filter(owner => owner.kind === 'project'), {
            domain: view.domain, query: this.query.value, order: this.order.value,
            featured: view.state.presentation?.featured,
        });
        const cards = this.root.querySelector('#cards');

        cards.classList.toggle('three', leads === MAX_LEADS);
        cards.replaceChildren(...list.map((project, index) => this.card(project, index < leads)),
            ...(list.length ? [] : [this.emptyNote()]));
    }

    card(project, large) {
        const { view } = this;

        // The button names the card and covers it, so the heading stays a heading for screen readers.
        return h('article', { class: large ? 'card large' : 'card', vars: { '--color': view.color(project) } },
        h('span', { class: 'art' }, view.artwork(project)), ownerTag(view, project),
        h('h3', { class: 'card-name' },
            h('button', { type: 'button', data: { open: project.id } }, project.name)),
        h('span', { class: 'card-text' }, project.text),
        project.display_stack?.length > 0 && h('span', { class: 'stack' }, project.display_stack.join(' / ')),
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
