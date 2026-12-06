// The languages of the verified servers, each with the flag shown next to it. The flags are drawn at
// 3:2 and simplified to what still reads at 20 px; one thin inner line keeps white and light
// fields apart from the page.

const flag = (inner, box = "0 0 30 20") =>
  `<svg class="flag" viewBox="${box}" width="21" height="14" aria-hidden="true">${inner}<rect x=".25" y=".25" width="29.5" height="19.5" fill="none" stroke="#000" stroke-opacity=".14" stroke-width=".5"/></svg>`;

const stripes = (...colors) => colors.map((c, i) =>
  `<rect y="${(20 / colors.length) * i}" width="30" height="${20 / colors.length}" fill="${c}"/>`).join("");

const FLAGS = {
  // United Kingdom, cropped from 2:1 like the flag is when it is shown at 3:2
  gb: flag(`<svg x="0" y="0" width="30" height="20" viewBox="0 0 60 30" preserveAspectRatio="xMidYMid slice">
    <rect width="60" height="30" fill="#012169"/>
    <path d="M0 0 60 30M60 0 0 30" stroke="#fff" stroke-width="6"/>
    <path d="M0 0 60 30M60 0 0 30" stroke="#C8102E" stroke-width="2"/>
    <path d="M30 0v30M0 15h60" stroke="#fff" stroke-width="10"/>
    <path d="M30 0v30M0 15h60" stroke="#C8102E" stroke-width="6"/></svg>`),
  de: flag(stripes("#000", "#DD0000", "#FFCE00")),
  ru: flag(stripes("#fff", "#0039A6", "#D52B1E")),
  ua: flag(stripes("#0057B7", "#FFD700")),
  // Belarus: red over green, the white band at the hoist with its red pattern
  by: flag(`<rect width="30" height="20" fill="#C8313E"/><rect y="13.33" width="30" height="6.67" fill="#4AA657"/>
    <rect width="3.6" height="20" fill="#fff"/>
    <path d="M1.8 .9 3 2.5 1.8 4.1.6 2.5ZM1.8 5.9 3 7.5 1.8 9.1.6 7.5ZM1.8 10.9 3 12.5 1.8 14.1.6 12.5ZM1.8 15.9 3 17.5 1.8 19.1.6 17.5Z" fill="#C8313E"/>`),
  // Kazakhstan: the sun with its rays and the eagle under it, the pattern at the hoist
  kz: flag(`<rect width="30" height="20" fill="#00AFCA"/>
    <circle cx="16.5" cy="8.4" r="3" fill="#FEC50C"/>
    <circle cx="16.5" cy="8.4" r="4.4" fill="none" stroke="#FEC50C" stroke-width="1.1" stroke-dasharray=".75 .63"/>
    <path d="M10.5 14.1c2.4-.2 4.3-.9 6-1.9 1.7 1 3.6 1.7 6 1.9-2 .9-4 1.2-6 .6-2 .6-4 .3-6-.6Z" fill="#FEC50C"/>
    <path d="M2.4 1v18" stroke="#FEC50C" stroke-width="1.3" stroke-dasharray="1.1 .7"/>`),
  // Brazil, without the stars and the motto, which are lost at this size
  br: flag(`<rect width="30" height="20" fill="#009C3B"/>
    <path d="M15 2.2 27.6 10 15 17.8 2.4 10Z" fill="#FFDF00"/>
    <circle cx="15" cy="10" r="4.4" fill="#002776"/>
    <path d="M10.7 9.1c3-.7 6-.2 8.6 1.6" fill="none" stroke="#fff" stroke-width=".8"/>`),
};

// code: the English name, and the flag of the country the servers speak it from
export const LANGUAGES = {
  en: { name: "English", flag: FLAGS.gb },
  de: { name: "German", flag: FLAGS.de },
  ru: { name: "Russian", flag: FLAGS.ru },
  uk: { name: "Ukrainian", flag: FLAGS.ua },
  be: { name: "Belarusian", flag: FLAGS.by },
  kk: { name: "Kazakh", flag: FLAGS.kz },
  pt: { name: "Portuguese", flag: FLAGS.br },
};
