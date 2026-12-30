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

/** Turn the rows of one section into one entry per package. */
function sectionPackages(section, icon) {
    const packages = new Map();

    for (const row of section.rows) {
        if (!packages.has(row.name)) {
            packages.set(row.name, {
                id: `package:${section.provider}:${row.name}`, kind: 'package', name: row.label || row.name,
                label: row.name, text: row.summary ?? '', icon, domain: section.domain, group: row.group,
                provider: section.provider, rows: [],
            });
        }

        packages.get(row.name).rows.push(row);
    }

    return [...packages.values()];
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
 * @returns {object} Domains, owners of satellites in list order, technologies and a lookup by ID.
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
    const families = [];
    const leading = new Map();

    for (const publication of nodes('publication')) {
        const project = familyProject(publication, projects);
        const owner = project ?? { ...publication, components: [], packages: [], sections: [] };
        const icons = publication.family_info?.package_icons ?? {};
        const packages = linked(publication.id, 'publishes').map(member => ({
            ...member, provider: 'nuget', icon: member.icon ?? (Object.hasOwn(icons, member.label) ? icons[member.label] : null),
        }));

        owner.icon ??= publication.icon;
        owner.packages.push(...packages);
        targets.set(publication.id, { owner });
        if (!project) families.push(owner);
        if (!leading.has(owner.domain)) leading.set(owner.domain, owner);
    }

    for (const section of state.sections ?? []) {
        const owner = targets.get(`project:${section.project}`)?.owner;
        if (!section.project || !owner) continue;

        owner.sections.push(section);
        owner.packages.push(...sectionPackages(section, owner.icon));
    }

    const owners = listOrder([...projects, ...families], domains, leading);
    let remaining = MAX_SATELLITES;

    for (const owner of owners) {
        const members = [...owner.components, ...owner.packages];
        const count = Math.min(members.length, MAX_FAMILY, remaining);

        for (const member of members) {
            member.parent = owner;
            targets.set(member.id, { owner, member });
        }

        owner.members = members;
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

    const lookup = new Map([...domains, ...owners, ...owners.flatMap(owner => owner.members), ...technologies]
        .map(item => [item.id, item]));

    return { domains, owners, technologies, byId: lookup };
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
