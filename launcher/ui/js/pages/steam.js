// OMSI 2 from the player's own Steam account: a QR code for the Steam app (on a phone, which
// cannot scan its own screen, the account's name and password), the DLC on the account, then the download into a folder that becomes the OMSI 2 folder (`omsi-steam`).

import { html, useEffect, useState } from '../../vendor/preact-htm.js';
import { S, set, toast } from '../store.js';
import { t, language } from '../i18n.js';
import { call, onPhone } from '../api.js';
import { Button, Card, Field, Input, Notice, Select, Spinner, Toggle } from '../ui.js';
import { loadContent } from '../data.js';

const LANGUAGES = [
  ['english', 'English'],
  ['german', 'Deutsch'],
  ['french', 'Français'],
  ['polish', 'Polski'],
  ['hungarian', 'Magyar'],
];
const FROM_ISO = { de: 'german', fr: 'french', pl: 'polish', hu: 'hungarian' };

const gb = (b) => `${(b / 1e9).toFixed(b >= 1e10 ? 0 : 1)} GB`;
const sizeIn = (sizes, lang) => (sizes?.[''] || 0) + (sizes?.[lang] || 0);

// Read availability once. A suspended integration never mounts the login/download
// component, so it cannot poll, load a saved account's library or display a QR code.
export function SteamCard() {
  const [status, setStatus] = useState(null);
  useEffect(() => {
    let live = true;
    call('steam_status')
      .then((s) => { if (live) setStatus(s); })
      .catch((e) => { if (live) setStatus({ available: false, disabled_reason: e.message }); });
    return () => { live = false; };
  }, []);
  if (!status) return null;
  if (status.available !== true) {
    return html`<${Card} title="OMSI 2 from Steam"><${Notice} kind="warn">${t(status.disabled_reason || "Steam content downloads are temporarily disabled pending Valve authorization. Import an existing legitimate OMSI 2 installation instead.")}</${Notice}></${Card}>`;
  }
  return html`<${ActiveSteamCard} />`;
}

