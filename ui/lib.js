// What every page shares: the bridge to the app, the palette, and the small
// pieces the screens are built from. The app (Rust) holds the state and sends
// it whole on every change; the pages only draw it and ask for changes.
import { html, render, useState, useEffect, useRef, useLayoutEffect } from './vendor/preact-htm.js';

export { html, render, useState, useEffect, useRef, useLayoutEffect };

export const SITE = 'https://lovearound.me';

const tauri = window.__TAURI__;

/// An error in a page goes to the app's log in full; nothing is shown for it.
function logError(kind, message, place, stack) {
  try {
    tauri.core.invoke('page_error', { kind, message: String(message), place: place ?? null, stack: stack ?? null }).catch(() => {});
  } catch {
    // No bridge: nothing to tell.
  }
}

// First, before anything here can fail.
addEventListener('error', (e) => logError('error', e.message, e.filename ? `${e.filename.split('/').pop()}:${e.lineno}:${e.colno}` : null, e.error?.stack));
addEventListener('unhandledrejection', (e) => logError('unhandled rejection', e.reason?.message ?? e.reason, null, e.reason?.stack));

/// A command of the app; one that fails is logged with its name (never its arguments).
export function invoke(command, args) {
  return tauri.core.invoke(command, args).catch((e) => {
    logError('command failed', `${command}: ${e}`);
    throw e;
  });
}

// ---- language -------------------------------------------------------------------

/// The app's language and its dictionary (i18n/<lang>.json, keyed by the
/// Russian text), with English under it for what is missing. A page is
/// loaded again when the language changes (useModel).
const STRINGS = await invoke('strings');
export const LANG = STRINGS.lang;
document.documentElement.lang = LANG;
const plurals = new Intl.PluralRules(LANG);

const fill = (text, args) => text.replace(/\{(\w+)\}/g, (all, key) => (args && key in args ? String(args[key]) : all));

const lookup = (text) => {
  for (const table of [STRINGS.table, STRINGS.fallback]) {
    if (table && text in table) return [table[text], table === STRINGS.table ? LANG : 'en'];
  }
  return [text, 'ru'];
};

/// tr('Пауза до {time}', { time: '08:00' })
export function tr(text, args) {
  const [value] = lookup(text);
  return fill(typeof value === 'string' ? value : text, args);
}

/// trn('{n} человек', 5): the form for `n` by the plural rules of the language.
export function trn(text, n, args) {
  const [value, lang] = lookup(text);
  let form = text;
  if (value && typeof value === 'object') {
    const category = (lang === LANG ? plurals : new Intl.PluralRules(lang)).select(n);
    form = value[category] ?? value.other ?? value.many ?? text;
  }
  return fill(form, { ...args, n });
}

/// The app's state, kept current.
export function useModel() {
  const [model, setModel] = useState(null);
  useEffect(() => {
    const update = (m) => (m.lang && m.lang !== LANG ? location.reload() : setModel(m));
    invoke('state').then(update);
    const off = tauri.event.listen('state', (event) => update(event.payload));
    return () => off.then((f) => f());
  }, []);
  return model;
}

/// The time, with a redraw every `ms` and on coming back to the window, for
/// what changes with time (the hour of "Кому-нибудь"). Looked at anew on every
/// redraw: the last tick's would be older than what just came (61 minutes).
export function useNow(ms) {
  const [, tick] = useState(0);
  useEffect(() => {
    const redraw = () => tick((n) => n + 1);
    const timer = setInterval(redraw, ms);
    addEventListener('focus', redraw);
    return () => {
      clearInterval(timer);
      removeEventListener('focus', redraw);
    };
  }, [ms]);
  return Date.now();
}

const darkQuery = matchMedia('(prefers-color-scheme: dark)');

/// Follows the system's light or dark mode.
export function useDark() {
  const [dark, setDark] = useState(darkQuery.matches);
  useEffect(() => {
    const changed = () => setDark(darkQuery.matches);
    darkQuery.addEventListener('change', changed);
    return () => darkQuery.removeEventListener('change', changed);
  }, []);
  return dark;
}

