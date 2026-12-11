// The settings: how a signal looks, when it may come, own devices, the account.
import {
  html, render, useState, useEffect, useRef, invoke, useModel, useDark, useFit, quietBrowser, SITE, tr, LANG,
  Icon, Avatar, Caption, Note, Field, SwitchRow, LinkRow, InviteRow, SwatchPicker, palette, Toast, useReportAction,
} from './lib.js';
import { kindInfo, statusLine, sections, removal, groups, pausedTill, isPhone, isComputer, isTelegram, isWatch } from './device-kinds.js';

/// The site's languages by their own names; "" follows Windows.
const LANGUAGES = [['en', 'English'], ['es', 'Español'], ['pt', 'Português'], ['de', 'Deutsch'], ['fr', 'Français'],
  ['it', 'Italiano'], ['pl', 'Polski'], ['tr', 'Türkçe'], ['uk', 'Українська'], ['be', 'Беларуская'], ['ru', 'Русский'],
  ['id', 'Bahasa Indonesia'], ['ko', '한국어'], ['zh', '中文']];

const TABS = [['signal', tr('Сигнал')], ['when', tr('Когда')], ['devices', tr('Устройства')], ['account', tr('Аккаунт')]];

function Settings() {
  const model = useModel();
  useDark();
  // In the address, so the page comes back on the same tab after a change of language.
  const [tab, setTabState] = useState(() => location.hash.slice(1) || 'signal');
  const setTab = (id) => {
    history.replaceState(null, '', '#' + id);
    setTabState(id);
  };
  const root = useRef();
  useFit(root, () => invoke('ready'));

  useEffect(() => {
    const key = (e) => e.key === 'Escape' && invoke('hide');
    addEventListener('keydown', key);
    return () => removeEventListener('keydown', key);
  }, []);

  let page = null;
  if (model) {
    if (tab === 'signal') page = html`<${Signal} model=${model} />`;
    if (tab === 'when') page = html`<${When} model=${model} />`;
    if (tab === 'devices') page = html`<${Devices} model=${model} />`;
    if (tab === 'account') page = html`<${Account} model=${model} />`;
  }
  return html`<div ref=${root} class="col" style="gap: 16px; padding: 16px 20px 20px">
    <div class="tabs">
      ${TABS.map(([id, title]) => html`<button class=${tab === id ? 'on' : ''} onClick=${() => setTab(id)}>${title}</button>`)}
    </div>
    ${page}
  </div>`;
}

const set = (key, value) => invoke('set_setting', { key, value });

// ---- Сигнал ----------------------------------------------------------------------

