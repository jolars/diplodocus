(() => {
  // Short blocks do not need a tab stop, but overflow must remain keyboard accessible.
  const focusOverflow = pre => {
    if (pre.scrollWidth > pre.clientWidth) pre.tabIndex = 0;
    else pre.removeAttribute('tabindex');
  };
  const observer = new ResizeObserver(entries => {
    for (const { target } of entries) focusOverflow(target);
  });
  const enhanceAnnotations = group => {
    const list = group.querySelector(':scope > ol');
    const markers = [...group.querySelectorAll('span.code-marker')]
      .filter(marker => marker.closest('.annotated-code') === group);
    if (!list || !markers.length) return;
    const mode = group.dataset.annotations;
    const notes = [...list.children];
    let selected = null;
    const buttons = markers.map(marker => {
      const button = document.createElement('button');
      button.type = 'button';
      button.className = 'code-marker';
      button.dataset.marker = marker.dataset.marker;
      button.setAttribute('aria-label', 'Annotation ' + marker.dataset.marker);
      const note = notes[Number(marker.dataset.marker) - 1];
      if (note) button.setAttribute('aria-description', note.textContent.trim());
      marker.replaceWith(button);
      return button;
    });
    const display = number => {
      list.hidden = mode !== 'below' && !number;
      notes.forEach((note, index) => {
        const active = index + 1 === Number(number);
        note.value = index + 1;
        note.hidden = mode !== 'below' && !active;
        note.classList.toggle('annotation-active', active);
      });
      for (const button of buttons) {
        const active = button.dataset.marker === number;
        button.setAttribute('aria-pressed', String(active));
        button.closest('.code-line').classList.toggle('annotation-active', active);
      }
    };
    for (const button of buttons) {
      const number = button.dataset.marker;
      button.addEventListener('click', () => {
        selected = selected === number ? null : number;
        display(selected);
      });
      if (mode === 'hover') {
        button.addEventListener('pointerenter', () => display(number));
        button.addEventListener('focus', () => display(number));
        button.addEventListener('blur', () => display(selected));
      }
    }
    if (mode === 'hover') group.addEventListener('pointerleave', () => display(selected));
    group.addEventListener('keydown', event => {
      if (event.key === 'Escape') {
        selected = null;
        display(null);
      }
    });
    display(null);
  };
  const initializeTools = () => {
    const tools = document.querySelector('main > .code-tools[hidden]');
    if (!tools) return;
    const sources = document.querySelectorAll('main .code-source');
    if (!sources.length) return;
    const setVisibility = show => {
      for (const source of sources) {
        const fold = source.closest('details.code-fold');
        if (fold) fold.open = show;
        else source.hidden = !show;
      }
    };
    tools.querySelector('[data-show-code]').addEventListener('click', () => setVisibility(true));
    tools.querySelector('[data-hide-code]').addEventListener('click', () => setVisibility(false));
    tools.hidden = false;
  };
  const initialize = () => {
    initializeTools();
    document.querySelectorAll('main .annotated-code').forEach(enhanceAnnotations);
    observer.disconnect();
    for (const code of document.querySelectorAll('main pre > code')) {
      const pre = code.parentElement;
      if (pre.hasAttribute('data-signature') || code.closest('.code-output') || pre.parentElement.classList.contains('code-block')) continue;
      const block = document.createElement('div');
      block.className = 'code-block';
      const toolbar = document.createElement('div');
      toolbar.className = 'code-toolbar';
      const status = document.createElement('span');
      status.setAttribute('role', 'status');
      const button = document.createElement('button');
      button.type = 'button';
      button.innerHTML = '<svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false"><rect x="8" y="3" width="8" height="4" rx="1"/><path d="M8 5H6a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7a2 2 0 0 0-2-2h-2"/></svg>';
      button.setAttribute('aria-label', 'Copy code');
      toolbar.append(status, button);
      pre.replaceWith(block);
      block.append(toolbar, pre);
      let feedbackTimer;
      button.addEventListener('click', async () => {
        clearTimeout(feedbackTimer);
        status.textContent = '';
        let copied = false;
        try {
          await navigator.clipboard.writeText(code.textContent);
          copied = true;
        } catch {
          if (!code.isConnected) return;
          // Static sites can run where the Clipboard API is unavailable.
          const text = document.createElement('textarea');
          text.value = code.textContent;
          text.className = 'copy-buffer';
          text.setAttribute('aria-hidden', 'true');
          document.body.append(text);
          text.select();
          try { copied = document.execCommand('copy'); } catch {}
          text.remove();
          button.focus({ preventScroll: true });
        }
        if (status.isConnected) {
          status.textContent = copied ? 'Copied!' : 'Unable to copy. Select the code to copy it.';
          feedbackTimer = setTimeout(() => { status.textContent = ''; }, 2500);
        }
      });
    }
    for (const pre of document.querySelectorAll('main pre')) {
      focusOverflow(pre);
      observer.observe(pre);
    }
  };
  document.addEventListener('diplodocus:before-page-change', () => observer.disconnect());
  document.addEventListener('diplodocus:page-change', initialize);
  initialize();
})();
