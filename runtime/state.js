/*
 * This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
 * If a copy of the MPL was not distributed with this file, You can obtain one at
 * https://mozilla.org/MPL/2.0/.
 */

import { BUILTIN_ICONS } from './builtin-icons.js';
import { PROVIDER_LABELS } from './providers.js';

/** Accept public HTTPS links without credentials or executable URL schemes. */
export function safePublicUrl(value) {
    try {
        const url = new URL(value);

        return url.protocol === 'https:' && !url.username && !url.password;
    } catch {
        return false;
    }
}

/** Subgroups are contiguous in the projection, so headings and member order remain stable. */
export function sectionBlocks(section) {
    return section.layout === 'grouped' ? Map.groupBy(section.rows, row => row.group) : new Map([['', section.rows]]);
}

/** Check the design-plane height contract without resolving auto again or sampling viewport fonts. */
function sectionHeight(section) {
    const detailed = section.layout === 'detailed';
    const columns = detailed ? 1 : 3;
    let height = 72 + 24;

    for (const rows of sectionBlocks(section).values()) {
        if (section.layout === 'grouped') height += 44;

        for (let start = 0; start < rows.length; start += columns) {
            let wraps = 0;

            for (const row of rows.slice(start, start + columns)) {
                const name = Math.ceil(row.name.length / (detailed ? 92 : 52)) - 1;
                const text = row.selector.length + (row.version ? row.version.length + 3 : 0);
                const release = Math.ceil(text / (detailed ? 58 : 52)) - 1;
                wraps = Math.max(wraps, detailed ? Math.max(name, release) : name + release);
            }

            height += 82 + 21 * wraps;
        }
    }

    return height;
}

/** Check optional collections before a malformed archive can replace the active graph. */
function optionalList(values, accepts) {
    return values == null || (Array.isArray(values) && values.every(accepts));
}

/** Presentation text is consumed as plain strings by the inspector and navigation. */
function isText(value) {
    return typeof value === 'string';
}

/** Leading projects must exist in the same snapshot, so an older one cannot point elsewhere. */
function validFeatured(state) {
    const featured = state.presentation?.featured ?? [];
    const projects = new Set(state.nodes.filter(node => node?.kind === 'project').map(node => node.id));

    return Array.isArray(featured) && featured.length <= 4 && new Set(featured).size === featured.length &&
        featured.every(id => projects.has(id));
}

/** Kinds of entries that each list of the display order may name. */
const ORDERED = {
    projects: ['project'], release_lines: ['project', 'publication', 'section'], technologies: ['technology'],
};

/** Every entry of the display order is named once. A section without public rows is absent from the snapshot. */
function validOrder(state) {
    const order = state.presentation?.order ?? {};
    const known = new Set(state.nodes.map(node => node?.id));

    return typeof order === 'object' && Object.entries(order).every(([name, ids]) =>
        Object.hasOwn(ORDERED, name) && Array.isArray(ids) && new Set(ids).size === ids.length &&
        ids.every(id => isText(id) && ORDERED[name].includes(id.split(':')[0]) &&
            (id.startsWith('section:') || known.has(id))));
}

/** Only technology relationships carry a purpose, always as one short line. */
function validPurpose(edge) {
    if (edge.purpose === undefined) return true;

    return ['implemented-with', 'integrates', 'targets'].includes(edge.kind) && edge.purpose !== '' &&
        publicationLabel(edge.purpose) && new TextEncoder().encode(edge.purpose).length <= 80;
}

/** Reject malformed presentation fields before any visible view is replaced. */
/** Symbols that an entry of the hardware list may name. */
const MACHINES = ['chip', 'laptop', 'server'];
const validMachine = value => isText(value?.label) && isText(value.detail) &&
    (value.icon === undefined || MACHINES.includes(value.icon));

