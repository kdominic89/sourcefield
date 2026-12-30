/*
 * This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
 * If a copy of the MPL was not distributed with this file, You can obtain one at
 * https://mozilla.org/MPL/2.0/.
 */

import { BUILTIN_ICONS } from './builtin-icons.js';
import { drawIcon } from './icons.js';
import { buildModel } from './model.js';
import { Scene } from './scene.js';

const mediaReducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)');
const mediaLight = window.matchMedia('(prefers-color-scheme: light)');

const stage = document.querySelector('#stage');
const engineLabel = document.querySelector('#engine-label');
const stateLabel = document.querySelector('#state-label');
const metrics = document.querySelector('#metrics');
const detailPanel = document.querySelector('#detail-panel');
const detailKind = document.querySelector('#detail-kind');
const detailTitle = document.querySelector('#detail-title');
const detailSummary = document.querySelector('#detail-summary');
const detailTags = document.querySelector('#detail-tags');
const detailList = document.querySelector('#detail-list');
const detailLink = document.querySelector('#detail-link');
const motionButton = document.querySelector('#motion-button');

const app = {
    state: null,
    nodeById: new Map(),
    neighbors: new Map(),
    // Domain IDs may literally be 'all', so the unfiltered choice needs a non-string value.
    domain: null,
    archive: '',
    detailsOpen: false,
    returnFocus: null,
    userPaused: false,
    scene: null,
};

/** Load canonical state and start the field. */
async function boot() {
    const response = await fetch('./profile-state.json', { cache: 'no-store', redirect: 'error' });
    if (!response.ok) throw new Error(`State ${response.status}`);

    const state = validateState(await response.json());
    detailPanel.inert = true;
    app.scene = new Scene({
        stage, canvas: document.querySelector('#field-canvas'), host: document.querySelector('#nodes'),
        dock: document.querySelector('.dock'), providers: PROVIDER_LABELS, onChange: updateControls,
    });
    app.scene.panel = coveredArea;
    app.scene.light = mediaLight.matches;
    bindEvents();
    showState(state);
    engineLabel.textContent = app.scene.engine;
    document.querySelector('.topbar').inert = false;
    document.querySelector('.dock').inert = false;

    // History is optional and can respond much later than the interactive graph.
    await loadHistory();
}

/** Replace every view of the active snapshot together. */
function showState(state, archive = '', caption = undefined) {
    // Everything that can fail runs before the previous snapshot is replaced.
    const model = buildModel(state);
    for (const definition of Object.values(state.icons ?? {})) drawIcon(definition, 'dark', 'none');

    closeDetails();
    app.archive = archive;
    app.state = state;
    app.nodeById = new Map(state.nodes.map((node, index) => [node.id, { node, index }]));
    stateLabel.textContent = caption ??
        `STATE ${formatHash(state.semantic_hash)} / ${state.mode.toUpperCase()}`;
    configureIdentity(state);
    renderFigures();
    renderMetrics();
    renderNavigation();
    app.scene.setModel(model, state.icons);
    renderOwners();
    app.scene.set({ domain: null, role: 'all', focus: null });
    document.querySelector('#archive').hidden = !app.archive;
    document.querySelector('#archive-label').textContent = app.archive ? stateLabel.textContent : '';
}

/** Apply public identity using DOM text APIs so authored labels cannot inject markup. */
function configureIdentity(state) {
    const { profile } = state;
    const organization = profile.variant === 'organization';
    const handle = organization ? profile.organization : profile.username;
    const identity = document.querySelector('.identity');
    const url = `https://github.com/${encodeURIComponent(handle)}`;

    document.documentElement.dataset.profileVariant = profile.variant;
    identity.href = url;
    identity.querySelector('.handle').textContent = handle;
    document.title = `SOURCEFIELD / ${handle}`;
    document.querySelector('#profile-name').textContent = profile.display_name || handle;
    document.querySelector('#profile-tagline').textContent = profile.headline ?? '';
    app.domain = null;
    app.neighbors = new Map(state.nodes.map(node => [node.id, new Set()]));

    for (const edge of state.edges) {
        app.neighbors.get(edge.from).add(edge.to);
        app.neighbors.get(edge.to).add(edge.from);
    }

    const items = [[handle, url], ['SOURCE', profile.source_url]];

    if (organization && profile.maintainer) {
        items.push([`${profile.maintainer.username} / ${profile.maintainer.role}`, profile.maintainer.url]);
    }

    for (const node of state.nodes) {
        if (node.kind === 'domain' && node.scope === 'organization' &&
            (!organization || node.url !== url)) {
            items.push([node.label, node.url]);
        }
    }

    document.querySelector('.footer-links').replaceChildren(
        ...items.filter(([, href]) => safePublicUrl(href)).map(([label, href]) => {
            const link = document.createElement('a');
            link.textContent = label;
            link.href = href;
            link.rel = 'noreferrer';

            return link;
        }),
    );
}

