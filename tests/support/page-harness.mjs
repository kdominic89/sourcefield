import { readFile } from 'node:fs/promises';
import vm from 'node:vm';
import { svgDocument } from './svg-document.mjs';

globalThis.document = svgDocument;
// Imported modules live outside the page context. Every animation ends with its first frame.
globalThis.requestAnimationFrame = step => step(performance.now() + 1e6);

/** Record what the page asks of the scene. The real one needs a canvas and has its own checks. */
class SceneProbe {
    constructor({ reduced = false } = {}) {
        Object.assign(this, {
            reduced, running: !reduced, immersive: false, zoom: 1, engine: 'WebGL2', model: null, themes: [], bursts: 0,
            view: { form: 'field', domain: null, role: 'all', focus: null, depth: 0 },
        });
    }

    get depths() { return { field: 2, capabilities: 1 }[this.view.form] ?? 0; }
    get depth() { return Math.min(this.view.depth, this.depths); }
    depthIsFree() { return this.depths > 0 && !this.view.focus; }
    setDepth(depth) { this.view.depth = Math.max(0, Math.min(this.depths, depth)); }

    setModel(model) { this.model = model; return 0; }
    mark(marks) { this.marks = marks; }
    setTheme(light) { this.themes.push(light); }
    set(change) { Object.assign(this.view, change); }
    setMotion({ running = this.running, reduced = this.reduced }) {
        this.reduced = reduced;
        this.running = running && !reduced;
    }
    reset() { this.zoom = 1; }
    resize() {}
    zoomBy(factor) { this.zoom *= factor; }
    pan(...step) { this.panned = step; }
    shows(id) {
        return [...this.model.owners, ...this.model.repositories, ...this.model.technologies]
            .some(entry => entry.id === id);
    }
    burst() { this.bursts++; }
    canBurst() { return true; }
    bursting() { return []; }
    artwork(item) { return { artwork: item.icon ?? null, textContent: '' }; }
    entryColor(item) { return `entry-${item.id}`; }
    ownerColor(domain) { return `color-${domain}`; }
}

/** Keep the view that a section would draw. The sections have checks of their own. */
class SectionProbe {
    update(view) { this.view = view; }
    draw() {}
    drawGrowth() {}
    resize() {}
}

/** Load everything that the page imports, so that a new import needs no change here. */
async function importedNames(source) {
    const imports = [...source.matchAll(/^import \{ (.+) \} from '\.\/(.+)';$/gm)];
    const loaded = await Promise.all(imports.map(async ([, names, file]) => {
        const module = await import(`../../runtime/${file}`);

        return names.split(', ').map(name => [name, module[name]]);
    }));

    return Object.fromEntries(loaded.flat());
}

/** Load browser helpers in a minimal host without starting I/O or animation. */
export async function browserHarness({ reducedMotion = false } = {}) {
    const makeElement = () => ({
        children: [],
        textContent: '',
        dataset: {},
        style: { setProperty() {} },
        setAttribute(name, value) { this[name] = value; },
        getAttribute(name) { return this[name] ?? null; },
        removeAttribute(name) { delete this[name]; },
        addEventListener() {},
        append(...children) { this.children.push(...children); },
        replaceChildren(...children) { this.children = children; },
    });
    const stored = new Map();
    const handlers = new Map();
    const elements = new Map();
    const element = selector => {
        if (selector === 'dialog[open]') return null;
        if (!elements.has(selector)) {
            elements.set(selector, {
                ...makeElement(),
                addEventListener: (event, handler) => handlers.set(`${selector}:${event}`, handler),
                classList: { add() {}, remove() {}, toggle() {} },
                showModal() { this.open = true; }, close() { this.open = false; },
                focus() {}, contains() {return false;}, isConnected:true, toggleAttribute() {}, click() {},
                dispatchEvent(event) { return handlers.get(`${selector}:${event.type}`)?.(event); },
                getBoundingClientRect: () => ({ left: 20, top: 30 }),
                setPointerCapture() {}, releasePointerCapture() {},
                querySelector: child => element(`${selector} ${child}`),
                closest: () => null,
            });
        }

        return elements.get(selector);
    };
    const text = await readFile(new URL('../../runtime/app.js', import.meta.url), 'utf8');
    const source = text.replace(/^import .*;\n/gm, '').replace(/boot\(\)\.catch\([\s\S]*$/, '');
    const context = vm.createContext({
        window: {
            matchMedia: query => ({
                matches: query === '(prefers-reduced-motion: reduce)' && reducedMotion,
                addEventListener: (event, handler) => handlers.set(`${query}:${event}`, handler),
            }),
            addEventListener: (event, handler) => handlers.set(`window:${event}`, handler),
            scrollTo() {}, scrollY: 0, innerHeight: 900, history: { replaceState() {} },
        },
        document: Object.assign(new EventTarget(), {
            querySelector: element, querySelectorAll: () => [],
            createElement: makeElement, body: element('body'), documentElement: element('html'),
        }),
        URL, Event, SceneProbe, ...await importedNames(text), ...await import('../../runtime/history.js'),
        ...await import('../../runtime/state.js'), Projects: SectionProbe, Packages: SectionProbe,
        Activity: SectionProbe, Setup: SectionProbe, setInterval() {}, setTimeout() {}, clearTimeout() {},
        performance, requestAnimationFrame,
        location: { hash: '', pathname: '/', search: '' },
        localStorage: { getItem: key => stored.get(key) ?? null, setItem: (key, value) => stored.set(key, value) },
    });
    vm.runInContext(source, context);
    vm.runInContext(`app.scene = new SceneProbe({ reduced: ${reducedMotion} }); bindEvents();`, context);

    const evaluate = code => vm.runInContext(code, context);
    const show = state => {
        evaluate('publish')(state);
        evaluate('showState')(state);
    };

    return { context, handlers, elements, stored, evaluate, show };
}
