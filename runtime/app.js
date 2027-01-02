/*
 * This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
 * If a copy of the MPL was not distributed with this file, You can obtain one at
 * https://mozilla.org/MPL/2.0/.
 */

import { Activity } from './activity.js';
import { destination, detailContent, kindLabel, summary } from './details.js';
import { breakable, formatDate, glyph, h, plural, roll } from './dom.js';
import { downloadCurve, RecordedHistory } from './history.js';
import { drawIcon } from './icons.js';
import { LAYERS, buildModel } from './model.js';
import { Packages } from './packages.js';
import { Playback, playbackChoices } from './playback.js';
import { Projects, ownerTag } from './projects.js';
import { PROVIDER_LABELS } from './providers.js';
import { ReplayCard, describeStep } from './replay.js';
import { Scene } from './scene.js';
import { Palette, closeOnBackdrop, searchEntries } from './search.js';
import { Setup } from './setup.js';
import { safePublicUrl, validateState } from './state.js';

/** Milliseconds that a day of the replay stays: with one line, for every further one, and at the end. */
const STEP = 850;
const LINE = 450;
const LAST_STEP = 2600;
/** Rest after the last entry has arrived. */
const SETTLE = 700;
const mediaReducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)');
const mediaLight = window.matchMedia('(prefers-color-scheme: light)');
const REFRESH_INTERVAL = 10 * 60 * 1000;
const RESIZE_PAUSE = 120;
const TOAST_TIME = 1900;

const stage = document.querySelector('#stage');
const detailPanel = document.querySelector('#detail-panel');
const detailTitle = document.querySelector('#detail-title');
const fieldScroll = document.querySelector('.field-scroll');
const detailLink = document.querySelector('#detail-link');
const motionButton = document.querySelector('#motion-button');

const app = {
    /** The published state and its model. An earlier state can be shown while these stay as they are. */
    published: null,
    publishedModel: null,
    state: null,
    archive: '',
    day: null,
    history: null,
    timeline: null,
    historyRequest: 0,
    historyPending: false,
    // Domain IDs may literally be 'all', so the unfiltered choice needs a non-string value.
    domain: null,
    detailsOpen: false,
    trail: [],
    returnFocus: null,
    origin: 0,
    fieldOrigin: 0,
    ascent: 0,
    scrolled: 0,
    userPaused: false,
    artwork: null,
    scene: null,
    palette: null,
    playback: null,
    projects: null,
    packages: null,
    activity: null,
    setup: null,
    checkedAt: null,
    checking: false,
    online: true,
};

/** Load canonical state and start the field. */
async function boot() {
    const state = await fetchPublished();
    app.checkedAt = new Date();
    app.scene = new Scene({
        stage, canvas: document.querySelector('#field-canvas'), host: document.querySelector('#nodes'),
        dock: document.querySelector('.dock'), providers: PROVIDER_LABELS, onChange: updateControls,
    });
    app.scene.panel = coveredArea;
    app.scene.light = isLight();
    labelTheme();
    bindEvents();
    publish(state);
    showState(state);
    document.querySelector('.topbar').inert = false;
    document.querySelector('.dock').inert = false;
    followScroll();
    openAddress();

    // History is optional and can respond much later than the interactive graph.
    await Promise.all([loadHistory(), loadVersion()]);
}

/** Read one JSON file of this site. */
async function fetchFile(path, options = {}) {
    const response = await fetch(path, { redirect: 'error', ...options });
    if (!response.ok) throw new Error(`${path} ${response.status}`);

    return response;
}

async function fetchJson(path, options = {}) {
    return (await fetchFile(path, options)).json();
}

/** Read the published state without a cache, so that a new publication becomes visible. */
async function fetchPublished() {
    return validateState(await fetchJson('./profile-state.json', { cache: 'no-store' }));
}

/** Everything that can fail runs before anything on the page is replaced. */
function prepareModel(state, order = state.presentation?.order) {
    const model = buildModel(state, order);
    for (const definition of Object.values(state.icons ?? {})) drawIcon(definition, 'dark', 'none');

    return model;
}

/** Remember the newest publication, whatever is shown. */
function publish(state) {
    app.publishedModel = prepareModel(state);
    app.published = state;
}

/** Look for a newer publication. A reader of an earlier state keeps it. */
async function refresh() {
    if (app.checking) return;

    app.checking = true;
    renderStatus();

    try {
        const state = await fetchPublished();
        const newer = Date.parse(state.generated_at) > Date.parse(app.published.generated_at);

        if (newer) {
            publish(state);
            if (app.archive) updateSections();
            else showState(state);
        }

        app.online = true;
        app.checkedAt = new Date();
        if (newer || app.historyPending) await loadHistory();
    } catch {
        app.online = false;
    }

    app.checking = false;
    renderStatus();
}

