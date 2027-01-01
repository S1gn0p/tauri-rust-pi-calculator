import { hydrateIcons, icon } from './icons.js';

/* --------------------------------------------------------------------------
   I18n (default: English)
   -------------------------------------------------------------------------- */
const I18N = {
  en: {
    documentTitle: 'Pi Calculator',
    navCompute: 'Compute',
    navMemory: 'Memory Settings',
    navToggleTitle: 'Expand / collapse navigation',
    navToggleAria: 'Expand or collapse navigation',
    languageLabel: 'Language',
    titleCompute: 'Pi Calculator',
    subtitleCompute: 'Chudnovsky formula + binary splitting · exact integer arithmetic, every digit correct',
    computeControl: 'Computation Control',
    copyPreview: 'Copy preview',
    copied: 'Copied',
    copyFailed: 'Copy failed',
    statDigits: 'Decimal digits',
    statMemory: 'Estimated memory',
    statElapsed: 'Active time',
    statSpeed: 'Speed',
    start: 'Start',
    pause: 'Pause',
    resume: 'Resume',
    clear: 'Clear',
    saveRecord: 'Save Record',
    saveDesc: 'Results are saved as <code>pi_&lt;timestamp&gt;_&lt;digits&gt;digits.txt</code> in the app folder.',
    copyPath: 'Copy path',
    notSavedYet: 'Not saved yet',
    saveMetaIdle: 'Pausing keeps the result in memory. "Clear" or closing the window saves first, then releases memory.',
    titleMemory: 'Memory Settings',
    subtitleMemory: 'Limit memory usage during computation to avoid exhausting system memory.',
    customLimit: 'Custom Memory Limit',
    limitHint: ({ gb }) => `Default is 80% of physical memory (${gb} GB). You can type a value directly.`,
    limitInputAria: 'Memory limit (MB)',
    limitSliderAria: 'Memory limit slider',
    limitEquivalent: ({ gb, mb }) => `About ${gb} GB (${mb} MB)`,
    resetDefault: 'Reset to 80% default',
    unlimited: 'No Limit',
    unlimitedDesc: 'Do not set a manual memory limit. If system memory is nearly exhausted, a checkpoint is saved and computation stops. When enabled, the custom limit controls above are disabled.',
    unlimitedAria: 'No limit',
    systemInfo: 'System Information',
    systemInfoDesc: 'Detected via GlobalMemoryStatusEx (Windows) / /proc/meminfo.',
    sysTotal: 'Total physical memory',
    sysLimit: 'Effective limit',
    detecting: 'Detecting…',
    memoryFallback: 'Physical memory not detected (fallback to 4 GB)',
    unlimitedActive: 'No limit (auto-save on low memory)',
    statusReady: 'Ready. Click "Start" to begin.',
    statusComputing: 'Computing with the Chudnovsky binary-splitting algorithm…',
    statusPaused: 'Paused. The computed digits remain in memory and you can resume anytime.',
    statusClearing: 'Saving and clearing…',
    statusCleared: 'Cleared. Computation memory has been released.',
    statusClearedSaved: ({ digits }) => `Cleared and saved · ${digits} decimal digits`,
    statusSaveMetaCleared: ({ digits }) => `Cleared and saved · ${digits} decimal digits`,
    badgeIdle: 'Not started',
    badgeComputing: 'Computing',
    badgePaused: 'Paused',
    badgeFinished: 'Stopped',
    speedZero: '0 digits/s',
    speedM: ({ v }) => `${v} M digits/s`,
    speed: ({ v }) => `${v} digits/s`,
    actionFailed: ({ err }) => `Action failed: ${err}`,
    clearFailed: ({ err }) => `Clear failed: ${err}`,
    backendError: ({ err }) => `Cannot connect to backend: ${err}`,
    unknownError: 'An unknown error occurred',
    reasonLimit: 'Memory limit reached. Saved and stopped automatically.',
    reasonLowMemory: 'System memory is low. Saved and stopped automatically.',
    savedReason: ({ reason, digits }) => `${reason} · ${digits} decimal digits`,
  },
  zh: {
    documentTitle: 'π 计算器',
    navCompute: '计算界面',
    navMemory: '内存设置',
    navToggleTitle: '展开 / 折叠导航',
    navToggleAria: '展开或折叠导航',
    languageLabel: '语言',
    titleCompute: 'π 计算器',
    subtitleCompute: 'Chudnovsky 公式 + 二分算法 · 精确整数运算，逐位无误差',
    computeControl: '计算控制',
    copyPreview: '复制预览',
    copied: '已复制',
    copyFailed: '复制失败',
    statDigits: '已计算小数位',
    statMemory: '估算内存占用',
    statElapsed: '有效运行时间',
    statSpeed: '计算速度',
    start: '开始计算',
    pause: '暂停计算',
    resume: '继续计算',
    clear: '清 0',
    saveRecord: '保存记录',
    saveDesc: '结果自动保存为 <code>pi_时间_位数digits.txt</code>，位于程序同文件夹',
    copyPath: '复制路径',
    notSavedYet: '尚未保存',
    saveMetaIdle: '暂停后继续计算不会清理结果；「清 0」或关闭窗口会先保存再释放内存',
    titleMemory: '内存设置',
    subtitleMemory: '限制计算期间的内存占用，避免系统内存耗尽',
    customLimit: '自定义内存上限',
    limitHint: ({ gb }) => `默认值为本机物理内存的 80%（${gb} GB），可直接选中数字用键盘修改`,
    limitInputAria: '内存上限（MB）',
    limitSliderAria: '内存上限滑块',
    limitEquivalent: ({ gb, mb }) => `约 ${gb} GB（${mb} MB）`,
    resetDefault: '恢复默认 80%',
    unlimited: '无上限',
    unlimitedDesc: '不设置人为内存上限。当系统可用内存接近耗尽时，自动保存检查点并停止计算；开启后上方的自定义内存设置会变灰不可用。',
    unlimitedAria: '无上限',
    systemInfo: '系统信息',
    systemInfoDesc: '由 GlobalMemoryStatusEx（Windows）/ /proc/meminfo 检测',
    sysTotal: '物理内存总量',
    sysLimit: '当前生效上限',
    detecting: '检测中…',
    memoryFallback: '未检测到物理内存（按 4 GB 回退）',
    unlimitedActive: '无上限（低内存自动保存）',
    statusReady: '就绪，点击「开始计算」',
    statusComputing: '正在以 Chudnovsky 二分算法高速计算…',
    statusPaused: '已暂停：已算出的圆周率保留在内存中，可随时继续',
    statusClearing: '正在保存并清 0…',
    statusCleared: '已清 0，计算内存已释放',
    statusClearedSaved: ({ digits }) => `已清 0 并保存 · ${digits} 位小数`,
    statusSaveMetaCleared: ({ digits }) => `已清 0 并保存 · ${digits} 位小数`,
    badgeIdle: '未开始',
    badgeComputing: '计算中',
    badgePaused: '已暂停',
    badgeFinished: '已停止',
    speedZero: '0 位/秒',
    speedM: ({ v }) => `${v} 百万位/秒`,
    speed: ({ v }) => `${v} 位/秒`,
    actionFailed: ({ err }) => `操作失败：${err}`,
    clearFailed: ({ err }) => `清 0 失败：${err}`,
    backendError: ({ err }) => `无法连接后端：${err}`,
    unknownError: '发生未知错误',
    reasonLimit: '已达到自定义内存上限，已自动保存并停止',
    reasonLowMemory: '系统可用内存不足，已自动保存并停止',
    savedReason: ({ reason, digits }) => `${reason} · 共 ${digits} 位小数`,
  },
};

