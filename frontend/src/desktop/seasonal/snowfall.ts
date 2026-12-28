interface Flake { x: number; y: number; size: number; speed: number; sway: number; phase: number; alpha: number }

const FRAME_MS = 50;
const AREA_PER_FLAKE = 9_600;
const MOST = 260;

function flake(width: number, y: number): Flake {
  const near = Math.random();
  return { x: Math.random() * width, y, size: near > 0.75 ? 4 : near > 0.35 ? 3 : 2, speed: 14 + near * 16, sway: 6 + Math.random() * 10, phase: Math.random() * 2 * Math.PI, alpha: 0.45 + near * 0.4 };
}

const SOLID = 'svg, img, canvas, button, a, input, select, textarea, table';

function covered(el: Element, found: DOMRect[]): void {
  if (!el.checkVisibility() && getComputedStyle(el).display !== 'contents') return;
  const style = getComputedStyle(el);
  const worded = [...el.childNodes].some((node) => node.nodeType === Node.TEXT_NODE && node.nodeValue?.trim());
  if (worded || el.matches(SOLID) || style.backgroundColor !== 'rgba(0, 0, 0, 0)' || style.backgroundImage !== 'none') found.push(el.getBoundingClientRect());
  else for (const child of el.children) covered(child, found);
}

export function snowfall(canvas: HTMLCanvasElement): () => void {
  const pen = canvas.getContext('2d');
  const page = canvas.parentElement;
  if (!pen || !page || typeof ResizeObserver === 'undefined') return () => {};
  const calm = matchMedia('(prefers-reduced-motion: reduce), (forced-colors: active)');
  let flakes: Flake[] = [];
  let [left, top, width, height] = [0, 0, 0, 0];
  let last = 0;
  let clock = 0;
  let timer: ReturnType<typeof setInterval> | undefined;

  const draw = (dt: number) => {
    clock += dt;
    pen.clearRect(0, 0, width, height);
    pen.fillStyle = getComputedStyle(canvas).color;
    const taken: DOMRect[] = [];
    for (const child of page.children) if (child !== canvas) covered(child, taken);
    flakes.forEach((one, i) => {
      one.y += one.speed * dt;
      if (one.y > height) one = flakes[i] = flake(width, 0);
      const x = Math.round(one.x + Math.sin(clock / 1.8 + one.phase) * one.sway);
      const y = Math.round(one.y);
      const [across, down] = [left + x, top + y];
      if (taken.some((box) => across + one.size > box.left && across < box.right && down + one.size > box.top && down < box.bottom)) return;
      pen.globalAlpha = one.alpha;
      pen.fillRect(x, y, one.size, one.size);
    });
  };
  const step = () => {
    const now = performance.now();
    const dt = Math.min(0.1, Math.max(0, (now - last) / 1000));
    last = now;
    draw(dt);
  };
  const still = () => draw(0);
  const place = () => {
    const box = page.getBoundingClientRect();
    left = box.left;
    top = Math.max(0, box.top);
    width = page.clientWidth;
    height = Math.max(0, Math.min(innerHeight, box.bottom) - top);
    canvas.width = Math.round(width * devicePixelRatio);
    canvas.height = Math.round(height * devicePixelRatio);
    pen.scale(devicePixelRatio, devicePixelRatio);
    Object.assign(canvas.style, { left: `${left}px`, top: `${top}px`, width: `${width}px`, height: `${height}px` });
    const wanted = Math.min(MOST, Math.round((width * height) / AREA_PER_FLAKE));
    flakes = flakes.filter((one) => one.x < width && one.y < height).slice(0, wanted);
    while (flakes.length < wanted) flakes.push(flake(width, Math.random() * height));
    still();
  };
  const run = () => {
    clearInterval(timer);
    timer = undefined;
    if (!document.hasFocus() || document.hidden || calm.matches) return;
    last = performance.now();
    timer = setInterval(step, FRAME_MS);
  };

  const watch = new ResizeObserver(place);
  watch.observe(page);
  page.addEventListener('scroll', still, { passive: true });
  addEventListener('focus', run);
  addEventListener('blur', run);
  document.addEventListener('visibilitychange', run);
  calm.addEventListener('change', run);
  run();
  return () => {
    clearInterval(timer);
    watch.disconnect();
    page.removeEventListener('scroll', still);
    removeEventListener('focus', run);
    removeEventListener('blur', run);
    document.removeEventListener('visibilitychange', run);
    calm.removeEventListener('change', run);
  };
}