function Signal({ model }) {
  const s = model.settings;
  const p = palette(s.myColor);
  return html`<div class="col" style="gap: 18px">
    <div class="col" style="gap: 8px">
      <div class="row"><${Caption}>${tr('Мой цвет сигнала')}<//><span class="grow"></span><span class="small" style=${{ color: p.deep }}>${p.name}</span></div>
      <${SwatchPicker} value=${s.myColor} onChange=${(i) => set('myColor', i)} size=${32} />
      <${Note}>${tr('Этим цветом светятся края экрана, когда кто-то о тебе думает.')}<//>
    </div>

    <div class="col" style="gap: 4px">
      <div class="row">
        <${Caption}>${tr('Смайликов за раз')}<//><span class="grow"></span>
        <span class="small muted">${s.emojiCount === 0 ? tr('только свет') : s.emojiCount}</span>
      </div>
      <input type="range" min="0" max="60" step="2" value=${s.emojiCount} disabled=${s.calm}
        onInput=${(e) => set('emojiCount', Number(e.target.value))} />
      ${s.calm && html`<${Note}>${tr('С «Без мигания и полёта» смайлики не летают.')}<//>`}
    </div>

    <div class="card">
      <${SwitchRow} title=${tr('Тихий звук')} on=${s.sound} onChange=${(v) => set('sound', v)} />
      <hr style="margin: 0" />
      <${SwitchRow} title=${tr('Без мигания и полёта')} on=${s.calm} onChange=${(v) => set('calm', v)} />
    </div>

    <button class="play" onClick=${() => invoke('play_effect')}><${Icon} name="play" />${tr('Показать, как это выглядит')}</button>

    <${CircleLook} model=${model} />
  </div>`;
}

/// "Кружки в меню": bare circles, or circles with names under them.
const MINI = ['#F2B8C0', '#B9D9C9', '#C9C2EE', '#F5D59B'];
function CircleLook({ model }) {
  const named = model.settings.circleNames;
  const mini = (withNames) => html`<span class="mini">${MINI.map((c) => html`<i><b style=${{ background: c }}></b>${withNames && html`<s></s>`}</i>`)}</span>`;
  return html`<div class="col" style="gap: 8px">
    <${Caption}>${tr('Кружки в меню')}<//>
    <div class="look">
      <button class=${named ? '' : 'on'} onClick=${() => set('circleNames', false)}>${mini(false)}${tr('Только кружки')}</button>
      <button class=${named ? 'on' : ''} onClick=${() => set('circleNames', true)}>${mini(true)}${tr('С именами')}</button>
    </div>
  </div>`;
}

// ---- Когда -----------------------------------------------------------------------

const GAPS = [1, 5, 15, 30, 60, 300, 900, 3600];

const gapTitle = (gap) => (gap < 60 ? tr('{n} с', { n: gap }) : gap < 3600 ? tr('{n} мин', { n: gap / 60 }) : tr('{n} ч', { n: gap / 3600 }));

function nearestGap(gap) {
  let best = 0;
  GAPS.forEach((g, i) => {
    if (Math.abs(g - gap) < Math.abs(GAPS[best] - gap)) best = i;
  });
  return best;
}

function When({ model }) {
  const s = model.settings;
  const gap = nearestGap(s.minGap);
  return html`<div class="col" style="gap: 18px">
    <div class="card">
      <${SwitchRow} title=${tr('Получать сердечки на этом компьютере')} on=${s.receiveHere} onChange=${(v) => set('receiveHere', v)} />
    </div>
    <${Note} style="margin-top: -10px">${tr('Выключишь, и этот компьютер не засветится. Телефон, часы и игрушки получают как раньше. Отправлять сердечки он может всегда.')}<//>

    <div class="col" style="gap: 8px">
      <${Caption}>${model.paused ? model.pauseText : tr('Пауза')}<//>
      ${model.paused
        ? html`<button class="secondary" onClick=${() => invoke('resume')}>${tr('Снять паузу')}</button>`
        : html`<div class="row" style="gap: 8px">
            <button class="secondary grow" onClick=${() => invoke('pause', { length: 'hour' })}>${tr('На час')}</button>
            <button class="secondary grow" onClick=${() => invoke('pause', { length: 'untilMorning' })}>${tr('До утра')}</button>
            <button class="secondary grow" onClick=${() => invoke('pause', { length: 'untilResumed' })}>${tr('Пока не сниму')}</button>
          </div>`}
    </div>

    <div class="col" style="gap: 4px">
      <div class="row"><${Caption}>${tr('Свечение не чаще раза в')}<//><span class="grow"></span><span class="small muted">${gapTitle(GAPS[gap])}</span></div>
      <input type="range" min="0" max=${GAPS.length - 1} step="1" value=${gap}
        onInput=${(e) => set('minGap', GAPS[Number(e.target.value)])} />
      <${Note}>${tr('Если о тебе думают часто, сигналы между вспышками не покажутся.')}<//>
    </div>

    <div class="card">
      <${SwitchRow} title=${tr('Тихо, когда что-то на весь экран')} on=${s.quietWhenPresenting} onChange=${(v) => set('quietWhenPresenting', v)} />
      <hr style="margin: 0" />
      <${SwitchRow} title=${tr('Запускать при входе в Windows')} on=${model.launchAtLogin} onChange=${(v) => set('launchAtLogin', v)} />
    </div>

    <div class="col" style="gap: 6px; padding: 4px 0 2px; border-radius: 10px; background: var(--anyone-3)">
      <${SwitchRow} title=${tr('Сердечки от кого-нибудь на свете')} on=${s.acceptAnyone} onChange=${(v) => set('acceptAnyone', v)} />
      <${Note} style="padding: 0 12px 10px">${tr('Кто-то где-то нажал «Кому-нибудь на свете», и сердечко может прилететь тебе. Бывает редко, тем и приятнее.')}<//>
    </div>

    ${model.problem && html`<div class="small danger">${model.problem}</div>`}
  </div>`;
}

// ---- Устройства --------------------------------------------------------------------
// Every place the hearts go: phones, computers, Telegram, watches, lamps, boards. A row opens
// its card here, in the same tab (device-kinds.js says what each kind shows).

const relative = new Intl.RelativeTimeFormat(LANG, { numeric: 'auto' });
const LOCAL_TZ = Intl.DateTimeFormat().resolvedOptions().timeZone;

/// "5 минут назад", "вчера".
function ago(when) {
  const seconds = (new Date(when).getTime() - Date.now()) / 1000;
  for (const [unit, size] of [['day', 86400], ['hour', 3600], ['minute', 60]]) {
    if (Math.abs(seconds) >= size) return relative.format(Math.round(seconds / size), unit);
  }
  return tr('только что');
}

const hhmm = (date) => date.toLocaleTimeString(LANG, { hour: '2-digit', minute: '2-digit', hour12: false });
const said = (line) => tr(line.key, line.args);
const kindName = (d) => tr(kindInfo(d.kind).name);

function RowStatus({ d, ownId }) {
  const line = statusLine(d, { hhmm, ago, ownId });
  return html`<span class=${'note' + (line.danger ? ' danger' : '')}>${kindName(d)} · ${line.ok
    ? html`<span class="ok">${d.id === ownId ? '' : '● '}${said(line)}</span>` : said(line)}</span>`;
}

/// The line under a card's name.
function cardStatus(d, ownId) {
  if (isTelegram(d)) return tr('Чат с ботом Love Around');
  if (isPhone(d)) return d.last_seen_at ? kindName(d) + ' · ' + tr('приложение открывали {ago}', { ago: ago(d.last_seen_at) }) : kindName(d);
  if (isWatch(d)) return kindName(d) + ' · ' + tr('сердечки приходят уведомлением');
  return kindName(d) + ' · ' + said(statusLine(d, { hhmm, ago, ownId }));
}

function removalNote(d, ownId) {
  const how = removal(d, ownId);
  if (!how) return null;
  if (how === 'unlink') return tr('Бот забудет этот чат. Привязать снова можно в самом боте.');
  if (how === 'disconnect') {
    if (isWatch(d)) return tr('Вернуть их можно по коду с экрана часов.');
    return Array.isArray(d.requested_capabilities) ? tr('Вернуть его можно по коду с экрана устройства.') : null;
  }
  return isComputer(d)
    ? tr('Пока на нём открыто приложение, он вернётся. Чтобы сердечки сюда не приходили, выключи «Получать сердечки».')
    : tr('Он вернётся, когда на нём снова откроют приложение. Чтобы сердечки туда не приходили, выключи «Получать сердечки».');
}

const removalWord = (d, ownId) => ({ hide: tr('Убрать из списка'), unlink: tr('Отвязать Telegram'), disconnect: tr('Отключить') })[removal(d, ownId)];

function KindIcon({ d, big }) {
  return html`<span class=${'kind-icon' + (big ? ' big' : '')}><${Icon} name=${kindInfo(d.kind).icon} size=${big ? 22 : 18} /></span>`;
}

function Devices({ model }) {
  const [devices, setDevices] = useState(null);
  const [failed, setFailed] = useState(false);
  const [opened, setOpened] = useState(null);
  const [adding, setAdding] = useState(false);
  const [name, setName] = useState('');
  const [receives, setReceives] = useState(true);
  const [sends, setSends] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState(null);
  const [removing, setRemoving] = useState(false);
  const [tokenAsked, setTokenAsked] = useState(false);
  /// The device being unplugged: a second click on "Отключить" waits for the first.
  const unplugging = useRef(null);
  const [copied, setCopied] = useState(false);

  const load = () => invoke('devices').then((list) => { setDevices(list); setFailed(false); }, () => setFailed(true));
  useEffect(() => { load(); }, []);

  const open = (id) => { setOpened(id); setError(null); setRemoving(false); setTokenAsked(false); };

  const add = async () => {
    const capabilities = [...(receives ? ['receive'] : []), ...(sends ? ['send'] : [])];
    if (!name.trim() || capabilities.length === 0 || busy) return;
    setBusy(true);
    setError(null);
    try {
      await invoke('add_device', { name: name.trim(), capabilities });
      setName('');
      setAdding(false);
      load();
    } catch (e) {
      setError(String(e));
    }
    setBusy(false);
  };

  /// One change; the server's answer replaces the device.
  const change = async (d, fields) => {
    setError(null);
    try {
      const updated = await invoke('change_device', { id: d.id, change: fields });
      setDevices((list) => list.map((x) => (x.id === d.id ? updated : x)));
    } catch (e) {
      setError(String(e));
    }
  };

  const remove = async (d) => {
    if (unplugging.current) return;
    unplugging.current = d.id;
    try {
      await invoke('remove_device', { id: d.id });
      setOpened(null);
      load();
    } catch {
      setError(tr('Не получилось отключить, попробуй ещё раз'));
    }
    unplugging.current = null;
    setRemoving(false);
  };

  const newToken = async (d) => {
    setTokenAsked(false);
    try {
      await invoke('new_device_token', { id: d.id, name: d.name });
    } catch (e) {
      setError(String(e));
    }
  };

  const created = model.createdDevice;
  if (created) {
    const copy = () => {
      invoke('copy', { text: created.token, secret: true });
      setCopied(true);
      setTimeout(() => setCopied(false), 1800);
    };
    return html`<div class="col" style="gap: 12px">
      <div class="title">${tr('«{name}» подключено', { name: created.name })}</div>
      <div class="card selectable" style="padding: 10px 12px; font-family: Consolas, monospace; font-size: 12.5px; word-break: break-all; -webkit-user-select: text; user-select: text">${created.token}</div>
      <${Note}>${tr('Это токен устройства. Мы покажем его только сейчас: скопируй и вставь в прошивку. С ним можно отправлять сердечки от твоего имени, так что никому не показывай.')}<//>
      <div class="row" style="gap: 8px">
        <button class="primary grow" onClick=${copy}><${Icon} name=${copied ? 'check' : 'copy'} />${copied ? tr('Скопировано') : tr('Скопировать токен')}</button>
        <button class="secondary grow" onClick=${() => invoke('forget_created_device')}>${tr('Готово')}</button>
      </div>
    </div>`;
  }

  const shown = opened && devices?.find((d) => d.id === opened);
  const ownId = model.ownDevice;
  if (shown) return html`<${DeviceCard} d=${shown} ownId=${ownId} back=${() => open(null)} change=${change} error=${error}
    removing=${removing} setRemoving=${setRemoving} remove=${remove} tokenAsked=${tokenAsked} setTokenAsked=${setTokenAsked} newToken=${newToken} />`;

  const canAdd = name.trim() && (receives || sends) && !busy;
  return html`<div class="col" style="gap: 16px">
    <${Note}>${tr('Всё, куда приходят твои сердечки: приложения, часы, лампы и Telegram.')} ${tr('Нажми на устройство, чтобы настроить его.')}<//>
    ${failed && html`<div class="small danger">${tr('Не получилось загрузить устройства')}</div>`}
    ${devices && groups(devices).map(([group, list]) => html`<div class="col" style="gap: 6px" key=${group}>
      <${Caption}>${group === 'apps' ? tr('Приложения') : tr('Часы, лампы, платы')}<//>
      <div class="card">
        ${list.map((d, i) => html`<div key=${d.id}>
          ${i > 0 && html`<hr style="margin: 0" />`}
          <button class="row device-row" onClick=${() => open(d.id)}>
            <${KindIcon} d=${d} />
            <span class="col grow" style="min-width: 0">
              <span class="ellipsis" style="font-size: 13.5px">${d.name}</span>
              <${RowStatus} d=${d} ownId=${ownId} />
            </span>
            <${Icon} name="chevronRight" />
          </button>
        </div>`)}
      </div>
      ${group === 'apps' && html`<${Note}>${tr('Входят под твоим аккаунтом, токена у них нет.')}<//>`}
    </div>`)}

    ${adding ? html`<div class="col" style="gap: 10px">
      <${Note}>${tr('Игрушка, лампа или своя плата, которая светится, когда о тебе думают, или отправляет сердечко по кнопке.')}<//>
      <${Field} title=${tr('Название')}>
        <input value=${name} maxlength="40" placeholder=${tr('Например, Котик на полке')} onInput=${(e) => setName(e.target.value)}
          onKeyDown=${(e) => e.key === 'Enter' && add()} />
      <//>
      <div class="card">
        <${SwitchRow} title=${tr('Принимает сердечки')} on=${receives} onChange=${setReceives} />
        <hr style="margin: 0" />
        <${SwitchRow} title=${tr('Отправляет сердечки')} on=${sends} onChange=${setSends} />
      </div>
      <button class="primary" disabled=${!canAdd} onClick=${add}>${busy ? tr('Подключаем…') : tr('Подключить устройство')}</button>
      ${error && html`<div class="small danger">${error}</div>`}
    </div>` : html`<button class="link-row" onClick=${() => setAdding(true)}><span>${tr('+ Подключить свою плату')}</span></button>`}

    <${LinkRow} icon="book" title=${tr('Как подключить свою плату')} onClick=${() => invoke('open_url', { url: SITE + '/docs' })} />
  </div>`;
}

function TimeInput({ value, onChange }) {
  return html`<input type="time" class="time" value=${value} onChange=${(e) => e.target.value && onChange(e.target.value)} />`;
}

function DeviceCard({ d, ownId, back, change, error, removing, setRemoving, remove, tokenAsked, setTokenAsked, newToken }) {
  const [nameText, setNameText] = useState(d.name);
  const parts = sections(d);
  const has = (c) => d.capabilities.includes(c);
  const may = (c) => !Array.isArray(d.requested_capabilities) || d.requested_capabilities.includes(c);
  const rows = [];
  if (parts.includes('receive')) {
    rows.push(html`<${SwitchRow} title=${tr('Получать сердечки')} on=${has('receive')} onChange=${(on) => change(d, { capabilities: on ? ['receive'] : [] })} />`);
  }
  if (parts.includes('does')) {
    const set = (c, on) => change(d, { capabilities: ['receive', 'send'].filter((x) => (x === c ? on : has(x))) });
    rows.push(html`<${SwitchRow} title=${tr('Принимает сердечки')} on=${has('receive')} onChange=${(on) => may('receive') && set('receive', on)} />`);
    rows.push(html`<${SwitchRow} title=${tr('Отправляет сердечки')} on=${has('send')} onChange=${(on) => may('send') && set('send', on)} />`);
  }
  if (parts.includes('who')) {
    const quiet = d.quiet_hours;
    rows.push(html`<${SwitchRow} title=${tr('Кому-нибудь на свете')} on=${!!d.accept_anyone} onChange=${(on) => change(d, { accept_anyone: on })} />`);
    rows.push(html`<${SwitchRow} title=${tr('Тихие часы')} on=${!!quiet} onChange=${(on) => change(d, { quiet_hours: on ? { from: '23:00', to: '08:00', tz: LOCAL_TZ } : null })} />`);
    if (quiet) {
      const set = (key, value) => change(d, { quiet_hours: { ...quiet, [key]: value, tz: quiet.tz || LOCAL_TZ } });
      rows.push(html`<div class="switch-row" style="gap: 8px">
        <span>${tr('с')}</span><${TimeInput} value=${quiet.from} onChange=${(v) => set('from', v)} />
        <span>${tr('до')}</span><${TimeInput} value=${quiet.to} onChange=${(v) => set('to', v)} />
        ${quiet.tz && quiet.tz !== LOCAL_TZ && html`<span class="note grow" style="text-align: right">${quiet.tz}</span>`}
      </div>`);
    }
  }
  if (parts.includes('book')) {
    const value = Array.isArray(d.book) ? 'chosen' : d.book === 'close' ? 'close' : 'all';
    rows.push(html`<div class="switch-row">
      <span class="grow">${tr('Кто в списке')}</span>
      <select class="book" value=${value} onChange=${(e) => e.target.value !== 'chosen' && change(d, { book: e.target.value })}>
        <option value="all">${tr('все из книги')}</option>
        <option value="close">${tr('близкие')}</option>
        ${value === 'chosen' && html`<option value="chosen" disabled>${tr('выбранные на телефоне')}</option>`}
      </select>
    </div>`);
  }
  const rename = () => { const v = nameText.trim(); if (v && v !== d.name) change(d, { name: v }); };
  const till = pausedTill(d);
  const footer = isTelegram(d) ? tr('Сообщением от бота') + '. ' + tr('В боте видна вся книга. Telegram у аккаунта один.')
    : isComputer(d) ? tr('По краям экрана этого компьютера') + '. ' + tr('Это общее с другими твоими приложениями: поменяешь здесь — поменяется и на телефоне. Звук, число сердечек, спокойный режим и язык — только на этом компьютере.')
    : isPhone(d) ? tr('Уведомлением на этот телефон') + '. ' + tr('На телефоне видна вся книга. Звук и вибрация — в настройках самого телефона.')
    : parts.includes('who') ? tr('Сердечки от людей из книги приходят всегда, кроме тихих часов.') : null;
  const note = removalNote(d, ownId);
  const word = removalWord(d, ownId);

  return html`<div class="col" style="gap: 14px">
    <button class="link-row" onClick=${back}><${Icon} name="chevronLeft" /><span>${tr('Устройства')}</span></button>
    <div class="row" style="gap: 12px">
      <${KindIcon} d=${d} big />
      <div class="col grow" style="min-width: 0">
        <div class="title ellipsis">${d.name}</div>
        <span class="note">${cardStatus(d, ownId)}</span>
      </div>
    </div>
    ${till && html`<div class="pause-pill">${tr('На паузе до {time} · снять можно на нём', { time: hhmm(till) })}</div>`}
    ${isTelegram(d) && d.blocked && html`<div class="card small danger" style="background: var(--danger-soft); padding: 10px 12px">
      ${tr('Бот заблокирован, поэтому сердечки не приходят. Разблокируй его в Telegram и включи «Получать сердечки».')}</div>`}
    <div class="col" style="gap: 6px">
      <div class="card">${rows.map((row, i) => html`${i > 0 && html`<hr style="margin: 0" />`}${row}`)}</div>
      ${footer && html`<${Note}>${footer}<//>`}
    </div>
    <${Field} title=${tr('Название')}>
      <input value=${nameText} maxlength="64" onInput=${(e) => setNameText(e.target.value)} onBlur=${rename}
        onKeyDown=${(e) => e.key === 'Enter' && e.target.blur()} />
    <//>
    ${parts.includes('token') && html`<div class="col" style="gap: 6px">
      ${tokenAsked
        ? html`<div class="row" style="gap: 8px; flex-wrap: wrap">
          <span class="small grow">${tr('Старый перестанет работать сразу, и «{name}» отключится, пока ты не вставишь новый в прошивку.', { name: d.name })}</span>
          <button class="pill" onClick=${() => setTokenAsked(false)}>${tr('Отмена')}</button>
          <button class="pill danger-fill" onClick=${() => newToken(d)}>${tr('Выпустить')}</button>
        </div>`
        : html`<${LinkRow} icon="copy" title=${tr('Выпустить новый токен')} onClick=${() => setTokenAsked(true)} />`}
      <${Note}>${tr('Токен показывают один раз. Потерялся — выпусти новый: старый перестанет работать сразу, и новый надо будет вставить в прошивку.')}<//>
    </div>`}
    ${error && html`<div class="small danger">${error}</div>`}
    ${word && html`<div class="col" style="gap: 6px">
      ${removing
        ? html`<div class="row" style="gap: 8px">
          <button class="pill" onClick=${() => setRemoving(false)}>${tr('Нет')}</button>
          <button class="pill danger-fill" onClick=${() => remove(d)}>${word}</button>
        </div>`
        : html`<button class="link-row danger" onClick=${() => setRemoving(true)}><span>${word}</span></button>`}
      ${note && html`<${Note}>${note}<//>`}
    </div>`}
  </div>`;
}

// ---- Аккаунт ---------------------------------------------------------------------

function signedInWith(provider) {
  switch (provider) {
    case 'apple.com': return tr('Вход через Apple');
    case 'google.com': return tr('Вход через Google');
    case 'password': return tr('Вход по почте');
    default: return tr('Книга хранится в аккаунте');
  }
}

function Account({ model }) {
  const [confirm, setConfirm] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState(null);

  const remove = async () => {
    setBusy(true);
    setError(null);
    try {
      await invoke('delete_account');
    } catch (e) {
      setError(String(e));
      setBusy(false);
    }
  };

  // Apple's "Hide my email" gives an address nobody would recognise.
  const hidden = (model.email || '').endsWith('@privaterelay.appleid.com');
  return html`<div class="col" style="gap: 18px">
    <div class="row card" style="gap: 12px; padding: 12px">
      <${Avatar} label=${model.email || '♥'} color=${palette(model.settings.myColor)} size=${38} icon=${hidden ? 'apple' : null} />
      <div class="col grow" style="min-width: 0">
        <span class="ellipsis" style="font-size: 13.5px; font-weight: 600">${hidden ? 'Apple ID' : model.email}</span>
        <span class="note">${hidden ? tr('Почту скрыл Apple') : signedInWith(model.provider)}</span>
        <span class="note row"><button class="link row" style="gap: 2px" onClick=${() => invoke('open_sign_in_methods')}>${tr('Способы входа')}<${Icon} name="arrowUpRight" size=${11} /></button></span>
      </div>
      <button class="small-button" style="flex: none; min-width: 76px; padding: 0 12px" onClick=${() => invoke('sign_out')}>${tr('Выйти')}</button>
    </div>

    <div class="col" style="gap: 6px">
      <${InviteRow} model=${model} />
      <${Note}>${tr('Отправь его тем, кто хочет нажимать, когда думает о тебе.')}<//>
    </div>

    <div class="col" style="gap: 8px">
      ${confirm
        ? html`<div class="small">${tr('Удалить аккаунт и весь список? Это навсегда.')}</div>
          <div class="row" style="gap: 8px">
            <button class="pill" onClick=${() => setConfirm(false)} disabled=${busy}>${tr('Не удалять')}</button>
            <button class="pill danger-fill" onClick=${remove} disabled=${busy}>${tr('Удалить навсегда')}</button>
          </div>`
        : html`<div class="row" style="gap: 10px">
            <div class="col grow">
              <span style="font-size: 13.5px">${tr('Удалить аккаунт')}</span>
              <span class="note">${tr('Вместе с книгой, устройствами и Love ID.')}</span>
            </div>
            <button class="small-button danger" onClick=${() => setConfirm(true)}>${tr('Удалить…')}</button>
          </div>`}
      ${error && html`<div class="small danger">${error}</div>`}
    </div>

    <div class="row" style="gap: 10px">
      <span class="grow" style="font-size: 13.5px">${tr('Язык')}</span>
      <select class="language" value=${model.settings.language || ''} onChange=${(e) => set('language', e.target.value)}>
        <option value="">${tr('Как в системе')}</option>
        ${LANGUAGES.map(([code, name]) => html`<option value=${code}>${name}</option>`)}
      </select>
    </div>

    <${Footer} model=${model} />
  </div>`;
}

/// «Love Around 0.2.21 · Скопировать отчёт для поддержки · Открыть папку с логом»
function Footer({ model }) {
  const [run, said] = useReportAction();
  return html`<div class="col" style="gap: 8px">
    <div class="note center">Love Around ${model.version}
      · <button class="link" style="font-size: inherit" onClick=${() => run('copy_report')}>${tr('Скопировать отчёт для поддержки')}</button>
      · <button class="link" style="font-size: inherit" onClick=${() => invoke('open_log_folder')}>${tr('Открыть папку с логом')}</button></div>
    ${said && html`<${Toast} text=${said.text} bad=${said.bad} />`}
  </div>`;
}

quietBrowser();
render(html`<${Settings} />`, document.getElementById('app'));