/** Check on request and say what came out, which the regular checks never do. */
async function checkNow() {
    if (app.checking) return;

    const result = document.querySelector('#status-result');
    const { published } = app;
    result.textContent = 'Checking for a newer state.';
    await refresh();
    result.textContent = !app.online ? 'The profile page is not reachable.' :
        app.historyPending ? 'The profile is current. History will be retried on the next check.' :
        app.published === published ? 'This is the newest state.' : 'A newer state was loaded.';
}

/** Keep the short status in the header and the rows of its dialog together. Both describe the publication. */
function renderStatus() {
    const { published, playback } = app;
    const label = app.checking ? 'Checking' : !app.online ? 'Offline' : published.mode === 'live' ? 'Live' : 'Snapshot';
    const button = document.querySelector('#status-button');
    button.dataset.status = label.toLowerCase();
    button.setAttribute('aria-label', `Data status: ${label}`);
    document.querySelector('#status-text').textContent = label;

    const [first] = playback.choices;
    const rows = [
        ['Published', formatTime(published.generated_at)], ['Last check', formatTime(app.checkedAt)],
        ['Profile page', app.online ? 'reachable' : 'not reachable'],
        ['History', app.historyPending ? 'Update pending' : playback.last < 1 ? 'none' :
            `${plural(playback.choices.length, 'state')}${first.date ? ` since ${formatDate(first.date)}` : ''}`],
        ['State', formatHash(published.semantic_hash)], ['Renderer', app.scene.engine],
    ];

    document.querySelector('#status-list').replaceChildren(
        ...rows.flatMap(([name, value]) => [h('dt', {}, name), h('dd', {}, value)]));
}

/** Show a point in time in the zone of the reader. */
function formatTime(value) {
    const time = new Date(value ?? Number.NaN);

    return Number.isNaN(time.getTime()) ? 'unavailable' :
        time.toLocaleString('en-GB', { dateStyle: 'medium', timeStyle: 'short' });
}

/** Tell which theme is visible. The page sets it before the first paint. */
function isLight() {
    return document.documentElement.dataset.theme === 'light';
}

/** Name the theme that the button switches to, as its icon does. */
function labelTheme() {
    const button = document.querySelector('#theme-button');
    button.title = `Switch to ${isLight() ? 'dark' : 'light'} mode`;
    button.setAttribute('aria-label', button.title);

    for (const meta of document.querySelectorAll('meta[name="theme-color"]')) {
        meta.content = isLight() ? '#f3f6fc' : '#050911';
    }
}

/** Repaint everything that carries a color of its own. */
function setTheme(theme) {
    document.documentElement.dataset.theme = theme;
    labelTheme();
    app.scene.setTheme(isLight());
    renderOwners();
    updateSections();
    showArtwork();
    if (app.detailsOpen) renderDetails();
}

/** Switch the theme and remember the choice for the next visit. */
function toggleTheme() {
    setTheme(isLight() ? 'dark' : 'light');

    try {
        localStorage.setItem('sourcefield-theme', document.documentElement.dataset.theme);
    } catch {
        // Blocked storage only means that the next visit follows the system again.
    }
}

/** Follow the system until the reader chooses a theme. */
function followSystemTheme() {
    let chosen = null;

    try {
        chosen = localStorage.getItem('sourcefield-theme');
    } catch {
        // Without storage there is no earlier choice.
    }

    if (chosen === null) setTheme(mediaLight.matches ? 'light' : 'dark');
}

/** Offer the commands that work in the present state. */
function paletteActions() {
    const { scene, playback } = app;
    const forms = [['Field', 'field'], ['Systems', 'tree'], ['Capabilities', 'links']];

    return [
        ...forms.map(([name, icon]) => [`${name} formation`, icon, () => setForm(name.toLowerCase())]),
        ...(playback.last > 0 ? [[playback.run ? 'Stop replay' : 'Replay history', playback.run ? 'pause' : 'play',
            () => playback.toggle()]] : []),
        ...(scene.engine === 'WebGL2' && !scene.reduced && scene.canBurst()
            ? [['Start a supernova', 'nova', () => scene.burst()]] : []),
        ...(scene.depthIsFree() && scene.depth < scene.depths ?
            [['Zoom out further', 'far', () => scene.setDepth(scene.depth + 1)]] : []),
        ...(scene.depthIsFree() && scene.depth ? [['Back to the main view', 'near', () => scene.setDepth(0)]] : []),
        ['Switch color theme', 'theme', toggleTheme],
        ...(scene.reduced ? [] : [[scene.running ? 'Pause motion' : 'Resume motion',
            scene.running ? 'pause' : 'play', toggleMotion]]),
        ['Immersive mode', 'full', () => setImmersive(!scene.immersive)],
        ['Check for new data', 'reset', refresh],
    ].map(([name, icon, run]) => ({ name, icon, run, kind: 'action' }));
}