function validatePresentation(state) {
    const { presentation, profile } = state;
    const handle = profile.variant === 'organization' ? profile.organization : profile.username;
    const labeled = value => isText(value?.label);
    const text = [
        state.generated_at, profile.tagline, profile.maintainer?.username, profile.maintainer?.role,
        presentation?.platform_note, presentation?.learning_note,
    ];

    if (text.some(value => value != null && !isText(value)) ||
        (handle != null && (!isText(handle) || !handle.isWellFormed())) ||
        (presentation?.publication_layout !== undefined &&
            !['legacy', 'compact', 'detailed'].includes(presentation.publication_layout)) ||
        !validFeatured(state) || !validOrder(state) ||
        !optionalList(presentation?.main_stack, isText) ||
        !optionalList(presentation?.supporting_stack, isText) ||
        !optionalList(presentation?.platforms, isText) ||
        !optionalList(presentation?.hardware, validMachine) ||
        !optionalList(state.interests, labeled) || !optionalList(state.learning, labeled) ||
        !optionalList(state.organizations, value => isText(value?.id))) {
        throw new Error('Invalid snapshot presentation');
    }
}

/** Public identifiers retain their display spelling, even if lookup folds a provider-local alias. */
function publicationIdentity(provider, name) {
    if (!isText(name) || !/^[a-zA-Z0-9_@.:\-+~/]{1,214}$/.test(name)) return null;

    const parts = name.split('/');
    if (parts.some(part => !part || part === '.' || part === '..')) return null;

    const lower = name.toLowerCase();
    const pair = /^[\w.-]+\/[\w.-]+$/.test(name);

    switch (provider) {
        case 'nuget': return name.length <= 100 && /^\w+(?:[.-]\w+)*$/.test(name) ? lower : null;
        case 'npm':
            return !['node_modules', 'favicon.ico'].includes(name) &&
                /^(?:@[a-z0-9-][a-z0-9._-]*\/)?[a-z0-9-][a-z0-9._-]*$/.test(name) ? name : null;
        case 'crates-io': return /^[a-z][\w-]{0,63}$/i.test(name) ? lower : null;
        case 'pypi': return /^[\da-z](?:[\w.-]*[\da-z])?$/i.test(name) ? lower.replace(/[._-]+/g, '-') : null;
        case 'go-modules':
            // Go excludes Windows short names only before the first dot in each component.
            return /^(?!-)[a-z0-9-]+(?:\.[a-z0-9-]+)+$/.test(parts[0]) &&
                parts.every(part => /^[\w.~-]+$/.test(part) && !part.startsWith('.') && !part.endsWith('.') &&
                    !/~\d+$/.test(part.split('.', 1)[0])) ? name : null;
        case 'mcp-registry': return /^[a-z0-9_-]+(?:\.[a-z0-9_-]+)+(?:\/[\w.-]+)+$/.test(name) ? name : null;
        case 'packagist': return pair && name === lower ? name : null;
        case 'hex': return /^[a-z0-9_]+$/.test(name) ? name : null;
        case 'opam': return /^[\w+-]+$/.test(name) && /[a-z]/i.test(name) ? name : null;
        case 'luarocks': return pair ? name : null;
        case 'maven-central': return /^[\w-]+(?:\.[\w-]+)*:(?!\.{1,2}$)[\w.-]+$/.test(name) ? name : null;
        case 'github-releases': return pair ? lower : null;
        case 'ghcr':
        case 'docker-hub':
            return name.includes('/') && name.split('/').every(part =>
                /^[a-z0-9](?:[a-z0-9_.-]*[a-z0-9])?$/.test(part)) ? name : null;
        case 'vscode-marketplace':
        case 'open-vsx': return /^[\w-]+\.[\w-]+$/.test(name) ? provider === 'open-vsx' ? name : lower : null;
        case 'homebrew':
            return /^(?:formula|cask)\/[a-zA-Z\d][\w.+-]*(?:@[a-zA-Z\d][\w.+-]*)?$/.test(name) ? name : null;
        case 'winget': return /^[\w-]+(?:\.[\w-]+)+$/.test(name) ? name : null;
        default: return null;
    }
}

/** Slashes in a release tag are data, never extra segments on a public destination. */
function releaseSegment(value) {
    return encodeURIComponent(value).replaceAll('!', '%21');
}

/** Reject traversal before encoding, including in tags that may contain several path components. */
function releaseToken(provider, value) {
    // Only Homebrew needs room for multiple comma-separated digests in one cask version.
    const limit = provider === 'homebrew' ? 256 : 128;

    return isText(value) && value.length <= limit && /^[a-zA-Z0-9._+~:/,@!\-]+$/.test(value) &&
        value.split('/').every(part => part && part !== '.' && part !== '..');
}

