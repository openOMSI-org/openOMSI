import { html, useState, useEffect } from '../../vendor/preact-htm.js';
import { useStore, toast } from '../store.js';
import { t } from '../i18n.js';
import { call, onPhone } from '../api.js';
import { Icon } from '../icons.js';
import { Button, Field, Input, Select, Toggle, Segmented, Slider, useConfirm } from '../ui.js';
import { choose, realTime, realDate, weatherName, weatherOfItsOwn, loadWeathers } from '../data.js';
import { WeatherEditor, isCustomWeather, editableWeather } from './weather-editor.js';
import { SEASONS, PHASES, setSeason, localNow, TimeInput, DateInput, DatePicker, seasonOf, weatherFits, weatherFacts, weatherIcon } from './drive.js';

function WeatherTile({ on, icon, name, sub, title, onClick }) {
  return html`<button type="button" class=${'weather-tile' + (on ? ' on' : '')} aria-pressed=${on} onClick=${onClick} title=${title || sub || name}>
    <${Icon} name=${icon} size=${22} />
    <span class="grow"><b>${name}</b>${sub && html`<span>${sub}</span>`}</span>
  </button>`;
}

export function CabinTemperatureOption() {
  const s = useStore();
  const c = s.choice;
  const us = s.settings?.units === 'us';
  const degrees = (v) => (us ? `${Math.round(v * 1.8 + 32)}°F` : `${v}°C`);
  // (the help says the temperature chosen with the slider, as the drive uses it)
  const temperature = degrees(c.start_cabin_temp ?? 22);
  return html`<div class="stack" style="gap:4px">
    <${Toggle} checked=${c.comfortable_cabin_on_start} onChange=${(comfortable_cabin_on_start) => choose({ comfortable_cabin_on_start })} label="Start with a comfortable cabin temperature" />
    <div class="muted small">${t('Sets the cabin to {temperature} when starting a drive.', { temperature })}</div>
    ${c.comfortable_cabin_on_start && html`<${Slider} label="Cabin temperature" value=${c.start_cabin_temp ?? 22} min=${-10} max=${30} step=${1} format=${degrees} onChange=${(start_cabin_temp) => choose({ start_cabin_temp })} />`}
    <${Toggle} checked=${c.start_coolant_temp != null} onChange=${(on) => choose({ start_coolant_temp: on ? 80 : null })} label="Start with the engine warm" />
    ${c.start_coolant_temp != null && html`<${Slider} label="Coolant temperature" value=${c.start_coolant_temp} min=${0} max=${100} step=${5} format=${degrees} onChange=${(start_coolant_temp) => choose({ start_coolant_temp })} />`}
    <${Toggle} checked=${c.start_air_bar != null} onChange=${(on) => choose({ start_air_bar: on ? 8.5 : null })} label="Start with the air tanks filled" />
    ${c.start_air_bar != null && html`<${Slider} label="Air pressure" value=${c.start_air_bar} min=${0} max=${12} step=${0.5} format=${(v) => `${v.toFixed(1)} bar`} onChange=${(start_air_bar) => choose({ start_air_bar })} />`}
  </div>`;
}

function Weather() {
  const s = useStore();
  const c = s.choice;
  const w = s.weather || [];
  const [airport, setAirport] = useState('');
  const [airports, setAirports] = useState([]);
  const [editing, setEditing] = useState(null);
  const [allSeasons, setAllSeasons] = useState(false);
  const [ask, confirm] = useConfirm();
  // (the presets that fit the season, as the game's own launcher showed them; the chosen one
  // always, and the rest on request)
  const season = seasonOf(c);
  const fitting = w.filter((x) => allSeasons || weatherFits(x, season) || x.file === c.weather);
  const unfitting = w.filter((x) => !weatherFits(x, season)).length;
  useEffect(() => {
    setAirport('');
    if (c.map) call('nearest_airport', { map: c.map }).then(setAirport).catch(() => {});
  }, [c.map]);
  const metarOn = c.weather?.startsWith('metar:');
  const metar = metarOn ? c.weather.slice(6) || airport : airport;
  useEffect(() => {
    if (metarOn && !airports.length) call('metar_airports').then(setAirports).catch(() => {});
  }, [c.weather]);
  const custom = isCustomWeather(c.weather);
  const other = weatherOfItsOwn(c.weather) && !custom && !metarOn && c.weather !== 'cycle' && c.weather !== 'tomorrow';
  const own = w.find((x) => x.own && x.file === c.weather);
  const remove = async () => {
    if (!(await ask({ title: 'Delete the weather', text: t('Delete "{name}"? It cannot be brought back.', { name: own.name }), yes: 'Delete', danger: true }))) return;
    try {
      await call('delete_weather', { file: own.file });
      await loadWeathers();
    } catch (e) {
      toast(t(e.message), 'error');
    }
  };
  const pick = (weather) => (isCustomWeather(weather) ? setEditing(weather) : choose({ weather }));
  return html`<div class="stack" style="gap:10px">
    <div class="section-title">${t('Weather')}</div>
    <div class="weather-tiles">
      <${WeatherTile} on=${!c.weather} icon="sun" name=${t('Natural weather')} sub=${t('Develops by itself through the day and the season')} onClick=${() => pick('')} />
      <${WeatherTile} on=${custom} icon="sliders" name=${t('Custom weather')} sub=${t('Set visibility, wind, clouds, rain, temperature and road state')} onClick=${() => setEditing(custom ? c.weather : 'custom:')} />
      ${metar && html`<${WeatherTile} on=${metarOn} icon="globe" name=${t('Current weather')} sub=${t('METAR of {} (fetched at the start)', [metar])} onClick=${() => pick(`metar:${metar}`)} />`}
      <${WeatherTile} on=${c.weather === 'cycle'} icon="refresh" name=${t('Weather cycle')} sub=${t('Changes every 25-60 minutes, as the month allows')} onClick=${() => pick('cycle')} />
      <${WeatherTile} on=${c.weather === 'tomorrow'} icon="globe" name="Tomorrow.io" sub=${t('Current weather')} onClick=${() => pick('tomorrow')} />
      ${other && html`<${WeatherTile} on icon="cloud" name=${weatherName(c.weather)} onClick=${() => {}} />`}
      ${fitting.map((x) => html`<${WeatherTile} on=${c.weather === x.file} icon=${weatherIcon(x)} name=${x.name} sub=${weatherFacts(x)} title=${x.description} onClick=${() => pick(x.file)} />`)}
    </div>
    ${unfitting > 0 && html`<${Toggle} checked=${allSeasons} onChange=${setAllSeasons} label=${t('Show the {n} that do not fit the season', { n: unfitting })} />`}
    ${metarOn && html`<${Field} label="Airport">
      <div class="row" style="gap:8px">
        <div style="width:96px"><${Input} key=${metar} value=${metar} placeholder="ICAO" maxLength="4" onInput=${(v) => {
          // any airport by its four letters, as the game's own launcher took them
          const code = v.toUpperCase().replace(/[^A-Z0-9]/g, '');
          if (code.length === 4) choose({ weather: `metar:${code}` });
        }} /></div>
        ${airports.length > 0 && html`<div class="grow"><${Select} raw value=${metar} options=${airports.some(([k]) => k === metar) ? airports : [[metar, metar], ...airports]} onChange=${(code) => choose({ weather: `metar:${code}` })} /></div>`}
      </div>
    </${Field}>`}
    ${editableWeather(c.weather) && !custom && html`<div class="row" style="gap:8px">
      <${Button} small icon="sliders" label="Edit selected weather as custom" onClick=${() => setEditing(c.weather)} />
      ${own && html`<${Button} small icon="trash" label="Delete" onClick=${remove} />`}
    </div>`}
    ${confirm}
    ${editing != null && html`<${WeatherEditor} from=${editing} onClose=${() => setEditing(null)} />`}
  </div>`;
}

