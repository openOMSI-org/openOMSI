import { test } from "node:test";
import assert from "node:assert/strict";
import { safeHtml } from "./github.mjs";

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
