/*
 * This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
 * If a copy of the MPL was not distributed with this file, You can obtain one at
 * https://mozilla.org/MPL/2.0/.
 */

import { breakable, formatDate, glyph, h, number, plural, short, svg } from './dom.js';
import { downloadCurve, joinedPackages } from './history.js';
import { publishedPackages } from './model.js';
import { ownerTag } from './projects.js';
import { PROVIDER_LABELS, countUnits, installation, sourceUnit } from './providers.js';

const STATUS = { missing: 'Not published', invalid: 'Unavailable', unavailable: 'Unavailable', withdrawn: 'Withdrawn' };

/** Say why a package has no version. */
export const missingLabel = member => STATUS[member.status] ?? 'Planned';

/** Describe what a version is for: a .NET release or a channel. */
export const versionTarget = version => [version.target, version.note].filter(Boolean).join(', ');

/** Show the versions of a package as labels. */
export function versionTags(member) {
    if (member.versions.length) {
        return member.versions.map(version => h('span', { class: 'version' }, h('b', {}, version.version),
            ` ${versionTarget(version)}`));
    }

    return [h('span', { class: 'version' }, member.version ?
        [h('b', {}, member.version), member.prerelease ? ' Prerelease' : ' Latest'] : missingLabel(member))];
}

/** Keep authored groups, but only once there is more than one. */
function groupsOf(list) {
    const groups = Map.groupBy(list, item => item.group ?? '');

    return groups.size > 1 ? [...groups] : [['', list]];
}

/** Each arm of the chevron turns around its own middle, so the icon folds instead of rotating. */
function chevron(name, turn = 0) {
    return svg('svg', { class: `glyph ${name}`, viewBox: '0 0 18 18', 'aria-hidden': 'true' },
        svg('g', { transform: `rotate(${turn} 9 9) translate(3 5)` },
            svg('path', { class: 'arm-left', d: 'M6 6.5 1 1.5' }),
            svg('path', { class: 'arm-right', d: 'M6 6.5 11 1.5' })));
}

function downloadGlyph() {
    return svg('svg', { class: 'glyph', viewBox: '0 0 18 18', 'aria-hidden': 'true' },
        svg('path', { class: 'drop', d: 'M9 2v9m-4-4 4 4 4-4' }), svg('path', { d: 'M3 13v3h12v-3' }));
}

/** Choose the packages that a reader can combine in one installation. */
export function familyOptions(family) {
    const databases = family.badges.filter(badge => badge.package);

    if (databases.length) {
        return { title: 'Database', base: null, list: databases.map(({ label, package: id }) =>
            ({ key: id, name: label })) };
    }

    const [first, ...others] = family.packages;
    // Only the name of a package has a scope to leave out. An authored label stays complete.
    const names = family.packages.map(member => family.provider === 'nuget' || member.name !== member.label ?
        member.name : member.name.split('/').at(-1));
    const list = family.packages.map((member, index) => ({
        key: member.label, group: member.group,
        name: names.indexOf(names[index]) === names.lastIndexOf(names[index]) ? names[index] : member.name,
    }));

    return family.provider === 'nuget' && others.length ?
        { title: 'Add-ons', base: first, list: list.slice(1) } : { title: 'Packages', base: null, list };
}

/** List the .NET releases or channels that a family publishes for. */
export function familyTargets(family) {
    if (family.provider !== 'nuget' || !family.lines.length) {
        return [...new Set(family.packages.flatMap(member => member.versions.map(version => version.target)))];
    }

    return [...new Set(family.lines.flatMap(line => line.frameworks))]
        .sort((left, right) => right - left).map(release => `.NET ${release}`);
}

/** Find the version of a package for one target. */
function versionFor(member, target) {
    const version = member.versions.find(candidate => candidate.target === target ||
        candidate.frameworks.some(release => `.NET ${release}` === target));

    // A package can be absent from every observed line even when it has a registry version.
    return target === null ? member.version : version?.version ?? null;
}

/** Sources that the introduction names one by one. */
const MAX_LISTED = 4;

/** Show downloads, the command builder and every release line. */
export class Packages {
    /** @param {HTMLElement} root Section with the containers for the three parts. */
    constructor(root) {
        Object.assign(this, { root, view: null, family: null, target: null, chosen: new Set() });
        this.builder = root.querySelector('#builder');
        this.builder.addEventListener('change', event => this.choose(event.target));
    }

