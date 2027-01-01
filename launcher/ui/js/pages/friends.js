// The friends list (`omsi-launcher-api`'s friends.rs, `services/friends`).

import { html, useEffect, useState } from '../../vendor/preact-htm.js';
import { S, set, toast, useStore } from '../store.js';
import { t } from '../i18n.js';
import { call } from '../api.js';
import { Icon } from '../icons.js';
import { Button, Card, Empty, Field, Input, Notice, PageHead, Spinner, Tag, Toggle, useConfirm } from '../ui.js';
import { mapName } from '../data.js';
import { selectSession } from './session-selection.js';

const PRIVACY_URL = 'https://openomsi.org/privacy/';
const dashed = (code) => code.replace(/^(.{4})(.{4})$/, '$1-$2');
const failed = (e) => toast(t(e.message), 'error');

function keep(friends) {
  const before = S.friends;
  if (JSON.stringify(friends) !== JSON.stringify(before)) set({ friends });
  if (before && friends.refused > before.refused) toast(friends.why, 'error');
}

const act = (cmd, args) => call('friends_' + cmd, args).then(keep, failed);
const say = (message) => act('say', { message });

/** Keeps `S.friends` as the launcher knows it. A player who never signed in costs one look. */
export function watchFriends() {
  const look = () => call('friends_status').then(keep).catch(() => {});
  look();
  setInterval(() => (['friends', 'profile'].includes(S.page) || S.friends?.signed_in) && look(), 2000);
}

/** Those first who can be joined, then who drives, who is there, and the others by name. */
export function sorted(friends) {
  const rank = (f) => (!f.online ? 3 : f.online.join ? 0 : f.online.playing ? 1 : 2);
  return [...friends].sort((a, b) => rank(a) - rank(b) || a.name.localeCompare(b.name));
}

async function join(friend) {
  const code = friend.online.join;
  try {
    const host = await call('server_query', { address: code });
    if (host.max_players > 0 && host.players >= host.max_players) return toast(t('the session is full ({} players)', [host.players]), 'error');
    selectSession({ lan_addr: code, lan_ws_fallback: null }, host);
  } catch (e) {
    failed(e);
  }
}

export function FriendsPage() {
  const { friends: st } = useStore();
  useEffect(() => { if (S.friends?.signed_in && !S.friends.connected) act('retry'); }, []);
  return html`<div class="stack">
    <${PageHead} title="Friends" text="See who is online and join their session with one click." />
    ${!st ? html`<div class="row muted"><${Spinner} /></div>` : !st.signed_in ? html`<${SignIn} st=${st} />` : !st.list ? html`<${Card}><div class="stack">
        ${st.lost ? html`<${Offline} />` : html`<div class="row muted"><${Spinner} />${t('Connecting to the friends service...')}</div>`}
        <div><${Button} small kind="ghost" label="Sign out" onClick=${() => act('sign_out')} /></div>
      </div></${Card}>` : html`<${List} st=${st} />`}
  </div>`;
}

/** On the Profile: the sign-in, or one quiet line under the driver once it is done. */
export function SteamSignIn() {
  const { friends: st } = useStore();
  return st && !st.signed_in && html`<${SignIn} st=${st} />`;
}

export function SteamLine() {
  const { friends: st } = useStore();
  return st?.signed_in && html`<div class="row muted small" style="margin-top:12px">
    <${Icon} name="steam" size=${16} /><span>${st.list?.me.name || 'Steam'}</span>
    <${Button} small kind="ghost" label="Sign out" onClick=${() => act('sign_out')} />
  </div>`;
}