/** Describe one search result. */
function describeResult(entry) {
    if (entry.run) return { art: glyph(entry.icon), text: '', aside: ['Action'] };

    const placed = !['technology', 'domain', 'interest'].includes(entry.kind);

    return {
        art: app.scene.artwork(entry), text: entry.kind === 'technology' ? LAYERS[entry.layer][0] : entry.text,
        aside: [placed && ownerTag(createView(), entry),
            h('span', {}, entry.kind === 'package' ? 'Package' : kindLabel(entry))],
    };
}

/** Change the formation and leave the focused entry. */
function setForm(form) {
    closeDetails();
    app.scene.set({ form, focus: null });
}

/** Give entries of an earlier state the artwork that they have today, if they had none yet. */
function withPresentArtwork(state) {
    const present = new Map(app.published.nodes.map(node => [node.id, node.icon]));

    return {
        ...state, icons: { ...app.published.icons, ...state.icons },
        nodes: state.nodes.map(node => node.icon || !present.get(node.id) ? node :
            { ...node, icon: present.get(node.id) }),
    };
}

/**
 * Replace every view of the shown state together.
 * @param {object} source Validated state.
 * @param {object|null} choice Choice of the history, or null for the published state.
 * @returns {number} Seconds until all entries have arrived during a replay.
 */
function showState(source, choice = null) {
    const state = choice ? withPresentArtwork(source) : source;
    const model = choice ? prepareModel(state, state.presentation?.order ?? app.published.presentation?.order) :
        app.publishedModel;

    app.state = state;
    app.archive = choice?.value ?? '';
    app.day = choice?.date ?? null;
    app.scene.hold = Boolean(choice);
    const flight = app.scene.setModel(model, state.icons);
    if (!model.domains.some(domain => domain.domain === app.domain)) app.domain = null;

    renderIdentity();
    renderFigures();
    renderOwners();
    renderArchive(choice);
    updateSections();
    renderStatus();
    showArtwork();

    if (!app.detailsOpen) return flight;

    // An entry that both states contain stays open, with the facts of the shown one.
    if (model.byId.has(app.trail.at(-1))) renderDetails();
    else closeDetails();

    return flight;
}

/** Show one day of the replay and return how many milliseconds it stays. */
function playStep(step, choice, state) {
    const { scene, card } = app;
    const before = step.first ? null : scene.model;
    document.body.classList.add('replaying');
    card.root.hidden = false;
    card.setDay(choice.date, step.last);
    scene.staged = step;
    const flight = showState(state ?? app.published, state ? choice : null);
    const { lines, marks } = describeStep(step, scene.model, before);
    card.setLines(lines);
    scene.mark(marks);

    const reading = step.last ? LAST_STEP : STEP + LINE * Math.max(0, lines.length - 1);

    return Math.max(reading, flight * 1000 + SETTLE);
}

/** Say that the page shows an earlier state, and from which day its field comes. */
function renderArchive(choice) {
    document.querySelector('#archive').hidden = !choice;
    document.querySelector('#archive-label').textContent = !choice ? '' : `Viewing ${
        choice.date ? formatDate(choice.date) : choice.value.slice(0, 8)}${
        choice.day === choice.date ? '' :
            `, field from ${formatDate(choice.day, { day: 'numeric', month: 'short' })}`}`;
}

/** Collect what the sections need to draw the shown state. */
function createView() {
    const { scene, state, published, publishedModel, timeline } = app;
    const { model } = scene;
    const day = app.day ?? published.generated_at?.slice(0, 10) ?? '9999-12-31';
    const known = app.archive && timeline ? downloadCurve(timeline, day).at(-1)?.value : undefined;
    const family = item => item.owner ?? item;

    return {
        state, model, published, publishedModel, timeline, day, domain: app.domain, light: isLight(),
        downloads: known ?? model.downloads,
        color: item => scene.entryColor(family(item)), artwork: item => scene.artwork(family(item)),
        ownerColor: domain => scene.ownerColor(domain),
        ownerName: domain => model.domains.length < 2 ? '' :
            model.domains.find(item => item.domain === domain)?.label ?? '',
    };
}

