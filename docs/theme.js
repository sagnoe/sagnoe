// Run before first paint. Only explicit overrides need a cookie.
(() => {
  const system = matchMedia('(prefers-color-scheme: dark)');
  const root = document.documentElement;
  function preference() {
    return document.cookie.match(/(?:^|;\s*)noe-theme=(dark|light)(?:;|$)/)?.[1] ?? 'system';
  }
  function apply() {
    const mode = preference();
    const dark = mode === 'system' ? system.matches : mode === 'dark';
    const changed = root.classList.contains('dark') !== dark;
    root.classList.toggle('dark', dark);
    document.querySelectorAll('noe-theme button').forEach(button => {
      button.setAttribute('aria-pressed',String(dark));
      button.title=dark?'Switch to light mode':'Switch to dark mode';
    });
    if (changed) window.dispatchEvent(new Event('noe-theme-change'));
  }
  apply();
  system.addEventListener('change', apply);
  window.addEventListener('pageshow', apply);
  window.addEventListener('focus', apply);

  customElements.define('noe-theme', class extends HTMLElement {
    connectedCallback() {
      if (this.firstElementChild) return;
      this.innerHTML = `
        <button type="button" aria-label="Dark mode" class="inline-flex size-10 cursor-pointer items-center justify-center rounded-lg border border-slate-400 bg-white text-slate-800 dark:border-slate-500 dark:bg-[#181b24] dark:text-slate-100">
          <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path class="dark:hidden" d="M21 14a9 9 0 1 1-11-11 9 9 0 0 0 11 11Z"/>
            <path class="hidden dark:block" d="M16 12a4 4 0 1 1-8 0 4 4 0 1 1 8 0ZM12 2v2m0 16v2M2 12h2m16 0h2M5 5l1 1m12 12 1 1M5 19l1-1M18 6l1-1"/>
          </svg>
        </button>`;
      const button = this.querySelector('button');
      apply();
      button.onclick = () => {
        const mode = root.classList.contains('dark') ? 'light' : 'dark';
        const secure = location.protocol === 'https:' ? '; Secure' : '';
        document.cookie = `noe-theme=${mode}; Max-Age=31536000; Path=/; SameSite=Lax${secure}`;
        apply();
      };
    }
  });
})();
