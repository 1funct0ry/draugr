// Copy buttons, and the caption under the roadmap board.
const timers = new WeakMap();

async function copy(button, target) {
  let message = "Copied";
  try {
    await navigator.clipboard.writeText(target.innerText.trimEnd());
  } catch {
    message = "Copy failed";
  }
  const status = button.nextElementSibling;
  clearTimeout(timers.get(button));
  status.textContent = message;
  timers.set(button, setTimeout(() => (status.textContent = ""), 2000));
}

if ("CommandEvent" in window) {
  document.addEventListener("command", (event) => {
    if (event.command === "--copy") copy(event.source, event.target);
  }, true);
} else {
  document.addEventListener("click", (event) => {
    const button = event.target.closest('button[command="--copy"]');
    const target = button && document.getElementById(button.getAttribute("commandfor"));
    if (target) copy(button, target);
  });
}

const caption = document.getElementById("caption");
if (caption) {
  caption.textContent = caption.dataset.rest;
  const board = caption.parentElement;
  const show = (event) => {
    const cell = event.target.closest("[data-name]");
    caption.textContent = cell ? cell.dataset.name : caption.dataset.rest;
  };
  board.addEventListener("pointerover", show);
  board.addEventListener("focusin", show);
}