/** Draw all sections. A section without content hides itself and its link. */
function updateSections() {
    const view = createView();
    for (const name of ['projects', 'packages', 'setup']) app[name].update(view);

    // Activity stays on the publication during replay, even when the archive defines the same icon differently.
    const catalog = view.published.icons ?? null;
    app.activity.update({
        ...view,
        color: item => app.scene.entryColor(item, catalog),
        artwork: item => app.scene.artwork(item, catalog),
    });

    for (const link of document.querySelectorAll('#sections a')) {
        link.hidden = document.querySelector(link.getAttribute('href')).hidden;
    }
}

/** Apply public identity using DOM text APIs so authored labels cannot inject markup. */
function renderIdentity() {
    const { profile, nodes, sources = [], semantic_hash: hash, mode } = app.state;
    const organization = profile.variant === 'organization';
    const handle = organization ? profile.organization : profile.username;
    const url = `https://github.com/${encodeURIComponent(handle)}`;

    document.documentElement.dataset.profileVariant = profile.variant;
    document.title = `SOURCEFIELD / ${handle}`;
    document.querySelector('.identity .handle').textContent = handle;
    document.querySelector('#github-link').href = url;
    document.querySelector('#profile-name').textContent = profile.display_name || handle;
    document.querySelector('#profile-tagline').textContent = profile.headline ?? '';

    const maintainer = organization ? profile.maintainer : null;
    const links = [
        ['Source', profile.source_url],
        ...(maintainer ? [[`${maintainer.username} / ${maintainer.role}`, maintainer.url]] : []),
        ...nodes.filter(node => node.kind === 'domain' && node.scope === 'organization' && node.url !== url)
            .map(node => [node.label, node.url]),
    ];
    const live = sources.filter(source => source.status === 'live').length;

    document.querySelector('#footer-links').replaceChildren(...links.filter(([, href]) => safePublicUrl(href))
        .map(([label, href]) => h('a', { href, rel: 'noreferrer' }, label)));
    document.querySelector('#state-label').textContent = `State ${formatHash(hash)} / ${mode}`;
    document.querySelector('#source-label').textContent = sources.length ?
        `${live} of ${sources.length} sources live` : '';
    document.querySelector('#engine-label').textContent = app.scene.engine;
}

/** Show the headline numbers that this state really has. */
function renderFigures() {
    const { profile, stats } = app.state;
    const view = createView();
    // NuGet reports totals, other registries report periods, so partial sums carry their source.
    const mixed = view.model.families.some(family => family.provider !== 'nuget');
    const figures = [
        ['Projects', view.model.owners.filter(owner => owner.kind === 'project').length],
        ['Packages', stats.package_count],
        [mixed ? 'NuGet downloads' : 'Downloads', view.downloads],
        ['Contributions', profile.variant === 'organization' ? null : stats.contribution_total],
    ].filter(([, value]) => Number.isFinite(value) && value > 0);
    const host = document.querySelector('#figures');
    const shown = new Map([...host.children].map(item => [item.children[0].textContent, item]));

    host.replaceChildren(...figures.map(([label, value]) => {
        const item = shown.get(label) ?? h('div', {}, h('dt', {}, label), h('dd'));
        roll(item.children[1], value, !mediaReducedMotion.matches && !document.hidden);

        return item;
    }));
}

/** The legend of owner colors is also the filter. A second click shows everything again. */
function renderOwners() {
    const { domains } = app.scene.model;

    for (const selector of ['#owners', '#project-owners']) {
        const host = document.querySelector(selector);
        host.hidden = domains.length < 2;
        host.replaceChildren(...domains.map(({ domain, label }) => h('button', {
            type: 'button', vars: { '--color': app.scene.ownerColor(domain) }, data: { owner: domain },
            on: { click: () => filterOwner(app.domain === domain ? null : domain) },
        }, label)));
    }

    markOwner();
}

/** Show the active filter in every legend. */
function markOwner() {
    for (const selector of ['#owners', '#project-owners']) {
        for (const button of document.querySelector(selector).children) {
            const active = button.dataset.owner === app.domain;
            button.setAttribute('aria-pressed', String(active));
            button.title = active ? 'Show all owners' : `Show only ${button.textContent}`;
        }
    }
}

/** Limit the field and the cards to one owner; null shows all of them. */
function filterOwner(domain) {
    closeDetails(false);
    app.domain = domain;
    app.scene.set({ domain, focus: null });
    app.projects.update(createView());
    markOwner();
}

