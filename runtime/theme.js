/*
 * This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
 * If a copy of the MPL was not distributed with this file, You can obtain one at
 * https://mozilla.org/MPL/2.0/.
 */

/** Select the color theme before the first paint. A module would run after it and flash the wrong one. */
(() => {
    let theme = null;

    try {
        theme = localStorage.getItem('sourcefield-theme');
    } catch {
        // Browsers can block storage. The system preference still applies.
    }

    if (theme !== 'dark' && theme !== 'light') {
        theme = matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark';
    }

    document.documentElement.dataset.theme = theme;
})();