/// The window takes the height of the page: the popover and the settings.
/// `onFirst` runs once the first size is set.
export function useFit(ref, onFirst) {
  useLayoutEffect(() => {
    let first = true;
    const fit = () => {
      const height = Math.ceil(ref.current.getBoundingClientRect().height);
      invoke('fit', { height }).then(() => {
        if (first) {
          first = false;
          onFirst?.();
        }
      });
    };
    const observer = new ResizeObserver(fit);
    observer.observe(ref.current);
    return () => observer.disconnect();
  }, []);
}

// ---- palette -------------------------------------------------------------------

/// The twelve warm colors: `color` for rings and the glow, `tint` for row
/// backgrounds, `deep` for text on the tint. Indices are what the server and settings store.
const PALETTE = [
  [tr('Коралловый'), 0xF07A62, 0xFDE6E0, 0xA8402B],
  [tr('Розовый'), 0xE86A9A, 0xFBE2EC, 0xA3305E],
  [tr('Голубой'), 0x4E9BD8, 0xE0EEF9, 0x22679E],
  [tr('Шалфей'), 0x6FAE7C, 0xE3F1E6, 0x39744A],
  [tr('Лавандовый'), 0x9B83DD, 0xECE6FA, 0x5E45A3],
  [tr('Медовый'), 0xE5A93B, 0xFBF0DA, 0x8A5E0E],
  [tr('Бирюзовый'), 0x3FB3A8, 0xDDF3F0, 0x1D6F68],
  [tr('Вишнёвый'), 0xC94A5E, 0xF8E1E5, 0x8E2638],
  [tr('Карамельный'), 0xC98B5E, 0xF6E9DE, 0x7D4F2C],
  [tr('Оливковый'), 0x9DA24A, 0xEEF0DC, 0x5C601F],
  [tr('Индиго'), 0x6474D6, 0xE4E7F8, 0x3640A0],
  [tr('Грифельный'), 0x7E8C99, 0xE8ECEF, 0x46525E],
];
export const PALETTE_SIZE = PALETTE.length;

const hex = (c) => '#' + c.toString(16).padStart(6, '0');

/// `a` with `t` of it turned into `b`, channel by channel.
function mix(a, b, t) {
  let result = 0;
  for (const shift of [16, 8, 0]) {
    const x = (a >> shift) & 0xff;
    const y = (b >> shift) & 0xff;
    result |= Math.round(x + (y - x) * t) << shift;
  }
  return result;
}

/// The pastel tint on light paper, a dim wash of the color on dark.
export function palette(index) {
  const [name, color, tint, deep] = PALETTE[((index % PALETTE.length) + PALETTE.length) % PALETTE.length];
  const dark = darkQuery.matches;
  return {
    name: tr(name),
    ring: hex(color),
    tint: hex(dark ? mix(color, 0x2a211d, 0.3) : tint),
    deep: hex(dark ? mix(color, 0xffffff, 0.45) : deep),
  };
}

// ---- the model's derived lists ---------------------------------------------------

const byName = (a, b) => a.label.localeCompare(b.label, LANG, { numeric: true, sensitivity: 'base' });

/// Circles on top of the menu, in the order set by hand.
export const closeContacts = (m) => m.contacts.filter((c) => c.close);

/// Everyone else, the most recently signalled first, then by name.
export function otherContacts(m) {
  const last = m.settings.lastSent;
  return m.contacts
    .filter((c) => !c.close)
    .sort((a, b) => (last[b.id] ?? 0) - (last[a.id] ?? 0) || byName(a, b));
}

/// The whole book by name.
export const contactsByName = (m) => [...m.contacts].sort(byName);

/// A contact's color is kept on the contact, so every device shows the same one.
export const colorFor = (contact) => palette(contact.color ?? 0);