/** Compare exact bytes so URL parsing cannot hide credentials, encoded aliases or extra path components. */
export function validDestination(provider, name, version, url) {
    const identity = publicationIdentity(provider, name);
    if (!identity || !releaseToken(provider, version) || !isText(url)) return false;

    const tag = releaseSegment(version);

    switch (provider) {
        case 'nuget': return url === `https://www.nuget.org/packages/${name}/${tag}`;
        case 'npm': return url === `https://www.npmjs.com/package/${name}/v/${tag}`;
        case 'crates-io': return url === `https://crates.io/crates/${name}/${tag}`;
        case 'pypi': return url === `https://pypi.org/project/${identity}/${tag}/`;
        case 'go-modules': return url === `https://pkg.go.dev/${name}@${tag}`;
        case 'packagist': return url === `https://packagist.org/packages/${name}`;
        case 'hex': return url === `https://hex.pm/packages/${name}/${tag}`;
        case 'opam': return url === `https://opam.ocaml.org/packages/${name}/${name}.${tag}/`;
        case 'luarocks': return url === `https://luarocks.org/modules/${name}`;
        case 'maven-central': return url === `https://central.sonatype.com/artifact/${name.replace(':', '/')}/${tag}`;
        case 'github-releases': return url === `https://github.com/${name}/releases/tag/${tag}`;
        case 'ghcr': {
            const [owner, ...parts] = name.split('/');
            const path = `${owner}/packages/container/package/${releaseSegment(parts.join('/'))}`;

            return url === `https://github.com/orgs/${path}` || url === `https://github.com/users/${path}`;
        }
        case 'docker-hub': return url === `https://hub.docker.com/r/${name}`;
        case 'vscode-marketplace': return url === `https://marketplace.visualstudio.com/items?itemName=${name}`;
        case 'open-vsx': return url === `https://open-vsx.org/extension/${name.replace('.', '/')}/${tag}`;
        case 'homebrew': return url === `https://formulae.brew.sh/${name}`;
        case 'winget': {
            const revision = url.match(/\/tree\/([0-9a-fA-F]{40})\//)?.[1];
            const path = `${name[0].toLowerCase()}/${name.replaceAll('.', '/')}/${tag}`;

            return Boolean(revision) &&
                url === `https://github.com/microsoft/winget-pkgs/tree/${revision}/manifests/${path}`;
        }
        case 'mcp-registry': {
            const server = releaseSegment(name);

            return url === `https://registry.modelcontextprotocol.io/v0.1/servers/${server}/versions/${tag}`;
        }
        default: return false;
    }
}

/** Match the producer's UTF-8 byte budget without accepting invalid surrogate replacements. */
function publicationLabel(value) {
    return isText(value) && value.length <= 214 && value.isWellFormed() && value.trim() === value &&
        !/\p{Cc}/u.test(value) && new TextEncoder().encode(value).length <= 214;
}

/** Admit exactly the known fields. Optional ones are absent instead of empty. */
function hasFields(value, required, optional) {
    const keys = Object.keys(value);

    return required.every(key => keys.includes(key)) &&
        keys.every(key => required.includes(key) || optional.includes(key));
}

/** Counters keep the source's own unit and period, which are shown as text. */
function validMetrics(metrics) {
    const text = value => isText(value) && /^[\x20-\x7e]{1,512}$/.test(value);

    return Array.isArray(metrics) && metrics.length > 0 && metrics.length <= 32 && metrics.every(metric =>
        metric && hasFields(metric, ['kind', 'period', 'value'], []) && text(metric.kind) && text(metric.period) &&
        Number.isInteger(metric.value) && metric.value >= 0);
}

/** A plan or unsuccessful selection must never inherit an older version or destination. */
export function validPublicationRow(provider, row) {
    const required = ['name', 'label', 'group', 'selector', 'version', 'url', 'status', 'deprecated', 'verified'];
    if (!row || !hasFields(row, required, ['summary', 'metrics']) ||
        (row.summary !== undefined && (!row.summary || !publicationLabel(row.summary))) ||
        (row.metrics !== undefined && !validMetrics(row.metrics)) || !publicationLabel(row.label) || !row.label ||
        !publicationLabel(row.group) || !releaseToken(provider, row.selector) ||
        (row.verified && provider !== 'npm') || typeof row.verified !== 'boolean' ||
            typeof row.deprecated !== 'boolean') return false;

    if (row.status === 'live' || row.status === 'fallback') {
        return validDestination(provider, row.name, row.version, row.url);
    }

    return ['planned', 'missing', 'invalid', 'unavailable', 'withdrawn'].includes(row.status) &&
        row.version === '' && row.url === null && !row.verified && !row.deprecated && row.metrics === undefined;
}

/** Release sections count published tags. Other providers count each member once across channels. */
function publishedCount(provider, rows) {
    const published = rows.filter(row => row.url);

    return new Set(published.map(row =>
        provider === 'github-releases' ? JSON.stringify([row.name, row.version]) : row.name)).size;
}

/** Only package and module providers contribute to the graph's package inventory. */
export function sectionPackageCount(sections = []) {
    const providers = new Set([
        'nuget', 'npm', 'crates-io', 'pypi', 'go-modules', 'packagist', 'hex', 'opam', 'luarocks', 'maven-central',
    ]);

    return sections.reduce((total, section) => total + (providers.has(section.provider) ? section.count : 0), 0);
}

/** Validate the resolved projection before history can detach the active inspector. */
function validateSections(state) {
    const { sections } = state;
    const packages = state.nodes.filter(node => node?.kind === 'package');

    if (state.schema_version === 3 && sections === undefined) {
        if (state.stats.package_count !== undefined && state.stats.package_count !== packages.length) {
            throw new Error('Invalid legacy publication package count');
        }

        return;
    }

    if (state.schema_version !== 4 || !Array.isArray(sections) || sections.length > 512 || !sections.length) {
        throw new Error('Invalid publication sections');
    }

    const ids = new Set();
    const members = new Map();
    const domains = new Set(state.nodes.filter(node => node?.kind === 'domain').map(node => node.id));
    for (const node of packages) {
        const identity = publicationIdentity('nuget', node.label);
        const key = JSON.stringify(['nuget', identity]);
        if (!identity || members.has(key)) throw new Error('Invalid publication package identity');

        members.set(key, { section: null });
    }

    let rows = 0;

    for (const section of sections) {
        if (!isText(section?.id) || section.id.length > 128 || !/^[\w-]+(?:\/[\w-]+)?$/.test(section.id) ||
            !hasFields(section, ['id', 'domain', 'label', 'provider', 'layout', 'rows', 'count'], ['project']) ||
            ids.has(section.id) || !publicationLabel(section.label) ||
            !section.label || !isText(section.domain) || !domains.has('domain:' + section.domain) ||
            (section.project !== undefined && !state.nodes.some(node => node?.kind === 'project' &&
                node.id === 'project:' + section.project && node.domain === section.domain &&
                node.visibility === 'public')) ||
            !['grouped', 'compact', 'detailed'].includes(section.layout) ||
            !Array.isArray(section.rows) || !section.rows.length) {
            throw new Error('Invalid publication section');
        }

        rows += section.rows.length;
        if (rows > 4096) throw new Error('Invalid publication capacity');

        ids.add(section.id);
        const groups = new Set();
        let previous;

        for (const row of section.rows) {
            const identity = publicationIdentity(section.provider, row?.name);
            if (!identity || !validPublicationRow(section.provider, row)) throw new Error('Invalid publication row');

            const key = JSON.stringify([section.provider, identity]);
            const member = members.get(key) ?? { section, row, selectors: new Set() };

            if (member.section !== section || member.row.name !== row.name || member.row.label !== row.label ||
                member.row.group !== row.group || member.row.summary !== row.summary ||
                member.selectors.has(row.selector) ||
                (member.row.status === 'planned') !== (row.status === 'planned')) {
                throw new Error('Ambiguous publication member');
            }

            members.set(key, member);
            member.selectors.add(row.selector);

            if (section.layout === 'grouped' && previous !== row.group) {
                if (groups.has(row.group)) throw new Error('Invalid publication grouping');

                groups.add(row.group);
                previous = row.group;
            }
        }

        if (section.count !== publishedCount(section.provider, section.rows)) {
            throw new Error('Invalid publication count');
        }
    }

    const additional = sectionPackageCount(sections);
    if (state.stats.package_count !== packages.length + additional ||
        (additional && state.stats.package_downloads != null)) {
        throw new Error('Invalid publication package totals');
    }

    const height = sections.reduce((total, section) => total + sectionHeight(section), 0);

    if (state.canvas.height < 640 + Math.ceil(height * state.canvas.width / 1800)) {
        throw new Error('Invalid publication canvas height');
    }
}

/** A repository leads to GitHub and may name its container image with the newest version. */
function validRepository({ kind, url, image, visibility }) {
    if (kind !== 'repository') return image === undefined;

    return isText(url) && /^https:\/\/github\.com\/[\w.-]+\/[\w.-]+$/.test(url) && visibility === 'public' &&
        (image === undefined || (Boolean(image) && hasFields(image, ['name'], ['version']) && isText(image.name) &&
            /^ghcr\.io(\/[a-z0-9]([a-z0-9._-]*[a-z0-9])?){2,}$/.test(image.name) &&
            (image.version === undefined || (isText(image.version) && /^v?\d+\.\d+\.\d+$/.test(image.version)))));
}

/** Only projects use repositories. */
const validUse = ({ from, to, kind }, kinds) =>
    kind !== 'uses' || (kinds.get(from) === 'project' && kinds.get(to) === 'repository');

/** Reject invalid snapshot geometry before replacing the active graph. */
export function validateState(state) {
    if (![3, 4].includes(state?.schema_version) || !Array.isArray(state.nodes) ||
        !Array.isArray(state.edges) || !state.canvas ||
        !state.profile || !['personal', 'organization'].includes(state.profile.variant) ||
        !state.stats || typeof state.mode !== 'string' || state.nodes.length > 512 || state.edges.length > 8192 ||
        !isText(state.semantic_hash) || !/^[a-f0-9]{16,64}$/i.test(state.semantic_hash)) {
        throw new Error('Invalid state');
    }

    if (state.profile.variant === 'organization' && (
        (state.interests?.length ?? 0) > 0 || (state.learning?.length ?? 0) > 0 ||
        (state.presentation?.hardware?.length ?? 0) > 0 || (state.presentation?.platforms?.length ?? 0) > 0 ||
        state.stats.private_repository_count != null ||
        state.nodes.some(node => node.kind === 'interest' ||
            (node.kind === 'domain' && node.scope !== 'organization')))) {
        throw new Error('Organization state contains personal content');
    }

    validatePresentation(state);
    validateSections(state);
    const { width, height } = state.canvas;

    if ((state.canvas.motion_seconds != null && !Number.isFinite(state.canvas.motion_seconds)) ||
        ![width, height].every(value => Number.isFinite(value) && value > 0 && value <= 100000)) {
        throw new Error('Invalid canvas');
    }

    const identifiers = new Map();

    for (const node of state.nodes) {
        if (!node || typeof node.id !== 'string' || identifiers.has(node.id) ||
            (node.icon != null && (!isText(node.icon) ||
                !(Object.hasOwn(BUILTIN_ICONS, node.icon) ||
                    Object.hasOwn(state.icons ?? {}, node.icon)))) ||
            (node.radius != null && (!Number.isFinite(node.radius) || node.radius <= 0)) ||
            (node.surface_label != null && !isText(node.surface_label)) ||
            (node.summary != null && !isText(node.summary)) ||
            (node.scope != null && !isText(node.scope)) || (node.kind != null && !isText(node.kind)) ||
            !optionalList(node.display_stack, isText) || !optionalList(node.tags, isText) ||
            !optionalList(node.details, isText) || (node.domain != null && !isText(node.domain)) ||
            typeof node.label !== 'string' || !Number.isFinite(node.x) || !Number.isFinite(node.y) ||
            node.x < 0 || node.y < 0 || node.x > width || node.y > height || !validRepository(node)) {
            throw new Error('Invalid node');
        }

        identifiers.set(node.id, node.kind);
    }

    if (!state.nodes.length || state.edges.some(edge => !identifiers.has(edge.from) ||
        !identifiers.has(edge.to) || !validPurpose(edge) || !validUse(edge, identifiers) || !Number.isFinite(edge.weight) ||
        edge.weight < 0 || edge.weight > 1)) {
        throw new Error('Invalid edge');
    }

    return state;
}
