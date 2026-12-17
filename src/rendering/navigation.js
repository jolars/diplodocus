(() => {
  const disclosure = document.querySelector('.nav-disclosure');
  const sidebar = document.querySelector('.layout > nav');
  const narrow = matchMedia('(max-width:760px)');
  const wide = matchMedia('(min-width:1100px)');
  const menu = document.querySelector('.mobile-menu');
  const closeMenu = () => { menu.open = false; };
  document.addEventListener('click', event => {
    if (!menu.contains(event.target) || event.target.closest('a[href]')) closeMenu();
  });
  document.addEventListener('keydown', event => {
    if (event.key !== 'Escape' || !menu.open) return;
    closeMenu();
    menu.querySelector('summary').focus({ preventScroll: true });
  });
  narrow.addEventListener('change', closeMenu);
  document.addEventListener('diplodocus:page-change', closeMenu);
  for (const dropdown of document.querySelectorAll('.repository-menu, .api-menu')) {
    const closeDropdown = () => { dropdown.open = false; };
    document.addEventListener('click', event => {
      if (!dropdown.contains(event.target) || event.target.closest('a[href]')) closeDropdown();
    });
    document.addEventListener('keydown', event => {
      if (event.key !== 'Escape' || !dropdown.open) return;
      event.preventDefault();
      closeDropdown();
      dropdown.querySelector('summary').focus({ preventScroll: true });
    });
    narrow.addEventListener('change', closeDropdown);
    document.addEventListener('diplodocus:page-change', closeDropdown);
  }
  const initializeToc = () => {
    const toc = document.querySelector('.toc-disclosure');
    if (!toc) return;
    toc.open = wide.matches;
    toc.dataset.ready = '';
  };
  const drawer = disclosure && sidebar ? document.createElement('dialog') : null;
  const closeDrawer = () => {
    if (drawer.open) drawer.close();
    if (narrow.matches) disclosure.open = false;
  };
  if (drawer) {
    disclosure.open = !narrow.matches;
    disclosure.dataset.ready = '';
    drawer.className = 'documentation-drawer';
    drawer.setAttribute('aria-label', 'Documentation menu');
    drawer.innerHTML = '<div class="drawer-heading"><strong>Menu</strong><button type="button" aria-label="Close menu" autofocus>×</button></div>';
    sidebar.append(drawer);
    const drawerToggle = disclosure.querySelector(':scope > summary');
    drawerToggle.setAttribute('aria-haspopup', 'dialog');
    const placeNavigation = () => {
      closeDrawer();
      const contextual = document.querySelector('.contextual-nav');
      (narrow.matches ? drawer : disclosure).append(contextual);
      disclosure.open = !narrow.matches;
    };
    placeNavigation();
    drawerToggle.addEventListener('click', event => {
      if (!narrow.matches) return;
      event.preventDefault();
      closeMenu();
      disclosure.open = true;
      drawer.showModal();
    });
    drawer.querySelector('button').addEventListener('click', closeDrawer);
    drawer.addEventListener('close', () => {
      if (narrow.matches && !drawer.open) disclosure.open = false;
    });
    drawer.addEventListener('click', event => {
      const bounds = drawer.getBoundingClientRect();
      if (event.target.closest('a[href]') || (event.target === drawer
          && (event.clientX < bounds.left || event.clientX > bounds.right
            || event.clientY < bounds.top || event.clientY > bounds.bottom))) closeDrawer();
    });
    narrow.addEventListener('change', placeNavigation);
  }
  wide.addEventListener('change', initializeToc);
  document.addEventListener('diplodocus:page-change', initializeToc);
  initializeToc();
  document.addEventListener('click', event => {
    const toc = document.querySelector('.toc-disclosure');
    if (wide.matches || !toc?.open) return;
    if (!toc.contains(event.target) || event.target.closest('a[href]')) toc.open = false;
  });
  document.addEventListener('keydown', event => {
    const toc = document.querySelector('.toc-disclosure');
    if (event.key !== 'Escape' || wide.matches || !toc?.open) return;
    event.preventDefault();
    toc.open = false;
    toc.querySelector('summary').focus({ preventScroll: true });
  });
  // Responsive navigation can change the sticky header's height.
  const header = document.querySelector('header');
  const updateHeaderBorder = () => {
    header.toggleAttribute('data-scrolled', scrollY > 0);
    document.body.toggleAttribute('data-controls-stuck', narrow.matches && header.getBoundingClientRect().bottom <= 0);
  };
  addEventListener('scroll', updateHeaderBorder, { passive: true });
  document.addEventListener('diplodocus:page-change', updateHeaderBorder);
  narrow.addEventListener('change', updateHeaderBorder);
  updateHeaderBorder();
  new ResizeObserver(() => {
    document.documentElement.style.setProperty('--header-height', `${header.getBoundingClientRect().height}px`);
    updateHeaderBorder();
  }).observe(header);

  if (!['http:', 'https:'].includes(location.protocol) || !window.fetch || !window.AbortController) return;
  const protocol = document.body.dataset.diplodocusNavigation;
  const shell = document.body.dataset.diplodocusShell;
  if (protocol !== '1' || !shell || !drawer) return;
  document.documentElement.dataset.diplodocusRouter = 'true';

  const normalizeSrcset = (srcset, base) => {
    // A URL token can contain commas, including the comma in a data URL.
    const urlToken = /[,\t\n\f\r ]*([^\t\n\f\r ,][^\t\n\f\r ]*)/gy;
    const descriptors = /(?:[^,(]+|\([^)]*(?:\)|$))*/y;
    let normalized = '';
    let end = 0;
    for (let match; (match = urlToken.exec(srcset));) {
      const token = match[1];
      const url = token.replace(/,+$/, '');
      const start = urlToken.lastIndex - token.length;
      normalized += srcset.slice(end, start);
      try {
        normalized += new URL(url, base).href;
      } catch {
        // Leave invalid candidates for the browser to ignore.
        normalized += url;
      }
      end = start + url.length;
      // A trailing comma ends a candidate without descriptors.
      if (url === token) {
        descriptors.lastIndex = urlToken.lastIndex;
        descriptors.exec(srcset);
        urlToken.lastIndex = descriptors.lastIndex;
      }
    }
    return normalized + srcset.slice(end);
  };

  const normalizeUrls = (root, base) => {
    for (const element of root.querySelectorAll('[href], [src]')) {
      for (const attribute of ['href', 'src']) {
        if (element.hasAttribute(attribute)) {
          element.setAttribute(attribute, new URL(element.getAttribute(attribute), base).href);
        }
      }
    }
    for (const element of root.querySelectorAll('[srcset]')) {
      const srcset = element.getAttribute('srcset');
      const normalized = normalizeSrcset(srcset, base);
      if (normalized !== srcset) element.setAttribute('srcset', normalized);
    }
  };
  // Retained elements must keep their URLs when navigation changes the document URL.
  normalizeUrls(document, location.href);
  document.querySelector('.skip-link').setAttribute('href', '#main');
  const home = document.querySelector('.brand').href;
  const documentKey = url => `${url.origin}${url.pathname}${url.search}`;
  const assetUrls = new Set();
  const rememberAssets = root => {
    for (const element of root.querySelectorAll('[src], link[rel="stylesheet"], link[rel="alternate"][type="text/markdown"]')) {
      assetUrls.add(documentKey(new URL(element.getAttribute('src') || element.getAttribute('href'))));
    }
  };
  rememberAssets(document);
  const emit = (name, detail) => document.dispatchEvent(new CustomEvent(`diplodocus:${name}`, { detail }));
  const sidebarStates = new Map();
  const scrollPositions = new Map();
  let serial = 0;
  let sequence = 0;
  let controller;
  let pendingPosition;
  let mountedUrl = new URL(location.href);
  let mountedEntry;
  const newEntry = () => ({ id: `${Date.now()}-${++serial}`, scroll: [0, 0], sidebar: [0, 0] });
  const entry = state => state?.diplodocus;
  const writeEntry = (value, url, push = false) => {
    const state = { ...history.state, diplodocus: value };
    if (push) history.pushState(state, '', url);
    else history.replaceState(state, '', url);
    scrollPositions.set(value.id, value);
    mountedEntry = value;
    mountedUrl = new URL(url);
  };
  const initialEntry = entry(history.state);
  writeEntry(initialEntry || newEntry(), location.href);
  history.scrollRestoration = 'manual';

  const viewportEntry = () => ({
    ...mountedEntry,
    scroll: [scrollX, scrollY],
    sidebar: [(narrow.matches ? drawer : disclosure).scrollTop, sidebar.scrollTop],
  });
  const recordPosition = () => {
    // During traversal the address bar already belongs to an unmounted page.
    if (pendingPosition || location.href !== mountedUrl.href || entry(history.state)?.id !== mountedEntry.id) return;
    writeEntry(viewportEntry(), location.href);
  };
  let scrollTimer;
  const recordScroll = () => {
    // History writes notify the browser process; keep them out of active scrolling.
    if (!pendingPosition && location.href === mountedUrl.href && entry(history.state)?.id === mountedEntry.id) {
      scrollPositions.set(mountedEntry.id, viewportEntry());
    }
    clearTimeout(scrollTimer);
    scrollTimer = setTimeout(recordPosition, 120);
  };
  window.addEventListener('scroll', recordScroll, { passive: true });
  disclosure.addEventListener('scroll', recordScroll, { passive: true });
  drawer.addEventListener('scroll', recordScroll, { passive: true });
  sidebar.addEventListener('scroll', recordScroll, { passive: true });
  window.addEventListener('pagehide', recordPosition);
  window.addEventListener('pageshow', () => { history.scrollRestoration = 'manual'; });

  const sidebarDisclosures = '.item-disclosure, .sidebar-disclosure';
  const disclosureKey = details => details.dataset.sidebarKey ?? details.querySelector('a').href;
  const rememberSidebar = () => {
    const contextual = document.querySelector('.contextual-nav');
    sidebarStates.set(contextual.dataset.section, {
      open: new Map(Array.from(contextual.querySelectorAll(sidebarDisclosures), details => [disclosureKey(details), details.open])),
      scroll: [(narrow.matches ? drawer : disclosure).scrollTop, sidebar.scrollTop],
    });
  };
  const updateSidebar = next => {
    const contextual = document.querySelector('.contextual-nav');
    const replacement = next.querySelector('.contextual-nav');
    const saved = sidebarStates.get(replacement.dataset.section);
    if (saved) {
      for (const details of replacement.querySelectorAll(sidebarDisclosures)) {
        const remembered = saved.open.get(disclosureKey(details));
        if (details.classList.contains('sidebar-disclosure')) {
          if (remembered !== undefined) details.open = remembered || !!details.querySelector('[aria-current="page"]');
        } else {
          details.open ||= remembered || false;
        }
      }
    }
    contextual.replaceWith(replacement);
    (narrow.matches ? drawer : disclosure).scrollTop = saved?.scroll[0] || 0;
    sidebar.scrollTop = saved?.scroll[1] || 0;
    for (const selector of ['.desktop-sections', '.mobile-sections']) {
      const selected = next.querySelector(`${selector} [aria-current]`)?.href;
      for (const link of document.querySelectorAll(`${selector} a`)) {
        if (link.href === selected) link.setAttribute('aria-current', 'true');
        else link.removeAttribute('aria-current');
      }
    }
  };

  const metadata = 'meta[name="description"], meta[name="robots"], meta[property^="og:"], meta[name^="twitter:"], link[rel="canonical"], link[rel="alternate"][type="text/markdown"]';
  const styles = new Map(Array.from(document.querySelectorAll('link[rel="stylesheet"]'), link => [link.href, Promise.resolve()]));
  const loadStyles = next => Promise.all(Array.from(next.querySelectorAll('link[rel="stylesheet"]'), source => {
    if (!styles.has(source.href)) {
      const link = source.cloneNode(true);
      const loaded = new Promise((resolve, reject) => {
        const timeout = setTimeout(() => failed(), 10000);
        const failed = () => {
          clearTimeout(timeout);
          link.remove();
          styles.delete(source.href);
          reject(new Error('Unable to load page styles.'));
        };
        link.addEventListener('load', () => { clearTimeout(timeout); resolve(); }, { once: true });
        link.addEventListener('error', failed, { once: true });
        document.head.insertBefore(link, document.head.querySelector("link[data-diplodocus-site-stylesheet]"));
      });
      styles.set(source.href, loaded);
    }
    return styles.get(source.href);
  }));

  const fragmentTarget = url => {
    let target;
    try { target = document.getElementById(decodeURIComponent(url.hash.slice(1))); } catch { return; }
    if (!target) return;
    if (target.classList.contains('fragment-alias')) {
      const owner = target.parentElement;
      target = owner.querySelector(':scope > h1, :scope > h2, :scope > h3, :scope > h4, :scope > h5, :scope > h6') || owner;
    }
    emit('reveal-fragment', { target });
    return target.classList.contains('tabset-heading') ? target.parentElement : target;
  };
  const focus = target => {
    if (!target.hasAttribute('tabindex') && target.tabIndex < 0) target.setAttribute('tabindex', '-1');
    target.focus({ preventScroll: true });
  };
  const positionPage = (url, saved, changedPage, moveFocus = true) => {
    const request = sequence;
    let active = true;
    const target = url.hash ? fragmentTarget(url) : undefined;
    const main = document.querySelector('#main');
    if (narrow.matches) closeDrawer();
    if (moveFocus && (changedPage || target)) focus(target || main.querySelector('h1') || main);
    const correct = () => {
      if (!active || request !== sequence) return;
      if (saved) {
        window.scrollTo({ left: saved.scroll[0], top: saved.scroll[1], behavior: 'instant' });
        (narrow.matches ? drawer : disclosure).scrollTop = saved.sidebar?.[0] || 0;
        sidebar.scrollTop = saved.sidebar?.[1] || 0;
      } else if (target) {
        target.scrollIntoView({ block: 'start', behavior: 'instant' });
      } else if (changedPage || !url.hash || url.hash.toLowerCase() === '#top') {
        window.scrollTo({ left: 0, top: 0, behavior: 'instant' });
      }
      // A new fragment entry needs a position even if another link wins before layout settles.
      if (!saved) writeEntry(viewportEntry(), location.href);
    };
    correct();
    if (!saved && !target) {
      recordPosition();
      return;
    }
    // Images without intrinsic dimensions can otherwise clamp and erase a saved position.
    const cleanup = [];
    const finish = (restore = true) => {
      if (pendingPosition !== finish) return;
      for (const dispose of cleanup) dispose();
      pendingPosition = undefined;
      if (restore) correct();
      active = false;
      if (request === sequence) recordPosition();
    };
    pendingPosition = finish;
    const observer = new ResizeObserver(correct);
    observer.observe(main);
    cleanup.push(() => observer.disconnect());
    const images = Array.from(main.querySelectorAll('img')).filter(image => !image.complete);
    const loaded = images.map(image => new Promise(resolve => {
      const done = () => { correct(); resolve(); };
      image.addEventListener('load', done, { once: true });
      image.addEventListener('error', done, { once: true });
      cleanup.push(() => {
        image.removeEventListener('load', done);
        image.removeEventListener('error', done);
      });
    }));
    loaded.push(document.fonts.ready);
    Promise.all(loaded).then(() => requestAnimationFrame(() => requestAnimationFrame(() => finish())));
    const timeout = setTimeout(finish, 5000);
    cleanup.push(() => clearTimeout(timeout));
  };
  const cancelPosition = () => {
    const pending = pendingPosition;
    // Superseding navigation keeps the intended position until its entry is left.
    pending?.(false);
  };
  for (const event of ['wheel', 'touchstart', 'pointerdown', 'keydown']) {
    window.addEventListener(event, () => pendingPosition?.(false), { passive: true, capture: true });
  }

  const readPage = async (response, hash) => {
    if (!response.ok || response.headers.get('content-type')?.split(';')[0].trim().toLowerCase() !== 'text/html'
        || response.headers.get('content-disposition')?.toLowerCase().startsWith('attachment')) {
      throw new Error('Destination is not a documentation page.');
    }
    const finalUrl = new URL(response.url);
    if (finalUrl.origin !== location.origin) throw new Error('Destination is outside this site.');
    finalUrl.hash ||= hash;
    return { next: readHtml(await response.text(), finalUrl), finalUrl };
  };

  const readHtml = (html, url) => {
    const next = new DOMParser().parseFromString(html, 'text/html');
    normalizeUrls(next, url);
    if (next.body.dataset.diplodocusNavigation !== protocol || next.body.dataset.diplodocusShell !== shell
        || next.querySelector('.brand')?.href !== home || !next.querySelector('.contextual-nav')
        || !next.querySelector('.page-content main#main') || !next.querySelector('.desktop-sections')
        || !next.querySelector('.mobile-sections') || !next.querySelector('title')) {
      throw new Error('Destination has an incompatible site shell.');
    }
    return next;
  };

  const navigatePage = async (destination, traversal = false, state) => {
    const request = ++sequence;
    const positioning = !!pendingPosition;
    cancelPosition();
    controller?.abort();
    controller = new AbortController();
    const signal = controller.signal;
    if (!traversal && !positioning) recordPosition();
    const current = () => request === sequence;
    const historyEntry = traversal ? entry(state) : undefined;
    const saved = scrollPositions.get(historyEntry?.id) || historyEntry;
    try {
      if (documentKey(destination) === documentKey(mountedUrl)) {
        if (traversal) writeEntry(saved || newEntry(), destination.href);
        else if (destination.href !== location.href) writeEntry(newEntry(), destination.href, true);
        positionPage(destination, saved, false, !traversal);
        return;
      }
      const response = await fetch(destination, { signal, headers: { Accept: 'text/html' } });
      if (!current()) return;
      const { next, finalUrl } = await readPage(response, destination.hash);
      if (!current()) return;
      await loadStyles(next);
      if (!current()) return;
      rememberAssets(next);
      if (!positioning) recordPosition();
      rememberSidebar();
      emit('before-page-change');
      writeEntry(saved || newEntry(), finalUrl.href, !traversal);
      document.title = next.title;
      for (const element of document.head.querySelectorAll(metadata)) element.remove();
      for (const element of next.head.querySelectorAll(metadata)) document.head.append(element);
      if (next.body.dataset.layout) document.body.dataset.layout = next.body.dataset.layout;
      else delete document.body.dataset.layout;
      updateSidebar(next);
      document.querySelector('.page-content').replaceWith(next.querySelector('.page-content'));
      emit('page-change');
      positionPage(finalUrl, saved, true);
    } catch {
      if (!current() || signal.aborted) return;
      if (traversal) location.reload();
      else location.assign(destination.href);
    }
  };

  let navigation;
  const navigate = (...args) => {
    const pending = navigatePage(...args);
    navigation = pending;
    void pending.then(() => { if (navigation === pending) navigation = undefined; });
    return pending;
  };

  const routeOf = doc => {
    const alternate = doc.querySelector('link[rel="alternate"][type="text/markdown"]');
    return alternate && decodeURIComponent(new URL(alternate.href).pathname).replace(/\.md$/, '.html');
  };

  async function updatePreview(route, html) {
    while (true) {
      if (navigation) await navigation;
      if (routeOf(document) !== route) return true;
      const request = sequence;
      let next;
      if (typeof html === 'string') {
        next = readHtml(html, mountedUrl);
      } else {
        const response = await fetch(mountedUrl, { cache: 'no-store', headers: { Accept: 'text/html' } });
        if (request !== sequence) continue;
        ({ next } = await readPage(response, mountedUrl.hash));
      }
      if (request !== sequence) continue;
      if (routeOf(next) !== route || next.title !== document.title) return false;
      const position = [scrollX, scrollY];
      rememberAssets(next);
      emit('before-page-change', { preview: true });
      document.querySelector('.page-content').replaceWith(next.querySelector('.page-content'));
      emit('page-change', { preview: true });
      scrollTo(...position);
      return true;
    }
  }

  document.addEventListener('diplodocus:preview-update', ({ detail }) => {
    detail.applied = updatePreview(detail.route, detail.html).catch(() => false);
  });

  document.addEventListener('click', event => {
    if (event.defaultPrevented || event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    const link = event.target.closest?.('a[href]');
    if (!link || link.hasAttribute('download') || (link.target && link.target.toLowerCase() !== '_self')
        || link.relList.contains('external') || (link.type && link.type !== 'text/html')) return;
    const destination = new URL(link.getAttribute('href'), mountedUrl);
    if (!['http:', 'https:'].includes(destination.protocol) || destination.origin !== location.origin
        || assetUrls.has(documentKey(destination))) return;
    event.preventDefault();
    void navigate(destination);
  });
  const nativeFragment = () => {
    const destination = new URL(location.href);
    ++sequence;
    cancelPosition();
    controller?.abort();
    writeEntry(newEntry(), destination.href);
    let marker;
    try { marker = document.getElementById(decodeURIComponent(destination.hash.slice(1))); } catch {}
    if (marker?.classList.contains('fragment-alias')) {
      // Native navigation focuses the marker after popstate; restore its owner's focus afterward.
      const request = sequence;
      requestAnimationFrame(() => {
        if (request === sequence && location.href === destination.href) positionPage(destination, undefined, false);
      });
    } else positionPage(destination, undefined, false);
  };
  window.addEventListener('popstate', event => {
    const destination = new URL(location.href);
    // A native location.hash assignment clones the old entry instead of creating router state.
    if (documentKey(destination) === documentKey(mountedUrl) && destination.href !== mountedUrl.href
        && (!entry(event.state) || entry(event.state).id === mountedEntry.id)) nativeFragment();
    else void navigate(destination, true, event.state);
  });
  window.addEventListener('hashchange', () => {
    // Traversal also emits hashchange; only native fragment changes need another update.
    if (location.href === mountedUrl.href || documentKey(new URL(location.href)) !== documentKey(mountedUrl)) return;
    nativeFragment();
  });
  document.addEventListener('DOMContentLoaded', () => {
    if (initialEntry) positionPage(new URL(location.href), initialEntry, false, false);
    else {
      if (location.hash) positionPage(new URL(location.href), undefined, false, false);
      else recordPosition();
    }
  });
})();
