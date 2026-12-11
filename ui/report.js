// «Сообщить о проблеме…» from the tray: a few words if one wants, and the
// report for support (version, Windows, the log) as one file.
import {
  html, render, useState, useEffect, useRef, invoke, useDark, useFit, quietBrowser, tr,
  Icon, Toast, reportSize, useReportAction,
} from './lib.js';

function Report() {
  useDark();
  const root = useRef();
  useFit(root, () => invoke('ready'));
  const [text, setText] = useState('');
  const [card, setCard] = useState(null);
  const [run, said] = useReportAction();

  useEffect(() => {
    invoke('report_card').then(setCard).catch(() => {});
    const key = (e) => e.key === 'Escape' && invoke('hide');
    addEventListener('keydown', key);
    return () => removeEventListener('keydown', key);
  }, []);

  const act = (command) => run(command, { text }).then((made) => made && setCard(made));
  return html`<div ref=${root} class="col" style="gap: 12px; padding: 18px">
    <div class="title">${tr('Сообщить о проблеме')}</div>
    <label class="field">
      <span class="caption">${tr('Что случилось? Можно не писать')}</span>
      <textarea rows="3" maxlength="4000" value=${text} onInput=${(e) => setText(e.target.value)}></textarea>
    </label>
    <div class="card report-card col">
      <div style="font-size: 13.5px; font-weight: 600">${tr('Отчёт для поддержки')}${card ? ' · ' + reportSize(card.size) : ''}</div>
      <div class="small muted">${tr('Версия, Windows, журнал работы и твой текст — одним файлом. В нём email и id аккаунта, без паролей и ключей.')}</div>
    </div>
    <div class="grid2">
      <button class="primary" onClick=${() => act('support')}><${Icon} name="send" />${tr('Написать в поддержку')}</button>
      <button class="secondary" onClick=${() => act('copy_report')}><${Icon} name="copy" />${tr('Скопировать отчёт')}</button>
    </div>
    <div class="note">${tr('«Написать в поддержку» скопирует отчёт и откроет @LoveAroundHelpBot в Telegram — там нажми Ctrl+V и отправь.')}</div>
    ${said && html`<${Toast} text=${said.text} bad=${said.bad} />`}
  </div>`;
}

quietBrowser();
render(html`<${Report} />`, document.getElementById('app'));
