interface Spark { x: number; y: number; vx: number; vy: number; life: number; tone: string }

/** When (ms), and where across and down the window, each burst opens. */
const BURSTS = [[0, 0.55, 0.3], [500, 0.8, 0.22], [950, 0.35, 0.25], [1500, 0.68, 0.4], [2100, 0.9, 0.35], [2600, 0.5, 0.2]] as const;
const RINGS = [[26, 210], [16, 120]] as const;
const LIFE_S = 1.7;
const GRID = 4;

/** Square ink sparks that shrink rather than fade. Runs once, then calls `done`. */
export function fireworks(canvas: HTMLCanvasElement, done: () => void): () => void {
  const pen = canvas.getContext('2d');
  if (!pen) { done(); return () => {}; }
  canvas.width = canvas.clientWidth;
  canvas.height = canvas.clientHeight;
  const { width, height } = canvas;
  const css = getComputedStyle(document.documentElement);
  const ink = css.getPropertyValue('--fg').trim();
  const tones = [ink, ink, css.getPropertyValue('--muted').trim()];
  const waiting = [...BURSTS];
  const began = performance.now();
  let last = began;
  let sparks: Spark[] = [];
  let frame = 0;
  const stop = () => { cancelAnimationFrame(frame); pen.clearRect(0, 0, width, height); done(); };
  const draw = (now: number) => {
    const dt = Math.max(0, Math.min(0.04, (now - last) / 1000));
    last = now;
    while (waiting.length && now - began >= waiting[0][0]) {
      const [, across, down] = waiting.shift()!;
      for (const [count, speed] of RINGS) for (let i = 0; i < count; i++) {
        const angle = (i / count) * 2 * Math.PI;
        sparks.push({ x: across * width, y: down * height, vx: Math.cos(angle) * speed, vy: Math.sin(angle) * speed, life: LIFE_S, tone: tones[i % tones.length] });
      }
    }
    pen.clearRect(0, 0, width, height);
    sparks = sparks.filter((spark) => (spark.life -= dt) > 0);
    for (const spark of sparks) {
      const drag = 1 - 1.3 * dt;
      spark.vx *= drag;
      spark.vy = spark.vy * drag + 70 * dt;
      spark.x += spark.vx * dt;
      spark.y += spark.vy * dt;
      const size = spark.life > 1 ? 7 : spark.life > 0.5 ? 5 : 3;
      pen.fillStyle = spark.tone;
      pen.fillRect(Math.round(spark.x / GRID) * GRID, Math.round(spark.y / GRID) * GRID, size, size);
    }
    if (waiting.length || sparks.length) frame = requestAnimationFrame(draw);
    else stop();
  };
  frame = requestAnimationFrame(draw);
  return stop;
}