/// For a new contact, as the server picks: a color nobody in the book has yet,
/// at random; any one once all are taken.
export function freeColor(m) {
  const used = new Set(m.contacts.map((c) => c.color));
  const free = [...PALETTE.keys()].filter((i) => !used.has(i));
  const from = free.length ? free : [...PALETTE.keys()];
  return from[Math.floor(Math.random() * from.length)];
}

/// "Рядом" holds 12 at most: the server refuses a 13th.
export const MAX_CLOSE = 12;
export const closeFull = (m) => closeContacts(m).length >= MAX_CLOSE;

/// New contacts start among the close ones while there is room.
export const newContactIsClose = (m) => !closeFull(m);

/// Whole minutes until the next signal to anyone, or null if it can go now.
export function anyoneWait(m, now = Date.now()) {
  if (m.settings.anyoneSentAt == null) return null;
  const left = m.settings.anyoneSentAt + 3600_000 - now;
  return left > 0 ? Math.ceil(left / 60_000) : null;
}

/// "23 человека", "2 человека", "5 человек".
export const peopleCount = (n) => trn('{n} человек', n);

export const firstLetter = (label) => (Array.from(label.trim())[0] ?? '♥').toUpperCase();

export const contains = (label, query) => label.toLocaleLowerCase(LANG).includes(query.toLocaleLowerCase(LANG));