function normalizeLang(lang) {
  return lang === 'zh' ? 'zh' : 'en';
}

function detectInitialLang() {
  try {
    const saved = localStorage.getItem('pi-lang');
    if (saved === 'en' || saved === 'zh') return saved;
  } catch { /* ignore */ }
  return 'en'; // default English
}

/* --------------------------------------------------------------------------
   Tauri IPC helpers (withGlobalTauri = true)
   -------------------------------------------------------------------------- */
const tauri = window.__TAURI__;
const invoke = (cmd, args = {}) =>
  tauri?.core?.invoke(cmd, args) ?? Promise.reject(new Error(ui.lang === 'zh' ? '当前不在 Tauri 环境中' : 'Not running inside Tauri'));
const listen = (name, handler) =>
  tauri?.event?.listen(name, handler) ?? Promise.resolve(() => {});

/* --------------------------------------------------------------------------
   State
   -------------------------------------------------------------------------- */
const ui = {
  lang: detectInitialLang(),
  state: 'idle', // idle | computing | paused | finished
  digits: 0,
  head: '3.',
  tail: '',
  lastPath: '',
  lastSaveMetaKey: 'saveMetaIdle',
  lastSaveMetaVars: null,
  statusKey: 'statusReady',
  statusVars: null,
  statusRaw: '',
  limitMb: 4096,
  defaultLimitMb: 4096,
  sliderMaxMb: 4096,
  unlimited: false,
  saveTimer: null,
};

