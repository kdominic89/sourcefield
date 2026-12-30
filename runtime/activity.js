/*
 * This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
 * If a copy of the MPL was not distributed with this file, You can obtain one at
 * https://mozilla.org/MPL/2.0/.
 */

import { formatDate, h, number, placeTip, plural, short } from './dom.js';
import { dailyHistory } from './history.js';

const COLORS = {
    dark: { low: [77, 231, 194], middle: [168, 152, 255], high: [255, 189, 122], none: [23, 33, 58], front: .34,
        side: .42 },
    light: { low: [38, 178, 150], middle: [134, 108, 240], high: [240, 146, 66], none: [206, 216, 234], front: .8,
        side: .62 },
};
const FEED_LENGTH = 6;
const MAX_ICONS = 4;
const LONG_DAY = { weekday: 'long', day: 'numeric', month: 'long' };
const SHORT_DAY = { day: 'numeric', month: 'short' };

/** Derive the headline numbers of a contribution calendar. */
export function contributionRhythm(activity) {
    const months = new Map();
    let run = 0;
    let streak = 0;

    for (const { date, count } of activity) {
        run = count ? run + 1 : 0;
        streak = Math.max(streak, run);
        months.set(date.slice(0, 7), (months.get(date.slice(0, 7)) ?? 0) + count);
    }

    return {
        active: activity.filter(day => day.count).length, streak,
        busiest: activity.reduce((most, day) => day.count > most.count ? day : most),
        month: [...months].reduce((most, entry) => entry[1] > most[1] ? entry : most),
    };
}

/** Group the changes of one day by the project that they belong to. */
export function projectChanges(items, model) {
    const groups = new Map();

    for (const item of items) {
        const id = item.project ? `project:${item.id}` : `package:${item.provider}:${item.id}`;
        const entry = model.byId.get(id) ?? (item.provider === 'nuget' ? model.byId.get(`package:${item.id}`) : null);
        const owner = entry?.parent ?? entry ?? null;
        const key = owner?.id ?? id;

        if (!groups.has(key)) {
            groups.set(key, {
                owner, name: owner?.name ?? item.label ?? item.id, joined: false, left: false, added: 0, removed: 0,
                steps: [],
            });
        }

        const group = groups.get(key);
        if (item.project) Object.assign(group, { joined: item.added, left: item.removed });
        else if (item.added) group.added++;
        else if (item.removed) group.removed++;

        // Packages of one project usually move together.
        for (const step of item.steps) {
            if (!group.steps.some(known => known.from === step.from && known.to === step.to)) group.steps.push(step);
        }
    }

    return [...groups.values()];
}

/** Say in one line per kind what happened to a project. */
function changeLines({ joined, left, added, removed, steps }) {
    return [
        joined && `New project${added ? ` with ${plural(added, 'package')}` : ''}`, left && 'Project removed',
        !joined && added && `${plural(added, 'package')} added`, removed && `${plural(removed, 'package')} removed`,
    ].filter(Boolean).map(text => h('small', {}, text)).concat(steps.map(({ from, to }) => h('small', {},
        h('code', {}, from), to ? [' to ', h('code', { class: 'to' }, to)] : ' withdrawn')));
}

/** Show the contribution calendar, downloads per day and recent changes. */
export class Activity {
    /** @param {HTMLElement} root Section with a canvas, a label for it and the containers below. */
    constructor(root) {
        Object.assign(this, { root, view: null, towers: [], hovered: -1, complete: false });
        this.canvas = root.querySelector('#skyline');
        this.reader = root.querySelector('#contribution-day');
        this.reading = root.querySelector('#contribution-value');
        this.reader.addEventListener('input', () => this.readDay());
        this.reader.addEventListener('focus', () => this.readDay());
        this.reader.addEventListener('blur', () => this.hover(null));
        this.tip = root.querySelector('#skyline-tip');
        this.plot = root.querySelector('#days');
        this.feed = root.querySelector('#feed');
        this.more = root.querySelector('#feed-more');

        this.canvas.addEventListener('pointermove', event => this.hover(event));
        this.canvas.addEventListener('pointerleave', () => this.hover(null));
        this.plot.addEventListener('pointerover', event => this.point(event));
        this.plot.addEventListener('focusin', event => this.point(event));
        this.plot.addEventListener('pointerleave', () => this.point(null));
        this.plot.addEventListener('focusout', () => this.point(null));
        this.feed.addEventListener('pointerover', event => this.mark(event.target.closest('[data-day]')?.dataset.day));
        this.feed.addEventListener('pointerleave', () => this.mark());
        this.more.addEventListener('click', () => {
            this.complete = !this.complete;
            this.drawFeed();
        });
    }

