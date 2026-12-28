interface Flake { x: number; y: number; size: number; speed: number; sway: number; phase: number; alpha: number }

const FRAME_MS = 50;
/** Workspace area (CSS px²) per flake. */
const SPREAD = 9_600;
const MOST = 260;

function flake(width: number, y: number): Flake {
  const near = Math.random();
  return { x: Math.random() * width, y, size: near > 0.75 ? 4 : near > 0.35 ? 3 : 2, speed: 14 + near * 16, sway: 6 + Math.random() * 10, phase: Math.random() * 2 * Math.PI, alpha: 0.45 + near * 0.4 };
}

/** Drifts square flakes over the canvas's parent while the window has focus. */
export function snowfall(canvas: HTMLCanvasElement): () => void {
  const pen = canvas.getContext('2d');
  const ground = canvas.parentElement;
  if (!pen || !ground || typeof ResizeObserver === 'undefined') return () => {};
  const calm = matchMedia('(prefers-reduced-motion: reduce), (forced-colors: active)');
  let flakes: Flake[] = [];
  let width = 0;
  let height = 0;
  let last = 0;
  let clock = 0;
  let timer: ReturnType<typeof setInterval> | undefined;

  const draw = () => {
    const now = performance.now();
    const dt = Math.min(0.1, Math.max(0, (now - last) / 1000));
    last = now;
    clock += dt;
    pen.clearRect(0, 0, width, height);
    pen.fillStyle = getComputedStyle(canvas).color;
    flakes.forEach((one, i) => {
      one.y += one.speed * dt;
      if (one.y > height) one = flakes[i] = flake(width, -4);
      pen.globalAlpha = one.alpha;
      pen.fillRect(Math.round(one.x + Math.sin(clock / 1.8 + one.phase) * one.sway), Math.round(one.y), one.size, one.size);
    });
  };
  const place = () => {
    const box = ground.getBoundingClientRect();
    const top = Math.max(0, box.top);
    width = ground.clientWidth;
    height = Math.max(0, Math.min(innerHeight, box.bottom) - top);
    canvas.width = width;
    canvas.height = height;
    Object.assign(canvas.style, { left: `${box.left}px`, top: `${top}px`, width: `${width}px`, height: `${height}px` });
    const wanted = Math.min(MOST, Math.round((width * height) / SPREAD));
    flakes = flakes.filter((one) => one.x < width && one.y < height).slice(0, wanted);
    while (flakes.length < wanted) flakes.push(flake(width, Math.random() * height));
    draw();
  };
  const run = () => {
    clearInterval(timer);
    timer = undefined;
    if (!document.hasFocus() || document.hidden || calm.matches) return;
    last = performance.now();
    timer = setInterval(draw, FRAME_MS);
  };

  const watch = new ResizeObserver(place);
  watch.observe(ground);
  addEventListener('focus', run);
  addEventListener('blur', run);
  document.addEventListener('visibilitychange', run);
  calm.addEventListener('change', run);
  run();
  return () => {
    clearInterval(timer);
    watch.disconnect();
    removeEventListener('focus', run);
    removeEventListener('blur', run);
    document.removeEventListener('visibilitychange', run);
    calm.removeEventListener('change', run);
  };
}