function t(key, vars) {
  const dict = I18N[ui.lang] || I18N.en;
  const val = dict[key] ?? I18N.en[key] ?? key;
  return typeof val === 'function' ? val(vars || {}) : val;
}

function locale() {
  return ui.lang === 'zh' ? 'zh-CN' : 'en-US';
}

const $ = (id) => document.getElementById(id);
const els = {
  shell: $('appShell'),
  navView: $('navView'),
  paneToggle: $('paneToggle'),
  navItems: $('navItems'),
  navIndicator: $('navIndicator'),
  statusText: $('statusText'),
  progressRing: $('progressRing'),
  progressRingSvg: $('progressRing')?.querySelector('svg'),
  stateBadge: $('stateBadge'),
  digitsHead: $('digitsHead'),
  digitsEllipsis: $('digitsEllipsis'),
  digitsTail: $('digitsTail'),
  digitsViewport: $('digitsViewport'),
  statDigits: $('statDigits'),
  statMemory: $('statMemory'),
  statElapsed: $('statElapsed'),
  statSpeed: $('statSpeed'),
  primaryBtn: $('primaryBtn'),
  primaryIcon: $('primaryIcon'),
  primaryLabel: $('primaryLabel'),
  clearBtn: $('clearBtn'),
  copyBtn: $('copyBtn'),
  savePath: $('savePath'),
  saveMeta: $('saveMeta'),
  copyPathBtn: $('copyPathBtn'),
  limitCard: $('limitCard'),
  limitInput: $('limitInput'),
  limitSlider: $('limitSlider'),
  limitHint: $('limitHint'),
  limitEquivalent: $('limitEquivalent'),
  sliderMaxLabel: $('sliderMaxLabel'),
  resetLimitBtn: $('resetLimitBtn'),
  unlimitedToggle: $('unlimitedToggle'),
  sysTotal: $('sysTotal'),
  sysLimit: $('sysLimit'),
};

const fmtInt = (n) => Math.round(n).toLocaleString(locale());

function formatBytes(bytes) {
  if (!bytes || bytes < 1024) return `${bytes || 0} B`;
  if (bytes < 1024 ** 2) return `${(bytes / 1024).toFixed(0)} KB`;
  if (bytes < 1024 ** 3) return `${(bytes / 1024 ** 2).toFixed(1)} MB`;
  return `${(bytes / 1024 ** 3).toFixed(2)} GB`;
}

/* --------------------------------------------------------------------------
   Theme: follows Windows apps light/dark + live OS changes
   -------------------------------------------------------------------------- */
const mql = window.matchMedia('(prefers-color-scheme: dark)');
function applyTheme(dark) {
  document.documentElement.classList.toggle('theme-dark', !!dark);
}
mql.addEventListener?.('change', (e) => applyTheme(e.matches));
applyTheme(mql.matches);

/* --------------------------------------------------------------------------
   Fluent Reveal highlight (pointer-following soft glow)
   -------------------------------------------------------------------------- */
document.addEventListener('pointermove', (e) => {
  const target = e.target?.closest?.('.reveal-target');
  if (!target) return;
  const rect = target.getBoundingClientRect();
  target.style.setProperty('--mx', `${e.clientX - rect.left}px`);
  target.style.setProperty('--my', `${e.clientY - rect.top}px`);
}, { passive: true });

/* --------------------------------------------------------------------------
   NavigationView: sliding blue indicator + collapsible pane
   -------------------------------------------------------------------------- */