    /** Activity always describes the published state, also while an earlier one is open. */
    update(view) {
        // Replay changes the graph, while this section always describes the current publication.
        const previous = this.view;
        const sameRecord = previous?.timeline === view.timeline && previous?.published === view.published;
        if (sameRecord && previous.light === view.light) return;

        if (sameRecord) {
            this.view = view;
            this.resize();

            return;
        }

        const { profile, stats } = view.published;
        // Contributions belong to a person, so an organization shows its changes only.
        const activity = profile.variant === 'organization' ? [] : view.published.activity ?? [];
        const counted = activity.some(day => day.count);
        const { days, periods } = previous && previous.timeline === view.timeline ? this :
            view.timeline ? dailyHistory(view.timeline) : { days: [], periods: [] };

        Object.assign(this, { view, activity, counted, days, periods, changes: new Map() });
        for (const day of days) this.changes.set(day, projectChanges(day.items, view.publishedModel));

        const events = days.some(day => day.items.length) || days.some(day => day.gain);
        this.root.hidden = !counted && !events;
        this.root.querySelector('.skyline').hidden = !counted;
        this.root.querySelector('#rhythm').hidden = !counted;
        this.root.querySelector('.recent').hidden = !events;
        if (this.root.hidden) return;

        this.root.querySelector('#activity-title').textContent = counted ?
            plural(stats.contribution_total ?? activity.reduce((sum, day) => sum + day.count, 0), 'contribution') :
            'Activity';
        this.root.querySelector('#activity-text').textContent = counted ?
            `One tower per day, from ${formatDate(activity[0].date)} to ${formatDate(activity.at(-1).date)}.` : '';
        this.hovered = -1;
        this.tip.replaceChildren();

        if (counted) {
            this.drawRhythm();
            const selected = this.reader.dataset.date;
            const index = selected ? activity.findIndex(day => day.date === selected) : -1;
            this.reader.max = activity.length - 1;
            this.reader.value = index < 0 ? this.reader.max : index;
            this.readDay();
        }

        this.resize();
    }

    /** Redraw what depends on the width. */
    resize() {
        if (!this.view || this.root.hidden) return;

        if (this.counted) this.drawSkyline();
        this.drawDays();
        this.drawFeed();
    }

    drawRhythm() {
        const { active, streak, busiest, month } = contributionRhythm(this.activity);
        const rows = [
            ['active days', active], ['days in the longest streak', streak],
            [`on the busiest day, ${formatDate(busiest.date, { day: 'numeric', month: 'long' })}`, busiest.count],
            [`in the busiest month, ${formatDate(`${month[0]}-15`, { month: 'long' })}`, month[1]],
        ];

        this.root.querySelector('#rhythm').replaceChildren(...rows.map(([label, value]) =>
            h('div', {}, h('dt', {}, label), h('dd', {}, number(value)))));
        this.canvas.setAttribute('aria-label',
            `Contributions per day. ${active} active days, ${busiest.count} on ${formatDate(busiest.date)}.`);
    }

    margin() {
        return Math.max(16, Number.parseFloat(getComputedStyle(this.root).paddingLeft));
    }

    /** Draw one tower per day, from the back row to the front one, so that nearer towers cover farther ones. */
    drawSkyline() {
        const { canvas, activity } = this;
        const width = canvas.clientWidth;
        const height = canvas.clientHeight;
        if (!width) return;

        const ratio = Math.min(devicePixelRatio || 1, 2);
        const context = canvas.getContext('2d');
        canvas.width = width * ratio;
        canvas.height = height * ratio;
        context.setTransform(ratio, 0, 0, ratio, 0, 0);

        const margin = this.margin();
        const offset = (new Date(`${activity[0].date}T12:00:00Z`).getUTCDay() + 6) % 7;
        const weeks = Math.ceil((activity.length + offset) / 7);
        const step = (width - margin * 2) / (weeks + 7 * .75);
        const plan = { margin, step, slant: step * .75, row: Math.max(step * .42, 3.4) };
        plan.base = height - 7 * plan.row - 40;
        plan.peak = Math.max(...activity.map(day => day.count));
        this.towers = [];

        for (let row = 0; row < 7; row++) {
            for (let week = 0; week < weeks; week++) {
                const index = week * 7 + row - offset;
                if (activity[index]) this.drawTower(context, plan, index, row, week);
            }
        }

        this.drawMonths(context, plan, offset, width, height);
    }