/** Show the published artwork. It follows the theme until the reader picks a version. */
function showArtwork(choice = app.artwork) {
    app.artwork = choice;
    const version = choice ?? (isLight() ? 'light' : 'dark');
    const source = `./sourcefield.${version}.svg`;
    const image = document.querySelector('#artwork-image');
    const { canvas } = app.published;

    for (const button of document.querySelectorAll('[data-artwork]')) {
        button.setAttribute('aria-pressed', String(button.dataset.artwork === version));
    }

    slideFormations();
    image.width = canvas.width;
    image.height = canvas.height;
    if (image.getAttribute('src') !== source) image.setAttribute('src', source);
    document.querySelector('#artwork-link').href = source;
}

/** Tell the scene which part of the stage the details cover. */
function coveredArea() {
    if (!app.detailsOpen) return {};

    const outer = stage.getBoundingClientRect();
    // The panel may still slide in. Its offsets already describe the place where it comes to rest.
    const { offsetLeft: left, offsetTop: top, offsetWidth: width } = detailPanel;
    if (!width) return {};

    return width > outer.width * .7 ? { bottom: Math.max(0, outer.bottom - top + 8) } :
        { right: Math.max(0, outer.right - left + 16) };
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

    updateDepth();
    updateMotionButton();
    slideFormations();
}

/** Say where each depth button leads, and hide the one that leads nowhere. */
function updateDepth() {
    const { scene } = app;
    const { depth, depths } = scene;
    const [farther, nearer] = ['#farther-button', '#nearer-button'].map(id => document.querySelector(id));
    const group = document.querySelector('#depth');
    const focused = [farther, nearer].find(button => button === document.activeElement);
    const name = (button, text) => {
        button.title = text;
        button.setAttribute('aria-label', text);
    };

    group.hidden = !scene.depthIsFree();
    group.classList.toggle('active', depth > 0);
    farther.hidden = depth >= depths;
    nearer.hidden = depth === 0;
    name(farther, depth ? 'Zoom out to the whole universe' :
        scene.view.form === 'field' ? 'Zoom out to the galaxies' : 'Zoom out to the nebulae');
    name(nearer, depth > 1 ? 'Zoom in to the galaxies' : 'Zoom in to the main view');

    // The last step hides the pressed button, so the keyboard continues on the other one.
    if (focused?.hidden && !group.hidden) (focused === farther ? nearer : farther).focus({ preventScroll: true });
}

/** Move the background of each button group to its pressed button. */
function slideFormations() {
    for (const group of document.querySelectorAll('.formations')) {
        const pressed = group.querySelector('[aria-pressed="true"]');
        group.style.setProperty('--offset', `${pressed.offsetLeft}px`);
        group.style.setProperty('--width', `${pressed.offsetWidth}px`);
    }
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
    if (immersive) {
        window.scrollTo({ top: 0, behavior: 'instant' });
        toast(window.innerWidth < 720 ? 'Tap the fullscreen button again to leave.' :
            'Scroll to zoom. Press F or Esc to leave.');
    }

    app.scene.resize();
}

/** Return to the formation as it was first shown. */
function resetView() {
    closeDetails();
    app.scene.reset();
}

/** Say something short that needs no answer. */
function toast(text) {
    const host = document.querySelector('#toast');
    host.textContent = text;
    host.classList.add('shown');
    clearTimeout(toast.timer);
    toast.timer = setTimeout(() => host.classList.remove('shown'), TOAST_TIME);
}

async function copyText(text) {
    try {
        await navigator.clipboard.writeText(text);
        toast('Copied');
    } catch {
        toast('Copy was blocked by the browser');
    }
}

/** Bind controls once. The scene owns gestures on the field itself. */
function bindEvents() {
    const { scene } = app;

    mediaLight.addEventListener('change', followSystemTheme);
    mediaReducedMotion.addEventListener('change', event => {
        scene.setMotion({ running: !app.userPaused, reduced: event.matches });
        updateControls();
    });

    for (const button of document.querySelectorAll('button[data-form]')) {
        button.addEventListener('click', () => setForm(button.dataset.form));
    }

    for (const button of document.querySelectorAll('[data-role]')) {
        button.addEventListener('click', () => scene.set({ role: button.dataset.role }));
    }

    motionButton.addEventListener('click', toggleMotion);
    document.querySelector('#burst-button').addEventListener('click', () => scene.burst());
    document.querySelector('#farther-button').addEventListener('click', () => scene.setDepth(scene.depth + 1));
    document.querySelector('#nearer-button').addEventListener('click', () => scene.setDepth(scene.depth - 1));
    document.querySelector('#zoom-in').addEventListener('click', () => scene.zoomBy(1.25));
    document.querySelector('#zoom-out').addEventListener('click', () => scene.zoomBy(.8));
    document.querySelector('#reset-button').addEventListener('click', resetView);
    document.querySelector('#immersive-button').addEventListener('click', () => setImmersive(!scene.immersive));

    bindSections();
    bindDialogs();
    bindDetails();
    window.addEventListener('keydown', handleKey);
    window.addEventListener('scroll', followScroll, { passive: true });
}