function moveIndicator(animate = false) {
  const active = els.navItems.querySelector('.nav-item.active');
  if (!active) return;
  const top = active.offsetTop + (active.offsetHeight - 18) / 2;
  const target = `translateY(${top}px)`;
  if (!animate || window.matchMedia('(prefers-reduced-motion: reduce)').matches) {
    els.navIndicator.style.transform = target;
    return;
  }
  const current = getComputedStyle(els.navIndicator).transform;
  els.navIndicator.getAnimations().forEach((animation) => animation.cancel());
  const from = current === 'none' ? 'translateY(12px)' : current;
  els.navIndicator.style.transform = from;
  els.navIndicator.animate(
    [{ transform: from }, { transform: target }],
    { duration: 230, easing: 'cubic-bezier(0.2, 0, 0, 1)', fill: 'forwards' }
  );
}

function switchPage(name) {
  const nextPage = document.getElementById(`page-${name}`);
  if (!nextPage || nextPage.classList.contains('active')) return;
  document.querySelectorAll('.page').forEach((p) =>
    p.classList.toggle('active', p.id === `page-${name}`)
  );
  document.querySelectorAll('.nav-item').forEach((item) => {
    const active = item.dataset.page === name;
    item.classList.toggle('active', active);
    if (active) item.setAttribute('aria-current', 'page');
    else item.removeAttribute('aria-current');
  });
  nextPage.getAnimations().forEach((animation) => animation.cancel());
  if (!window.matchMedia('(prefers-reduced-motion: reduce)').matches) {
    nextPage.animate(
      [{ opacity: 0, transform: 'translateY(12px)' }, { opacity: 1, transform: 'translateY(0)' }],
      { duration: 230, easing: 'cubic-bezier(0.2, 0, 0, 1)' }
    );
  }
  moveIndicator(true);
}

document.querySelectorAll('.nav-item').forEach((item) => {
  item.addEventListener('click', () => switchPage(item.dataset.page));
});
els.paneToggle.addEventListener('click', () => {
  const reduceMotion = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  const currentColumns = getComputedStyle(els.shell).gridTemplateColumns;
  els.shell.getAnimations().forEach((animation) => animation.cancel());
  const collapsing = !els.shell.classList.contains('collapsed');
  const navWidth = parseFloat(getComputedStyle(document.documentElement).getPropertyValue(
    collapsing ? '--nav-collapsed' : '--nav-expanded'
  ));
  els.shell.classList.toggle('collapsed', collapsing);
  if (!reduceMotion) {
    const remainingWidth = Math.max(0, els.shell.clientWidth - navWidth);
    els.shell.animate(
      [
        { gridTemplateColumns: currentColumns },
        { gridTemplateColumns: `${navWidth}px ${remainingWidth}px` },
      ],
      { duration: 230, easing: 'cubic-bezier(0.2, 0, 0, 1)' }
    );
  }
});
els.shell.addEventListener('transitionend', (e) => {
  if (e.propertyName === 'grid-template-columns') moveIndicator();
});
window.addEventListener('resize', moveIndicator);

/* --------------------------------------------------------------------------
   Digits display: keep complete digits in JS, render bounded preview
   -------------------------------------------------------------------------- */
function renderDigits() {
  const text = ui.head + ui.tail;
  const total = 2 + ui.digits; // "3." + fractional digits
  if (text.length >= total) {
    els.digitsHead.textContent = text;
    els.digitsTail.textContent = '';
    els.digitsEllipsis.hidden = true;
  } else {
    els.digitsHead.textContent = ui.head;
    els.digitsTail.textContent = ui.tail;
    els.digitsEllipsis.hidden = false;
  }
  els.digitsViewport.scrollTop = 0;
}

function showDigitPreview(payload) {
  if (payload.head) {
    const digits = payload.head;
    ui.head = digits.length ? `${digits[0]}.${digits.slice(1)}` : '3.';
    ui.tail = payload.chunk || '';
  }
  ui.digits = payload.digits || 0;
  renderDigits();
}

function resetDigits() {
  ui.digits = 0;
  ui.head = '3.';
  ui.tail = '';
  renderDigits();
}

/* --------------------------------------------------------------------------
   Compute control state machine
   -------------------------------------------------------------------------- */
function setStatus(key, vars) {
  ui.statusKey = key;
  ui.statusVars = vars || null;
  ui.statusRaw = '';
  els.statusText.textContent = t(key, vars);
}
function setStatusRaw(text) {
  ui.statusRaw = text;
  ui.statusKey = '';
  ui.statusVars = null;
  els.statusText.textContent = text;
}