    drawTower(context, plan, index, row, week) {
        const palette = COLORS[this.view.light ? 'light' : 'dark'];
        const { count } = this.activity[index];
        const share = Math.sqrt(count / plan.peak);
        const tall = plan.base - 18;
        const size = count ? 4 + (share * share * .55 + share * .27) * tall : 0;
        const x = plan.margin + week * plan.step + (6 - row) * plan.slant;
        const y = plan.base + (row + 1) * plan.row;
        const width = plan.step * .82;
        const across = plan.slant * .8;
        const back = -plan.row * .8;
        const blend = (from, to, amount) => from.map((value, channel) => value + (to[channel] - value) * amount);
        const color = !count ? palette.none : share < .5 ? blend(palette.low, palette.middle, share * 2) :
            blend(palette.middle, palette.high, share * 2 - 1);
        const glow = index === this.hovered ? 1.35 : 1;
        const channel = value => Math.round(Math.min(255, value * glow));
        const paint = factor => `rgb(${color.map(value => channel(value * factor)).join(' ')})`;
        const shape = (fill, ...points) => {
            context.fillStyle = fill;
            context.beginPath();
            points.forEach(([left, top], corner) => corner ? context.lineTo(left, top) : context.moveTo(left, top));
            context.fill();
        };

        if (size) {
            const front = context.createLinearGradient(0, y - size, 0, y);
            front.addColorStop(0, paint(.86));
            front.addColorStop(1, paint(palette.front));
            context.fillStyle = front;
            context.fillRect(x, y - size, width, size);
            shape(paint(palette.side), [x + width, y], [x + width + across, y + back],
                [x + width + across, y + back - size], [x + width, y - size]);
        }

        shape(paint(1), [x, y - size], [x + across, y + back - size],
            [x + width + across, y + back - size], [x + width, y - size]);
        this.towers.push({ index, x, y: y - size + back, width: width + across, height: size - back });
    }

    drawMonths(context, plan, offset, width, height) {
        context.fillStyle = getComputedStyle(document.body).color;
        context.globalAlpha = .72;
        context.font = '13px -apple-system, BlinkMacSystemFont, sans-serif';
        let previous = '';
        let right = -99;

        this.activity.forEach(({ date }, index) => {
            const month = date.slice(0, 7);
            const x = plan.margin + Math.floor((index + offset) / 7) * plan.step;

            if (month !== previous && Number(date.slice(8)) <= 7 && x - right > 44 && x < width - plan.margin - 40) {
                context.fillText(formatDate(date, { month: 'short' }), x, height - 14);
                right = x;
            }

            previous = month;
        });
        context.globalAlpha = 1;
    }

    /** The native slider exposes even days whose towers are hidden behind taller ones. */
    readDay() {
        const index = this.reader.valueAsNumber;
        const day = this.activity[index];
        const text = `${formatDate(day.date)}, ${plural(day.count, 'contribution')}`;

        this.reader.dataset.date = day.date;
        this.reader.setAttribute('aria-valuetext', text);
        this.reading.textContent = text;
        if (this.reader === document.activeElement) this.highlight(index);
    }

    hover(event) {
        const box = this.canvas.getBoundingClientRect();
        const x = event ? event.clientX - box.left : -1;
        const y = event ? event.clientY - box.top : -1;
        const tower = this.towers.findLast(candidate => x >= candidate.x && x <= candidate.x + candidate.width &&
            y >= candidate.y && y <= candidate.y + candidate.height);
        const selected = this.reader === document.activeElement ? this.reader.valueAsNumber : -1;
        this.highlight(tower?.index ?? selected);
    }

    highlight(index) {
        if (index === this.hovered) return;

        this.hovered = index;
        this.drawSkyline();
        const tower = this.towers.find(item => item.index === index);
        const day = this.activity[index];
        this.tip.replaceChildren(...(day ? [h('b', {}, plural(day.count, 'contribution')),
            h('span', {}, formatDate(day.date, LONG_DAY))] : []));
        if (tower) placeTip(this.tip, tower.x + tower.width / 2, tower.y - 10, this.canvas.clientWidth, this.margin());
    }

    /** Draw downloads per day. The icons above show whose version or package is new. */
    drawDays() {
        const width = this.plot.parentElement.clientWidth || 600;
        const count = width < 720 ? 14 : Math.max(14, Math.min(30, Math.floor(width / 43)));
        const list = this.days.slice(-count);
        const rate = day => day.period ? day.period.gain / day.period.days : day.gain;
        const peak = Math.max(0, ...list.map(rate));
        const mixed = this.view.publishedModel.families.some(family => family.provider !== 'nuget');

        this.shown = list;
        this.wide = width / Math.max(1, list.length) >= 40;
        this.root.querySelector('#days-text').textContent = peak ?
            `${mixed ? 'NuGet downloads' : 'Downloads'} per day. Icons mark new versions, packages and projects.` :
            'New versions, packages and projects.';
        this.plot.hidden = !peak;
        if (!peak) return;

        this.plot.style.setProperty('--days', list.length);
        this.plot.replaceChildren(h('div', { class: 'plot' },
            this.periods.map(period => this.periodBlock(period, peak)),
            list.map((day, index) => this.dayColumn(day, index, rate(day) / peak))),
        h('p', { class: 'tip', id: 'day-tip' }));
    }

