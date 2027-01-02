import { dictionaryStore, readDictionary } from './setvar-pins.js';

export function dictionaryLanguage(choice, launcher) {
  const code = (choice || launcher || '').toLowerCase().split(/[-_]/)[0];
  return ['zh', 'de'].includes(code) ? code : 'en';
}

// One downloaded pack and one personal overlay per language. No network on startup.
export function dictionaryLibrary(storage = () => window.localStorage) {
  const prefix = 'setvar-dictionary-v1';
  const stores = new Map();
  let preference = '', temporary = false, firstLanguage;
  try { preference = storage().getItem(prefix + '-language') || ''; } catch {}
  if (!['en','de','zh'].includes(preference)) preference = '';

  function open(launcher) {
    const lang = dictionaryLanguage(preference, launcher);
    firstLanguage ??= lang;
    if (!stores.has(lang)) {
      // Keep the original import under its existing key, even when storage is full.
      let key = prefix + '-custom-' + lang;
      try {
        if (storage().getItem(prefix)) {
          const owner = storage().getItem(prefix + '-owner') || firstLanguage;
          if (owner === lang) {
            key = prefix;
            storage().setItem(prefix + '-owner', owner);
          }
        }
      } catch { temporary = true; }
      const personal = dictionaryStore(storage, key);
      const pack = dictionaryStore(storage, prefix + '-pack-' + lang);
      stores.set(lang, { personal, pack });
    }
    const { personal, pack } = stores.get(lang);
    const custom = personal.get(), installed = pack.get();
    const dictionary = custom.dictionary
      ? { ...custom.dictionary, base: installed.dictionary } : installed.dictionary;
    return { preference, lang, personal, pack, dictionary,
      temporary: temporary || installed.temporary || custom.temporary };
  }

  function choose(value, launcher) {
    preference = value;
    try { storage().setItem(prefix + '-language', value); temporary = false; }
    catch { temporary = true; }
    return open(launcher);
  }
  return { open, choose };
}

export const library = dictionaryLibrary();

export function checkPack(text, installed) {
  const dict = readDictionary(text);
  if (!dict.global.size && !dict.vehicles.size) throw new Error('Empty dictionary');
  return installed && JSON.stringify(JSON.parse(installed)) === JSON.stringify(JSON.parse(text))
    ? null : text;
}
