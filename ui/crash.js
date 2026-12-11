// The crash window: the app was started again with --crashed after a panic
// (crash.rs). Only this window, with the report for support.
import {
  html, render, useState, useEffect, useRef, invoke, useDark, useFit, quietBrowser, tr,
  Icon, Toast, reportSize, useReportAction,
} from './lib.js';

function Crash() {
  useDark();
  const root = useRef();
  const [info, setInfo] = useState(null);
  const [run, said] = useReportAction();
  useFit(root, () => invoke('ready'));

  useEffect(() => {
    invoke('crash_info').then(setInfo).catch(() => setInfo({}));
  }, []);

  const card = info?.report;
  const again = info && !info.inLoop;
  return html`<div ref=${root} class="col" style="gap: 14px; padding: 22px 22px 20px">
    <div class="col center" style="gap: 10px; align-items: center">
      <div class="row crash-badge"><${Icon} name="heartBolt" size=${28} /></div>
      <h1 class="crash-title">${tr('Love Around неожиданно закрылся')}</h1>
      <p class="muted" style="margin: 0; max-width: 380px">${tr('Мы записали, что происходило перед этим. Отправь нам отчёт — так мы быстрее найдём причину.')}</p>
    </div>

    <div class="card row report-card" style="gap: 10px">
      <div class="row file-badge"><${Icon} name="file" /></div>
      <div class="col" style="gap: 1px; min-width: 0">
        <div style="font-size: 13.5px; font-weight: 600">${tr('Отчёт для поддержки')}</div>
        <div class="small muted">${card ? `${card.name} · ${reportSize(card.size)} · ` : ''}${tr('журнал работы, версия, Windows')}</div>
      </div>
    </div>

    <div class="note">${tr('«Написать в поддержку» скопирует отчёт и откроет @LoveAroundHelpBot в Telegram — там нажми Ctrl+V и отправь.')} ${tr('В отчёте есть email и id твоего аккаунта; паролей, ключей и сообщений нет.')}</div>

    <details class="more">
      <summary>${tr('Подробности')}</summary>
      <div class="selectable">${info?.version ?? ''} · ${info?.os ?? ''}<br />${info?.reason || tr('Причина не записалась')}</div>
    </details>

    ${info?.inLoop && html`<div class="small muted">${tr('Love Around закрылся несколько раз подряд, поэтому сам он не запустится. Напиши нам — разберёмся.')}</div>`}

    <div class="grid2" style="padding-top: 2px">
      <button class="primary" onClick=${() => run('support')}><${Icon} name="send" />${tr('Написать в поддержку')}</button>
      <button class="secondary" onClick=${() => run('copy_report')}><${Icon} name="copy" />${tr('Скопировать отчёт')}</button>
      <button class="secondary" style=${again ? null : { gridColumn: '1 / -1' }} onClick=${() => invoke('open_log_folder')}><${Icon} name="folder" />${tr('Открыть папку')}</button>
      ${again && html`<button class="secondary" onClick=${() => invoke('start_again')}><${Icon} name="restart" />${tr('Запустить снова')}</button>`}
    </div>
    ${said && html`<${Toast} text=${said.text} bad=${said.bad} />`}
  </div>`;
}

quietBrowser();
render(html`<${Crash} />`, document.getElementById('app'));