    periodBlock(period, peak) {
        const covered = this.shown.flatMap((day, index) => day.period === period ? [index] : []);
        if (!covered.length) return null;

        const block = h('div', { class: 'period', vars: { '--height': (period.gain / period.days / peak).toFixed(4) } },
            covered.length > 3 && h('span', {}, `${number(period.gain)} in ${period.days} days`));
        block.style.setProperty('grid-column', `${covered[0] + 1} / span ${covered.length}`);

        return block;
    }

    dayColumn(day, index, share) {
        const changes = this.changes.get(day);
        const shown = changes.slice(0, changes.length > MAX_ICONS ? MAX_ICONS - 1 : MAX_ICONS);
        const first = index === 0 || this.shown[index - 1].date.slice(0, 7) !== day.date.slice(0, 7);
        const names = changes.map(change => change.name);
        const column = h('button', {
            type: 'button', class: day.period ? 'covered' : null, data: { day: day.date, index },
            vars: { '--height': share.toFixed(4) },
            'aria-label': [`${formatDate(day.date, LONG_DAY)}: ${amount(day)}`, ...names].join(', '),
        },
        h('span', { class: 'icons' }, shown.map(change => this.changeIcon(change)),
            changes.length > shown.length && h('small', {}, `+${changes.length - shown.length}`)),
        !day.period && this.wide && h('em', {}, day.gain >= 1e4 ? short(day.gain) : number(day.gain)),
        h('i', { class: 'column' }),
        h('time', { datetime: day.date }, String(Number(day.date.slice(8))),
            first && h('b', {}, formatDate(day.date, { month: 'short' }))));
        column.style.setProperty('grid-column', String(index + 1));

        return column;
    }

    changeIcon({ owner }) {
        return owner ? this.view.artwork(owner) : h('i', { class: 'bead' });
    }

    /** Explain the day under the pointer, but leave out what its column already shows. */
    point(event) {
        const tip = this.plot.querySelector('#day-tip');
        const column = event?.target.closest('[data-index]');
        const day = column && this.shown[column.dataset.index];
        this.mark(day?.date);
        if (!tip) return;

        const names = day ? this.changes.get(day).map(change => change.name).join(', ') : '';

        if (!day || (!names && !day.period && this.wide)) {
            tip.replaceChildren();

            return;
        }

        tip.replaceChildren(...(names && (this.wide || day.period) ?
            [h('b', {}, names), h('span', {}, formatDate(day.date, LONG_DAY))] :
            [h('b', {}, plural(day.period?.gain ?? day.gain, 'download')),
                h('span', {}, day.period ? range(day.period) : formatDate(day.date, LONG_DAY)),
                h('span', {}, day.period ? 'No daily numbers' : names)].filter(line => line.textContent)));

        const outer = this.plot.getBoundingClientRect();
        const box = column.getBoundingClientRect();
        const mark = [...column.querySelectorAll('.icons, em, .column')].find(item => item.offsetHeight);
        placeTip(tip, box.left - outer.left + box.width / 2, mark.getBoundingClientRect().top - outer.top - 9,
            outer.width, 0);
    }

    /** Highlight the same day in the plot and in the list. */
    mark(date) {
        for (const item of this.root.querySelectorAll('[data-day]')) item.classList.toggle('marked',
            item.dataset.day === date);
    }

    drawFeed() {
        const events = this.days.filter(day => day.items.length).reverse();
        const rows = this.complete ? events : events.slice(0, FEED_LENGTH);

        this.feed.replaceChildren(...rows.map(day => {
            const changes = this.changes.get(day);

            return h('li', { class: `span-${Math.min(4, changes.length)}`, data: { day: day.date } },
                h('time', { datetime: day.date }, formatDate(day.date, SHORT_DAY)),
                h('div', {}, changes.map(change => this.feedEntry(change))));
        }));
        this.more.hidden = events.length <= FEED_LENGTH;
        this.more.textContent = this.complete ? 'Show fewer' : `Show all ${events.length}`;
    }

    feedEntry(change) {
        const text = h('span', {}, h('b', {}, change.name), changeLines(change));

        return change.owner ? h('button', {
            type: 'button', data: { open: change.owner.id }, vars: { '--color': this.view.color(change.owner) },
        }, this.changeIcon(change), text) : h('span', { class: 'entry' }, this.changeIcon(change), text);
    }
}

/** Name the days that share one number. */
const range = period => `${formatDate(period.from, SHORT_DAY)} to ${formatDate(period.to, SHORT_DAY)}`;

const amount = day => day.period ? `${plural(day.period.gain, 'download')} from ${range(day.period)}` :
    plural(day.gain, 'download');
