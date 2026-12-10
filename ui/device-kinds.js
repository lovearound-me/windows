// The kinds of device as every app shows them: the group in «Устройства», the icon and the
// kind's name, the status line and what a card holds (the server's
// docs/superpowers/specs/2026-12-10-device-cards-design.md; Android's DeviceKinds.kt is the
// same model; this file is the web app's web/src/js/device-kinds.js, tested there). Pure: words
// come back as Russian keys for tr().

/// Marks a key for the dictionary check; the page translates it with the real tr().
const tr = (key) => key;

const APPS = { ios: ['phone', 'iPhone'], android: ['phone', tr('Телефон Android')], macos: ['laptop', 'Mac'],
  windows: ['monitor', 'Windows'], linux: ['monitor', 'Linux'], telegram: ['telegram', 'Telegram'] };
const THINGS = { watchos: ['watch', 'Apple Watch'], wearos: ['watch', tr('Часы Wear OS')], watch: ['watch', tr('Часы')],
  lamp: ['lamp', tr('Лампа')], toy: ['lamp', tr('Игрушка')], custom: ['cpu', tr('Своя плата')] };
const WATCHES = ['watch', 'watchos', 'wearos'];
const COMPUTERS = ['macos', 'windows', 'linux'];
const PHONES = ['ios', 'android'];

/// `{group: 'apps' | 'things', icon, name}`; an unknown kind is «Устройство».
export function kindInfo(kind) {
  if (Object.hasOwn(APPS, kind ?? '')) return { group: 'apps', icon: APPS[kind][0], name: APPS[kind][1] };
  if (Object.hasOwn(THINGS, kind ?? '')) return { group: 'things', icon: THINGS[kind][0], name: THINGS[kind][1] };
  return { group: 'things', icon: 'chip', name: tr('Устройство') };
}

export const isPhone = (d) => PHONES.includes(d.kind);
export const isComputer = (d) => COMPUTERS.includes(d.kind);
export const isTelegram = (d) => d.kind === 'telegram';
export const isWatch = (d) => WATCHES.includes(d.kind);
const receives = (d) => (d.capabilities || []).includes('receive');
const sends = (d) => (d.capabilities || []).includes('send');
const paired = (d) => Array.isArray(d.requested_capabilities);
const may = (d, c) => !paired(d) || d.requested_capabilities.includes(c);

const parsed = (iso) => {
  const at = iso ? new Date(iso) : null;
  return at && !Number.isNaN(at.getTime()) ? at : null;
};

/// When a phone's pause ends, if it is still ahead.
export function pausedTill(d, now = new Date()) {
  const at = parsed(d.paused_until);
  return at && at > now ? at : null;
}

const does = (d) => ({ key: receives(d) && sends(d) ? tr('принимает и отправляет') : receives(d) ? tr('принимает') : sends(d) ? tr('отправляет') : tr('не принимает') });

/// What follows «<kind name> · »: `{key, args?, danger?, ok?}`.
/// `opts`: `now`, `hhmm(date)`, `ago(date)` (the page's own formatters), `ownId` (the device
/// this app is, if it is one: «это устройство»).
export function statusLine(d, { now = new Date(), hhmm, ago, ownId = null }) {
  if (ownId && d.id === ownId) return { key: tr('это устройство'), ok: true };
  if (isPhone(d)) {
    const till = pausedTill(d, now);
    return till ? { key: tr('на паузе до {time}'), args: { time: hhmm(till) } } : does(d);
  }
  if (isTelegram(d)) return d.blocked ? { key: tr('Не принимает: бот заблокирован'), danger: true } : does(d);
  if (isWatch(d)) return does(d);
  if (d.online) return { key: tr('в сети'), ok: true };
  const seen = parsed(d.last_seen_at);
  if (seen) return { key: tr('был в сети {ago}'), args: { ago: ago(seen) } };
  return isComputer(d) ? { key: tr('ещё не подключался') } : d.link === 'phone' ? { key: tr('через телефон') } : { key: tr('ещё не подключался') };
}

/// The card's parts, in order: receive, who, book, does, name, token.
export function sections(d) {
  if (kindInfo(d.kind).group === 'apps') return ['receive', 'who', 'name'];
  const out = [];
  if (d.link !== 'phone') out.push('who');
  if (isWatch(d) || (d.about && may(d, 'send'))) out.push('book');
  out.push('does', 'name');
  if (!paired(d) && !isWatch(d) && d.link !== 'phone') out.push('token');
  return out;
}

/// 'hide' (it comes back by itself), 'unlink' (Telegram), 'disconnect'; null for the device this
/// app is (`ownId`), which is not removed from itself.
export function removal(d, ownId = null) {
  if (ownId && d.id === ownId) return null;
  if (isTelegram(d)) return 'unlink';
  return kindInfo(d.kind).group === 'apps' ? 'hide' : 'disconnect';
}

/// `[[group, devices]]`, apps first, each in the server's order, empty ones left out.
export function groups(devices) {
  return ['apps', 'things'].map((g) => [g, devices.filter((d) => kindInfo(d.kind).group === g)]).filter(([, list]) => list.length > 0);
}
