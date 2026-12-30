/*
 * This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
 * If a copy of the MPL was not distributed with this file, You can obtain one at
 * https://mozilla.org/MPL/2.0/.
 */

import { glyph, h, plural } from './dom.js';
import { safePublicUrl } from './state.js';

const MAX_ARTWORK = 5;

/** Find the technology that an authored stack name means, also if its label adds a word. */
export function findTechnology(technologies, name) {
    const text = name.toLowerCase();
    const labels = technologies.map(technology => technology.name.toLowerCase());
    const exact = labels.indexOf(text);
    const tagged = technologies.find(technology => technology.id === `technology:${text}`);

    return technologies[exact] ?? tagged ?? technologies.find((_, index) =>
        labels[index].startsWith(`${text} `)) ?? null;
}

/** Count each project once, by its closest relation to a technology. */
export function closestUse(technology) {
    for (const [role, verb] of [['built', 'Builds'], ['integrates', 'Used by'], ['supports', 'Support in']]) {
        const owners = [...new Set((technology?.links ?? []).filter(link => link.role === role).map(link =>
            link.owner))];

        if (owners.length) return { owners, text: `${verb} ${plural(owners.length, 'project')}` };
    }

    return { owners: [], text: '' };
}

/** Split an authored list of topics into labels. */
const topics = text => text.replace(/\.$/, '').split(/\s*[,/]\s*/).filter(Boolean)
    .map(topic => topic[0].toUpperCase() + topic.slice(1));

/** Show the stack, machines, interests and learning of a personal profile. */
export class Setup {
    /** @param {HTMLElement} root Section with one container. */
    constructor(root) {
        this.root = root;
    }

    update(view) {
        const { presentation = {}, profile, interests = [], learning = [] } = view.published;
        const { main_stack: main = [], supporting_stack: supporting = [], hardware = [],
            platforms = [] } = presentation;
        const content = [main, supporting, hardware, platforms, interests, learning].some(list => list.length);

        this.view = view;
        this.root.hidden = profile.variant === 'organization' || !content;
        if (this.root.hidden) return;

        this.root.querySelector('#gear').replaceChildren(...[
            main.length > 0 && h('div', { class: 'languages' }, main.map(name => this.stackCard(name))),
            supporting.length > 0 && h('div', { class: 'also' }, h('h3', {}, 'Also in use'), this.chips(supporting)),
            h('div', { class: 'panes' },
                hardware.length + platforms.length > 0 &&
                    this.machines(hardware, platforms, presentation.platform_note),
                interests.length > 0 && h('div', { class: 'pane' }, h('h3', {}, 'Interests'), interests.map(interest =>
                    h('div', { class: 'topic' }, h('p', {}, interest.summary), this.chips(topics(interest.label))))),
                learning.length > 0 && this.learning(learning, presentation.learning_note)),
        ].filter(Boolean));
    }

    stackCard(name) {
        const technology = findTechnology(this.view.model.technologies, name);
        const { owners, text } = closestUse(technology);
        const shown = owners.slice(0, owners.length > MAX_ARTWORK ? MAX_ARTWORK - 1 : MAX_ARTWORK);
        const options = { class: 'language', vars: { '--color': owners.length ? this.view.color(owners[0]) :
            'var(--mint)' } };

        return h(technology ? 'button' : 'div', {
            ...options, ...(technology && { type: 'button', data: { open: technology.id } }),
        },
        h('b', {}, name), h('span', { class: 'users' }, shown.map(owner => this.view.artwork(owner)),
            owners.length > shown.length && h('i', {}, `+${owners.length - shown.length}`)), h('small', {}, text));
    }

    chips(names) {
        return h('div', { class: 'chips' }, names.map(name => {
            const technology = findTechnology(this.view.model.technologies, name);

            return technology ? h('button', { type: 'button', data: { open: technology.id } }, name) :
                h('span', {}, name);
        }));
    }

    machines(hardware, platforms, note) {
        return h('div', { class: 'pane wide' },
            h('div', { class: 'pane-head' }, h('h3', {}, 'Machines'), this.chips(platforms)),
            hardware.length > 0 && h('ul', { class: 'machines' },
                hardware.map(({ label, detail, icon = 'chip' }) => h('li', {},
                    h('span', { class: 'machine' }, glyph(icon)),
                    h('span', {}, h('b', {}, label), h('small', {}, detail.replace(/\.$/, '')))))),
            note && h('p', {}, note));
    }

    learning(entries, note) {
        return h('div', { class: 'pane' }, h('h3', {}, 'Learning'),
            h('ul', { class: 'learning' }, entries.map(({ label, url }) =>
                h('li', {}, safePublicUrl(url) ? h('a', { href: url, target: '_blank', rel: 'noopener noreferrer' },
                    h('b', {}, label), h('small', {}, new URL(url).hostname), glyph('out')) : h('b', {}, label)))),
            note && h('p', {}, note.replace(/\s*\n\s*/g, ' ')));
    }
}
