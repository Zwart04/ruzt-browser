(() => {
  if (window !== top || !/^https?:$/.test(location.protocol)) return;
  const send = window.ipc.postMessage.bind(window.ipc);
  let previous = '', timer, pending, canvas;
  async function refresh() {
    const links = [...document.querySelectorAll('head link[rel~="icon" i][href], head link[rel="apple-touch-icon" i][href]')];
    const candidates = [...new Set(links.filter(link => !link.media || matchMedia(link.media).matches)
      .sort((a, b) => Number(b.sizes.contains('32x32')) - Number(a.sizes.contains('32x32')))
      .map(link => link.href).filter(url => /^(https?:|data:image\/)/i.test(url) && url.length <= 65536))].slice(0, 4);
    const key = candidates.join('\n');
    if (key === previous) return;
    previous = key;
    pending?.removeAttribute('src');
    pending = null;
    for (const src of candidates) {
      const img = pending = new Image();
      img.crossOrigin = 'anonymous';
      img.referrerPolicy = 'no-referrer';
      img.src = src;
      try {
        await img.decode();
        if (pending !== img) return;
        if (!canvas) {
          canvas = document.createElement('canvas');
          canvas.width = canvas.height = 32;
        }
        const ctx = canvas.getContext('2d');
        ctx.clearRect(0, 0, 32, 32);
        ctx.drawImage(img, 0, 0, 32, 32);
        send('__ICON_KEY__' + JSON.stringify([location.href, canvas.toDataURL()]));
        return;
      } catch {
        if (pending !== img) return;
        canvas = null;
      } finally {
        if (pending === img) pending = null;
      }
    }
  }
  document.addEventListener('DOMContentLoaded', () => {
    if (!document.head) return;
    refresh();
    new MutationObserver(records => {
      if (records.some(r => r.target.tagName === 'LINK' || [...r.addedNodes, ...r.removedNodes].some(n => n.tagName === 'LINK'))) {
        clearTimeout(timer);
        timer = setTimeout(refresh, 150);
      }
    }).observe(document.head, {childList:true, subtree:true, attributes:true, attributeFilter:['href','rel']});
  }, {once:true});
})();