/** The legend of owner colors is also the filter. A second click shows everything again. */
function renderOwners() {
    const { domains } = app.scene.model;
    const host = document.querySelector('#owners');

    host.hidden = domains.length < 2;
    host.replaceChildren(...domains.map(({ domain, label }) => {
        const button = document.createElement('button');
        button.type = 'button';
        button.textContent = label;
        button.dataset.owner = domain;
        button.style.setProperty('--color', app.scene.ownerColor(domain));
        button.addEventListener('click', () => filterOwner(app.domain === domain ? null : domain));

        return button;
    }));
    markOwner();
}

/** Show the active filter in the legend. */
function markOwner() {
    for (const button of document.querySelector('#owners').children) {
        const active = button.dataset.owner === app.domain;
        button.setAttribute('aria-pressed', String(active));
        button.title = active ? 'Show all owners' : `Show only ${button.textContent}`;
    }
}

/** Limit the field and the lists to one owner; null shows all of them. */
function filterOwner(domain) {
    closeDetails();
    app.domain = domain;
    app.scene.set({ domain, focus: null });
    renderNavigation();
    markOwner();
}

/** Tell the scene which part of the stage the details cover. */
function coveredArea() {
    if (!app.detailsOpen) return {};

    const outer = stage.getBoundingClientRect();
    const inner = detailPanel.getBoundingClientRect();
    if (!inner.width || !inner.height) return {};

    return inner.width > outer.width * .7 ? { bottom: Math.max(0, outer.bottom - inner.top + 8) } :
        { right: Math.max(0, outer.right - inner.left + 16) };
}

/** Keep button states equal to the scene, whatever changed it. */
function updateControls() {
    const { scene } = app;
    if (!scene) return;

    for (const button of document.querySelectorAll('[data-form]')) {
        if (button.localName === 'button') {
            button.setAttribute('aria-pressed', String(button.dataset.form === scene.view.form));
        }
    }

    for (const button of document.querySelectorAll('[data-role]')) {
        button.setAttribute('aria-pressed', String(button.dataset.role === scene.view.role));
    }

    document.querySelector('#roles').hidden = scene.view.form !== 'capabilities' || Boolean(scene.view.focus);
    document.querySelector('[data-role="personal"]').hidden = !scene.model?.technologies.some(item => item.personal);

    const zoom = `${Math.round(scene.zoom * 100)}%`;
    const reset = document.querySelector('#reset-button');
    reset.textContent = zoom;
    reset.setAttribute('aria-label', `Reset view, zoom ${zoom}`);

    const bursting = scene.bursting();
    const burst = document.querySelector('#burst-button');
    burst.hidden = scene.engine !== 'WebGL2' || scene.reduced;
    burst.disabled = !scene.canBurst();
    burst.classList.toggle('busy', bursting.length > 0);
    if (bursting.length) burst.style.setProperty('--color', scene.ownerColor(bursting[0]));

    updateMotionButton();
}

/** Keep actual motion, accessibility state, and the system preference consistent. */
function updateMotionButton() {
    const { running, reduced } = app.scene;

    document.body.classList.toggle('motion-paused', !running);
    motionButton.disabled = reduced;
    motionButton.setAttribute('aria-pressed', String(!running));
    motionButton.title = reduced ? 'Motion disabled by system preference' : running ? 'Pause motion' : 'Resume motion';
    motionButton.setAttribute('aria-label', motionButton.title);
    motionButton.querySelector('.pause').toggleAttribute('hidden', !running);
    motionButton.querySelector('.play').toggleAttribute('hidden', running);
}

/** Pause and resume by choice. The system preference stays in charge. */
function toggleMotion() {
    app.userPaused = app.scene.running;
    app.scene.setMotion({ running: !app.scene.running });
    updateControls();
}

/** Give the field the whole window, where scrolling zooms instead of moving the page. */
function setImmersive(immersive) {
    app.scene.immersive = immersive;
    stage.classList.toggle('immersive', immersive);
    document.body.classList.toggle('immersed', immersive);
    document.querySelector('#immersive-button').setAttribute('aria-pressed', String(immersive));
    if (immersive) window.scrollTo({ top: 0 });

    app.scene.resize();
}

/** Return to the formation as it was first shown. */
function resetView() {
    closeDetails();
    app.scene.reset();
}

