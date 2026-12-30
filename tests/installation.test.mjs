import assert from 'node:assert/strict';
import test from 'node:test';
import { Packages } from '../runtime/packages.js';
import { installation } from '../runtime/providers.js';
import { svgDocument } from './support/svg-document.mjs';

globalThis.document = svgDocument;

/** Read the actual command displayed by the interactive package builder. */
function command(family, chosen = []) {
    const builder = svgDocument.createElement('div');
    builder.contains = () => false;
    const section = new Packages({ querySelector: () => builder });
    section.view = {
        model: { families: [{ badges: [], lines: [], name: 'Example', ...family }] },
        color: () => 'blue',
        artwork: () => svgDocument.createElement('svg'),
    };
    section.chosen = new Set(chosen);

    section.drawBuilder();

    return builder.children.at(-1);
}

const core = { name: 'Core', label: 'Example.Core', version: '10.0.0', versions: [] };

test('an explicit target never inherits a package version without release line evidence', () => {
    const family = { provider: 'nuget', packages: [core], lines: [{ frameworks: [11] }, { frameworks: [10] }] };

    const box = command(family);

    assert.equal(box.children.at(-1).dataset.copy, '');
    assert.equal(box.children.at(-1).attributes.disabled, '');
    assert.match(box.textContent, /Example.Core: no published version for \.NET 11/);
});

test('a family without a release policy still offers the published NuGet version', () => {
    const family = { provider: 'nuget', packages: [core] };

    const box = command(family);

    assert.equal(box.children.at(-1).dataset.copy, 'dotnet add package Example.Core --version 10.0.0');
});

test('a shared line matches either target and a NuGet badge preserves the published spelling', () => {
    const versions = [{ frameworks: [10, 11], version: '2.0.0', target: '.NET 10 / 11' }];
    const family = {
        provider: 'nuget', packages: [{ ...core, versions }], lines: [{ frameworks: [10, 11] }],
        badges: [{ package: 'example.core', label: 'Core' }],
    };

    const box = command(family);

    assert.equal(box.children.at(-1).dataset.copy, 'dotnet add package Example.Core --version 2.0.0');
});

test('selecting one Go module does not add a different path that differs only in case', () => {
    const packages = ['example.org/Lib', 'example.org/lib'].map(label => ({
        name: label, label, versions: [{ target: 'latest', version: 'v1.0.0', frameworks: [] }],
    }));

    const box = command({ provider: 'go-modules', packages }, ['example.org/lib']);

    assert.equal(box.children.at(-1).dataset.copy, 'go get example.org/lib@v1.0.0');
});

const pin = 'sha256:' + 'ab'.repeat(32);

for (const [provider, prefix] of [['ghcr', 'ghcr.io/'], ['docker-hub', '']]) {
    test(`${provider} selects image digests by @ and tags by colon`, () => {
        const list = [['example/demo', pin], ['example/lib', '_stable-2.0']];

        const { lines } = installation(provider, list);

        assert.deepEqual(lines, [
            `docker pull ${prefix}example/demo@${pin}`,
            `docker pull ${prefix}example/lib:_stable-2.0`,
        ]);
    });

    test(`${provider} rejects malformed digests and non-tag coordinates`, () => {
        const versions = [pin.slice(1), pin.slice(0, -1), pin + '0', pin.toUpperCase(), pin + ';', 'tag/path', null];

        const { lines } = installation(provider, versions.map(version => ['example/demo', version]));

        assert.deepEqual(lines, []);
    });
}

test('digest syntax does not widen the accepted versions of other providers', () => {
    const list = [['example', pin]];

    const { lines } = installation('npm', list);

    assert.deepEqual(lines, []);
});
