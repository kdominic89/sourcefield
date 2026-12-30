/*
 * This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
 * If a copy of the MPL was not distributed with this file, You can obtain one at
 * https://mozilla.org/MPL/2.0/.
 */

/** Arrange one validated snapshot for the scene without deriving facts that it does not state. */

/** Roles of a technology, in display order. Edge kinds are the only source. */
export const ROLES = { 'implemented-with': 'built', integrates: 'integrates', targets: 'supports' };
export const LAYERS = [
    ['Languages', ['language', 'language-target', 'structural-target']],
    ['Frameworks', ['frontend', 'runtime', 'framework']],
    ['Databases', ['database']],
    ['Platforms', ['platform', 'integration']],
    ['Security', ['security']],
    ['Tooling', ['protocol', 'ai-runtime', 'code-intelligence', 'tool']],
    ['Formats', ['format']],
];
export const SIDES = [[0, 1, 6], [2, 3, 4, 5]];
const TOOLING = 5;

/** Packages drawn around one owner. The rest stays available in lists and is counted in headings. */
export const MAX_FAMILY = 48;
/** Packages and components drawn at the same time across all owners. */
export const MAX_SATELLITES = 640;

/** Join wrapped presentation text into one line. */
const line = value => (value ?? '').replace(/\s*\n\s*/g, ' ');

/** Group outgoing relationships by their source. */
function outgoing(edges) {
    const result = new Map();

    for (const edge of edges) {
        if (!result.has(edge.from)) result.set(edge.from, []);

        result.get(edge.from).push(edge);
    }

    return result;
}

/** Find the project of a package family by ID, or by the only repository that both name. */
function familyProject(publication, projects) {
    const id = `project:${publication.id.slice('publication:'.length)}`;
    const named = projects.find(project => project.id === id);

    if (named || !publication.url) return named ?? null;

    const matches = projects.filter(project =>
        project.url === publication.url && project.domain === publication.domain);

    return matches.length === 1 ? matches[0] : null;
}

/** A row with a public version, also if it came from the last successful collection. */
const released = row => row.status === 'live' || row.status === 'fallback';

/** Turn the rows of one section into one entry per package. Its channels become versions. */
function sectionPackages(section, icon) {
    const packages = new Map();

    for (const row of section.rows) {
        if (!packages.has(row.name)) {
            packages.set(row.name, {
                id: `package:${section.provider}:${row.name}`, kind: 'package', name: row.label || row.name,
                label: row.name, text: row.summary ?? '', icon, domain: section.domain, group: row.group,
                provider: section.provider, rows: [], versions: [], version: null, url: null, metrics: [],
                downloads: null, prerelease: false, status: row.status, counted: false,
            });
        }

        const member = packages.get(row.name);
        member.rows.push(row);
        if (!released(row)) continue;

        const note = [row.verified && 'verified', row.deprecated && 'deprecated', row.status === 'fallback' && 'cached']
            .filter(Boolean).join(', ');
        member.versions.push({ version: row.version, target: row.selector, note, frameworks: [], url: row.url });

        if (member.version === null) {
            Object.assign(member, {
                version: row.version, url: row.url, status: row.status, counted: true, metrics: row.metrics ?? [],
                downloads: row.metrics?.find(metric =>
                    metric.kind === 'downloads' && metric.period === 'lifetime')?.value ?? null,
            });
        }
    }

    return [...packages.values()];
}

/** Read the release lines of a repository. Their package IDs are lowercase. */
function releaseLines(state, url) {
    const repository = (url ?? '').replace('https://github.com/', '');

    return Object.hasOwn(state.release_lines ?? {}, repository) ? state.release_lines[repository] : [];
}