function setState(state, messageKey, messageVars, rawMessage) {
  const same = ui.state === state && !messageKey && !rawMessage;
  ui.state = state;
  const computing = state === 'computing';
  els.progressRing.hidden = !computing;
  els.stateBadge.className = `state-badge${computing ? ' running' : state === 'paused' ? ' paused' : ''}`;
  els.stateBadge.textContent = computing ? t('badgeComputing') : state === 'paused' ? t('badgePaused') : state === 'finished' ? t('badgeFinished') : t('badgeIdle');

  if (computing) {
    els.primaryIcon.innerHTML = icon('pause');
    els.primaryLabel.textContent = t('pause');
    els.primaryBtn.classList.add('is-pause');
  } else {
    els.primaryIcon.innerHTML = icon('play');
    els.primaryLabel.textContent = state === 'paused' ? t('resume') : t('start');
    els.primaryBtn.classList.remove('is-pause');
  }
  els.clearBtn.disabled = !computing && state !== 'paused' && ui.digits === 0;
  if (rawMessage) setStatusRaw(rawMessage);
  else if (messageKey) setStatus(messageKey, messageVars);
  else if (!same && !ui.statusRaw && ui.statusKey) setStatus(ui.statusKey, ui.statusVars);
}

function updateStats({ digits, estimatedBytes, elapsedMs, speed }) {
  if (digits !== undefined) els.statDigits.textContent = fmtInt(digits);
  if (estimatedBytes > 0) els.statMemory.textContent = formatBytes(estimatedBytes);
  if (elapsedMs > 0) els.statElapsed.textContent = `${(elapsedMs / 1000).toFixed(1)} s`;
  if (speed !== undefined && speed >= 0) {
    els.statSpeed.textContent = speed <= 0
      ? t('speedZero')
      : speed >= 1e6
        ? t('speedM', { v: (speed / 1e6).toLocaleString(locale(), { minimumFractionDigits: 2, maximumFractionDigits: 2 }) })
        : t('speed', { v: fmtInt(speed) });
  }
}

function setSaved(path, metaKey, metaVars, rawMeta) {
  ui.lastPath = path || '';
  els.savePath.textContent = path || t('notSavedYet');
  els.savePath.title = path || '';
  if (rawMeta) {
    ui.lastSaveMetaKey = '';
    ui.lastSaveMetaVars = null;
    els.saveMeta.textContent = rawMeta;
  } else if (metaKey) {
    ui.lastSaveMetaKey = metaKey;
    ui.lastSaveMetaVars = metaVars || null;
    els.saveMeta.textContent = t(metaKey, metaVars);
  }
}

function renderSavedMeta() {
  if (!ui.lastSaveMetaKey) return;
  els.saveMeta.textContent = t(ui.lastSaveMetaKey, ui.lastSaveMetaVars);
}

function localizeReason(reason) {
  if (!reason) return '';
  if (reason.includes('内存上限') || reason.toLowerCase().includes('memory limit')) return t('reasonLimit');
  if (reason.includes('可用内存不足') || reason.toLowerCase().includes('low memory') || reason.toLowerCase().includes('system memory')) return t('reasonLowMemory');
  return reason;
}