    update(view) {
        this.view = view;
        this.root.hidden = !view.model.families.length;
        if (this.root.hidden) return;

        this.drawHeadline();
        this.drawGrowth();
        this.drawBuilder();
        this.drawBoard();
    }

    get mixed() {
        return this.view.model.families.some(family => family.provider !== 'nuget');
    }

    drawHeadline() {
        const { families } = this.view.model;
        const counts = new Map();

        for (const { provider, packages } of families) {
            counts.set(provider, (counts.get(provider) ?? 0) + packages.filter(member => member.counted).length);
        }

        const amounts = [...counts].filter(([, count]) => count).map(([provider, count]) =>
            countUnits(provider, count));
        const total = [...counts.values()].reduce((sum, count) => sum + count, 0);
        const listed = amounts.length > MAX_LISTED ? `${number(total)} entries from ${amounts.length} sources` :
            new Intl.ListFormat('en-US').format(amounts);
        const libraries = families.length === 1 ? 'one library family' : `${families.length} library families`;
        const inventory = `${listed || 'Planned packages'} across ${libraries}.`;
        const { downloads } = this.view;
        const source = this.mixed ? 'Only NuGet reports lifetime downloads here. That' : 'The';

        // Zero is no headline. The details still show it as the measured value of a package.
        this.root.querySelector('#growth-title').textContent = downloads ?
            `${number(downloads)} ${this.mixed ? 'NuGet ' : ''}downloads` : 'Packages';
        this.root.querySelector('#growth-text').textContent = downloads ? `${inventory} ${
            source} total grows with new downloads and whenever another package joins the profile.` : inventory;
    }

    /** Draw the lifetime total. Without a daily history there is nothing to draw. */
    drawGrowth() {
        const { timeline, day } = this.view;
        const host = this.root.querySelector('#growth');
        const points = timeline ? downloadCurve(timeline, day) : [];

        this.root.querySelector('.growth').classList.toggle('plain', points.length < 2);
        host.hidden = points.length < 2;
        host.replaceChildren(...(host.hidden ? [] : [this.growthChart(points, joinedPackages(timeline, day), host)]));
    }

    growthChart(points, joined, host) {
        const width = host.clientWidth || 600;
        const height = host.clientHeight || 260;
        const edge = { left: 4, right: 58, top: 30, bottom: 28 };
        const floor = height - edge.bottom;
        const time = point => Date.parse(point.date);
        const first = time(points[0]);
        const span = Math.max(1, time(points.at(-1)) - first);
        const peak = Math.max(...points.map(point => point.value)) * 1.02 || 1;
        const x = point => edge.left + (time(point) - first) / span * (width - edge.left - edge.right);
        const y = point => floor - point.value / peak * (floor - edge.top);
        const line = points.map(point => `${x(point).toFixed(1)},${y(point).toFixed(1)}`).join(' ');
        const last = points.at(-1);
        const marks = points.filter(point => joined.has(point.date));
        const crowded = marks.some(point => x(point) < 140 && y(points[0]) - y(point) < 18);
        const label = { day: 'numeric', month: 'short' };
        const reading = point => `${number(point.value)} on ${formatDate(point.date)}`;

        return svg('svg', {
            viewBox: `0 0 ${width} ${height}`, role: 'img',
            'aria-label': `Total downloads from ${reading(points[0])} to ${reading(last)}`,
        },
        svg('line', { class: 'axis', x1: edge.left, x2: width - edge.right, y1: floor, y2: floor }),
        svg('polygon', { class: 'area', points: `${edge.left},${floor} ${line} ${x(last).toFixed(1)},${floor}` }),
        svg('polyline', { class: 'curve', points: line }),
        marks.map(point => [
            svg('line', { class: 'joined', x1: x(point), x2: x(point), y1: y(point) + 9, y2: floor }),
            svg('circle', { class: 'joined', cx: x(point), cy: y(point), r: 5 }),
            svg('text', { class: 'joined', x: x(point) - 9, y: y(point) - 9, 'text-anchor': 'end' },
                `+${plural(joined.get(point.date), 'package')}`),
        ]),
        svg('circle', { class: 'latest', cx: x(last), cy: y(last), r: 6 }),
        svg('text', { class: 'latest', x: x(last) + 12, y: y(last) + 5 }, short(last.value)),
        !crowded && svg('text', { x: edge.left, y: y(points[0]) - 10 }, short(points[0].value)),
        svg('text', { x: edge.left, y: height - 6 }, formatDate(points[0].date, label)),
        svg('text', { x: width - edge.right, y: height - 6, 'text-anchor': 'end' }, formatDate(last.date, label)));
    }

