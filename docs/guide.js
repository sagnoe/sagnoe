const select = selector => document.querySelector(selector);
const root = document.documentElement;
const theme = select('#theme');

function setTheme(dark) {
  root.classList.toggle('dark', dark);
  theme.setAttribute('aria-pressed', dark);
  theme.innerHTML = dark
    ? '<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="4"/><path d="M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1 1m12 12 1 1M5 19l1-1M18 6l1-1"/></svg>'
    : '<svg viewBox="0 0 24 24"><path d="M20.7 14a9 9 0 0 1-10.8-11 9.1 9.1 0 1 0 10.8 11Z"/></svg>';
}
setTheme(matchMedia('(prefers-color-scheme: dark)').matches);
theme.onclick = () => setTheme(!root.classList.contains('dark'));
select('#print').onclick = () => window.print();

function commandBlock(pre) {
  const code = pre.querySelector('code');
  const toolbar = document.createElement('div');
  toolbar.className = 'toolbar';
  toolbar.innerHTML = '<span>Shell</span><button aria-live="polite"><svg viewBox="0 0 24 24"><rect x="8" y="8" width="13" height="13" rx="2"/><path d="M15 5V3H3v12h2"/></svg><span>Copy</span></button>';
  if (pre.dataset.lang === 'http' || code.classList.contains('lang-http')) {
    toolbar.querySelector('span').textContent = 'HTTP headers';
  }
  if (pre.dataset.file) toolbar.querySelector('span').textContent = pre.dataset.file;
  pre.before(toolbar);
  const button = toolbar.querySelector('button');
  const label = button.querySelector('span');
  button.onclick = async () => {
    try {
      await navigator.clipboard.writeText(code.textContent.trimEnd());
      label.textContent = 'Copied';
    } catch {
      window.getSelection().selectAllChildren(code);
      label.textContent = 'Selected';
    }
    setTimeout(() => label.textContent = 'Copy', 2000);
  };
}

// Show the exact files the browser tests run. The same links open on GitHub.
async function showExample(link) {
  const file = link.getAttribute('href').match(/(?:^|\/)(examples\/(?:direct|proxy|site)\/[\w.-]+)$/)?.[1];
  if (!file) return;
  let source = window.$docsify.examples?.[file];
  if (!source) {
    link.href = file;
    const response = await fetch(file).catch(() => null);
    if (!response?.ok) return;
    source = await response.text();
  }
  const details = document.createElement('details');
  const summary = document.createElement('summary');
  summary.textContent = link.textContent;
  const pre = document.createElement('pre');
  pre.dataset.file = file.slice('examples/'.length);
  const code = document.createElement('code');
  code.textContent = source;
  pre.append(code);
  details.append(summary, pre);
  link.parentNode.replaceWith(details);
  commandBlock(pre);
}

function checklist(list) {
  const count = document.createElement('small');
  count.setAttribute('aria-live', 'polite');
  list.previousElementSibling.append(count);
  const items = [...list.children];
  const update = () => count.textContent = `${list.querySelectorAll(':checked').length} of ${items.length} ready`;
  for (const item of items) {
    const label = document.createElement('label');
    label.append(...item.childNodes);
    const box = document.createElement('input');
    box.type = 'checkbox';
    box.onchange = update;
    label.prepend(box);
    item.append(label);
  }
  update();
}

function searchGuide(sections) {
  const dialog = select('dialog');
  const input = dialog.querySelector('input');
  const results = dialog.querySelector('nav');
  const search = () => {
    const query = input.value.trim().toLowerCase();
    results.replaceChildren();
    for (const {link, text} of sections) {
      if (text.toLowerCase().includes(query)) results.append(link.cloneNode(true));
    }
    if (!results.childElementCount) results.textContent = 'No matching sections.';
  };
  input.oninput = search;
  results.onclick = () => dialog.close();
  input.onkeydown = event => {
    if (event.key === 'Enter' || event.key === 'ArrowDown') {
      event.preventDefault();
      if (event.key === 'Enter') results.firstElementChild?.click();
      else results.firstElementChild?.focus();
    }
  };
  select('#find').onclick = () => {
    input.value = '';
    search();
    dialog.showModal();
  };
  document.addEventListener('keydown', event => {
    if (dialog.open || select('.content').inert) return;
    if (event.key === '/' || ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'k')) {
      event.preventDefault();
      select('#find').click();
    }
  });
}