/** Bind controls once. The scene owns gestures on the field itself. */
function bindEvents() {
    const { scene } = app;

    mediaLight.addEventListener('change', () => {
        scene.setTheme(mediaLight.matches);
        renderOwners();
    });
    mediaReducedMotion.addEventListener('change', event => {
        scene.setMotion({ running: !app.userPaused, reduced: event.matches });
        updateControls();
    });

    for (const button of document.querySelectorAll('button[data-form]')) {
        button.addEventListener('click', () => {
            closeDetails();
            scene.set({ form: button.dataset.form, focus: null });
        });
    }

    for (const button of document.querySelectorAll('[data-role]')) {
        button.addEventListener('click', () => scene.set({ role: button.dataset.role }));
    }

    motionButton.addEventListener('click', toggleMotion);
    document.querySelector('#burst-button').addEventListener('click', () => scene.burst());
    document.querySelector('#zoom-in').addEventListener('click', () => scene.zoomBy(1.25));
    document.querySelector('#zoom-out').addEventListener('click', () => scene.zoomBy(.8));
    document.querySelector('#reset-button').addEventListener('click', resetView);
    document.querySelector('#immersive-button').addEventListener('click', () => setImmersive(!scene.immersive));
    document.querySelector('#detail-close').addEventListener('click', closeDetails);

    stage.addEventListener('click', event => {
        const id = event.target.closest('.node')?.dataset.id;

        if (id) openEntry(id);
        else if (!event.target.closest('.controls, .detail-panel')) closeDetails();
    });

    window.addEventListener('keydown', handleKey);
}

/** Shortcuts act on the field only, and never on a focused control. */
function handleKey(event) {
    const { scene } = app;

    if (event.key === 'Escape') {
        if (app.detailsOpen) closeDetails();
        else if (scene.immersive) setImmersive(false);

        return;
    }

    const inField = event.target === document.body || Boolean(event.target.closest?.('#nodes'));
    if (!inField || event.metaKey || event.ctrlKey || event.altKey) return;

    const forms = { 1: 'field', 2: 'systems', 3: 'capabilities' };
    const steps = { ArrowLeft: [50, 0], ArrowRight: [-50, 0], ArrowUp: [0, 50], ArrowDown: [0, -50] };
    const key = event.key.toLowerCase();

    if (forms[key]) {
        document.querySelector(`button[data-form="${forms[key]}"]`).click();
    } else if (steps[event.key] && (scene.immersive || event.target !== document.body)) {
        event.preventDefault();
        scene.pan(...steps[event.key]);
    } else if (event.key === ' ' && event.target === document.body && !scene.reduced) {
        event.preventDefault();
        toggleMotion();
    } else if (key === 'r' || key === '0') {
        resetView();
    } else if (key === 'f') {
        setImmersive(!scene.immersive);
    } else if (key === '+' || key === '=') {
        scene.zoomBy(1.25);
    } else if (key === '-') {
        scene.zoomBy(.8);
    }
}

/** Open an entry of the field. Packages from sections have no graph node of their own. */
function openEntry(id) {
    const node = app.nodeById.get(id)?.node;

    if (node) {
        openDetails(node);

        return;
    }

    const item = app.scene.model.byId.get(id);
    const section = item?.parent.sections.find(candidate => candidate.rows.includes(item.rows[0]));
    if (section) inspectPublication(section, item.rows[0], id);
}

/** Show the headline numbers that this state really has. */
function renderFigures() {
    const { nodes, sections, stats } = app.state;
    // NuGet reports totals, other registries report periods, so partial sums carry their source.
    const downloads = sectionPackageCount(sections) ? 'NuGet downloads' : 'Downloads';
    const figures = [
        ['Projects', nodes.filter(node => node.kind === 'project').length], ['Packages', stats.package_count],
        [downloads, stats.package_downloads], ['Contributions', stats.contribution_total],
    ];

    document.querySelector('#figures').replaceChildren(
        ...figures.filter(([, value]) => Number.isFinite(value) && value > 0).map(([label, value]) => {
            const item = document.createElement('div');
            const term = document.createElement('dt');
            const number = document.createElement('dd');
            term.textContent = label;
            number.textContent = value.toLocaleString('en-US');
            item.append(term, number);

            return item;
        }),
    );
}

/** Render unknown counters as unavailable rather than a fabricated zero. */
function renderMetrics() {
    const stats = app.state.stats;
    const status = document.querySelector('#data-status');
    status.textContent = `${app.state.mode} metadata / ${app.state.generated_at ?? 'date unavailable'}`;

    const signals = [
        ...(app.state.profile?.variant === 'organization' ? [] : [['PERSONAL', stats.personal_public_repositories]]),
        ['ORG', stats.organization_public_repositories],
        ['PACKAGES', stats.package_count],
    ];

    const organization = app.state.profile?.variant === 'organization';
    if (organization && !sectionPackageCount(app.state.sections)) signals.push(['DOWNLOADS', stats.package_downloads]);
    if (!organization || stats.followers != null) signals.push(['FOLLOWERS', stats.followers]);

    // Absence means collection was disabled or unavailable; a known zero is still an observation.
    if (app.state.profile?.variant !== 'organization' && stats.private_repository_count != null) {
        signals.push(['TOKEN-VISIBLE OWNED PRIVATE', stats.private_repository_count]);
    }

    metrics.replaceChildren(...signals.map(([label, value]) => {
        const item = document.createElement('span');
        const count = document.createElement('b');
        count.textContent = Number.isFinite(value) ? String(value) : 'unavailable';
        item.append(`${label} `, count);

        return item;
    }));
}

