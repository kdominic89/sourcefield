/*
 * This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
 * If a copy of the MPL was not distributed with this file, You can obtain one at
 * https://mozilla.org/MPL/2.0/.
 */

import { formatDate, svg } from './dom.js';
import { downloadCurve, historyChoices } from './history.js';

/** Validated states that stay in memory, so that moving back and forth does not load them again. */
const MAX_KEPT = 128;
const REPLAY_TIME = 24000;
const pauseBetween = count => Math.max(200, Math.min(750, REPLAY_TIME / count));

/** The published endpoint stays available even if its archive could not be refreshed. */
function publishedChoice(published) {
    const date = published.generated_at?.slice(0, 10) ?? null;

    return { value: '', date, day: date, entry: null, caption: () => `Latest, ${date ?? 'published'}` };
}

/**
 * List the choices of the slider from the first to the published state, which is always the last one.
 * @param {object[]} entries Validated entries of the history index.
 * @param {object|null} timeline Validated daily history, if there is one.
 * @param {object} published Published state.
 * @returns {object[]} Choices. The published one has an empty value and no entry.
 */
export function playbackChoices(entries, timeline, published) {
    const latest = publishedChoice(published);
    const same = choice => timeline ? choice.date === latest.date :
        choice.value === published.semantic_hash.toLowerCase();
    const earlier = historyChoices(entries, timeline ?? undefined).reverse().filter(choice => !same(choice));

    return [...earlier, latest];
}

/** Move through earlier states with a slider, or play them from the first one. */
export class Playback {
    /**
     * @param {HTMLElement} root Group with a button, a slider, a label and a curve.
     * @param {object} actions `load` reads and checks the state of an entry, `show` displays a choice with its
     * state, `fail` reports that a choice cannot be shown.
     */
    constructor(root, { load, show, fail }) {
        Object.assign(this, { root, load, show, fail, choices: [], index: 0, request: 0, run: null,
            states: new Map() });
        this.button = root.querySelector('#replay-button');
        this.range = root.querySelector('#history-range');
        this.label = root.querySelector('#history-day');
        this.curve = root.querySelector('#history-curve');

        this.markButton();
        this.button.addEventListener('click', () => this.toggle());
        this.range.addEventListener('input', () => {
            this.stop();

            return this.go(Number(this.range.value));
        });
    }

    get last() {
        return this.choices.length - 1;
    }

    /** Keep the latest label current even when the new archive is temporarily unavailable. */
    updatePublished(published) {
        if (!this.choices.length) return;

        this.choices[this.last] = publishedChoice(published);
        if (this.index === this.last) this.mark(this.last);
    }

    /** Preserve a selection only while both its requested day and its backing archive survive. */
    setChoices(choices, timeline = null) {
        // Old indices no longer refer to the same entries after retention or an import.
        this.stop();
        this.request += 1;
        const shown = this.choices[this.index];
        const position = choices.findIndex(choice =>
            choice.value === shown?.value && choice.entry?.file === shown?.entry?.file);

        this.choices = choices;
        this.index = position < 0 ? this.last : position;
        this.root.hidden = choices.length < 2;
        this.range.max = this.last;
        this.drawCurve(timeline);
        this.mark(this.index);

        if (shown?.entry && position < 0) this.show(choices[this.last], null);
    }

    /** Draw the downloads of every choice behind the slider. */
    drawCurve(timeline) {
        const points = timeline ? downloadCurve(timeline, timeline.dates.at(-1)) : [];
        // Archived dates and points are ordered. Only a restored publication can precede them.
        let cursor = 0;
        const values = this.choices.map(({ date }, index) => {
            if (index === this.last && cursor && points[cursor - 1].date > date) cursor = 0;
            while (cursor < points.length && points[cursor].date <= date) cursor += 1;

            return points[cursor - 1]?.value ?? null;
        });

        const known = values.filter(value => value !== null);

        if (this.last < 1 || known.length < 2) {
            this.curve.replaceChildren();

            return;
        }

        const low = Math.min(...known) * .92;
        const range = Math.max(...known) - low || 1;
        const height = value => (26 - ((value ?? low) - low) / range * 22).toFixed(1);
        const line = values.map((value, index) =>
            `${(index / this.last * 100).toFixed(2)},${height(value)}`).join(' ');
        this.curve.replaceChildren(svg('polygon', { points: `0,27 ${line} 100,27` }),
            svg('polyline', { points: line }));
    }

    /** Name the choice at the slider. */
    mark(index) {
        const choice = this.choices[index];
        if (!choice) return;

        const latest = index === this.last;
        const options = latest ? { day: 'numeric', month: 'short' } : undefined;
        const date = choice.date ? formatDate(choice.date, options) : choice.value.slice(0, 8);
        this.range.value = index;
        this.range.setAttribute('aria-valuetext', choice.caption());
        this.label.textContent = latest ? ['Latest', date].filter(Boolean).join(', ') : date;
    }

    /**
     * Show one choice. An answer that arrives after a newer request is ignored.
     * @returns {Promise<boolean>} Whether this choice is shown now.
     */
    async go(index) {
        const request = ++this.request;
        const choice = this.choices[index];
        if (!choice) return false;

        this.mark(index);

        try {
            const state = choice.entry ? await this.read(choice.entry) : null;
            if (request !== this.request) return false;

            this.show(choice, state);
            this.index = index;
        } catch {
            if (request !== this.request) return false;

            this.mark(this.index);
            this.fail(choice);

            return false;
        }

        return true;
    }

    async read(entry) {
        const state = this.states.get(entry.file) ?? await this.load(entry);
        this.states.delete(entry.file);
        this.states.set(entry.file, state);
        if (this.states.size > MAX_KEPT) this.states.delete(this.states.keys().next().value);

        return state;
    }

    /** Return to the published state. */
    latest() {
        this.stop();

        return this.go(this.last);
    }

    async toggle() {
        if (this.run) {
            this.stop();

            return;
        }

        const run = {};
        this.run = run;
        this.markButton();
        let shown = this.index < this.last || await this.go(0);

        while (shown && this.run === run && this.index < this.last) {
            await new Promise(resolve => setTimeout(resolve, pauseBetween(this.choices.length)));
            if (this.run === run) shown = await this.go(this.index + 1);
        }

        if (this.run === run) this.stop();
    }

    stop() {
        this.run = null;
        this.markButton();
    }

    markButton() {
        const playing = Boolean(this.run);
        this.button.title = playing ? 'Stop replay' : 'Replay history';
        this.button.setAttribute('aria-label', this.button.title);
        this.button.querySelector('.play').toggleAttribute('hidden', playing);
        this.button.querySelector('.pause').toggleAttribute('hidden', !playing);
    }
}
