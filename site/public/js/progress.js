// The reading bar at the top of every page follows the scroll in every
// browser: CSS drives it where scroll-driven animations exist; this keeps
// --p up to date everywhere else (Firefox, older Safari) and when motion is
// reduced.
const bar = document.querySelector(".scroll-progress");
if (bar) {
  let queued = false;
  const update = () => {
    queued = false;
    const root = document.documentElement;
    const max = root.scrollHeight - innerHeight;
    const p = max > 0 ? Math.min(1, Math.max(0, scrollY / max)) : 0;
    bar.style.setProperty("--p", p.toFixed(4));
  };
  const ask = () => {
    if (!queued) {
      queued = true;
      requestAnimationFrame(update);
    }
  };
  addEventListener("scroll", ask, { passive: true });
  addEventListener("resize", ask);
  addEventListener("load", ask);
  new ResizeObserver(ask).observe(document.body);
  update();
}