/** Let users inspect each published member at a shared family anchor. */
function detailItem(node, value) {
    const item = document.createElement('li');
    const member = node.kind === 'publication' && app.state.presentation?.publication_layout === 'compact'
        ? app.nodeById.get(`package:${value}`)?.node : null;

    if (member?.kind === 'package' && app.neighbors.get(node.id)?.has(member.id)) {
        const button = document.createElement('button');
        button.type = 'button';
        button.textContent = member.label;
        button.addEventListener('click', () => openDetails(member));
        item.append(button);
    } else {
        item.textContent = value;
    }

    return item;
}

/** Name each technology with its role, followed by the purpose if one was authored. */
function connectionItems(node) {
    const roles = { 'implemented-with': 'Built with', integrates: 'Integrates', targets: 'Supports' };

    return (app.state?.edges ?? []).filter(edge => edge.to === node.id && roles[edge.kind]).map(edge => {
        const item = document.createElement('li');
        const technology = app.nodeById.get(edge.from)?.node.label ?? edge.from;
        const purpose = edge.purpose ? `: ${edge.purpose}` : '';
        item.textContent = `${roles[edge.kind]} ${technology}${purpose}`;

        return item;
    });
}

/** Present approved node content using text nodes and safe public links. */
function openDetails(node, entry = node.id) {
    detailKind.textContent = `${node.kind}${node.scope ? ` / ${node.scope}` : ''}`;
    detailTitle.textContent = node.label;
    detailSummary.textContent = node.summary;
    detailTags.replaceChildren(...(node.tags ?? []).slice(0, 12).map(value => {
        const element = document.createElement('span');
        element.textContent = value;

        return element;
    }));
    detailList.replaceChildren(
        ...(node.details ?? []).map(value => detailItem(node, value)),
        ...connectionItems(node),
    );

    const maintainer = app.state?.organizations?.find(organization => organization.id === node.domain)?.maintainer;

    if (maintainer && safePublicUrl(maintainer.url)) {
        const item = document.createElement('li');
        const link = document.createElement('a');
        link.href = maintainer.url;
        link.rel = 'noreferrer';
        link.textContent = `${maintainer.username} / ${maintainer.role}`;
        item.append(link);
        detailList.append(item);
    }

    detailLink.hidden = !node.url;
    document.querySelector('#detail-link-label').textContent = 'Open public source';
    detailLink.removeAttribute('aria-label');
    detailLink.removeAttribute('href');
    if (node.url && safePublicUrl(node.url)) detailLink.href = node.url;
    else detailLink.hidden = true;
    detailPanel.classList.add('is-open');
    detailPanel.setAttribute('aria-hidden', 'false');
    detailPanel.inert = false;
    // Selecting another node inside the open inspector must retain its external initiator.
    if (!app.detailsOpen || !detailPanel.contains(document.activeElement)) {
        app.returnFocus = document.activeElement;
    }

    app.detailsOpen = true;
    document.querySelector('#detail-close').focus({ preventScroll: true });

    if (app.scene?.model?.byId.has(entry)) app.scene.set({ focus: entry });
}

/** Hide details from pointer and keyboard navigation, restoring the initiating focus. */
function closeDetails() {
    detailPanel.classList.remove('is-open');
    detailPanel.setAttribute('aria-hidden', 'true');
    detailPanel.inert = true;
    detailList.replaceChildren();
    detailLink.removeAttribute('href');
    detailLink.removeAttribute('aria-label');
    detailLink.hidden = true;
    const wasOpen = app.detailsOpen;
    const initiator = app.returnFocus;
    app.detailsOpen = false;
    app.returnFocus = null;

    if (wasOpen) {
        // History can replace navigation while details are open; never focus detached or inert nodes.
        const target = initiator?.isConnected && !detailPanel.contains(initiator)
            ? initiator : document.querySelector('button[data-form="field"]');
        target?.focus?.({ preventScroll: true });
    }

    if (app.scene?.view.focus) app.scene.set({ focus: null });
}

/** Group the state digest for human scanning. */
function formatHash(value) { return value.match(/.{1,4}/g)?.join('\u00b7') ?? value; }
/** Accept public HTTPS links without credentials or executable URL schemes. */
function safePublicUrl(value) {
    try {
        const url = new URL(value);

        return url.protocol === 'https:' && !url.username && !url.password;
    } catch {
        return false;
    }
}

/** Keep selector and status visible even when the member has no public destination. */
function publicationText(row) {
    return [
        row.label !== row.name && row.label, row.name, [row.selector, row.version].filter(Boolean).join(' / '),
        [row.status, row.verified && 'verified', row.deprecated && 'deprecated'].filter(Boolean).join(' / '),
    ].filter(Boolean);
}

/** Match the accessible name in the independently generated SVG. */
function publicationName(section, row) {
    return [section.provider, ...publicationText(row)].join(' / ');
}

