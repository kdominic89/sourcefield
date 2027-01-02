/*
 * This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
 * If a copy of the MPL was not distributed with this file, You can obtain one at
 * https://mozilla.org/MPL/2.0/.
 */

import { h } from './dom.js';

const MAX_HITS = 40;
const FIRST_PROJECTS = 6;
const WEIGHTS = { project: 5, domain: 4, technology: 3 };

/** Collect everything that can be opened by name. */
export function searchEntries(model) {
    const members = new Set([...model.owners, ...model.families]
        .flatMap(entry => entry.members ?? entry.packages));

    return [...model.owners, ...members, ...model.repositories, ...model.technologies, ...model.domains, ...model.interests];
}

/** Rate one entry. Every word has to occur; a match in the name counts more than one in the text. */
function score(entry, query, words) {
    const name = entry.name.toLowerCase();
    const names = `${name} ${(entry.label ?? '').toLowerCase()}`;
    const text = `${names} ${entry.text ?? ''} ${(entry.display_stack ?? []).join(' ')}`.toLowerCase();
    if (!words.every(word => text.includes(word))) return -1;

    return (name === query ? 50 : 0) + (names.startsWith(query) ? 20 : 0) +
        words.filter(word => names.includes(word)).length * 8 + (WEIGHTS[entry.kind] ?? 0);
}

/**
 * Find entries and actions.
 * @param {object[]} entries Entries with a name and an optional label, text and stack.
 * @param {object[]} actions Named commands of the page.
 * @param {string} text Text as typed.
 * @returns {object[]} Best matches first; the first projects and all actions without any text.
 */
export function findEntries(entries, actions, text) {
    const query = text.trim().toLowerCase();
    if (!query) return [...entries.filter(entry => entry.kind === 'project').slice(0, FIRST_PROJECTS), ...actions];

    const words = query.split(/\s+/);

    return [...entries, ...actions].map(entry => ({ entry, rank: score(entry, query, words) }))
        .filter(hit => hit.rank >= 0).sort((left, right) => right.rank - left.rank)
        .slice(0, MAX_HITS).map(hit => hit.entry);
}

/** Close a modal dialog with a click on its backdrop. */
export function closeOnBackdrop(dialog) {
    dialog.addEventListener('click', event => {
        const box = dialog.getBoundingClientRect();
        const inside = event.clientX >= box.left && event.clientX <= box.right &&
            event.clientY >= box.top && event.clientY <= box.bottom;

        if (event.target === dialog && !inside) dialog.close();
    });
}

/** A dialog with one input. The arrow keys move through the results while the input keeps the focus. */
export class Palette {
    /**
     * @param {HTMLDialogElement} dialog Dialog with an input and a list of results.
     * @param {object} source Functions for the current entries, the actions, the parts of a row and the choice.
     */
    constructor(dialog, { entries, actions, describe, choose }) {
        Object.assign(this, { dialog, entries, actions, describe, choose, hits: [], selected: 0 });
        this.input = dialog.querySelector('input');
        this.list = dialog.querySelector('[role="listbox"]');

        this.input.addEventListener('input', () => this.update());
        this.input.addEventListener('keydown', event => this.handleKey(event));
        this.list.addEventListener('click', event => this.accept(this.rowOf(event)));
        this.list.addEventListener('pointermove', event => {
            const row = this.rowOf(event);
            if (row >= 0 && row !== this.selected) this.select(row);
        });
        closeOnBackdrop(dialog);
    }

    open() {
        if (this.dialog.open) return;

        this.input.value = '';
        this.dialog.showModal();
        this.update();
        this.input.focus();
    }

    update() {
        this.hits = findEntries(this.entries(), this.actions(), this.input.value);
        this.list.replaceChildren(...this.hits.map((entry, index) => this.createRow(entry, index)));
        this.dialog.querySelector('.no-hits').hidden = this.hits.length > 0;
        this.select(0);
    }

    createRow(entry, index) {
        const { art, text, aside } = this.describe(entry);

        return h('button', { type: 'button', id: `hit-${index}`, role: 'option', tabindex: -1 }, art,
            h('span', {}, h('b', {}, entry.kind === 'package' ? entry.label : entry.name),
                text && h('small', {}, text)),
            h('em', {}, aside));
    }

    rowOf(event) {
        return [...this.list.children].indexOf(event.target.closest('[role="option"]'));
    }

    select(index) {
        const count = this.hits.length;
        this.selected = count ? (index + count) % count : 0;
        [...this.list.children].forEach((row, position) =>
            row.setAttribute('aria-selected', String(position === this.selected)));

        const row = this.list.children[this.selected];
        this.input.setAttribute('aria-activedescendant', row?.id ?? '');
        row?.scrollIntoView({ block: 'nearest' });
    }

    accept(index) {
        const entry = this.hits[index];
        if (!entry) return;

        this.dialog.close();
        this.choose(entry);
    }

    handleKey(event) {
        if (event.key === 'ArrowDown') this.select(this.selected + 1);
        else if (event.key === 'ArrowUp') this.select(this.selected - 1);
        else if (event.key === 'Enter') this.accept(this.selected);
        else return;

        event.preventDefault();
    }
}
