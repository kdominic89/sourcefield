/** Keep the attributes and children that the page writes; no browser engine is involved. */
function createElement(tag) {
    const classes = new Set();
    let children = [];

    return {
        tag, attributes: {}, dataset: {}, listeners: {}, classes,
        style: { setProperty(key, value) { this[key] = value; } },
        classList: {
            add: (...names) => names.forEach(name => classes.add(name)),
            toggle: (name, active) => active ? classes.add(name) : classes.delete(name),
        },
        get children() { return children; },
        get textContent() { return children.map(child => child.textContent ?? String(child)).join(''); },
        set textContent(text) { children = [text]; },
        setAttribute(name, value) { this.attributes[name] = value; },
        append(...added) { children.push(...added); },
        replaceChildren(...added) { children = added; },
        addEventListener(type, listener) { this.listeners[type] = listener; },
    };
}

export const svgDocument = { createElement, createElementNS: (_, tag) => createElement(tag) };
