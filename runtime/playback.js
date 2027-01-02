/*
 * This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
 * If a copy of the MPL was not distributed with this file, You can obtain one at
 * https://mozilla.org/MPL/2.0/.
 */

import { formatDate, svg } from './dom.js';
import { downloadCurve, historyChoices } from './history.js';
import { replaySteps } from './replay.js';

/** Milliseconds for the way between two events. Every quiet day adds a little. */
const SHORTEST_TRAVEL = 180;
const LONGEST_TRAVEL = 700;
const QUIET_DAY = 40;

/** The published endpoint stays available even if the history could not be refreshed. */
function publishedChoice(published) {
    const date = published.generated_at?.slice(0, 10) ?? null;

    return { value: '', date, day: date, entry: null, caption: () => `Latest, ${date ?? 'published'}` };
}

/**
 * List the choices of the slider from the first to the published state, which is always the last one.
 * @param {object[]} entries Recorded states.
 * @param {object} timeline Validated daily history.
 * @param {object} published Published state.
 * @returns {object[]} Choices. The published one has an empty value and no entry.
 */
export function playbackChoices(entries, timeline, published) {
    const latest = publishedChoice(published);
    const earlier = historyChoices(entries, timeline).reverse().filter(choice => choice.date !== latest.date);

    return [...earlier, latest];
}

/** Move through earlier states with a slider, or play them from the first one. */
export class Playback {
    /**
     * @param {HTMLElement} root Group with a button, a slider, a label and a curve.
     * @param {object} actions `load` restores and checks the state of an entry, `show` displays a choice with its
     * state, `fail` reports that a choice cannot be shown. For a replay, `play` stages a step and returns how long it
     * stays, `pass` names a quiet day on the way and `rest` ends it.
     */
    constructor(root, { load, show, fail, play, pass, rest }) {
        Object.assign(this, { root, load, show, fail, play, pass, rest });
        Object.assign(this, { choices: [], steps: [], index: 0, run: null });
        this.button = root.querySelector('#replay-button');
        this.range = root.querySelector('#history-range');
        this.label = root.querySelector('#history-day');
        this.curve = root.querySelector('#history-curve');

        this.markButton();
        this.button.addEventListener('click', () => this.toggle());
        this.range.addEventListener('input', () => {
            const position = Number(this.range.value);
            this.stop();

            return this.go(position);
        });
    }

    get last() {
        return this.choices.length - 1;
    }

    /** Keep the latest label current even when the history is temporarily unavailable. */
    updatePublished(published) {
        if (!this.choices.length) return;

        this.choices[this.last] = publishedChoice(published);
        if (this.index === this.last) this.mark(this.last);
    }

    /** Preserve a selection only while both its requested day and its recorded state survive. */
    setChoices(choices, timeline = null) {
        // Old indices no longer refer to the same entries after an import.
        this.stop();
        const shown = this.choices[this.index];
        const position = choices.findIndex(choice =>
            choice.value === shown?.value && choice.entry?.generated_at === shown?.entry?.generated_at);

        this.choices = choices;
        this.steps = replaySteps(choices, timeline);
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
     * Show one choice.
     * @returns {boolean} Whether this choice is shown now.
     */
    go(index) {
        const choice = this.choices[index];
        if (!choice) return false;

        this.mark(index);

        try {
            this.show(choice, choice.entry ? this.load(choice.entry) : null);
            this.index = index;
        } catch {
            this.mark(this.index);
            this.fail(choice);

            return false;
        }

        return true;
    }

    /** Return to the published state. */
    latest() {
        this.stop();

        return this.go(this.last);
    }

    /** Play the days on which something happened, from the shown one or from the first. */
    async toggle() {
        if (this.run) {
            this.stop();

            return;
        }

        const run = {};
        this.run = run;
        this.markButton();
        const resumed = this.index > 0 && this.index < this.last;
        const steps = this.steps.filter(step => !resumed || step.index > this.index);

        for (const step of steps) {
            if (!step.first) await this.travel(step.index, run);
            if (this.run !== run) return;

            const choice = this.choices[step.index];
            let time;

            try {
                time = this.play(step, choice, choice.entry ? this.load(choice.entry) : null);
            } catch {
                this.fail(choice);
                break;
            }

            this.index = step.index;
            this.mark(step.index);
            await new Promise(resolve => setTimeout(resolve, time));
            if (this.run !== run) return;
        }

        if (this.run === run) this.stop();
    }

    /** Run over the quiet days, with the slider, the date and the downloads. */
    async travel(target, run) {
        const from = this.index;
        const start = performance.now();
        const time = Math.min(LONGEST_TRAVEL, SHORTEST_TRAVEL + (target - from) * QUIET_DAY);

        for (let share = 0; share < 1;) {
            await new Promise(requestAnimationFrame);
            if (this.run !== run) return;

            share = Math.min(1, (performance.now() - start) / time);
            const index = Math.round(from + (target - from) * share);
            this.mark(index);
            this.pass(this.choices[index], index === this.last);
        }
    }

    stop() {
        if (this.run) {
            this.run = null;
            this.rest();
            // The slider can be on its way to the next event.
            this.mark(this.index);
        }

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