const pages = [
  {path: '/', name: 'Overview'},
  {path: '/install/hetzner', name: 'Hetzner'},
  {path: '/install/kubernetes', name: 'Kubernetes'},
  {path: '/integration', name: 'Connect your site'},
  {path: '/testing', name: 'Testing'},
];

// Search every page, including in the standalone guide.
async function indexGuide() {
  const sections = [];
  searchGuide(sections);
  for (const {path, name} of pages) {
    const file = path === '/' ? 'README.md' : path.slice(1) + '.md';
    const content = window.$docsify.routes?.[path] ?? await fetch(file).then(response => response.text());
    Docsify.slugify.clear();
    for (const section of content.split(/^## /m)) {
      const heading = section.split('\n')[0];
      const intro = heading.startsWith('# ');
      const link = document.createElement('a');
      link.href = '#' + path + (intro ? '' : '?id=' + Docsify.slugify(heading));
      link.textContent = intro ? name : name + ' / ' + heading;
      link.className = 'section-link';
      sections.push({link, text: name + ' ' + section});
    }
    Docsify.slugify.clear();
  }
}

function renderGuide() {
  const article = select('#main');
  const headings = [...article.querySelectorAll('h1,h2')];
  if (!headings.length) return;
  const lead = document.createElement('div');
  lead.className = 'lead';
  const title = headings[0];
  const start = headings.find(heading => heading.textContent.startsWith('1. '));
  title.before(lead);
  lead.append(title, title.nextElementSibling);
  document.title = title.textContent + ' · Nö!';
  if (start) {
    const jump = document.createElement('a');
    jump.className = 'start';
    jump.href = start.querySelector('a').hash;
    jump.innerHTML = 'Start installation <svg viewBox="0 0 24 24"><path d="M12 4v16m-7-7 7 7 7-7"/></svg>';
    lead.append(jump);
    checklist(article.querySelector('ul'));
  } else if (title.id === 'install-halt9000') {
    article.querySelector('ul')?.classList.add('choices');
  }

  const nav = select('.sidebar-nav');
  const currentPath = location.hash.split('?')[0] || '#/';
  nav.innerHTML = '<p>Getting started</p><ul></ul><p>Install</p><ul></ul><p>On this page</p><ul></ul>';
  const [home, install, contents] = nav.querySelectorAll('ul');
  for (const {name, path} of pages) {
    const link = document.createElement('a');
    link.className = 'section-link';
    link.href = '#' + path;
    link.textContent = name;
    if (link.hash === currentPath) link.setAttribute('aria-current', 'page');
    const item = document.createElement('li');
    item.append(link);
    (path.startsWith('/install/') ? install : home).append(item);
  }
  const sections = headings.slice(1).map(heading => {
    const link = heading.querySelector('a').cloneNode(true);
    link.className = 'section-link';
    const name = heading.textContent.trim();
    const step = name.match(/^(\d+)\. (.*)/);
    if (step) {
      heading.dataset.step = link.dataset.step = step[1];
      heading.querySelector('span').textContent = step[2];
    }
    link.textContent = heading.textContent;
    const item = document.createElement('li');
    item.append(link);
    contents.append(item);
    return {heading, link};
  });
  const currentSection = () => {
    const last = window.scrollY + innerHeight >= root.scrollHeight - 2;
    const current = sections.findLast(({heading}) => last || heading.getBoundingClientRect().top <= 130);
    if (current?.link.hasAttribute('aria-current')) return;
    contents.querySelector('[aria-current]')?.removeAttribute('aria-current');
    current?.link.setAttribute('aria-current', 'location');
  };
  window.onscroll = window.onresize = currentSection;
  currentSection();
  article.querySelectorAll('pre').forEach(commandBlock);
  article.querySelectorAll('p > a[href*="examples/"]:only-child').forEach(showExample);
}

window.$docsify = {
  maxLevel: 2,
  auto2top: true,
  plugins: [hook => {
    hook.doneEach(renderGuide);
    hook.ready(indexGuide);
  }]
};