    choose({ name, value, checked }) {
        if (name === 'library') {
            this.family = value;
            this.chosen.clear();
        } else if (name === 'target') {
            this.target = value;
        } else {
            const { base, list } = familyOptions(this.current());
            // The first package counts as chosen until the reader picks one.
            if (!base && !list.some(option => this.chosen.has(option.key))) this.chosen.add(list[0].key);
            if (checked) this.chosen.add(value);
            else this.chosen.delete(value);
        }

        this.drawBuilder();
    }

    current() {
        const { families } = this.view.model;

        return families.find(family => family.id === this.family) ?? families[0];
    }

    /** Write a command from published versions only. */
    drawBuilder() {
        const { view, builder } = this;
        const family = this.current();
        const nuget = family.provider === 'nuget';
        const targets = familyTargets(family);
        const options = familyOptions(family);
        if (!targets.includes(this.target)) this.target = targets[0] ?? null;

        const picked = options.list.filter(option => this.chosen.has(option.key));
        const active = picked.length || options.base ? picked : options.list.slice(0, 1);
        // Only NuGet badges supply independent names. Other keys are the exact validated registry labels.
        const identity = label => nuget ? label.toLowerCase() : label;
        const wanted = new Set(active.map(option => identity(option.key)));
        const members = family.packages.filter(member => member === options.base || wanted.has(identity(member.label)));
        const focused = builder.contains(document.activeElement) ? document.activeElement : null;
        const key = focused && [focused.name, focused.value];

        builder.style.setProperty('--color', view.color(family));
        builder.replaceChildren(
            h('div', { class: 'builder-head' }, h('h3', {}, 'Find the right package'),
                h('p', {}, 'Pick a library and target. The command uses the published version for that ',
                    family.lines.length ? '.NET release.' : 'channel.')),
            this.libraryChoice(family),
            h('div', { class: 'choices' },
                h('fieldset', {}, h('legend', {}, nuget ? 'Target' : 'Channel'), h('div', {}, targets.length ?
                    targets.map(target => this.choice('radio', 'target', target, target, target === this.target)) :
                    h('em', {}, members.some(member => member.version) ? 'Latest' : 'Planned'))),
                groupsOf(options.list).map(([group, list]) => h('fieldset', {}, h('legend', {}, group || options.title),
                    h('div', {}, list.map(option =>
                        this.choice('checkbox', 'package', option.key, option.name, active.includes(option))))))),
            this.commandBox(family, members),
        );

        if (key) {
            [...builder.querySelectorAll('input')].find(input => input.name === key[0] && input.value === key[1])
                ?.focus({ preventScroll: true });
        }
    }

    libraryChoice(selected) {
        const { families } = this.view.model;

        return h('fieldset', { class: 'libraries', vars: { '--columns': Math.min(8, Math.max(6, families.length)) } },
            h('legend', {}, 'Library'), h('div', {},
                families.map(family => h('label', { vars: { '--color': this.view.color(family) } },
                    h('input', { type: 'radio', name: 'library', value: family.id, checked: family === selected }),
                    h('span', {}, this.view.artwork(family), h('b', {}, breakable(family.name)))))));
    }

    choice(type, name, value, label, checked) {
        return h('label', {}, h('input', { type, name, value, checked }), h('span', {}, label));
    }

    commandBox(family, members) {
        const wanted = members.map(member => ({ member, version: versionFor(member, this.target) }));
        const missing = wanted.filter(({ version }) => !version);
        const { lines, file } = installation(family.provider,
            wanted.map(({ member, version }) => [member.label, version]));
        const notes = missing.map(({ member }) =>
            `# ${member.label}: no published version${this.target ? ` for ${this.target}` : ''}`);

        if (!lines.length && !missing.length) {
            notes.push(`# Install steps are listed on ${PROVIDER_LABELS[family.provider]}`);
        }

        if (wanted.some(({ member }) => member.prerelease)) notes.push('# Prerelease, not a stable version yet');

        return h('div', { class: 'command' },
            h('pre', {}, file && [h('i', {}, `# ${file}`), '\n'],
                lines.flatMap(text => [...(file ? [] : [h('i', {}, '$'), ' ']), ...highlight(text, wanted), '\n']),
                notes.map(note => [h('i', {}, note), '\n'])),
            h('button', { type: 'button', class: 'action', data: { copy: lines.join('\n') }, disabled: !lines.length },
                glyph('copy'), `Copy ${file ? 'lines' : lines.length > 1 ? 'commands' : 'command'}`));
    }

