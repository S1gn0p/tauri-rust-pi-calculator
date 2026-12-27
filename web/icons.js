// Fluent / WinUI 3 style 20px outline icons (hand-authored SVG paths).

const icons = {
  menu: `<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"><path d="M3 5.5h14M3 10h14M3 14.5h14"/></svg>`,
  calculator: `<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round"><rect x="3.5" y="2.5" width="13" height="15" rx="2"/><path d="M6 6h8v2.5H6zM6.5 11.5h1.5M10 11.5h1.5M13.5 11.5h.5M6.5 14.5h1.5M10 14.5h1.5M13.5 14.5h.5"/></svg>`,
  memory: `<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><rect x="4" y="4" width="12" height="12" rx="2"/><rect x="7" y="7" width="6" height="6" rx="1"/><path d="M7 2v2M10 2v2M13 2v2M7 16v2M10 16v2M13 16v2M2 7h2M2 10h2M2 13h2M16 7h2M16 10h2M16 13h2"/></svg>`,
  play: `<svg viewBox="0 0 20 20" fill="currentColor"><path d="M6 3.8a1 1 0 0 1 1.53-.85l9 6.2a1 1 0 0 1 0 1.7l-9 6.2A1 1 0 0 1 6 16.2V3.8z"/></svg>`,
  pause: `<svg viewBox="0 0 20 20" fill="currentColor"><rect x="4.5" y="3.5" width="4" height="13" rx="1.2"/><rect x="11.5" y="3.5" width="4" height="13" rx="1.2"/></svg>`,
  clear: `<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 6h13M8 6V4.2a1 1 0 0 1 1-1h2a1 1 0 0 1 1 1V6M5.5 6l.8 10a1.5 1.5 0 0 0 1.5 1.4h4.4a1.5 1.5 0 0 0 1.5-1.4L14.5 6M8.5 9.5v5M11.5 9.5v5"/></svg>`,
};

export function icon(name) {
  return icons[name] || '';
}

export function hydrateIcons(root = document) {
  root.querySelectorAll('[data-icon]').forEach((el) => {
    el.innerHTML = icon(el.dataset.icon);
  });
}