/** Native registry names, shared by section captions and the daily history. */
const PROVIDER_LABELS = {
    nuget: 'NuGet', npm: 'npm', 'crates-io': 'crates.io', pypi: 'PyPI', 'go-modules': 'Go modules',
    packagist: 'Packagist', hex: 'Hex', opam: 'opam', luarocks: 'LuaRocks', 'maven-central': 'Maven Central',
    'github-releases': 'GitHub Releases', ghcr: 'GitHub Container Registry', 'docker-hub': 'Docker Hub',
    'vscode-marketplace': 'VS Code Marketplace', 'open-vsx': 'Open VSX', homebrew: 'Homebrew',
    winget: 'WinGet', 'mcp-registry': 'MCP Registry',
};

/** Keep section totals in provider-native units, separate from the legacy graph counters. */
function sectionCaption(section) {
    const { provider, count } = section;
    const one = count === 1;
    let unit = one ? 'PACKAGE' : 'PACKAGES';

    if (provider === 'go-modules') unit = one ? 'MODULE' : 'MODULES';
    if (provider === 'github-releases') unit = one ? 'RELEASE' : 'RELEASES';
    if (['ghcr', 'docker-hub'].includes(provider)) unit = one ? 'IMAGE REPOSITORY' : 'IMAGE REPOSITORIES';
    if (['vscode-marketplace', 'open-vsx'].includes(provider)) unit = one ? 'LISTING' : 'LISTINGS';
    if (['homebrew', 'winget'].includes(provider)) unit = one ? 'INSTALL RECORD' : 'INSTALL RECORDS';
    if (provider === 'mcp-registry') unit = one ? 'DIRECTORY ENTRY' : 'DIRECTORY ENTRIES';

    return `${PROVIDER_LABELS[provider].toUpperCase()} / ${count} ${unit}${plannedCaption(section.rows)}`;
}

/** Planned identities contribute to their own subtotal once, regardless of selectors. */
function plannedCaption(rows) {
    const plans = new Set(rows.filter(row => row.status === 'planned').map(row => row.name));

    return plans.size ? ` / ${plans.size} PLANNED` : '';
}

/** Release sections count published tags. Other providers count each member once across channels. */
function publishedCount(provider, rows) {
    const keys = new Set();

    for (const row of rows) {
        if (!row.url) continue;

        keys.add(provider === 'github-releases' ? JSON.stringify([row.name, row.version]) : row.name);
    }

    return keys.size;
}

/** Count and name one subgroup. */
function groupCaption(provider, label, rows) {
    const count = publishedCount(provider, rows);

    return `${label || 'Other'} / ${count}${plannedCaption(rows)}`;
}

/** A registry listing may move as new releases arrive. Identify it separately from a version link. */
function publicationLinkLabel(provider) {
    if (['packagist', 'luarocks', 'ghcr', 'docker-hub', 'vscode-marketplace', 'homebrew'].includes(provider)) {
        return 'Open current listing';
    }

    if (provider === 'winget') return 'Open manifest';
    if (provider === 'mcp-registry') return 'Open registry record';

    return 'Open release';
}

/** Keep registry rows independent of graph nodes. */
function inspectPublication(section, row, entry = `package:${section.provider}:${row.name}`) {
    openDetails({
        kind: section.provider,
        label: row.label || row.name,
        summary: [row.summary, publicationName(section, row)].filter(Boolean).join('\n'),
        details: (row.metrics ?? []).map(metric =>
            `${metric.value.toLocaleString('en-US')} ${metric.kind} (${metric.period})`),
        tags: [section.label, row.group, app.nodeById.get(`project:${section.project}`)?.node.label].filter(Boolean),
        url: row.url,
    }, entry);

    if (row.url) {
        const label = publicationLinkLabel(section.provider);
        document.querySelector('#detail-link-label').textContent = label;
        detailLink.setAttribute('aria-label', `${label}: ${publicationName(section, row)}`);
    }
}

/** Expose the same member through the inspector and an independent native link. */
function publicationItem(section, row) {
    const item = document.createElement('li');
    item.dataset.member = row.name;
    item.dataset.selector = row.selector;
    const button = document.createElement('button');
    button.type = 'button';
    button.textContent = publicationName(section, row);
    button.addEventListener('click', () => inspectPublication(section, row));
    item.append(button);

    if (row.url) {
        const link = document.createElement('a');
        link.href = row.url;
        link.rel = 'noreferrer';
        link.textContent = publicationLinkLabel(section.provider);
        link.setAttribute('aria-label', `${link.textContent}: ${button.textContent}`);
        item.append(link);
    }

    return item;
}