function ActiveSteamCard() {
  const [st, setSt] = useState(null);
  const [lib, setLib] = useState(null);
  const [libError, setLibError] = useState('');
  const [lang, setLang] = useState(FROM_ISO[language()] || 'english');
  const [dlc, setDlc] = useState(null);
  const [folder, setFolder] = useState('');
  const [name, setName] = useState('');
  const [password, setPassword] = useState('');

  // the status twice a second while something runs, every few seconds otherwise
  useEffect(() => {
    let live = true;
    let timer;
    const tick = async () => {
      const s = await call('steam_status').catch(() => null);
      if (!live) return;
      if (s) setSt(s);
      const busy = s && (s.login === 'waiting' || s.login === 'scanned' || ['preparing', 'downloading'].includes(s.download?.state));
      timer = setTimeout(tick, busy ? 500 : 3000);
    };
    tick();
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, []);

  // what the account has, once signed in
  useEffect(() => {
    if (!st?.account || lib) return;
    setLibError('');
    call('steam_library')
      .then((l) => {
        setLib(l);
        if (l.owned) setDlc(l.dlc.filter((d) => d.owned).map((d) => d.app));
      })
      .catch((e) => setLibError(t(e.message)));
  }, [st?.account]);

  // a finished download is the OMSI 2 folder now
  const dl = st?.download;
  const [seen, setSeen] = useState('');
  useEffect(() => {
    if (dl?.state === 'done' && seen !== dl.folder) {
      setSeen(dl.folder);
      toast(t('OMSI 2 was downloaded from Steam.'), 'ok');
      call('bootstrap')
        .then((b) => {
          set({ boot: { ...S.boot, root: b.root, root_error: b.root_error }, config: b.config ?? S.config });
          loadContent();
        })
        .catch(() => {});
    }
  }, [dl?.state]);

  if (!st) return null;
  const signIn = () => call('steam_login').then(setSt).catch((e) => toast(t(e.message), 'error'));
  const signInHere = (e) => {
    e.preventDefault();
    call('steam_login_password', { name, password }).then(setSt).catch((e) => toast(t(e.message), 'error'));
    setPassword('');
  };
  const logout = async () => {
    setSt(await call('steam_logout'));
    setLib(null);
    setDlc(null);
  };
  const running = dl && ['preparing', 'downloading'].includes(dl.state);
  const chosen = dlc || [];
  const total = lib?.owned ? sizeIn(lib.base, lang) + lib.dlc.filter((d) => chosen.includes(d.app)).reduce((a, d) => a + sizeIn(d.size, lang), 0) : 0;
  const start = () =>
    call('steam_download', { folder, language: lang, dlc: chosen })
      .then(setSt)
      .catch((e) => toast(t(e.message), 'error'));
  const browse = async () => {
    const p = await call('pick_folder', { title: t('Choose where OMSI 2 goes') }).catch(() => null);
    if (p) setFolder(p);
  };

  let body;
  const qr = html`<div style="width:220px;height:220px;background:#fff;border-radius:8px;padding:6px;display:grid;place-items:center">
    ${st.qr ? html`<div style="width:100%;height:100%" dangerouslySetInnerHTML=${{ __html: st.qr }} />` : html`<${Spinner} />`}
  </div>`;
  const scan = html`<div>${t('Open the Steam app on your phone, tap the Steam Guard button, then on the QR code button, and point it at this code. The code changes now and then; the one shown is always the right one.')}</div>`;
  const cancel = html`<div><${Button} small label="Cancel" onClick=${() => call('steam_login_cancel').then(setSt)} /></div>`;
  if ((st.login === 'waiting' || st.login === 'scanned') && st.guard) {
    body = html`<div class="stack"><${Guard} st=${st} setSt=${setSt} />${cancel}</div>`;
  } else if (st.login === 'waiting' || st.login === 'scanned') {
    body = html`<div class=${onPhone ? 'stack' : 'row'} style="align-items:flex-start;gap:20px">
      ${qr}
      <div class="stack grow">
        ${st.login === 'scanned' ? html`<${Notice} icon="check">${t('Scanned. Approve the sign-in in the Steam app.')}</${Notice}>` : scan}
        ${cancel}
      </div>
    </div>`;
  } else if (!st.account && onPhone) {
    body = html`<div class="stack">
      <div>${t('Sign in with your Steam account: the OMSI 2 and the DLC on it are downloaded from Steam into a folder of their own. Your password goes to Steam only and is not kept.')}</div>
      ${st.login === 'failed' && html`<${Notice} kind="danger">${t(st.login_error)}</${Notice}>`}
      <form class="stack" style="gap:10px" onSubmit=${signInHere}>
        <${Field} label="Steam account name (not your e-mail address)"><${Input} value=${name} onInput=${setName} autocomplete="username" autocapitalize="none" /></${Field}>
        <${Field} label="Password"><${Input} type="password" value=${password} onInput=${setPassword} autocomplete="current-password" /></${Field}>
        <div><${Button} type="submit" kind="primary" icon="download" label="Sign in to Steam" disabled=${!name.trim() || !password} /></div>
      </form>
      <div><${Button} small label="Scan a QR code from another phone instead" onClick=${signIn} /></div>
    </div>`;
  } else if (!st.account) {
    body = html`<div class="stack">
      <div>${t('Sign in with the Steam app on your phone: the OMSI 2 and the DLC on your account are downloaded from Steam into a folder of their own. No password is typed into openOMSI.')}</div>
      ${st.login === 'failed' && html`<${Notice} kind="danger">${st.login_error}</${Notice}>`}
      <div><${Button} kind="primary" icon="download" label="Sign in with a QR code" onClick=${signIn} /></div>
    </div>`;
  } else {
    body = html`<div class="stack">
      <div class="row"><div class="grow">${t('Signed in to Steam as {name}.', { name: st.account })}</div><${Button} small label="Sign out" onClick=${logout} disabled=${running} /></div>
      ${libError && html`<${Notice} kind="danger">${libError}</${Notice}>`}
      ${!lib && !libError && html`<div class="row"><${Spinner} /> ${t('Reading the account…')}</div>`}
      ${lib && !lib.owned && html`<${Notice} kind="warn">${t('This Steam account does not own OMSI 2.')}</${Notice}>`}
      ${lib?.owned &&
      html`
        <${Field} label="Language">
          <${Select} raw value=${lang} options=${LANGUAGES.filter(([l]) => lib.languages.includes(l))} onChange=${setLang} disabled=${running} />
        </${Field}>
        <${Field} label="What to download">
          <div class="stack" style="gap:6px">
            <${Toggle} checked disabled label=${`OMSI 2 - ${gb(sizeIn(lib.base, lang))}`} />
            ${lib.dlc
              .filter((d) => d.owned)
              .map(
                (d) => html`<${Toggle}
                  checked=${chosen.includes(d.app)}
                  disabled=${running}
                  label=${`${d.name.replace(/^OMSI 2 Add-?on /i, '')} - ${gb(sizeIn(d.size, lang))}`}
                  onChange=${(on) => setDlc(on ? [...chosen, d.app] : chosen.filter((a) => a !== d.app))}
                />`,
              )}
          </div>
        </${Field}>
        <${Field} label="Folder" help="It becomes the OMSI 2 folder once the download is done. A download that was stopped goes on where it was.">
          <div class="row"><div class="grow"><${Input} value=${folder} placeholder=${st.default_folder} onInput=${setFolder} /></div>${!onPhone && html`<${Button} icon="folder" label="Browse…" onClick=${browse} disabled=${running} />`}</div>
        </${Field}>
        ${dl && html`<${DownloadState} dl=${dl} />`}
        <div class="row">
          ${running
            ? html`<${Button} label="Stop" onClick=${() => call('steam_cancel').then(setSt)} />`
            : html`<${Button} kind="primary" icon="download" label=${t('Download {size}', { size: gb(total) })} onClick=${start} />`}
        </div>
      `}
    </div>`;
  }
  return html`<${Card} title="OMSI 2 from Steam" hint="Your own copy, from your Steam account">${body}</${Card}>`;
}

// What Steam Guard asks once Steam has taken the password.
function Guard({ st, setSt }) {
  const [code, setCode] = useState('');
  const asks = (way) => st.guard.includes(way);
  const send = (e) => {
    e.preventDefault();
    call('steam_login_code', { code }).then(setSt).catch((e) => toast(t(e.message), 'error'));
    setCode('');
  };
  return html`${!st.guard.length && html`<${Spinner} />`}
    ${asks('app') && html`<${Notice}>${t('Open the Steam app and approve the sign-in, then come back here.')}</${Notice}>`}
    ${asks('email_link') && html`<${Notice}>${t('Open the link in the e-mail from Steam, then come back here.')}</${Notice}>`}
    ${(asks('app_code') || asks('email_code')) &&
    html`<form class="stack" style="gap:10px" onSubmit=${send}>
      <div>${t(asks('app_code') ? 'Type the code from the Steam app (Steam Guard) here.' : 'Steam sent you a code by e-mail. Type it here.')}</div>
      ${st.wrong_code && html`<${Notice} kind="danger">${t('This code is not right. Try again.')}</${Notice}>`}
      <${Input} value=${code} placeholder="Steam Guard code" onInput=${setCode} autocomplete="one-time-code" autocapitalize="characters" />
      <div><${Button} type="submit" kind=${asks('app') ? undefined : 'primary'} label="Continue" disabled=${!code.trim()} /></div>
    </form>`}`;
}

function DownloadState({ dl }) {
  const pct = dl.total ? (dl.done * 100) / dl.total : 0;
  if (dl.state === 'preparing') return html`<div class="row"><${Spinner} /> ${t('Getting the file lists from Steam…')}</div>`;
  if (dl.state === 'downloading') {
    const left = dl.rate > 0 ? (dl.total - dl.done) / Math.max(1, dl.done / dl.seconds) : 0;
    return html`<div class="stack" style="gap:6px">
      <div class="progress"><div style=${`width:${pct.toFixed(1)}%`}></div></div>
      <div class="hint">${gb(dl.done)} / ${gb(dl.total)} · ${(dl.rate / 1e6).toFixed(1)} MB/s${left > 0 && dl.done > 0 ? ` · ${t('{n} min left', { n: Math.max(1, Math.round(left / 60)) })}` : ''}</div>
    </div>`;
  }
  if (dl.state === 'done') return html`<${Notice} icon="check">${t('Downloaded into {folder}.', { folder: dl.folder })}</${Notice}>`;
  if (dl.state === 'cancelled') return html`<${Notice}>${t('Stopped. Downloading again goes on where it was.')}</${Notice}>`;
  if (dl.state === 'failed') return html`<${Notice} kind="danger">${dl.message}</${Notice}>`;
  return null;
}
