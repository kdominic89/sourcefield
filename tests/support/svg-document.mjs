/** Keep the attributes and children that the artwork code writes; no SVG engine is involved. */
export const svgDocument = {
    createElementNS: (_, tag) => {
        const classes = new Set();
        const style = {};

        return {
            tag, attributes: {}, children: [], classes, style: { ...style, setProperty(key, value) { this[key] = value; } },
            classList: {
                add: (...names) => names.forEach(name => classes.add(name)),
                toggle: (name, active) => active ? classes.add(name) : classes.delete(name),
            },
            setAttribute(name, value) { this.attributes[name] = value; },
            append(...children) { this.children.push(...children); },
        };
    },
};