    drawBoard() {
        const { view, root } = this;
        const { families } = view.model;
        const peak = Math.max(1, ...families.map(family => family.downloads ?? 0));
        const opened = new Set([...root.querySelectorAll('.release[open]')].map(item => item.dataset.family));

        root.querySelector('#release-note').textContent = this.mixed ?
            'NuGet versions show the .NET release they target, other sources show their channel.' :
            'Versions are grouped by the .NET release they target.';
        root.querySelector('#board').replaceChildren(...families.map(family => h('details', {
            class: 'release', open: opened.has(family.id), data: { family: family.id, provider: family.provider },
            vars: { '--color': view.color(family) },
        },
        h('summary', {}, view.artwork(family),
            h('div', {}, ownerTag(view, family), h('h4', {}, family.name), h('p', {}, family.text)),
            h('div', { class: 'lines' }, familyVersions(family)),
            h('div', { class: 'amount' }, this.familyAmount(family, peak)), chevron('fold')),
        groupsOf(family.packages).map(([group, list]) => [
            group && h('h5', {}, group, h('span', {}, String(list.length))),
            h('ul', {}, list.map(member => this.packageRow(member))),
        ]))));
    }

    familyAmount(family, peak) {
        if (family.downloads === null) {
            const count = publishedPackages(family.packages).length;
            const unit = sourceUnit(family.provider, count);
            const planned = !family.packages.some(member => member.counted);

            return [h('b', {}, number(count)), ' ', h('small', {}, planned ? `planned ${unit}` : unit)];
        }

        return [h('b', {}, number(family.downloads)), ' ', h('small', {}, 'downloads'),
            h('div', { class: 'bar' },
                h('i', { vars: { '--share': `${(family.downloads / peak * 100).toFixed(1)}%` } }))];
    }

    packageRow(member) {
        const counted = member.downloads !== null;

        return h('li', {}, h('button', { type: 'button', class: counted ? 'package' : 'package plain',
            data: { open: member.id } },
            this.view.artwork(member),
            h('span', { class: 'package-name' }, h('b', {}, breakable(member.label)), h('small', {}, member.text)),
            h('span', { class: 'versions' }, versionTags(member)),
            counted && h('span', { class: 'count' }, downloadGlyph(), h('span', {}, number(member.downloads)),
                h('span', { class: 'unseen' }, ' downloads')),
            chevron('forward', -90)));
    }
}

/** Mark package names and versions inside a command. */
function highlight(text, wanted) {
    let parts = [text];

    for (const { member, version } of wanted) {
        for (const [value, tag] of [[member.label, 'b'], [version, 'span']]) {
            if (!value) continue;

            parts = parts.flatMap(part => {
                const at = typeof part === 'string' ? part.indexOf(value) : -1;

                return at < 0 ? [part] : [part.slice(0, at), h(tag, {}, tag === 'b' ? breakable(value) : value),
                    part.slice(at + value.length)];
            });
        }
    }

    return parts;
}

/** Summarize a family by its release lines, or by the channels of its first published package. */
function familyVersions(family) {
    const lines = family.lines.flatMap(({ frameworks, versions = {} }) => {
        const newest = Object.values(versions).sort((left, right) =>
            left.localeCompare(right, 'en', { numeric: true })).at(-1);

        return newest ? [[newest, `.NET ${frameworks.join(' / ')}`]] : [];
    });
    const main = family.packages.find(member => member.version);
    const channels = main?.versions.map(version => [version.version, versionTarget(version)]) ?? [];
    const rows = lines.length ? lines : channels.length ? channels :
        [main ? [main.version, main.prerelease ? 'prerelease' : 'latest'] : ['planned', '']];

    return rows.flatMap(([version, target]) => [h('b', {}, version), h('span', {}, target)]);
}
