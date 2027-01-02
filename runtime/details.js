/*
 * This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
 * If a copy of the MPL was not distributed with this file, You can obtain one at
 * https://mozilla.org/MPL/2.0/.
 */

import { breakable, formatDate, glyph, h, number, plural, svg } from './dom.js';
import { downloadCurve } from './history.js';
import { publishedPackages } from './model.js';
import { missingLabel, versionTarget } from './packages.js';
import { PROVIDER_LABELS, countUnits, installation, sourceUnit } from './providers.js';
import { safePublicUrl } from './state.js';

const ROLES = [
    ['built', 'Built with', 'Used to build'], ['integrates', 'Integrates with', 'Integrated by'],
    ['supports', 'Supports', 'Supported by'],
];
/** A registry listing moves with new releases. Name it differently from a link to one version. */
const LISTINGS = new Set(['packagist', 'luarocks', 'ghcr', 'docker-hub', 'vscode-marketplace', 'homebrew']);

/** Say where the link of a package leads. */
export function destinationLabel(provider) {
    if (LISTINGS.has(provider)) return 'Open current listing';
    if (provider === 'winget') return 'Open manifest';
    if (provider === 'mcp-registry') return 'Open registry record';

    return `Open on ${PROVIDER_LABELS[provider]}`;
}

const KINDS = {
    project: 'Project', repository: 'Repository', component: 'Component', technology: 'Technology', domain: 'Namespace', interest: 'Interest',
};

/** Name the kind of an entry above its title. */
export const kindLabel = item => item.kind === 'package' ? sourceUnit(item.provider, 1) : KINDS[item.kind] ?? 'Library';

/** Choose the public destination of an entry, with a label for it. */
export function destination(item) {
    if (!item.url || !safePublicUrl(item.url)) return null;

    return { url: item.url, label: item.kind === 'package' ? destinationLabel(item.provider) :
        new URL(item.url).hostname === 'github.com' ? 'Open on GitHub' : 'Open website' };
}

/** Summarize an entry in one sentence. */
export function summary(item, layers) {
    if (item.kind === 'technology') {
        return `${layers[item.layer][0]}${item.personal ? '. Part of the personal stack' : ''}.`;
    }

    if (item.kind === 'domain') return item.repository_caption ?? item.text;

    if (item.kind === 'package' && !item.text) return item.group || sourceUnit(item.provider, 1);

    return item.text;
}

/** Offer another entry as a row with its artwork. */
function entryRow(view, item, text = item.text, aside = null) {
    return h('li', {}, h('button', { type: 'button', class: 'entry-row', data: { open: item.id },
        vars: { '--color': view.color(item) } },
        view.artwork(item), h('span', {}, h('b', {}, breakable(item.kind === 'package' ? item.label : item.name)),
            h('small', {}, text)), aside));
}

/** Draw the counter of some packages over time. */
function downloadLine(view, packages) {
    if (!view.timeline) return null;

    const ids = new Set(packages.filter(member => member.provider === 'nuget').map(member => member.label));
    const points = downloadCurve(view.timeline, view.day, ids);
    if (points.length < 2) return null;

    const values = points.map(point => point.value);
    const low = Math.min(...values);
    const range = Math.max(...values) - low || 1;
    const height = point => (41 - (point.value - low) / range * 36).toFixed(1);
    const line = points.map((point, index) =>
        `${(index / (points.length - 1) * 100).toFixed(1)},${height(point)}`).join(' ');

    return svg('svg', {
        class: 'trend', viewBox: '0 0 100 44', preserveAspectRatio: 'none', role: 'img',
        'aria-label': `Downloads since ${formatDate(points[0].date)}`,
    }, svg('polygon', { points: `0,44 ${line} 100,44` }), svg('polyline', { points: line }));
}

const fact = (value, label) => h('div', {}, h('b', {}, number(value)), h('span', {}, label));

function projectDetails(view, project) {
    const { technologies } = view.model;
    const used = technologies.filter(technology => technology.uses.includes(project.id));
    const extra = (project.display_stack ?? []).filter(name => !used.some(technology =>
        name.toLowerCase().includes(technology.name.toLowerCase()) || technology.name.includes(name)));
    const published = publishedPackages(project.packages).length;
    const providers = [...new Set(project.packages.map(member => member.provider))];
    // Components follow with their own rows, so a note that starts with their name would repeat them.
    const notes = (project.details ?? []).filter(text =>
        !project.components.some(component => text.startsWith(`${component.name}:`)));
    const maintainer = view.state.organizations?.find(organization => organization.id === project.domain)?.maintainer;

    return [
        project.visibility !== 'public' && !project.url && h('p', { class: 'note' }, glyph('lock'),
            'Private repository. Only this summary is published.'),
        project.packages.length > 0 && [h('div', { class: 'numbers' },
            project.downloads !== null && fact(project.downloads,
                providers.length > 1 ? 'NuGet downloads' : 'downloads'),
            fact(published, published === 1 ? 'package' : 'packages')), downloadLine(view, project.packages)],
        notes.length > 0 && h('ul', { class: 'notes' }, notes.map(text => h('li', {}, text))),
        roleLists(technologies, project, extra),
        project.components.length > 0 && [h('h3', {}, 'Components'),
            h('ul', {}, project.components.map(component => entryRow(view, component)))],
        providers.map(provider => {
            const list = project.packages.filter(member => member.provider === provider);

            return [h('h3', {}, countUnits(provider, list.length)),
                h('ul', {}, list.map(member => entryRow(view, member, member.text,
                    h('em', {}, member.version ?? missingLabel(member).toLowerCase()))))];
        }),
        project.planned?.length > 0 && [h('h3', {}, 'Planned packages'),
            h('ul', {}, project.planned.map(member => entryRow(view, member)))],
        maintainer && safePublicUrl(maintainer.url) && [h('h3', {}, 'Maintainer'),
            h('p', {}, h('a', { href: maintainer.url, rel: 'noreferrer' },
                `${maintainer.username} / ${maintainer.role}`))],
    ];
}

