/*
 * This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
 * If a copy of the MPL was not distributed with this file, You can obtain one at
 * https://mozilla.org/MPL/2.0/.
 */

/** Native registry names. */
export const PROVIDER_LABELS = {
    nuget: 'NuGet', npm: 'npm', 'crates-io': 'crates.io', pypi: 'PyPI', 'go-modules': 'Go modules',
    packagist: 'Packagist', hex: 'Hex', opam: 'opam', luarocks: 'LuaRocks', 'maven-central': 'Maven Central',
    'github-releases': 'GitHub Releases', ghcr: 'GitHub Container Registry', 'docker-hub': 'Docker Hub',
    'vscode-marketplace': 'VS Code Marketplace', 'open-vsx': 'Open VSX', homebrew: 'Homebrew',
    winget: 'WinGet', 'mcp-registry': 'MCP Registry',
};

const UNITS = {
    'go-modules': ['module', 'modules'], 'github-releases': ['release', 'releases'], ghcr: ['image', 'images'],
    'docker-hub': ['image', 'images'], 'vscode-marketplace': ['extension', 'extensions'],
    'open-vsx': ['extension', 'extensions'], 'mcp-registry': ['server', 'servers'],
};

/** Name what a provider lists, for one or for several. */
export function unitName(provider, count) {
    return (UNITS[provider] ?? ['package', 'packages'])[count === 1 ? 0 : 1];
}

/** Name the entries of one provider together with their source. */
export function sourceUnit(provider, count) {
    const source = { 'github-releases': 'GitHub', 'go-modules': 'Go' }[provider] ?? PROVIDER_LABELS[provider];

    return `${source} ${unitName(provider, count)}`;
}

/** Count the entries of one provider in words. */
export const countUnits = (provider, count) => `${count.toLocaleString('en-US')} ${sourceUnit(provider, count)}`;

/** Commands are pasted into a shell. Anything beyond these characters yields no command at all. */
const NAME = /^@?[A-Za-z0-9_][A-Za-z0-9._~+@/:-]*$/;
const VERSION = /^[A-Za-z0-9_][A-Za-z0-9._~+/-]*$/;

const one = write => list => list.map(([name, version]) => write(name, version));
const joined = (command, write) => list =>
    [`${command} ${list.map(([name, version]) => write(name, version)).join(' ')}`];

/** One entry per provider with a documented installation; SOURCES.md lists the references. */
const COMMANDS = {
    nuget: one((name, version) => `dotnet add package ${name} --version ${version}`),
    npm: joined('npm install', (name, version) => `${name}@${version}`),
    'crates-io': joined('cargo add', (name, version) => `${name}@${version}`),
    pypi: joined('python -m pip install', (name, version) => `${name}==${version}`),
    'go-modules': joined('go get', (name, version) => `${name}@${version}`),
    packagist: joined('composer require', (name, version) => `${name}:${version}`),
    opam: joined('opam install', (name, version) => `${name}.${version}`),
    luarocks: one((name, version) => `luarocks install ${name} ${version}`),
    'github-releases': one((name, version) => `gh release download ${version} --repo ${name}`),
    ghcr: one((name, version) => `docker pull ghcr.io/${name}:${version}`),
    'docker-hub': one((name, version) => `docker pull ${name}:${version}`),
    'vscode-marketplace': one((name, version) => `code --install-extension ${name}@${version}`),
    homebrew: one(name => name.startsWith('cask/') ? `brew install --cask ${name.slice(5)}` :
        `brew install ${name.replace(/^formula\//, '')}`),
    winget: one((name, version) => `winget install --id ${name} --exact --version ${version}`),
};

/** Ecosystems that declare a dependency in a file instead of running a command. */
const DECLARATIONS = {
    hex: ['mix.exs', one((name, version) => `{:${name}, "~> ${version}"}`)],
    'maven-central': ['pom.xml', list => list.flatMap(([name, version]) => {
        const [group, artifact] = name.split(':');

        return ['<dependency>', `  <groupId>${group}</groupId>`, `  <artifactId>${artifact}</artifactId>`,
            `  <version>${version}</version>`, '</dependency>'];
    })],
};

/**
 * Write the documented installation of published versions.
 * @param {string} provider Registry key.
 * @param {string[][]} list Pairs of package name and version.
 * @returns {{lines: string[], file: string|null}} Shell commands, or lines for the named file.
 * Empty without a known way.
 */
export function installation(provider, list) {
    const safe = list.filter(([name, version]) => NAME.test(name) && VERSION.test(version ?? ''));
    if (!safe.length) return { lines: [], file: null };
    if (Object.hasOwn(COMMANDS, provider)) return { lines: COMMANDS[provider](safe), file: null };

    const [file, write] = DECLARATIONS[provider] ?? [null, () => []];

    return { lines: write(safe), file };
}