function SignIn({ st }) {
  const s = useStore();
  const [name, setName] = useState(s.config?.profile || '');
  const begin = (e) => {
    e.preventDefault();
    act('sign_in', { name: name.trim() });
  };
  if (st.waiting) {
    return html`<${Card} title="Sign in through Steam"><div class="stack">
      <div class="row"><${Spinner} />${t('Sign in on the Steam page that opened in your browser.')}</div>
      <div class="row">
        <${Button} small icon="external" label="Open the page again" onClick=${() => call('open_url', { url: st.waiting }).catch(failed)} />
        <${Button} small kind="ghost" label="Cancel" onClick=${() => act('cancel')} />
      </div>
    </div></${Card}>`;
  }
  return html`<${Card} title="Sign in through Steam"><form class="stack" onSubmit=${begin}>
    <div>${t("Your password is typed on Steam's own page. openOMSI only learns which Steam account is yours, and your friends never see it.")}</div>
    <div class="muted small">${t('OMSI 2 from a box or another shop was activated on Steam too: sign in with that Steam account.')}</div>
    ${st.error && html`<${Notice} kind="danger">${st.error}</${Notice}>`}
    <${Field} label="Name your friends see"><${Input} value=${name} maxlength="32" onInput=${setName} /></${Field}>
    <div class="row">
      <${Button} type="submit" kind="primary" icon="steam" label="Sign in through Steam" disabled=${!name.trim()} />
      <${Button} kind="ghost" label="Privacy" onClick=${() => call('open_url', { url: PRIVACY_URL }).catch(failed)} />
    </div>
    <div class="muted small">${t('Session codes and servers work without signing in.')}</div>
  </form></${Card}>`;
}

const Offline = () => html`<${Notice} kind="warn">${t('No connection to the friends service. It is tried again by itself.')}</${Notice}>`;

const Badge = () => html`<${Tag} kind="ok" title=${t('Steam confirmed that this player owns OMSI 2.')}>${t('Owns OMSI 2')}</${Tag}>`;

function Person({ p, note, dot, children }) {
  return html`<div class="list-item" key=${p.id}>
    <span class="avatar">${(p.name[0] || '?').toUpperCase()}</span>
    <div class="grow" style="min-width:0">
      <div class="title">${dot && html`<span class=${'dot' + (p.online ? ' ok' : '')}></span> `}${p.name} ${p.owns && html`<${Badge} />`}</div>
      ${note && html`<div class="sub">${note}</div>`}
    </div>
    ${children}
  </div>`;
}