/** Add versions and counters to a package of a NuGet family. */
function familyPackage(member, icon, lines, facts) {
    const key = member.label.toLowerCase();
    const fact = facts.get(key);
    const versions = lines.flatMap(({ frameworks, versions: known }) => Object.hasOwn(known ?? {}, key) ?
        [{
            version: known[key], target: `.NET ${frameworks.join(' / ')}`, note: '', frameworks,
            url: member.url ? `${member.url.replace(/\/$/, '')}/${known[key]}/` : null,
        }] : []);
    const version = fact?.version ?? null;

    return {
        ...member, provider: 'nuget', icon, versions, version, downloads: fact?.total_downloads ?? null, metrics: [],
        prerelease: !versions.length && Boolean(version?.includes('-')), status: version ? 'live' : 'missing',
        counted: true,
    };
}

/** A planned package of a NuGet family is no part of the graph. It gets the ID that it will have there. */
const plannedPackage = ({ id, label, summary }, icon, owner) => ({
    id: `package:${id}`, kind: 'package', name: label || id, label: id, text: summary ?? '', icon, parent: owner,
    domain: owner.domain, provider: 'nuget', versions: [], version: null, downloads: null, metrics: [], url: null,
    prerelease: false, status: 'planned', counted: false,
});

/** Planned packages count only while nothing else belongs to the family. */
export function publishedPackages(packages) {
    const published = packages.filter(member => member.counted);

    return published.length ? published : packages;
}

/** Add up lifetime counters. Returns nothing if no package has one. */
function sumDownloads(packages) {
    const counted = packages.filter(member => member.provider === 'nuget' && member.downloads !== null);

    return counted.length ? counted.reduce((sum, member) => sum + member.downloads, 0) : null;
}

/** Count technology relationships per owner and role, and keep the packages that they name. */
function technologyLinks(edges, owners) {
    const links = new Map();

    for (const edge of edges) {
        const role = ROLES[edge.kind];
        const target = owners.get(edge.to);
        if (!role || !target) continue;

        const key = JSON.stringify([target.owner.id, role]);
        const link = links.get(key) ?? { owner: target.owner, role, purpose: '', packages: [] };

        if (target.member) link.packages.push({ member: target.member, purpose: edge.purpose ?? '' });
        else link.purpose ||= edge.purpose ?? '';

        links.set(key, link);
    }

    return [...links.values()];
}

/**
 * Build the scene model.
 * @param {object} state Snapshot that passed the browser's validation.
 * @returns {object} Domains, owners of satellites in list order, package families, technologies and a lookup by ID.
 */
