/*
MIT License

Copyright (c) 2026 aolie454-png

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
*/
// Setvar Studio line icons (MIT, aolie454-png/Setvar-Studio).
import { html } from '../vendor/preact-htm.js';

const paths = {
  bus: 'M5 18V5Q5 3 8 3H16Q19 3 19 5V18H5ZM7 18V21M17 18V21M5 13H19M10 6H14M8 15.5H9M15 15.5H16M2 8V12M22 8V12',
  engine: 'M3 10H6L8 7H16L18 10V17H16L14 19H9L6 16H3ZM8 4H14M11 4V7M1 11V15M21 9V18M18 12H21M18 15H21',
  gear: 'M5 5V18M12 5V18M19 5V12H5M3 3H7M10 3H14M17 3H21M3 20H7M10 20H14',
  fuel: 'M3 21H15M5 21V4Q5 3 6 3H13Q14 3 14 4V21M5 10H14M14 14H16Q17 14 17 15V17A2 2 0 0 0 21 17V9L17 5M19 7L18 9L21 12',
  parts: 'M14 7A5 5 0 0 0 8 13L3 18A2 2 0 0 0 6 21L12 15A5 5 0 0 0 18 9L15 12L12 9L15 6ZM17 3H22M19.5 1V6',
  preset: 'M4 3H20V21H4ZM8 8H16M8 12H16M8 16H12',
  play: 'M6 4L19 12L6 20Z',
  down: 'M6 9L12 15L18 9',
  left: 'M15 6L9 12L15 18',
  right: 'M9 6L15 12L9 18',
  door: 'M4 21V3H20V21ZM12 3V21M7 7V13M17 7V13',
  light: 'M13 5C2 6 2 18 13 19Q16 12 13 5ZM17 8L22 6M17 13L22 11M17 18L22 16',
  moon: 'M20.8 14.1A9 9 0 0 1 9.9 3.2A9 9 0 1 0 20.8 14.1Z',
  focus: 'M8 3H3V8M16 3H21V8M3 16V21H8M21 16V21H16M16 12A4 4 0 1 1 8 12A4 4 0 1 1 16 12Z',
  pin: 'M21 12A9 9 0 1 1 3 12A9 9 0 1 1 21 12ZM14 12A2 2 0 1 1 10 12A2 2 0 1 1 14 12Z',
  home: 'M3 11L12 3L21 11M6 9V21H18V9M10 21V15H14V21',
  rotate: 'M3 10C6 5 21 7 21 12C21 17 7 19 3 14M3 10L4 5M3 10L8 11',
  mouse: 'M5 10A7 7 0 0 1 19 10V14A7 7 0 0 1 5 14ZM12 7V10',
  info: 'M21 12A9 9 0 1 1 3 12A9 9 0 1 1 21 12ZM12 11V16M12 7V7.5',
  search: 'M17 10A7 7 0 1 1 3 10A7 7 0 1 1 17 10ZM15 15L21 21',
  save: 'M4 3H16L21 8V21H4ZM8 3V9H15V3M9 21V14H16V21',
  undo: 'M4 5V11H10M4 11A8 8 0 1 1 6 18',
  check: 'M4 12L9 17L20 6',
  wheel: 'M22 12A10 10 0 1 1 2 12A10 10 0 1 1 22 12ZM18 12A6 6 0 1 1 6 12A6 6 0 1 1 18 12ZM6 12H18M12 6V18',
  display: 'M3 5H21V18H3ZM7 10H8M11 10H12M15 10H16M9 21H15',
  glass: 'M4 4H20V20H4ZM4 10H20M14 4V10M8 16L11 13',
  seat: 'M5 4Q5 2 7 3L9 4L10 13H19V16H7ZM9 17V21M17 17V21',
  close: 'M6 6L18 18M6 18L18 6',
  sync: 'M4 12A8 8 0 0 1 18.5 7.5M20 4V8H16M20 12A8 8 0 0 1 5.5 16.5M4 20V16H8',
  edit: 'M12 20H21M16.5 3.5A2.1 2.1 0 0 1 19.5 6.5L7 19L3 20L4 16Z',
};
export const icon = name => html`<svg viewBox="0 0 24 24" fill="none" stroke="currentColor"
  stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
  <path d=${paths[name]} />
</svg>`;
