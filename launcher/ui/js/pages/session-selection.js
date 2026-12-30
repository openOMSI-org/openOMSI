import { S, set } from '../store.js';
import { choose, allowedBus, serverJoined, cancelJoin } from '../data.js';

export function selectSession(connection, host, name) {
  if (S.choice.lan_mode !== 'join') set({ driveBeforeJoin: { ...S.choice } });
  const map = (host?.map || '').replace(/\\/g, '/');
  const installed = map && S.maps?.some((m) => m.file.toLowerCase() === map.toLowerCase());
  choose({ lan_mode: 'join', take_host_mods: false, ...connection, lan_map: map, ...serverJoined(host ? { ...host, name: name || host.name } : null), ...(installed ? { map } : {}) });
  choose(allowedBus());
  // (what the session's mods are: `SessionMods`, once its host says)
  set({ page: 'drive', sessionMods: host?.reached_at ? { address: host.reached_at } : null });
}

export const cancelSession = cancelJoin;