/** Create the sections and the history controls. */
function bindSections() {
    const section = name => document.querySelector(name);
    app.projects = new Projects(section('#projects'), () => filterOwner(null));
    app.packages = new Packages(section('#packages'));
    app.activity = new Activity(section('#activity'));
    app.setup = new Setup(section('#setup'));
    app.card = new ReplayCard(section('#replay-card'));
    app.playback = new Playback(section('#time'), {
        load: loadRecorded, show: (choice, state) => showState(state ?? app.published, state ? choice : null),
        fail: () => toast('This earlier state could not be loaded'),
        play: playStep,
        pass: (choice, latest) => {
            app.card.setDay(choice.date, latest);
            app.card.setLines([]);
        },
        rest: () => {
            app.scene.staged = null;
            app.card.root.hidden = true;
            document.body.classList.remove('replaying');
        },
    });
    section('#archive-close').addEventListener('click', () => app.playback.latest());

    for (const button of document.querySelectorAll('[data-artwork]')) {
        button.addEventListener('click', () => showArtwork(button.dataset.artwork));
    }

    for (const link of document.querySelectorAll('#sections a, .identity')) {
        link.addEventListener('click', () => {
            if (app.scene.immersive) setImmersive(false);
            closeDetails(false);
        });
    }

    let resized;
    window.addEventListener('resize', () => {
        clearTimeout(resized);
        resized = setTimeout(() => {
            app.packages.drawGrowth();
            app.activity.resize();
        }, RESIZE_PAUSE);
    });
}

function bindDialogs() {
    const status = document.querySelector('#status');
    app.palette = new Palette(document.querySelector('#search'), {
        entries: () => searchEntries(app.scene.model), actions: paletteActions, describe: describeResult,
        choose: entry => entry.run ? entry.run() : openEntry(entry.id),
    });
    closeOnBackdrop(status);
    document.querySelector('#search-button').addEventListener('click', () => app.palette.open());
    document.querySelector('#theme-button').addEventListener('click', toggleTheme);
    document.querySelector('#status-check').addEventListener('click', checkNow);
    document.querySelector('#status-close').addEventListener('click', () => status.close());

    for (const button of ['#status-button', '#footer-status']) {
        document.querySelector(button).addEventListener('click', () => {
            document.querySelector('#status-result').textContent = '';
            status.showModal();
        });
    }

    setInterval(() => {
        if (!document.hidden) refresh();
    }, REFRESH_INTERVAL);
}

/** Entries can be opened from everywhere, also from content that is drawn later. */
function bindDetails() {
    document.querySelector('#detail-close').addEventListener('click', () => closeDetails());
    document.querySelector('#detail-back').addEventListener('click', () => {
        app.trail.pop();
        openEntry(app.trail.at(-1), { add: false, lift: false });
    });
    stage.addEventListener('click', event => {
        const id = event.target.closest('.node')?.dataset.id;

        if (id) openEntry(id);
        else if (!event.target.closest('.controls')) closeDetails();
    });
    document.addEventListener('click', event => {
        const copied = event.target.closest?.('[data-copy]');
        const opened = event.target.closest?.('[data-open]');

        if (copied) copyText(copied.dataset.copy);
        else if (opened) openEntry(opened.dataset.open);
    });
    window.addEventListener('hashchange', openAddress);
}

/** Shortcuts act on the field only, and never on a focused control. */
function handleKey(event) {
    const { scene } = app;
    if (document.querySelector('dialog[open]')) return;

    const typing = Boolean(event.target.closest?.('input, select, textarea'));
    const command = event.metaKey || event.ctrlKey;

    if ((command && event.key.toLowerCase() === 'k') || (event.key === '/' && !command && !event.altKey && !typing)) {
        event.preventDefault();
        app.palette.open();

        return;
    }

    if (event.key === 'Escape') {
        app.ascent += 1;
        if (app.detailsOpen) closeDetails();
        else if (scene.immersive) setImmersive(false);

        return;
    }

    // Further down the page, the same keys scroll as usual.
    const away = window.scrollY > window.innerHeight * .6;
    const inField = !away && (event.target === document.body || Boolean(event.target.closest?.('#nodes')));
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
    } else if (key === 'z') {
        // The capital letter goes back one step. The small one starts again behind the last step.
        scene.setDepth(event.key === 'Z' ? scene.depth - 1 : scene.depth < scene.depths ? scene.depth + 1 : 0);
    }
}