function List({ st }) {
  const [code, setCode] = useState('');
  const [name, setName] = useState(null);
  const [ask, confirm] = useConfirm();
  const { me, friends, asks, asked, blocked } = st.list;
  const add = (e) => {
    e.preventDefault();
    say({ do: 'ask', code });
    setCode('');
  };
  const rename = (e) => {
    e.preventDefault();
    say({ do: 'name', name });
    setName(null);
  };
  const sure = async (title, text, yes, then) => (await ask({ title, text, yes, danger: true })) && then();
  const remove = (p) => sure(t('Remove {name} from your friends?', { name: p.name }), 'You also disappear from their list.', 'Remove', () => say({ do: 'remove', id: p.id }));
  const block = (p) => sure(t('Block {name}?', { name: p.name }), 'They no longer see you and cannot send you requests. They are not told.', 'Block', () => say({ do: 'block', id: p.id }));
  const renew = () => sure('Get a new friend code?', 'The old code stops working. Your friends stay.', 'New code', () => say({ do: 'code' }));
  const erase = () => sure('Delete your account?', 'Your friends list is erased from the service at once. This cannot be undone.', 'Delete account', () => act('delete'));
  const doing = (o) => (!o ? t('Offline') : !o.playing ? t('Online') : o.map ? t('Driving on {map}', { map: mapName(`maps/${o.map}/global.cfg`) }) : t('Driving'));
  const people = (list, row) => html`<div class="list" style="margin:0 -8px">${list.map(row)}</div>`;
  return html`<div class="stack">
    ${!st.connected && html`<${Offline} />`}
    ${asks.length > 0 && html`<${Card} title="Friend requests">${people(asks, (p) => html`<${Person} p=${p}>
      <${Button} small kind="primary" icon="check" label="Accept" onClick=${() => say({ do: 'accept', id: p.id })} />
      <${Button} small label="Decline" onClick=${() => say({ do: 'remove', id: p.id })} />
      <${Button} small kind="ghost" label="Block" onClick=${() => block(p)} />
    </${Person}>`)}</${Card}>`}
    <${Card} title="Friends">
      ${friends.length === 0 ? html`<${Empty} icon="users" text="Nobody here yet. Give your friend code to a friend, or type theirs." />` : people(sorted(friends), (p) => html`<${Person} p=${p} dot note=${doing(p.online)}>
        ${p.online?.join && html`<${Button} small kind="primary" icon="play" label="Join" onClick=${() => join(p)} />`}
        <${Button} small kind="ghost" icon="trash" title="Remove" onClick=${() => remove(p)} />
        <${Button} small kind="ghost" label="Block" onClick=${() => block(p)} />
      </${Person}>`)}
    </${Card}>
    <${Card} title="Add a friend"><div class="stack">
      <div class="row wrap"><span class="muted">${t('Your friend code')}</span><b class="selectable" style="font-size:18px">${dashed(me.code)}</b>
        <${Button} small icon="copy" label="Copy code" onClick=${() => navigator.clipboard.writeText(dashed(me.code)).then(() => toast(t('Copied'), 'ok'), failed)} />
        <${Button} small kind="ghost" label="New code" onClick=${renew} /></div>
      <form class="row" onSubmit=${add}>
        <div class="grow"><${Input} value=${code} placeholder="Your friend's code" maxlength="12" autocapitalize="characters" aria-label=${t("Your friend's code")} onInput=${setCode} /></div>
        <${Button} type="submit" kind="primary" icon="plus" label="Send a request" disabled=${!code.trim() || !st.connected} />
      </form>
      ${asked.length > 0 && people(asked, (p) => html`<${Person} p=${p} note=${t('Waiting for an answer')}><${Button} small label="Cancel" onClick=${() => say({ do: 'remove', id: p.id })} /></${Person}>`)}
    </div></${Card}>
    <${Card} title="Your account"><div class="stack">
      ${name == null
        ? html`<div class="row"><b>${me.name}</b>${me.owns && html`<${Badge} />`}<${Button} small kind="ghost" label="Rename" onClick=${() => setName(me.name)} /></div>`
        : html`<form class="row" onSubmit=${rename}><div class="grow"><${Input} value=${name} maxlength="32" aria-label=${t('Name your friends see')} onInput=${setName} /></div>
            <${Button} type="submit" kind="primary" label="Save" disabled=${!name.trim()} /><${Button} label="Cancel" onClick=${() => setName(null)} /></form>`}
      ${!me.owns && html`<div class="row"><div class="grow muted small">${st.unproven || t('Show your friends that you own OMSI 2: Steam confirms it.')}</div>
        ${st.checking ? html`<div class="row muted small"><${Spinner} />${t('Checking…')}</div>` : html`<${Button} small label="Check my copy" onClick=${() => act('verify')} />`}</div>`}
      <${Toggle} checked=${st.join} label="Friends can join the sessions I host" help="They see a Join button, without needing the code. An ordinary session leads them to your internet address, one in streamer mode does not." onChange=${(on) => act('join', { on })} />
      ${blocked.length > 0 && html`<${Field} label="Blocked players">${people(blocked, (p) => html`<${Person} p=${p}><${Button} small label="Unblock" onClick=${() => say({ do: 'remove', id: p.id })} /></${Person}>`)}</${Field}>`}
      <div class="row"><${Button} small label="Sign out" onClick=${() => act('sign_out')} /><${Button} small kind="danger" label="Delete account" onClick=${erase} /></div>
    </div></${Card}>
    ${confirm}
  </div>`;
}