export function DayStep() {
  const s = useStore();
  const c = s.choice;
  const rt = realTime();
  const rd = realDate();
  const joined = c.lan_mode === 'join';
  const srv = c.lan_server || {};
  const [picking, setPicking] = useState(false);
  return html`<div class="stack">
    ${joined
      ? html`<div class="stack" style="gap:10px">
          <div class="muted small">${t('Set by {server}', { server: srv.name || c.lan_addr })}</div>
          <dl class="facts">
            ${srv.date && html`<dt>${t('Date')}</dt><dd>${srv.date}</dd>`}
            <dt>${t('Time')}</dt><dd>${srv.time || '-'}</dd>
            <dt>${t('Weather')}</dt><dd>${srv.weather || t("the map's (the server's)")}</dd>
          </dl>
          <p class="muted small">${t('On a server the map, the time, the date and the weather are the same for everybody: the server keeps the world\'s clock. You choose your bus and your duty.')}</p>
        </div>`
      : html`<div class="grid-2 day-when">
          <${Field} label="Start time" help=${rt ? 'Follows the computer\'s clock (Settings)' : null}>
            <div class="row" style="gap:6px">
              <div class="grow"><${TimeInput} minutes=${c.time} disabled=${rt} onChange=${(time) => choose({ time })} /></div>
              <${Button} icon="clock" title="Current time" disabled=${rt} onClick=${() => choose({ time: localNow().time })} />
            </div>
          </${Field}>
          <${Field} label="Date" help=${rd ? 'Today (Settings)' : null}>
            <div class="row" style="gap:6px">
              <div class="grow"><${DateInput} value=${c.date} disabled=${rd} onChange=${(date) => choose({ date, season: 'auto', own_date: null })} /></div>
              <${Button} icon="down" title="Choose a date" disabled=${rd} onClick=${() => setPicking(true)} />
              <${Button} icon="calendar" title="Current date" disabled=${rd} onClick=${() => choose({ date: localNow().date, season: 'auto', own_date: null })} />
            </div>
          </${Field}>
        </div>
        <${Field} label="Season">
          <${Segmented} full value=${c.season} options=${SEASONS} onChange=${(v) => setSeason(v, c.phase)} />
        </${Field}>
        ${c.season !== 'auto' && html`<${Segmented} full value=${c.phase} options=${PHASES} onChange=${(p) => setSeason(c.season, p)} />`}`}
    <${Slider} label="Cars around" value=${c.traffic} min=${0} max=${onPhone ? 120 : 300} step=${1} onChange=${(traffic) => choose({ traffic })} format=${(v) => (v ? String(Math.round(v)) : t('None'))} />
    <div class="toggles-2">
      ${[
        ['passengers', 'Passengers', 'People wait at the stops and ride along'],
        ['schedule', 'Timetable buses', 'Other buses of the timetable drive their lines'],
        ['autostart', 'Bus ready to go', 'Engine running, doors and lights set'],
        ['on_foot', 'Start on foot', 'Walk to the bus, or place one later from the menu'],
      ].map(([key, label, help]) => html`<div title=${t(help)}><${Toggle} checked=${c[key]} onChange=${(v) => choose({ [key]: v })} label=${label} /></div>`)}
    </div>
    ${!joined && html`<${Weather} />`}
    <${CabinTemperatureOption} />
    ${picking && html`<${DatePicker} value=${c.date} onClose=${() => setPicking(false)} onPick=${(date) => (setPicking(false), choose({ date, season: 'auto', own_date: null }))} />`}
  </div>`;
}