/** Mark the section in view. Scrolling down also leaves the focused entry, but the way up belongs to opening it. */
function followScroll() {
    const line = window.scrollY + window.innerHeight * .38;
    const links = [...document.querySelectorAll('#sections a')].filter(link => !link.hidden);
    const current = links.findLast(link => document.querySelector(link.getAttribute('href')).offsetTop <= line);
    const down = window.scrollY > app.scrolled;
    app.scrolled = window.scrollY;

    for (const link of links) {
        if (link === current) link.setAttribute('aria-current', 'true');
        else link.removeAttribute('aria-current');
    }

    if (down && app.detailsOpen && window.scrollY > window.innerHeight * .55) closeDetails(false);
}

/** Bring the field into view before the flight to an entry starts. A newer call replaces an older one. */
function ascend(done) {
    const from = window.scrollY;
    const duration = Math.max(360, Math.min(620, 300 + from * .07));
    const start = performance.now();
    const run = ++app.ascent;

    const step = now => {
        if (run !== app.ascent) return;

        const time = Math.max(0, Math.min(1, (now - start) / duration));
        const progress = time < .5 ? 4 * time ** 3 : 1 - (2 - 2 * time) ** 3 / 2;
        window.scrollTo({ top: from * (1 - progress), behavior: 'instant' });
        if (time < 1) requestAnimationFrame(step);
        else done();
    };

    requestAnimationFrame(step);
}

/** Open the entry that the address names. */
function openAddress() {
    if (!location.hash.startsWith('#/')) return;

    try {
        const id = decodeURIComponent(location.hash.slice(2));
        if (app.scene.model.byId.has(id) && id !== app.trail.at(-1)) openEntry(id);
    } catch {
        // A malformed address opens nothing.
    }
}

/**
 * Open an entry in the field and beside it.
 * @param {string} id Entry of the shown model.
 * @param {{add?: boolean, lift?: boolean}} options Whether the entry joins the way back, and whether the page
 * moves up to the field first.
 */
function openEntry(id, { add = true, lift = true } = {}) {
    const { scene } = app;
    const item = scene.model.byId.get(id);

    if (!item) {
        toast('Not part of this state');

        return;
    }

    if (lift) {
        // Another entry from inside the panel must keep the control that opened it first.
        if (!app.detailsOpen) {
            Object.assign(app, {
                returnFocus: document.activeElement, origin: window.scrollY, fieldOrigin: fieldScroll.scrollTop,
            });
        }

        if (window.scrollY > window.innerHeight * .2 && !mediaReducedMotion.matches) {
            ascend(() => openEntry(id, { add, lift: false }));

            return;
        }

        window.scrollTo({ top: 0, behavior: 'instant' });
    }

    app.ascent += 1;
    if (add && app.trail.at(-1) !== item.id) app.trail.push(item.id);
    app.detailsOpen = true;
    renderDetails();
    focusEntry(item);
    detailPanel.classList.add('is-open');
    detailPanel.setAttribute('aria-hidden', 'false');
    detailPanel.inert = false;
    detailPanel.scrollTop = 0;
    window.history.replaceState(null, '', `#/${encodeURIComponent(item.id)}`);
    detailTitle.focus({ preventScroll: true });
}

/** Lead the field to an entry, and to the project of a member that has no place of its own. */
function focusEntry(item) {
    const { scene } = app;
    const technology = item.kind === 'technology';
    const { role } = scene.view;
    const domain = (item.parent ?? item).domain;

    if (!technology && app.domain !== null && domain && domain !== app.domain) {
        app.domain = null;
        markOwner();
        app.projects.update(createView());
    }

    // From far away, the field shows all technologies itself.
    const stays = scene.view.form === 'field' && scene.depth > 1;
    const fits = role === 'all' || (role === 'personal' ? item.personal : item.links?.some(link => link.role === role));
    scene.set({
        domain: app.domain, focus: [item.id, item.parent?.id].find(id => scene.shows(id)) ?? null,
        ...(technology && !stays && { form: 'capabilities', role: fits ? role : 'all' }),
    });
}

