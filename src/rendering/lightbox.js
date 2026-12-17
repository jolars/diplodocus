(() => {
  document.addEventListener('click', event => {
    if (event.defaultPrevented || event.button !== 0 || event.metaKey ||
        event.ctrlKey || event.shiftKey || event.altKey) return;
    const trigger = event.target.closest?.('a[data-figure-lightbox]');
    const thumbnail = trigger?.querySelector('img');
    if (!thumbnail) return;

    const dialog = document.createElement('dialog');
    if (typeof dialog.showModal !== 'function') return;
    const image = document.createElement('img');
    const close = document.createElement('button');
    dialog.className = 'figure-lightbox';
    dialog.setAttribute('aria-label', 'Enlarged image');
    close.textContent = 'Close';
    close.type = 'button';
    image.src = trigger.href;
    image.alt = thumbnail.alt;
    dialog.append(close, image);
    close.addEventListener('click', () => dialog.close());
    dialog.addEventListener('click', event => {
      if (event.target === dialog) dialog.close();
    });
    dialog.addEventListener('close', () => {
      dialog.remove();
      if (trigger.isConnected) trigger.focus({ preventScroll: true });
    }, { once: true });
    document.body.append(dialog);
    dialog.showModal();
    event.preventDefault();
  }, { capture: true });
})();