export function buildModel(state) {
    const edges = outgoing(state.edges);
    const byId = new Map(state.nodes.map(node => [node.id, node]));
    const entry = node => ({
        ...node, name: node.surface_label ?? node.label, text: line(node.summary), source: node,
        icon: node.icon ?? null,
    });
    const nodes = kind => state.nodes.filter(node => node.kind === kind).map(entry);
    const linked = (id, kind) => (edges.get(id) ?? []).filter(edge => edge.kind === kind)
        .map(edge => entry(byId.get(edge.to)));
    const domains = nodes('domain').sort((left, right) =>
        (left.scope === 'organization') - (right.scope === 'organization'));
    const projects = nodes('project').map(project => ({
        ...project, components: linked(project.id, 'component'), packages: [], sections: [],
    }));
    const targets = new Map(projects.map(project => [project.id, { owner: project }]));
    const facts = new Map((state.packages ?? []).map(fact => [fact.id.toLowerCase(), fact]));
    const unowned = [];
    const families = [];
    const aliases = [];
    const leading = new Map();

    for (const publication of nodes('publication')) {
        const project = familyProject(publication, projects);
        const owner = project ?? { ...publication, components: [], packages: [], sections: [] };
        const icons = publication.family_info?.package_icons ?? {};
        const lines = releaseLines(state, publication.url ?? owner.url);
        const iconOf = id => Object.hasOwn(icons, id) ? icons[id] : null;
        const packages = linked(publication.id, 'publishes').map(member =>
            familyPackage(member, member.icon ?? iconOf(member.label), lines, facts));
        const known = new Set(packages.map(member => member.label.toLowerCase()));
        const planned = (publication.family_info?.planned ?? []).filter(plan => !known.has(plan.id.toLowerCase()))
            .map(plan => plannedPackage(plan, iconOf(plan.id), owner));

        owner.icon ??= publication.icon;
        owner.packages.push(...packages);
        owner.planned = planned;
        targets.set(publication.id, { owner });
        if (!project) unowned.push(owner);
        else aliases.push([publication.id, project]);

        families.push({
            id: publication.id, provider: 'nuget', name: owner.name, icon: owner.icon, text: publication.text,
            domain: owner.domain, owner, packages: [...packages, ...planned], lines,
                badges: publication.family_info?.badges ?? [],
        });
        if (!leading.has(owner.domain)) leading.set(owner.domain, owner);
    }

    for (const section of state.sections ?? []) {
        const owner = section.project ? targets.get(`project:${section.project}`)?.owner ?? null : null;
        const packages = sectionPackages(section, owner?.icon ?? null);

        families.push({
            id: `section:${section.id}`, provider: section.provider, name: section.label, icon: owner?.icon ?? null,
            text: owner?.text ?? '', domain: section.domain, owner, packages, lines: [], badges: [],
        });
        if (!owner) continue;

        owner.sections.push(section);
        owner.packages.push(...packages);
    }

    for (const family of families) family.downloads = sumDownloads(family.packages);

    const owners = listOrder([...projects, ...unowned], domains, leading);
    let remaining = MAX_SATELLITES;

    for (const owner of owners) {
        const members = [...owner.components, ...owner.packages];
        const count = Math.min(members.length, MAX_FAMILY, remaining);

        for (const member of members) {
            member.parent = owner;
            targets.set(member.id, { owner, member });
        }

        owner.members = members;
        owner.downloads = sumDownloads(owner.packages);
        owner.satellites = members.slice(0, count);
        remaining -= count;
    }

    const personal = new Set(domains.filter(domain => domain.scope !== 'organization')
        .flatMap(domain => edges.get(domain.id) ?? [])
        .filter(edge => edge.kind === 'affinity').map(edge => edge.to));
    const technologies = nodes('technology').map(technology => {
        const links = technologyLinks(edges.get(technology.id) ?? [], targets);
        const uses = [...new Set(links.map(link => link.owner.id))];
        const layer = LAYERS.findIndex(([, tags]) => tags.includes(technology.tags?.[0]));

        return {
            ...technology, links, uses, personal: personal.has(technology.id), layer: layer < 0 ? TOOLING : layer,
        };
    }).sort((left, right) => left.layer - right.layer || left.name.localeCompare(right.name, 'en'));

    const interests = nodes('interest');
    const lookup = new Map([
        ...families.flatMap(family => family.packages), ...interests, ...domains, ...owners,
        ...owners.flatMap(owner => owner.members), ...technologies,
    ].map(item => [item.id, item]).concat(aliases));

    return {
        domains, owners, families, technologies, interests, byId: lookup,
        downloads: sumDownloads(families.flatMap(family => family.packages)),
    };
}

/** Order the owners of one domain from the top, so each keeps its side of the hub in the README artwork. */
export function ringOrder(entries, domain) {
    const owners = entries.filter(owner => owner.domain === domain.domain);
    if (domain.scope !== 'organization') return owners;

    const turn = Math.PI * 2;
    const angle = owner =>
        (Math.atan2(domain.y - owner.y, owner.x - domain.x) - Math.PI / 2 + 2 * turn + .2) % turn;

    return owners.sort((left, right) => angle(left) - angle(right));
}

/**
 * Keep the profile order, but let each organization fill its places clockwise around its ring.
 * The project with the first package family leads.
 */
function listOrder(owners, domains, leading) {
    const next = new Map(domains.filter(domain => domain.scope === 'organization').map(domain => {
        const ring = ringOrder(owners, domain).reverse();
        const start = Math.max(0, ring.indexOf(leading.get(domain.domain)));

        return [domain.domain, [...ring.slice(start), ...ring.slice(0, start)].values()];
    }));

    return owners.map(owner => next.get(owner.domain)?.next().value ?? owner);
}