/** Fill the panel with the last entry of the trail, using text nodes and safe public links only. */
function renderDetails() {
    const view = createView();
    const item = view.model.byId.get(app.trail.at(-1));
    const link = destination(item);
    const placed = !['technology', 'domain', 'interest'].includes(item.kind);
    const pictured = item.kind === 'repository' ||
        (item.icon && !['technology', 'component', 'interest'].includes(item.kind));

    detailPanel.style.setProperty('--color', view.color(item));
    document.querySelector('#detail-back').hidden = app.trail.length < 2;
    document.querySelector('#detail-kind').replaceChildren(
        ...[h('span', {}, kindLabel(item)), placed && ownerTag(view, item)].filter(Boolean));
    document.querySelector('#detail-artwork').replaceChildren(...(pictured ? [view.artwork(item)] : []));
    detailTitle.replaceChildren(...breakable(['package', 'project'].includes(item.kind) ? item.label : item.name));
    document.querySelector('#detail-summary').textContent = summary(item, LAYERS);
    document.querySelector('#detail-content').replaceChildren(...detailContent(view, item));

    detailLink.hidden = !link;
    if (link) detailLink.setAttribute('href', link.url);
    else detailLink.removeAttribute('href');
    document.querySelector('#detail-link-label').textContent = link?.label ?? '';
}

/**
 * Hide details from pointer and keyboard navigation.
 * @param {boolean} restore Whether focus and scroll position return to where the details were opened.
 */
function closeDetails(restore = true) {
    const { detailsOpen, returnFocus, origin, fieldOrigin } = app;
    Object.assign(app, { detailsOpen: false, returnFocus: null, origin: 0, fieldOrigin: 0, trail: [] });
    if (!detailsOpen) return;

    detailPanel.classList.remove('is-open');
    detailPanel.setAttribute('aria-hidden', 'true');
    detailPanel.inert = true;
    detailLink.removeAttribute('href');
    document.querySelector('#detail-content').replaceChildren();
    window.history.replaceState(null, '', location.pathname + location.search);
    app.scene.set({ focus: null });
    if (!restore) return;

    // The focused field is no taller than the screen, which moved the list on phones back to its start.
    fieldScroll.scrollTop = fieldOrigin;

    // Another state can replace the initiator while details are open; never focus detached or inert nodes.
    const target = returnFocus?.isConnected && !detailPanel.contains(returnFocus) ?
        returnFocus : document.querySelector('button[data-form="field"]');
    target?.focus?.({ preventScroll: true });

    if (origin > window.innerHeight / 2) {
        window.scrollTo({ top: origin, behavior: mediaReducedMotion.matches ? 'instant' : 'smooth' });
    }
}

/** Group the state digest for human scanning. */
function formatHash(value) {
    return value.match(/.{1,4}/g)?.join('\u00b7') ?? value;
}

/** Restore an earlier state and check that it is complete. */
function loadRecorded(entry) {
    return validateState(app.history.state(entry));
}

/** Load the history of this page only, which is one file with every published state. */
async function loadHistory() {
    // The optional startup read can overlap the first manual check.
    const request = ++app.historyRequest;
    let history;
    let choices;

    try {
        history = new RecordedHistory(await (await fetchFile('./history/history.jsonl', { cache: 'no-cache' })).text());
        choices = playbackChoices(history.entries, history.timeline, app.published);
    } catch {
        if (request !== app.historyRequest) return;

        // Keep the last complete history. Only the live endpoint has changed.
        app.historyPending = true;
        app.playback.updatePublished(app.published);
        renderStatus();

        return;
    }

    if (request !== app.historyRequest) return;

    app.historyPending = false;
    app.history = history;
    app.timeline = history.timeline;
    app.card.setTimeline(history.timeline);
    app.playback.setChoices(choices, history.timeline);

    renderStatus();
    updateSections();
}

/** Name the generator in the footer, if its record is published. */
async function loadVersion() {
    try {
        const { generator_version: version } = await fetchJson('./build-meta.json');
        if (/^[\w.+-]{1,40}$/.test(version)) {
            document.querySelector('#version-label').textContent = `Sourcefield ${version}`;
        }
    } catch {
        // The version is a detail that the page does not need.
    }
}

boot().catch(() => {
    document.querySelector('#profile-name').textContent = 'Profile unavailable';
    document.querySelector('#profile-tagline').textContent = 'The published data could not be loaded.';
    document.querySelector('#engine-label').textContent = 'Field not started';
});