/** A repository names its container image without a version if its registry has not answered yet. */
function repositoryDetails(view, { image, usedBy }) {
    const command = image && `docker pull ${image.name}${image.version ? `:${image.version}` : ''}`;

    return [
        image && [h('h3', {}, 'Container image'), snippet(command)],
        usedBy.length > 0 && [h('h3', {}, 'Used by'), h('ul', {}, usedBy.map(owner => entryRow(view, owner)))],
    ];
}

/** Show a command with a button that copies it. */
function snippet(text) {
    return h('div', { class: 'snippet' }, h('code', {}, text), h('button', {
        type: 'button', class: 'round', data: { copy: text }, 'aria-label': 'Copy command', title: 'Copy command',
    }, glyph('copy')));
}

/** Show only the connections authored for this package, while projects summarize all of their packages. */
function roleLists(technologies, item, extra = []) {
    const member = item.kind === 'package';
    const owner = member ? item.parent : item;

    return ROLES.map(([role, title]) => {
        const linked = [];

        for (const technology of technologies) {
            const link = technology.links.find(candidate => candidate.owner === owner && candidate.role === role);
            if (!link) continue;

            const connection = member ? link.packages.find(entry => entry.member === item) : link;
            if (!connection) continue;

            const purpose = member ? connection.purpose : useText(link);
            linked.push(h('li', {},
                h('button', { type: 'button', data: { open: technology.id } }, technology.name),
                purpose && h('small', {}, purpose)));
        }

        const names = role === 'built' ? extra : [];

        return linked.length + names.length > 0 && [h('h3', { class: `role ${role}` }, title),
            h('ul', { class: 'uses' }, linked, names.map(name => h('li', {}, h('span', {}, name))))];
    });
}

/** Use the purpose of the project, or the ones of its packages. */
function useText(link) {
    return link.purpose || [...new Set(link.packages.map(entry => entry.purpose).filter(Boolean))].join(', ');
}

/** Lead to the page of one version, if its registry has one. */
function versionRow(version) {
    const text = [h('b', {}, version.version), h('span', {}, versionTarget(version))];

    return version.url && safePublicUrl(version.url) ?
        h('a', { href: version.url, rel: 'noreferrer' }, text, glyph('out')) : text;
}

function packageDetails(view, member) {
    const versions = member.versions.length || !member.version ? member.versions :
        [{ version: member.version, target: member.prerelease ? 'Prerelease' : 'Latest', note: '' }];
    const steps = versions.map(version => ({ version,
        ...installation(member.provider, [[member.label, version.version]]) }))
        .filter(step => step.lines.length);
    const open = (member.rows ?? []).filter(row => !member.versions.some(version => version.target === row.selector));

    return [
        member.downloads !== null && [h('div', { class: 'numbers' }, fact(member.downloads, 'downloads')),
            downloadLine(view, [member])],
        member.metrics.length > 0 && h('ul', { class: 'notes' }, member.metrics.map(metric =>
            h('li', {}, `${number(metric.value)} ${metric.kind} (${metric.period})`))),
        steps.length > 0 && [h('h3', {}, 'Install'), steps.map(({ version, lines, file }) => [
            h('small', { class: 'target' }, [versionTarget(version), file].filter(Boolean).join(' / ')),
            snippet(lines.join('\n')),
        ])],
        (member.rows ?? member.versions).length > 0 && [h('h3', {}, 'Versions'),
            h('ul', { class: 'channels' }, member.versions.map(version => h('li', {}, versionRow(version))),
                open.map(row => h('li', {}, h('span', {}, `${row.selector}: ${row.status}`))))],
        !member.version && h('p', { class: 'note' },
            `${missingLabel(member)}. There is no published version to install.`),
        roleLists(view.model.technologies, member),
        partOf(view, member),
    ];
}

function partOf(view, member) {
    return member.parent && [h('h3', {}, 'Part of'), h('ul', {}, entryRow(view, member.parent))];
}

function technologyDetails(view, technology) {
    const lists = ROLES.map(([role, , title]) => {
        const links = technology.links.filter(link => link.role === role);

        return links.length > 0 && [h('h3', { class: `role ${role}` }, `${title} ${plural(links.length, 'project')}`),
            h('ul', {}, links.flatMap(link => link.packages.length ?
                link.packages.map(({ member, purpose }) =>
                    entryRow(view, member, purpose || link.purpose || member.text)) :
                [entryRow(view, link.owner, link.purpose || link.owner.text)]))];
    });

    return technology.links.length ? lists : [h('p', {}, 'No linked project in this state.')];
}

function domainDetails(view, domain) {
    const owners = view.model.owners.filter(owner => owner.domain === domain.domain);

    return [h('h3', {}, plural(owners.length, 'project')), h('ul', {}, owners.map(owner => entryRow(view, owner)))];
}

const CONTENT = {
    package: packageDetails, technology: technologyDetails, domain: domainDetails,
    repository: repositoryDetails, component: (view, item) => [partOf(view, item)], interest: () => [],
};

/**
 * Describe one entry for the details panel.
 * @param {object} view Shown model with its history, colors and artwork.
 * @param {object} item Entry of the model.
 * @returns {Node[]} Content below the summary.
 */
export function detailContent(view, item) {
    const describe = CONTENT[item.kind] ?? projectDetails;

    return describe(view, item).flat(4).filter(Boolean);
}