/// The code from an invite link (or the bare code), as typed: 10 characters
/// of the server's alphabet, dashes anywhere. The server never says whether a
/// code is taken, so this is the only check a typo gets.
export function inviteId(text) {
  let rest = text.trim();
  for (const marker of ['/i/', 'lovearound://add/', 'needed://add/']) {
    const at = rest.lastIndexOf(marker);
    if (at >= 0) rest = rest.slice(at + marker.length);
  }
  // The link ends at a space, a new line or a dot after it in a message:
  // "…/i/GSSV7-A33HN.", "…/i/GSSV7-A33HN, жду!".
  rest = rest.split(/[/?#\s]/)[0].replace(/^[^\p{L}\p{N}]+|[^\p{L}\p{N}]+$/gu, '');
  const code = rest.toUpperCase().replaceAll('-', '');
  return code.length === 10 && /^[23456789ABCDEFGHJKMNPQRSTVWXYZ]+$/.test(code) ? rest : null;
}

// ---- icons ---------------------------------------------------------------------

const ICONS = {
  book: '<path d="M4 19.5v-15A2.5 2.5 0 0 1 6.5 2H20v20H6.5a2.5 2.5 0 0 1 0-5H20"/>',
  gear: '<path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/>',
  wifiOff: '<path d="M12 20h.01"/><path d="M8.5 16.43a5 5 0 0 1 7 0"/><path d="M5 12.86a10 10 0 0 1 5.17-2.69"/><path d="M19 12.86a10 10 0 0 0-2-1.52"/><path d="M2 8.82a15 15 0 0 1 4.18-2.64"/><path d="M22 8.82a15 15 0 0 0-11.29-3.76"/><path d="m2 2 20 20"/>',
  search: '<circle cx="11" cy="11" r="7.5"/><path d="m20.5 20.5-4.2-4.2"/>',
  plus: '<path d="M5 12h14"/><path d="M12 5v14"/>',
  plusCircle: '<circle cx="12" cy="12" r="10"/><path d="M8 12h8"/><path d="M12 8v8"/>',
  check: '<path d="M20 6 9 17l-5-5"/>',
  alert: '<circle cx="12" cy="12" r="10"/><path d="M12 7.5v5.5"/><path d="M12 16.5h.01"/>',
  copy: '<rect x="8" y="8" width="14" height="14" rx="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/>',
  chevronLeft: '<path d="m15 18-6-6 6-6"/>',
  chevronRight: '<path d="m9 18 6-6-6-6"/>',
  phone: '<rect x="7" y="2.5" width="10" height="19" rx="2.5"/><path d="M11 18.5h2"/>',
  laptop: '<rect x="4" y="4" width="16" height="11" rx="1.5"/><path d="M2 19h20"/>',
  monitor: '<rect x="3" y="4" width="18" height="12" rx="1.5"/><path d="M9 20h6"/><path d="M12 16v4"/>',
  telegram: '<path d="M21 4 3 11l6 2.5L11 20l3.5-4.5L19 19z"/><path d="M9 13.5 21 4"/>',
  watch: '<rect x="6" y="6" width="12" height="12" rx="3.5"/><path d="M9 6l.6-3h4.8l.6 3"/><path d="M9 18l.6 3h4.8l.6-3"/><path d="M12 9.5V12l1.5 1"/>',
  lamp: '<path d="M9 18h6"/><path d="M10 21h4"/><path d="M9 15c0-1.3-.5-2.1-1.4-3A5 5 0 1 1 16.4 12c-.9.9-1.4 1.7-1.4 3z"/>',
  cpu: '<rect x="5" y="5" width="14" height="14" rx="2"/><rect x="9" y="9" width="6" height="6" rx="1"/><path d="M9 2v3M15 2v3M9 19v3M15 19v3M2 9h3M2 15h3M19 9h3M19 15h3"/>',
  chip: '<rect x="5" y="5" width="14" height="14" rx="2"/><path d="M9 2v3M15 2v3M9 19v3M15 19v3M2 9h3M2 15h3M19 9h3M19 15h3"/><path d="M10 10.5a2 2 0 1 1 2.5 1.9c-.4.1-.5.4-.5.8"/><path d="M12 15h.01"/>',
  trash: '<path d="M3 6h18"/><path d="M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6"/><path d="M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2"/>',
  globe: '<circle cx="12" cy="12" r="10"/><path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20"/><path d="M2 12h20"/>',
  mail: '<rect x="2" y="4" width="20" height="16" rx="2.5"/><path d="m2.5 6.5 9.5 6.5 9.5-6.5"/>',
  arrowUpRight: '<path d="M7 17 17 7"/><path d="M8 7h9v9"/>',
  share: '<path d="M12 3v12"/><path d="m8 7 4-4 4 4"/><path d="M5 12v7a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2v-7"/>',
  sparkles: '<path d="M9.94 15.5A2 2 0 0 0 8.5 14.06l-6.14-1.58a.5.5 0 0 1 0-.96L8.5 9.94A2 2 0 0 0 9.94 8.5l1.58-6.14a.5.5 0 0 1 .96 0l1.58 6.14a2 2 0 0 0 1.44 1.44l6.14 1.58a.5.5 0 0 1 0 .96l-6.14 1.58a2 2 0 0 0-1.44 1.44l-1.58 6.14a.5.5 0 0 1-.96 0z"/><path d="M20 3v4"/><path d="M22 5h-4"/><path d="M4 17v2"/><path d="M5 18H3"/>',
  xCircle: { filled: true, d: '<path d="M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20Zm3.7 12.3-1.4 1.4L12 13.4l-2.3 2.3-1.4-1.4 2.3-2.3-2.3-2.3 1.4-1.4 2.3 2.3 2.3-2.3 1.4 1.4-2.3 2.3Z"/>' },
  apple: { filled: true, d: '<path d="M16.37 12.6c-.02-2.3 1.88-3.4 1.96-3.46-1.07-1.56-2.73-1.78-3.32-1.8-1.41-.14-2.76.83-3.47.83-.72 0-1.82-.81-2.99-.79-1.54.02-2.96.9-3.75 2.27-1.6 2.78-.41 6.88 1.15 9.13.76 1.1 1.67 2.33 2.86 2.29 1.15-.05 1.58-.74 2.97-.74 1.38 0 1.78.74 2.99.72 1.24-.02 2.02-1.12 2.77-2.22.87-1.28 1.23-2.52 1.25-2.58-.03-.01-2.4-.92-2.42-3.65zM14.1 5.86c.63-.77 1.06-1.83.94-2.89-.91.04-2.02.61-2.67 1.37-.58.67-1.1 1.76-.96 2.8 1.02.08 2.06-.52 2.69-1.28z"/>' },
  google: { filled: true, d: '<g transform="scale(.5)"><path fill="#EA4335" d="M24 9.5c3.54 0 6.71 1.22 9.21 3.6l6.85-6.85C35.9 2.38 30.47 0 24 0 14.62 0 6.51 5.38 2.56 13.22l7.98 6.19C12.43 13.72 17.74 9.5 24 9.5z"/><path fill="#4285F4" d="M46.98 24.55c0-1.57-.15-3.09-.38-4.55H24v9.02h12.94c-.58 2.96-2.26 5.48-4.78 7.18l7.73 6c4.51-4.18 7.09-10.36 7.09-17.65z"/><path fill="#FBBC05" d="M10.53 28.59c-.48-1.45-.76-2.99-.76-4.59s.27-3.14.76-4.59l-7.98-6.19C.92 16.46 0 20.12 0 24c0 3.88.92 7.54 2.56 10.78l7.97-6.19z"/><path fill="#34A853" d="M24 48c6.48 0 11.93-2.13 15.89-5.81l-7.73-6c-2.15 1.45-4.92 2.3-8.16 2.3-6.26 0-11.57-4.22-13.47-9.91l-7.98 6.19C6.51 42.62 14.62 48 24 48z"/></g>' },
  heart: { filled: true, d: '<path d="M19 14c1.49-1.46 3-3.21 3-5.5A5.5 5.5 0 0 0 16.5 3c-1.76 0-3 .5-4.5 2-1.5-1.5-2.74-2-4.5-2A5.5 5.5 0 0 0 2 8.5c0 2.3 1.5 4.05 3 5.5l7 7Z"/>' },
  moon: { filled: true, d: '<path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z"/>' },
  power: '<path d="M12 2v10"/><path d="M18.4 6.6a9 9 0 1 1-12.77.04"/>',
  play: { filled: true, d: '<path d="M7 4v16l13-8Z"/>' },
  file: '<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/><path d="M10 13H8M16 17H8"/>',
  folder: '<path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/>',
  send: '<path d="M14.5 21.7a.5.5 0 0 0 .9 0l6.5-19a.5.5 0 0 0-.6-.6l-19 6.5a.5.5 0 0 0 0 .9l7.9 3.2a2 2 0 0 1 1.1 1.1Z"/><path d="m21.9 2.1-10.9 10.9"/>',
  restart: '<path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/>',
  heartBolt: '<path d="M19 14c1.49-1.46 3-3.21 3-5.5A5.5 5.5 0 0 0 16.5 3c-1.76 0-3 .5-4.5 2-1.5-1.5-2.74-2-4.5-2A5.5 5.5 0 0 0 2 8.5c0 2.3 1.5 4.05 3 5.5l7 7Z"/><path d="M12.5 8.5l-2 3.5h3l-2 3.5"/>',
};

export function Icon({ name, size, style }) {
  const icon = ICONS[name];
  const filled = typeof icon === 'object';
  return html`<svg class=${'icon' + (filled ? ' filled' : '')} viewBox="0 0 24 24" aria-hidden="true"
    style=${{ ...(size ? { width: size + 'px', height: size + 'px' } : {}), ...style }}
    dangerouslySetInnerHTML=${{ __html: filled ? icon.d : icon }} />`;
}

// ---- pieces --------------------------------------------------------------------

/// A letter in a ring; `icon` draws that icon in place of the letter.
export function Avatar({ label, color, size, icon }) {
  return html`<div class="avatar" style=${{
    width: size + 'px', height: size + 'px', fontSize: size * 0.41 + 'px',
    color: color.deep, boxShadow: `inset 0 0 0 2.5px ${color.ring}`,
  }}>${icon ? html`<${Icon} name=${icon} size=${size * 0.46} />` : firstLetter(label)}</div>`;
}

export const Caption = ({ children }) => html`<div class="caption">${children}</div>`;

/// The small grey explanation under a setting.
export const Note = ({ children, style }) => html`<div class="note" style=${style}>${children}</div>`;

export function Field({ title, children }) {
  return html`<label class="field"><span class="caption">${title}</span>${children}</label>`;
}

export function SearchField({ value, onInput, placeholder }) {
  return html`<div class="search">
    <${Icon} name="search" />
    <input value=${value} placeholder=${placeholder} onInput=${(e) => onInput(e.target.value)} spellcheck="false" />
    ${value && html`<button class="faint row" aria-label=${tr('Очистить')} onClick=${() => onInput('')}><${Icon} name="xCircle" /></button>`}
  </div>`;
}

/// Title on the left, switch on the right edge, whatever the title's length.
export function SwitchRow({ title, on, onChange, style }) {
  return html`<div class="switch-row" style=${style}>
    <span class="grow">${title}</span>
    <button class=${'switch' + (on ? ' on' : '')} role="switch" aria-checked=${on} aria-label=${title} onClick=${() => onChange(!on)}></button>
  </div>`;
}

export function IconButton({ icon, help, onClick }) {
  return html`<button class="icon-button" title=${help} aria-label=${help} onClick=${onClick}><${Icon} name=${icon} /></button>`;
}

export function LinkRow({ icon, title, onClick }) {
  return html`<button class="link-row" onClick=${onClick}><${Icon} name=${icon} /><span>${title}</span></button>`;
}

export function Banner({ icon, text, children }) {
  return html`<div class="banner"><${Icon} name=${icon} /><span class="grow">${text}</span>${children}</div>`;
}

export function SwatchPicker({ value, onChange, size }) {
  return html`<div class="swatches" style=${{ '--cell': size + 6 + 'px' }}>
    ${PALETTE.map((_, i) => {
      const p = palette(i);
      return html`<button class=${'swatch' + (value === i ? ' on' : '')} style=${{ '--ring': p.ring }}
        title=${p.name} aria-label=${p.name} aria-pressed=${value === i} onClick=${() => onChange(i)}>
        <span style=${{ background: p.ring }}></span>
      </button>`;
    })}
  </div>`;
}

export const INVITE_MESSAGE = tr('Добавь меня по этой ссылке и нажимай сердечко, когда думаешь обо мне ♥');

/// The link without the scheme: "lovearound.me/i/…" reads better than a URL.
const shownLink = (link) => link.replace('https://', '').replace('http://', '');

/// The own link as one quiet card: the link itself, copied on a click.
export function InviteRow({ model }) {
  if (!model.inviteUrl) return null;
  return html`<${LinkCard} url=${model.inviteUrl} caption=${tr('Твой Love ID')} aria=${tr('Скопировать свой Love ID')}
    title=${tr('Кто добавит тебя по этой ссылке, сможет нажимать, когда думает о тебе')} />`;
}

/// Someone's link from the book, to pass on: the one it was added by.
export function ContactLinkRow({ contact, name }) {
  if (!contact.inviteUrl) return null;
  return html`<${LinkCard} url=${contact.inviteUrl} caption=${tr('Love ID: {name}', { name })} aria=${tr('Скопировать ссылку')} />`;
}

function LinkCard({ url, caption, aria, title }) {
  const [copied, setCopied] = useState(false);
  const copy = () => {
    invoke('copy', { text: url });
    setCopied(true);
    setTimeout(() => setCopied(false), 1500);
  };
  return html`<button class="invite" onClick=${copy} aria-label=${aria} title=${title}>
    <span class="badge"><${Icon} name="heart" /></span>
    <span class="col grow" style="min-width: 0">
      <span class="muted ellipsis" style="font-size: 11px">${caption}</span>
      <span class="code ellipsis">${shownLink(url)}</span>
    </span>
    <span class=${'action' + (copied ? ' copied' : '')}>
      <${Icon} name=${copied ? 'check' : 'copy'} /><span class="label">${copied ? tr('Скопировано') : tr('Скопировать')}</span>
    </span>
  </button>`;
}

/// Under the link field when it holds one's own link: what it is for, a copy
/// of it with the line to send along, and a way out.
function OwnLinkNote({ url, onClear }) {
  const [copied, setCopied] = useState(false);
  const copy = () => {
    invoke('copy', { text: `${INVITE_MESSAGE}\n${url}` });
    setCopied(true);
    setTimeout(() => setCopied(false), 1600);
  };
  return html`<div class="own-link" role="alert">
    <div class="what"><${Icon} name="alert" />
      <span><b>${tr('Это твоя собственная ссылка')}</b>${tr('Отправь её тому, кто будет о тебе думать.')}</span></div>
    <div class="row" style="gap: 8px">
      <button class="pill danger-fill" onClick=${copy}><${Icon} name=${copied ? 'check' : 'copy'} />${copied ? tr('Скопировано') : tr('Скопировать')}</button>
      <button class="pill" onClick=${onClear}>${tr('Очистить')}</button>
    </div>
  </div>`;
}

/// Adding someone by their invite link: the popover's "Новый человек" and the
/// book's "Добавить по ссылке". The server never says whether a code belongs
/// to anyone (so codes can't be probed): only its shape is checked here.
export function ContactForm({ model, invite, onDone, onAdded }) {
  const [link, setLink] = useState('');
  const [name, setName] = useState('');
  const [color, setColor] = useState(() => freeColor(model));
  const [close] = useState(() => newContactIsClose(model));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState(null);

  useEffect(() => {
    // Copied from a message a moment ago: no need to paste it.
    if (invite) setLink(`${SITE}/i/${invite}`);
    else invoke('pasted_invite').then((code) => code && setLink((now) => now || `${SITE}/i/${code}`));
  }, [invite]);

  const label = name.trim();
  const code = link.trim() ? inviteId(link) : null;
  // One's own link, pasted to add oneself: said at once, with the way to send it instead.
  const bare = (c) => c && c.toUpperCase().replaceAll('-', '');
  const own = !!code && bare(code) === bare(inviteId(model.inviteUrl || ''));
  const canSave = label.length >= 1 && label.length <= 64 && code && !own;

  const save = async () => {
    if (!canSave || busy) return;
    setBusy(true);
    setError(null);
    try {
      const id = await invoke('add_contact', { code, label, color, close });
      onAdded?.(id);
    } catch (e) {
      setError(String(e));
      setBusy(false);
    }
  };

  const p = palette(color);
  return html`<div class="col" style="gap: 14px">
    ${onDone && html`<div class="row" style="gap: 6px">
      <${IconButton} icon="chevronLeft" help=${tr('Назад')} onClick=${onDone} />
      <span class="title">${tr('Новый человек')}</span>
    </div>`}

    <${Field} title=${tr('Ссылка-приглашение')}>
      <input class=${own ? 'bad' : ''} value=${link} placeholder="lovearound.me/i/…" spellcheck="false" onInput=${(e) => setLink(e.target.value)} />
    <//>
    <div style="font-size: 12.5px; margin-top: -6px">
      ${!link.trim()
        ? html`<span class="faint">${tr('Вставь ссылку, которую тебе прислали')}</span>`
        : own
          ? html`<${OwnLinkNote} url=${model.inviteUrl} onClear=${() => setLink('')} />`
          : code
            ? html`<span class="ok row" style="gap: 5px"><${Icon} name="check" />${tr('Ссылка в порядке. Осталось подписать.')}</span>`
            : html`<span class="muted">${tr('Не похоже на ссылку-приглашение')}</span>`}
    </div>

    <div class=${'col' + (own ? ' dimmed' : '')} style="gap: 14px">
      <${Field} title=${tr('Как назовёшь?')}>
        <input value=${name} placeholder=${tr('Например, Мама')} onInput=${(e) => setName(e.target.value)}
          onKeyDown=${(e) => e.key === 'Enter' && save()} />
      <//>

      <div class="col" style="gap: 8px">
        <div class="row"><${Caption}>${tr('Цвет')}<//><span class="grow"></span><span class="small" style=${{ color: p.deep }}>${p.name}</span></div>
        <${SwatchPicker} value=${color} onChange=${setColor} size=${30} />
      </div>
    </div>

    <button class="primary" disabled=${!canSave || busy} onClick=${save}>${busy ? tr('Сохраняем…') : tr('Добавить')}</button>
    ${error && html`<div class="small danger">${error}</div>`}
    <div class="note" style="margin-top: -4px">
      ${tr('{name} не увидит ни имя, ни цвет. Кружки можно переставлять перетаскиванием.', { name: label || tr('Человек') })}
    </div>
  </div>`;
}

/// A pointer drag that tells a drag from a click: past 4 px it is a drag,
/// and the click that ends it is swallowed.
export function startDrag(event, { onStart, onMove, onEnd }) {
  if (event.button !== 0) return;
  const target = event.currentTarget;
  const [x0, y0] = [event.clientX, event.clientY];
  let dragging = false;
  target.setPointerCapture(event.pointerId);
  const move = (e) => {
    if (!dragging && Math.hypot(e.clientX - x0, e.clientY - y0) > 4) {
      dragging = true;
      onStart?.(e);
    }
    if (dragging) onMove?.(e);
  };
  const up = (e) => {
    target.removeEventListener('pointermove', move);
    target.removeEventListener('pointerup', up);
    target.removeEventListener('pointercancel', up);
    if (dragging) {
      onEnd?.(e);
      const swallow = (c) => { c.stopPropagation(); c.preventDefault(); };
      window.addEventListener('click', swallow, { capture: true, once: true });
      setTimeout(() => window.removeEventListener('click', swallow, { capture: true }), 0);
    }
  };
  target.addEventListener('pointermove', move);
  target.addEventListener('pointerup', up);
  target.addEventListener('pointercancel', up);
}

// ---- the report for support ------------------------------------------------------

export const COPIED_NOTICE = tr('Отчёт скопирован — вставь его в чат поддержки (Ctrl+V)');

/// "48 КБ"
export const reportSize = (bytes) => tr('{n} КБ', { n: Math.max(1, Math.round((bytes || 0) / 1024)) });

/// A dark line saying what just happened (the report copied), for a moment.
export function Toast({ text, bad }) {
  return html`<div class=${'toast' + (bad ? ' bad' : '')} role="status"><${Icon} name=${bad ? 'alert' : 'check'} /><span>${text}</span></div>`;
}

/// «Скопировать отчёт» / «Написать в поддержку» with the result shown for a
/// few seconds: `[run, said]`, `said` being { text, bad } or null.
export function useReportAction() {
  const [said, setSaid] = useState(null);
  const timer = useRef();
  const run = (command, args) => {
    clearTimeout(timer.current);
    return invoke(command, args)
      .then((card) => {
        setSaid({ text: COPIED_NOTICE, bad: false });
        return card;
      })
      .catch((e) => setSaid({ text: String(e), bad: true }))
      .finally(() => {
        timer.current = setTimeout(() => setSaid(null), 6000);
      });
  };
  return [run, said];
}

/// Ctrl+R and the browser's own menu mean nothing in an app window.
export function quietBrowser() {
  addEventListener('contextmenu', (e) => {
    if (!e.target.closest('input, textarea, .selectable')) e.preventDefault();
  });
  addEventListener('keydown', (e) => {
    if (e.key === 'F5' || (e.ctrlKey && ['r', 'p', 'f', 'g', 'j', 'u'].includes(e.key.toLowerCase())) || (e.ctrlKey && e.shiftKey && e.key === 'I')) {
      e.preventDefault();
    }
  });
}
