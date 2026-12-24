import { test } from "node:test";
import assert from "node:assert/strict";
import { readNetwork } from "./dist/network.js";

function entry(url, status, type) {
  return { pageref:"page", request: { url, method:"GET" }, response:{ status }, _resourceType:type };
}

test("show successful responses and cache checks without credentials or queries", () => {
  const entries = [
    entry("https://example.org/", 200, "document"),
    entry("https://me:password@cdn.example.org/path.css?private#hash", 304, "stylesheet"),
    entry("https://example.org/blocked", 0, "script"),
    entry("https://example.org/error", 404, "image"),
    entry("data:text/plain,sensitive", 200, "document"),
  ];
  const rows = readNetwork(JSON.stringify({ log: { entries } }));
  assert.equal(rows.length, 2);
  assert.deepEqual(rows[1], {site:"https://example.org", source:"https://cdn.example.org",
    directive:null, count:1, file:{ status:304, path:"/path.css", type:"Styles" }});
});

test("do not infer the site from a third-party source", () => {
  const entries = [entry("https://cdn.example.com/image",200,"image")];
  assert.equal(readNetwork(JSON.stringify({ log: { entries } }))[0].site, "Unknown page");
});