function applyLanguage(lang) {
  ui.lang = normalizeLang(lang);
  try { localStorage.setItem('pi-lang', ui.lang); } catch { /* ignore */ }
  document.documentElement.lang = ui.lang === 'zh' ? 'zh-CN' : 'en';
  document.title = t('documentTitle');

  document.querySelectorAll('[data-i18n]').forEach((el) => {
    const key = el.dataset.i18n;
    const val = t(key, {
      gb: (ui.defaultLimitMb / 1024).toFixed(2),
      mb: fmtInt(ui.limitMb),
      digits: fmtInt(ui.digits),
    });
    if (el.dataset.i18nHtml) el.innerHTML = val;
    else el.textContent = val;
  });
  document.querySelectorAll('[data-i18n-title]').forEach((el) => { el.title = t(el.dataset.i18nTitle); });
  document.querySelectorAll('[data-i18n-aria]').forEach((el) => { el.setAttribute('aria-label', t(el.dataset.i18nAria)); });

  document.querySelectorAll('.lang-option[data-lang]').forEach((btn) => {
    const active = btn.dataset.lang === ui.lang;
    btn.classList.toggle('active', active);
    btn.setAttribute('aria-pressed', active ? 'true' : 'false');
  });

  // Refresh dynamic bits
  setState(ui.state); // refresh badge/button labels
  if (ui.statusRaw) els.statusText.textContent = ui.statusRaw;
  else setStatus(ui.statusKey || 'statusReady', ui.statusVars);
  renderSavedMeta();
  if (!ui.lastPath) els.savePath.textContent = t('notSavedYet');
  els.limitHint.textContent = t('limitHint', { gb: (ui.defaultLimitMb / 1024).toFixed(2) });
  updateMemoryLabels(ui.limitMb);
  // refresh stats formatting
  els.statDigits.textContent = fmtInt(ui.digits);
  // keep memory/elapsed/speed as-is except speed zero case
  if (els.statSpeed.textContent === '0 位/秒' || els.statSpeed.textContent === '0 digits/s') {
    els.statSpeed.textContent = t('speedZero');
  }
  // copy buttons reset labels if not in transient copied state
  if (els.copyBtn.textContent !== (ui.lang === 'zh' ? '已复制' : 'Copied') && els.copyBtn.textContent !== (ui.lang === 'zh' ? '复制失败' : 'Copy failed')) {
    els.copyBtn.textContent = t('copyPreview');
  }
  if (els.copyPathBtn.textContent !== (ui.lang === 'zh' ? '已复制' : 'Copied')) {
    els.copyPathBtn.textContent = t('copyPath');
  }
}

async function primaryAction() {
  try {
    if (ui.state === 'computing') {
      await invoke('pause_calculation');
      setState('paused', 'statusPaused');
    } else if (ui.state === 'paused') {
      await invoke('resume_calculation');
      setState('computing', 'statusComputing');
    } else {
      resetDigits();
      updateStats({ digits: 0, estimatedBytes: 0, elapsedMs: 0, speed: 0 });
      await invoke('start_calculation');
      setState('computing', 'statusComputing');
    }
  } catch (err) {
    setStatus('actionFailed', { err: String(err) });
  }
}

async function clearAction() {
  try {
    setState('computing', 'statusClearing');
    await invoke('clear_calculation');
  } catch (err) {
    setStatus('clearFailed', { err: String(err) });
  }
}

els.primaryBtn.addEventListener('click', primaryAction);
els.clearBtn.addEventListener('click', clearAction);
els.copyBtn.addEventListener('click', async () => {
  const text = `3.${ui.head.slice(2)}${ui.tail}`;
  try {
    await navigator.clipboard.writeText(text);
    els.copyBtn.textContent = t('copied');
    setTimeout(() => (els.copyBtn.textContent = t('copyPreview')), 1200);
  } catch {
    els.copyBtn.textContent = t('copyFailed');
    setTimeout(() => (els.copyBtn.textContent = t('copyPreview')), 1200);
  }
});
els.copyPathBtn.addEventListener('click', async () => {
  if (!ui.lastPath) return;
  try {
    await navigator.clipboard.writeText(ui.lastPath);
    els.copyPathBtn.textContent = t('copied');
    setTimeout(() => (els.copyPathBtn.textContent = t('copyPath')), 1200);
  } catch { /* ignore */ }
});

/* --------------------------------------------------------------------------
   Memory page controls
   -------------------------------------------------------------------------- */
function syncSliderFill() {
  const min = Number(els.limitSlider.min) || 1;
  const max = Number(els.limitSlider.max) || 4096;
  const val = Number(els.limitSlider.value);
  const pct = ((val - min) * 100) / Math.max(1, max - min);
  els.limitSlider.style.setProperty('--fill', `${pct}%`);
}

function updateMemoryLabels(mb) {
  const gb = (mb / 1024).toFixed(2);
  els.limitEquivalent.textContent = t('limitEquivalent', { gb, mb: fmtInt(mb) });
  els.sysLimit.textContent = ui.unlimited ? t('unlimitedActive') : `${gb} GB`;
  syncSliderFill();
}

function commitLimit(mb) {
  const clamped = Math.max(1, Math.min(ui.sliderMaxMb, Math.round(mb)));
  ui.limitMb = clamped;
  els.limitInput.value = String(clamped);
  els.limitSlider.value = String(clamped);
  updateMemoryLabels(clamped);
  clearTimeout(ui.saveTimer);
  ui.saveTimer = setTimeout(() => {
    invoke('set_memory_limit_mb', { mb: clamped }).catch(() => {});
  }, 60);
}

