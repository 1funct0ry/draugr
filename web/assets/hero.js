// The home page hero: a swarm of particles that gathers into the draugr's
// eyes beside the text. Most of the time the particles wander over the whole
// hero; now and then they slowly draw the eyes, hold them briefly and scatter.
// Purely decorative.
(() => {
  const figure = document.getElementById('swarm');
  if (!figure) return;
  const hero = figure.closest('.hero');
  const canvas = hero.querySelector('canvas');
  const ctx = canvas.getContext('2d');
  if (!ctx) return;

  // The grid the eyes are sampled on; scaled to the size of the #swarm box.
  const W = 360, H = 270, SPACING = 6, STEP = 1000 / 60;
  // One cycle, in milliseconds: wander, form the eyes, hold them.
  const WANDER = 40000, FORM = 22000, HOLD = 200;
  // The first cycle starts part-way, so a new visitor soon sees the eyes.
  const FIRST_WANDER = 6000;
  const still = matchMedia('(prefers-reduced-motion: reduce)');
  // The eyes from icon.svg.
  const eyes = new Path2D('M8 24L28 31Q24 42 15 38Q10 34 8 24ZM56 24L36 31Q40 42 49 38Q54 34 56 24Z');

  // Sample a grid and keep the points that fall inside the shape.
  const particles = [];
  ctx.save();
  ctx.setTransform(6, 0, 0, 6, W / 2 - 32 * 6, H / 2 - 32 * 6);
  const toShape = ctx.getTransform().inverse();
  ctx.setTransform(1, 0, 0, 1, 0, 0);
  for (let y = 0; y < H; y += SPACING) {
    for (let x = 0; x < W; x += SPACING) {
      const point = toShape.transformPoint({ x, y });
      if (ctx.isPointInPath(eyes, point.x, point.y)) {
        // gx, gy: place in the eyes. fx, fy: where it has wandered to. x, y:
        // where it is drawn. ox, oy: how far the pointer has pushed it aside.
        // The eyes are drawn from the outer tips inwards, with some jitter.
        const delay = 0.55 * (1 - Math.abs(x - W / 2) / (W / 2)) + 0.1 * Math.random();
        particles.push({ gx: x, gy: y, hx: 0, hy: 0, x: 0, y: 0, fx: 0, fy: 0, ox: 0, oy: 0, delay,
          heading: Math.random() * 2 * Math.PI, turn: 0, speed: 0.05 + Math.random() * 0.1, burst: 0 });
      }
    }
  }
  ctx.restore();

  let clock = WANDER - FIRST_WANDER, pointer = null, visible = true, frame = 0, last = 0, owed = 0;
  // All positions below are CSS pixels from the top left of the hero.
  let width = 0, height = 0, radius = 2.2, strength = 0, placed = false, colour = '';

  function layout() {
    const box = canvas.getBoundingClientRect(), target = figure.getBoundingClientRect();
    const scale = target.width / W;
    width = box.width;
    height = box.height;
    radius = Math.max(1.6, 2.2 * scale);
    for (const p of particles) {
      p.hx = target.left - box.left + p.gx * scale;
      p.hy = target.top - box.top + p.gy * scale;
      if (!placed) {
        p.x = p.fx = Math.random() * width;
        p.y = p.fy = Math.random() * height;
      }
    }
    placed = true;
    colour = getComputedStyle(canvas).color;
    canvas.width = Math.round(width * devicePixelRatio);
    canvas.height = Math.round(height * devicePixelRatio);
    draw();
  }

  // Lets go of the eyes: each particle carries on from where it is, outwards.
  function scatter() {
    for (const p of particles) {
      p.fx = p.x - p.ox;
      p.fy = p.y - p.oy;
      p.heading = Math.atan2(p.fy - height / 2, p.fx - width * 0.5) + (Math.random() - 0.5) * 2.5;
      p.burst = 0.3 + Math.random() * 0.9;
    }
    strength = 0.999;
  }

  function update() {
    clock += STEP;
    if (clock >= WANDER + FORM + HOLD) {
      clock = 0;
      scatter();
    }
    const forming = (clock - WANDER) / FORM;
    let joined = 0;
    for (const p of particles) {
      // A slowly changing heading gives each one its own meandering path.
      p.turn = p.turn * 0.97 + (Math.random() - 0.5) * 0.006;
      p.heading += p.turn;
      const speed = p.speed + p.burst;
      p.burst *= 0.985;
      p.fx += Math.cos(p.heading) * speed;
      p.fy += Math.sin(p.heading) * speed;
      if (p.fx < 0 || p.fx > width) {
        p.heading = Math.PI - p.heading;
        p.fx = Math.min(width, Math.max(0, p.fx));
      }
      if (p.fy < 0 || p.fy > height) {
        p.heading = -p.heading;
        p.fy = Math.min(height, Math.max(0, p.fy));
      }

      // Each particle sets off after its own delay, but all arrive at the same
      // moment and still moving, so the finished eyes only flash into view.
      const v = Math.min(1, Math.max(0, (forming - p.delay) / (1 - p.delay)));
      const near = v * v * (2 - v);
      joined += near;
      const dx = p.hx - p.fx, dy = p.hy - p.fy, curve = 0.25 * Math.sin(Math.PI * near);
      if (pointer) {
        const px = p.x - pointer.x, py = p.y - pointer.y, d = Math.hypot(px, py);
        if (d > 0 && d < 50) {
          p.ox += (px / d) * 2;
          p.oy += (py / d) * 2;
        }
      }
      p.ox *= 0.95;
      p.oy *= 0.95;
      p.x = p.fx + dx * near - dy * curve + p.ox;
      p.y = p.fy + dy * near + dx * curve + p.oy;
    }
    // Brightness follows the formation, and fades slowly after a scatter.
    strength = Math.max(joined / particles.length, strength * 0.995);
  }

  function draw() {
    ctx.setTransform(devicePixelRatio, 0, 0, devicePixelRatio, 0, 0);
    ctx.clearRect(0, 0, width, height);
    ctx.fillStyle = colour;
    ctx.globalAlpha = still.matches ? 1 : 0.4 + 0.55 * strength;
    ctx.beginPath();
    for (const p of particles) {
      const x = still.matches ? p.hx : p.x, y = still.matches ? p.hy : p.y;
      ctx.moveTo(x + radius, y);
      ctx.arc(x, y, radius, 0, 2 * Math.PI);
    }
    ctx.fill();
  }

  function tick(now) {
    // Fixed steps keep the speed the same on 60 Hz and 120 Hz screens. The cap
    // stops a long stall from being replayed all at once.
    owed = Math.min(owed + now - last, 100);
    last = now;
    for (; owed >= STEP; owed -= STEP) update();
    draw();
    frame = requestAnimationFrame(tick);
  }

  // Run only while the reader can see it and wants motion.
  function refresh() {
    cancelAnimationFrame(frame);
    draw();
    if (visible && !still.matches) {
      last = performance.now();
      frame = requestAnimationFrame(tick);
    }
  }

  hero.addEventListener('pointermove', (event) => {
    const box = canvas.getBoundingClientRect();
    pointer = { x: event.clientX - box.left, y: event.clientY - box.top };
  });
  hero.addEventListener('pointerleave', () => { pointer = null; });
  still.addEventListener('change', refresh);
  matchMedia('(prefers-color-scheme: dark)').addEventListener('change', layout);

  figure.hidden = false;
  const resized = new ResizeObserver(layout);
  resized.observe(hero);
  resized.observe(figure);
  new IntersectionObserver(([entry]) => {
    visible = entry.isIntersecting;
    refresh();
  }).observe(canvas);
  refresh();
})();
