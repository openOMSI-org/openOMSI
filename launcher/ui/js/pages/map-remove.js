// Deleting a map from the map picker (#4375): the mod it came with is deleted the way the
// Mods page deletes it, keeping the objects and splines another map still uses.

import { html } from '../../vendor/preact-htm.js';
import { useStore, toast } from '../store.js';
import { t, bytes } from '../i18n.js';
import { call } from '../api.js';
import { Icon } from '../icons.js';
import { useConfirm } from '../ui.js';
import { choose, loadContent, rereadUntil } from '../data.js';

export function useMapRemove() {
  const s = useStore();
  const [ask, node] = useConfirm();
  const fail = (e) => (toast(t(e.message), 'error'), undefined);
  const remove = async (m) => {
    const name = m.friendly || m.name;
    const owner = await call('map_owner', { file: m.file }).catch(fail);
    if (owner === undefined) return;
    if (!owner) return toast(t('This map is not in the content folder (it comes from the original OMSI 2 folder), so it is not deleted here.'), 'error');
    const plan = await call('mod_remove_preview', { id: owner.id }).catch(fail);
    if (!plan) return;
    // (a map read from an archive goes with the whole archive)
    const archive = owner.paths.find((p) => /^archives\//i.test(p));
    const text = [
      t('{name} is deleted from the content folder.', { name }),
      archive
        ? t('It is read from the archive {file}, and the whole archive is deleted: every other map and vehicle in it goes too.', { file: archive.split('/').pop() })
        : owner.paths.length > 1 && t('It came with the mod {mod}, and everything that mod installed goes with it: {n} folders and files.', { mod: owner.name, n: owner.paths.length }),
      plan.freed.length > 0 && t('Folders of objects and splines that no other map uses go with it: {n}, {size}.', { n: plan.freed.length, size: bytes(plan.bytes) }),
      plan.kept.length > 0 && t('Folders of objects and splines that another map still uses stay: {n}.', { n: plan.kept.length }),
    ].filter(Boolean);
    if (!(await ask({ title: 'Delete this map?', text, yes: 'Delete', danger: true }))) return;
    try {
      await call('mod_remove', { id: owner.id });
      toast(t('{name} deleted', { name }), 'ok');
      if (s.choice.map === m.file) choose({ map: '', entry: -1, start_trip: null });
      loadContent();
      await rereadUntil('mods', 'mods_status');
    } catch (e) {
      fail(e);
    }
  };
  const button = (m) => m.installed && html`<button class="star tile-del" title=${t('Delete the map')} onClick=${() => remove(m)}><${Icon} name="trash" /></button>`;
  return [button, node];
}