els.limitSlider.addEventListener('input', () => commitLimit(Number(els.limitSlider.value)));
els.limitInput.addEventListener('keydown', (e) => {
  if (e.key === 'Enter') {
    e.preventDefault();
    const parsed = Number(els.limitInput.value.replace(/[^\d]/g, ''));
    commitLimit(Number.isFinite(parsed) && parsed > 0 ? parsed : ui.limitMb);
    els.limitInput.blur();
  }
});
els.limitInput.addEventListener('blur', () => {
  const parsed = Number(els.limitInput.value.replace(/[^\d]/g, ''));
  commitLimit(Number.isFinite(parsed) && parsed > 0 ? parsed : ui.limitMb);
});

function setUnlimitedUI(unlimited) {
  ui.unlimited = unlimited;
  els.unlimitedToggle.checked = unlimited;
  els.limitCard.classList.toggle('is-disabled', unlimited);
  els.limitInput.disabled = unlimited;
  els.limitSlider.disabled = unlimited;
  els.resetLimitBtn.disabled = unlimited;
  updateMemoryLabels(ui.limitMb);
}

els.unlimitedToggle.addEventListener('change', () => {
  const on = els.unlimitedToggle.checked;
  setUnlimitedUI(on);
  invoke('set_unlimited', { unlimited: on }).catch(() => {});
  if (!on) commitLimit(ui.defaultLimitMb); // Rust resets to the 80% default
});

els.resetLimitBtn.addEventListener('click', () => {
  if (ui.unlimited) {
    setUnlimitedUI(false);
    invoke('set_unlimited', { unlimited: false }).catch(() => {});
  }
  commitLimit(ui.defaultLimitMb);
});

/* --------------------------------------------------------------------------
   Worker events
   -------------------------------------------------------------------------- */
async function init() {
  hydrateIcons();
  els.paneToggle.innerHTML = icon('menu');
  document.querySelectorAll('.lang-option[data-lang]').forEach((btn) => {
    btn.addEventListener('click', () => applyLanguage(btn.dataset.lang));
  });
  moveIndicator();
  renderDigits();
  setSaved('', 'saveMetaIdle');
  setState('idle', 'statusReady');
  applyLanguage(ui.lang);

  try {
    const init = await invoke('initial_state');
    ui.sliderMaxMb = Math.max(4096, Math.round((init.totalMemoryBytes || 0) / 1024 / 1024));
    ui.defaultLimitMb = init.defaultLimitMb || 4096;
    ui.limitMb = init.limitMb || ui.defaultLimitMb;

    els.limitSlider.max = String(ui.sliderMaxMb);
    els.sliderMaxLabel.textContent = `${fmtInt(ui.sliderMaxMb)} MB`;
    els.sysTotal.textContent = init.totalMemoryLabel || t('memoryFallback');
    commitLimit(ui.limitMb);
    setUnlimitedUI(!!init.unlimited);
    applyLanguage(ui.lang); // refresh labels with real default memory

    if (init.darkMode) applyTheme(true);
    if (init.micaApplied) document.documentElement.classList.add('native-mica');
  } catch (err) {
    setStatus('backendError', { err: String(err) });
  }

  await listen('pi-event', ({ payload }) => {
    switch (payload.type) {
      case 'progress':
        showDigitPreview(payload);
        updateStats(payload);
        setState('computing');
        break;
      case 'paused':
        updateStats(payload);
        setState('paused', 'statusPaused');
        break;
      case 'stopped': {
        const reason = localizeReason(payload.reason);
        setSaved(payload.path || '', 'savedReason', { reason, digits: fmtInt(payload.digits) });
        setState('finished', null, null, reason);
        break;
      }
      case 'cleared':
        if (payload.error) setStatusRaw(payload.error);
        else if (payload.path) {
          setSaved(payload.path, 'statusSaveMetaCleared', { digits: fmtInt(ui.digits) });
        } else {
          setSaved('', 'saveMetaIdle');
        }
        resetDigits();
        updateStats({ digits: 0, estimatedBytes: 0, elapsedMs: 0, speed: 0 });
        setState('finished', payload.error ? null : 'statusCleared', null, payload.error || '');
        break;
      case 'error':
        setStatusRaw(payload.message || t('unknownError'));
        break;
    }
  });
}

init();