/** Subgroups are contiguous in the projection, so headings and member order remain stable. */
function sectionBlocks(section) {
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

/** Preserve the producer's resolved layout and reading order at every viewport size. */
function renderSections() {
    const host = document.querySelector('#publication-sections');
    host.replaceChildren();

    for (const section of app.state.sections ?? []) {
        if (app.domain !== null && app.domain !== section.domain) continue;

        const panel = document.createElement('section');
        panel.dataset.sectionId = section.id;
        panel.dataset.layout = section.layout;
        const heading = document.createElement('h2');
        heading.textContent = `${section.label} / ${sectionCaption(section)}`;
        panel.append(heading);

        for (const [label, rows] of sectionBlocks(section)) {
            if (section.layout === 'grouped') {
                const title = document.createElement('h3');
                title.textContent = groupCaption(section.provider, label, rows);
                panel.append(title);
            }

            const list = document.createElement('ul');
            for (const row of rows) list.append(publicationItem(section, row));

            panel.append(list);
        }

        host.append(panel);
    }
}

/** Render a keyboard and narrow-screen alternative to the spatial graph. */
function renderNavigation() {
    renderSections();
    const list = document.querySelector('#node-list');
    list.replaceChildren();
    const nodes = app.state.nodes.filter(node => node.kind !== 'domain' &&
        (app.domain === null || node.domain === app.domain || node.domain == null));
    const featured = app.state.presentation?.featured ?? [];
    const rank = node => featured.includes(node.id) ? featured.indexOf(node.id) : featured.length;
    nodes.sort((left, right) => rank(left) - rank(right));

    for (const node of nodes) {
        const item = document.createElement('li');
        const button = document.createElement('button');
        button.type = 'button';
        button.textContent = node.label;
        button.dataset.nodeId = node.id;
        button.addEventListener('click', () => openDetails(node));
        const summary = document.createElement('p');
        summary.textContent = node.summary ?? '';
        const stack = document.createElement('small');
        stack.textContent = (node.display_stack ?? []).join(' / ');
        item.append(button, summary, stack);
        list.append(item);
    }

    const presentation = app.state.presentation ?? {};
    const context = document.querySelector('#profile-context');
    context.replaceChildren();
    const groups = app.state.profile.variant === 'organization' ? [] : [
        ['Languages and tools', [...(presentation.main_stack ?? []), ...(presentation.supporting_stack ?? [])]],
        ['Interests', (app.state.interests ?? []).map(value => value.label)],
        ['Learning', (app.state.learning ?? []).map(value => value.label)],
        ['Platforms', presentation.platforms ?? []],
        ['Hardware', (presentation.hardware ?? []).map(value => `${value.label}: ${value.detail}`)],
    ];

    for (const [label, values] of groups) {
        if (!values.length) continue;

        const heading = document.createElement('h3');
        heading.textContent = label;
        const text = document.createElement('p');
        text.textContent = values.join(' / ');
        context.append(heading, text);
    }

    for (const note of app.state.profile.variant === 'organization' ? [] : [presentation.platform_note, presentation.learning_note]) {
        if (!note) continue;

        const text = document.createElement('p');
        text.textContent = note;
        context.append(text);
    }

    for (const membership of app.state.profile.variant === 'organization' ? [] : app.state.learning ?? []) {
        if (!safePublicUrl(membership.url)) continue;

        const link = document.createElement('a');
        link.href = membership.url;
        link.rel = 'noreferrer';
        link.textContent = membership.label;
        const paragraph = document.createElement('p');
        paragraph.append(link);
        context.append(paragraph);
    }
}

/** Same bound as the generator and the artifact validator. */
const MAX_HISTORY_ENTRIES = 1024;

/** Validate the complete producer protocol before publishing any selectable history entries. */
function validatedHistoryEntries(index) {
    if (![3, 4].includes(index?.schema_version) || !Array.isArray(index.states) || index.states.length > MAX_HISTORY_ENTRIES ||
        (index.timeline !== undefined && index.timeline !== 'timeline.json')) {
        throw new Error('Unsupported history format or capacity; run the explicit migration tool');
    }

    const identities = new Set();

    for (const entry of index.states) {
        if (typeof entry?.hash !== 'string' || !/^[a-f0-9]{16,64}$/i.test(entry.hash)) {
            throw new Error('Invalid history hash');
        }

        if (index.schema_version === 4 ? ![3, 4].includes(entry.state_schema) : entry.state_schema !== undefined) {
            throw new Error('Invalid history entry schema');
        }

        // Native semantic identifiers are uppercase; archive filenames are canonical lowercase.
        const identity = entry.hash.toLowerCase();

        if (entry.file !== `${identity}.json` || identities.has(identity)) {
            throw new Error('Invalid history filename or duplicate identity');
        }

        identities.add(identity);
    }

    return index.states;
}

/** Accept a real ISO calendar day only. */
function isDay(value) {
    const time = typeof value === 'string' ? Date.parse(`${value}T00:00:00Z`) : NaN;

    return Number.isFinite(time) && new Date(time).toISOString().slice(0, 10) === value;
}

/** Apply one daily change. It must match the inventory left by all earlier ones. */
function replayChange(change, projects, packages) {
    const named = value => typeof value === 'string' && value !== '';
    const keys = Object.keys(change).filter(key => !['date', 'kind', 'id'].includes(key)).sort().join();

    if (!named(change.id)) return false;

    if (['project-added', 'project-removed'].includes(change.kind)) {
        const added = change.kind === 'project-added';

        if (keys !== (added ? 'label' : '') || (added && !named(change.label))) return false;
        if (!added) return projects.delete(change.id);

        return !projects.has(change.id) && Boolean(projects.add(change.id));
    }

    const key = JSON.stringify([change.provider, change.id]);
    const channels = packages.get(key);

    if (!Object.hasOwn(PROVIDER_LABELS, change.provider)) return false;
    if (change.kind === 'package-removed') return keys === 'provider' && packages.delete(key);
    if (change.kind === 'package-added') return keys === 'provider' && !channels && Boolean(packages.set(key, new Map()));

    const { channel, from, to } = change;

    if (!['baseline', 'version'].includes(change.kind) || !channels || !named(channel) || from === to ||
        !['channel,from,provider', 'channel,provider,to', 'channel,from,provider,to'].includes(keys) ||
        [from, to].some(value => value !== undefined && !named(value)) ||
        (change.kind === 'baseline' && from !== undefined) || channels.get(channel) !== from) return false;

    if (to === undefined) channels.delete(channel);
    else channels.set(channel, to);

    return true;
}

/** Check daily numbers and changes with the generator's own replay rules. */
function validatedTimeline(timeline) {
    const { dates, series, changes, since = {} } = timeline ?? {};

    if (timeline?.schema_version !== 1 || ![dates, series, changes].every(Array.isArray) ||
        !dates.every((date, index) => isDay(date) && (index === 0 || dates[index - 1] < date))) {
        throw new Error('Invalid history timeline');
    }

    const positions = new Map(dates.map((date, index) => [date, index]));
    const known = Object.keys(PROVIDER_LABELS);
    const only = (value, ...keys) => Object.keys(value).every(key => keys.includes(key));
    const counters = new Set(series.map(row => JSON.stringify([row?.provider, row?.id, row?.kind, row?.period])));
    const projects = new Set();
    const packages = new Map();
    let last = 0;

    const valid = only(timeline, 'schema_version', 'dates', 'since', 'series', 'changes') &&
        counters.size === series.length && series.every(row => known.includes(row.provider) &&
        only(row, 'provider', 'id', 'kind', 'period', 'values') &&
        [row.id, row.kind, row.period].every(value => typeof value === 'string' && value) &&
        Array.isArray(row.values) && row.values.length === dates.length &&
        row.values.every(value => value === null || (Number.isSafeInteger(value) && value >= 0))) &&
        Object.entries(since).every(([provider, periods]) => known.includes(provider) &&
            Object.keys(periods).length > 0 && Object.entries(periods).every(([end, start]) => positions.has(end) && positions.has(start) && start < end)) &&
        changes.every(change => {
            const position = positions.get(change?.date) ?? -1;
            const ordered = position >= last;

            last = position;

            return ordered && replayChange(change, projects, packages);
        });

    if (!valid) throw new Error('Invalid history timeline');

    return timeline;
}

/** Describe the exact numbers and changes of one recorded day. */
function dayCaption(timeline, date) {
    const position = timeline.dates.indexOf(date);
    const totals = new Map();

    for (const { provider, kind, period, values } of timeline.series) {
        if (kind !== 'downloads' || period !== 'lifetime' || values[position] === null) continue;

        totals.set(provider, (totals.get(provider) ?? 0) + values[position]);
    }

    const parts = [...totals].map(([provider, total]) => `${PROVIDER_LABELS[provider]} ${total.toLocaleString('en-US')} downloads`);
    // A release appears in the newest version and in its line, so count packages.
    const today = timeline.changes.filter(change => change.date === date && change.kind !== 'baseline');
    const count = kinds => new Set(today.filter(change => kinds.includes(change.kind))
        .map(change => JSON.stringify([change.kind, change.provider, change.id]))).size;

    for (const [name, kinds] of [
        ['updated', ['version']], ['added', ['project-added', 'package-added']],
        ['removed', ['project-removed', 'package-removed']],
    ]) {
        const number = count(kinds);

        if (number) parts.push(`${number} ${name}`);
    }

    return [date, ...parts].join(' / ');
}

/** Offer every recorded day with the full state that lies closest to it. */
function historyChoices(entries, timeline) {
    if (!timeline) {
        return entries.map(entry => {
            const hash = entry.hash.toLowerCase();

            return { value: hash, label: `${entry.generated_at ?? 'Snapshot'} / ${hash.slice(0, 8)}`, entry };
        });
    }

    const states = entries
        .map(entry => ({ entry, day: new Date(entry.generated_at).toISOString().slice(0, 10) }))
        .map(state => ({ ...state, time: Date.parse(state.day) }))
        .sort((left, right) => Date.parse(left.entry.generated_at) - Date.parse(right.entry.generated_at));

    if (!states.length) return [];

    let position = 0;

    // Days and states are both in time order, so the closest state only moves forward.
    return timeline.dates.map(date => {
        const distance = index => Math.abs(states[index].time - Date.parse(date));

        while (position + 1 < states.length && distance(position + 1) <= distance(position)) position += 1;

        const { entry, day } = states[position];
        const caption = () => dayCaption(timeline, date) + (day === date ? '' : ` / field from ${day}`);

        return { value: date, label: date, entry, caption };
    }).reverse();
}

/** Load only validated local snapshot names; history never redirects fetches. */
async function loadHistory() {
    const select = document.querySelector('#history-select');
    const files = new Map();

    try {
        const response = await fetch('./history/index.json', { redirect: 'error' });

        if (!response.ok) return;

        const index = await response.json();
        const entries = validatedHistoryEntries(index);
        let timeline;

        if (index.timeline) {
            const record = await fetch(`./history/${index.timeline}`, { redirect: 'error' });

            if (!record.ok) throw new Error('Daily history unavailable');

            timeline = validatedTimeline(await record.json());
        }

        for (const choice of historyChoices(entries, timeline)) {
            files.set(choice.value, choice);

            const option = document.createElement('option');
            option.value = choice.value;
            option.textContent = choice.label;
            select.append(option);
        }
    } catch {
        // An absent archive does not invalidate the current profile.
        select.disabled = true;

        return;
    }

    let request = 0;
    select.disabled = files.size === 0;
    document.querySelector('#archive-close').addEventListener('click', () => {
        select.value = '';
        select.dispatchEvent(new Event('change'));
    });

    select.addEventListener('change', async () => {
        const currentRequest = ++request;
        const selected = select.value;

        try {
            if (selected && !files.has(selected)) throw new Error('Unknown history selection');

            const { entry, caption } = files.get(selected) ?? {};
            const path = entry ? `./history/${entry.file}` : './profile-state.json';
            const response = await fetch(path, { redirect: 'error' });

            if (!response.ok) throw new Error('Snapshot unavailable');

            const state = validateState(await response.json());
            if (entry && (state.schema_version !== (entry.state_schema ?? 3) ||
                state.semantic_hash !== entry.hash)) {
                throw new Error('Snapshot identity mismatch');
            }

            if (currentRequest !== request) return;

            showState(state, selected, caption?.());
        } catch {
            if (currentRequest !== request) return;

            select.value = app.archive;
            stateLabel.textContent = 'SNAPSHOT UNAVAILABLE';
        }
    });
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

/** Only technology relationships carry a purpose, always as one short line. */
function validPurpose(edge) {
    if (edge.purpose === undefined) return true;

    return ['implemented-with', 'integrates', 'targets'].includes(edge.kind) && edge.purpose !== '' &&
        publicationLabel(edge.purpose) && new TextEncoder().encode(edge.purpose).length <= 80;
}

/** Reject malformed presentation fields before any visible view is replaced. */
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
        !validFeatured(state) ||
        !optionalList(presentation?.main_stack, isText) ||
        !optionalList(presentation?.supporting_stack, isText) ||
        !optionalList(presentation?.platforms, isText) ||
        !optionalList(presentation?.hardware, value => labeled(value) && isText(value.detail)) ||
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
function validDestination(provider, name, version, url) {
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
function validPublicationRow(provider, row) {
    const required = ['name', 'label', 'group', 'selector', 'version', 'url', 'status', 'deprecated', 'verified'];
    if (!row || !hasFields(row, required, ['summary', 'metrics']) ||
        (row.summary !== undefined && (!row.summary || !publicationLabel(row.summary))) ||
        (row.metrics !== undefined && !validMetrics(row.metrics)) || !publicationLabel(row.label) || !row.label ||
        !publicationLabel(row.group) || !releaseToken(provider, row.selector) ||
        (row.verified && provider !== 'npm') || typeof row.verified !== 'boolean' || typeof row.deprecated !== 'boolean') return false;

    if (row.status === 'live' || row.status === 'fallback') {
        return validDestination(provider, row.name, row.version, row.url);
    }

    return ['planned', 'missing', 'invalid', 'unavailable', 'withdrawn'].includes(row.status) &&
        row.version === '' && row.url === null && !row.verified && !row.deprecated && row.metrics === undefined;
}

/** Only package and module providers contribute to the graph's package inventory. */
function sectionPackageCount(sections = []) {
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

/** Reject invalid snapshot geometry before replacing the active graph. */
function validateState(state) {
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

    const identifiers = new Set();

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
            node.x < 0 || node.y < 0 || node.x > width || node.y > height) {
            throw new Error('Invalid node');
        }

        identifiers.add(node.id);
    }

    if (!state.nodes.length || state.edges.some(edge => !identifiers.has(edge.from) ||
        !identifiers.has(edge.to) || !validPurpose(edge) || !Number.isFinite(edge.weight) ||
        edge.weight < 0 || edge.weight > 1)) {
        throw new Error('Invalid edge');
    }

    return state;
}

boot().catch(() => {
    engineLabel.textContent = 'FIELD INITIALIZATION FAILED';
    stateLabel.textContent = 'PROFILE DATA UNAVAILABLE';
});
