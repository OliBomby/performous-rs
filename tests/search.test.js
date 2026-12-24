// Run with node --test tests/search.test.js. Capture the typeahead callbacks
// without requiring a browser or a running game.
const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

function searchTab() {
    let open, options;
    const requests = [];
    const $ = selector => ({
        typeahead(config) { options = config; },
        click(handler) { if (selector === "#search-tab") open = handler; },
        is() { return false; },
        keypress() {},
        on() {}
    });
    $.get = (_, callback) => requests.push(callback);
    const script = join(__dirname, "../data/themes/default/www/js/search.js");
    vm.runInNewContext(readFileSync(script, "utf8"), { $ });
    return {
        open() {
            open();
            return requests.shift();
        },
        lookup(query) {
            let result;
            options.source(query, hits => { result = Array.from(hits); });
            return result;
        }
    };
}

test("suggestions preserve prefix, exact-case and folded order and song identity", () => {
    const tab = searchTab();
    const songs = ["An ÉTÉ", "Un été", "Été", "Été", "Autumn"].map(name => ({ name }));
    tab.open()(songs);
    const hits = tab.lookup("été");
    assert.deepEqual(hits, [songs[2], songs[3], songs[1], songs[0]]);
    assert.equal(hits[1], songs[3]);
    assert.deepEqual(tab.lookup("winter"), []);
});

test("late prefixes outrank earlier substrings and stale responses cannot replace the catalog", () => {
    const tab = searchTab();
    const stale = tab.open();
    const prefixes = Array.from({ length: 20 }, (_, i) => ({ name: "Artist " + i }));
    const others = Array.from({ length: 20 }, (_, i) => ({ name: i + " artist" }));
    tab.open()(others.concat(prefixes));
    stale([{ name: "Another" }]);
    assert.deepEqual(tab.lookup("a"), prefixes.slice(0, 10));
});
