import { test } from "node:test";
import assert from "node:assert/strict";
import { discussion, safeHtml } from "./github.mjs";

test("keeps the images of the notes", () => {
  assert.equal(
    safeHtml('<img width="1600" alt="What\'s new" src="https://github.com/user-attachments/assets/x" />'),
    '<img width="1600" alt="What\'s new" src="https://github.com/user-attachments/assets/x">',
  );
});

test("drops scripts, handlers and odd URLs", () => {
  for (const bad of [
    "<script>alert(1)</script>",
    "<scr<script>ipt>alert(1)</script>",
    '<img src=x onerror="alert(1)">',
    "<img src='javascript:alert(1)'>",
    '<img alt=\'a" onerror="alert(1)\' src="https://a">',
    '<a href="javascript:alert(1)">x</a>',
    "<!--> <script>alert(1)</script> --!>",
    "<iframe src=https://a>",
  ]) {
    const out = safeHtml(bad);
    assert.doesNotMatch(out, /<(script|iframe|a)\b|\son\w+\s*=\s*["'\w]|src="(?!https:)/i, `${bad} -> ${out}`);
  }
});

test("an issue's discussion is written only when every comment is there", () => {
  const gh = { comments: { 1: [{ body: "a" }], 2: [{ body: "b" }] } };
  assert.deepEqual(discussion(gh, { number: 1, comments: 1, body: "" }), [{ body: "a" }]);
  assert.equal(discussion(gh, { number: 2, comments: 3, body: "" }), null);
  assert.deepEqual(discussion(gh, { number: 3, comments: 0, body: "x" }), []);
  assert.equal(discussion(gh, { number: 3, comments: 0 }), null); // (a cached copy from before the texts were kept)
  assert.equal(discussion({}, { number: 1, comments: 1, body: "" }), null);
});
