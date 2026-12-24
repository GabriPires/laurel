// Movement (spec app.animations; the values are in the style guide, "Movimento"): short,
// and never in the way. What the page does is done at once; a movement only draws it. Most
// of it is in style.css, as transitions; here is what they cannot do: the content of a
// filter or a page, which is drawn again, the highlight that slides to the active item,
// the glow, and what leaves a list that is drawn again. The library's cards are in
// card-motion.js. While nothing may move, the page has the class "still", as it does until
// the settings are read.

const motion = { on: false };
const windowsReduces = matchMedia('(prefers-reduced-motion: reduce)');

// Windows' own animation effects come before the option.
const moving = () => motion.on && !windowsReduces.matches;

function showMotion() {
  document.documentElement.classList.toggle('still', !moving());
  if (!moving()) for (const movement of document.getAnimations()) movement.finish();
  $('animations-windows').hidden = !(motion.on && windowsReduces.matches);
}
windowsReduces.addEventListener('change', showMotion);

// The option in Settings, Appearance.
function setAnimations(on) {
  motion.on = on;
  showMotion();
}

// One movement of `el`, or of its `pseudoElement`, for the time that style.css gives its
// kind in --time-<kind>, or a `share` of it. Gives the movement, or null when nothing moves.
function animate(el, frames, kind, { pseudoElement, share = 1, fill } = {}) {
  if (!moving()) return null;
  const root = getComputedStyle(document.documentElement);
  const duration = share * parseFloat(root.getPropertyValue(`--time-${kind}`));
  return el.animate(frames, { duration, easing: root.getPropertyValue('--ease'), pseudoElement, fill });
}

// Once a movement has ended, or was cut short; at once when nothing moved.
const ended = async (movement) => { await movement?.finished.catch(() => {}); };

// The new content of a filter or of a Settings page.
function enterContent(...elements) {
  for (const el of elements) animate(el, [{ opacity: 0, translate: '0 6px' }, { opacity: 1, translate: '0 0' }], 'screen');
}

// Where the highlight of an active item is drawn: on the item, or on its way there.
function highlightBox(item) {
  const box = item?.getBoundingClientRect();
  if (!box?.width) return null;
  const { a, d, e, f } = new DOMMatrix(getComputedStyle(item, '::before').transform);
  return { x: box.x + e, y: box.y + f, w: box.width * a, h: box.height * d };
}

// Slides the highlight to the active item `item` from the box `from`.
function slideHighlight(item, from) {
  const to = item?.getBoundingClientRect();
  if (!from || !to?.width) return;
  const [x, y] = [from.x - to.x, from.y - to.y];
  if (Math.abs(x) < 1 && Math.abs(y) < 1) return;
  const start = `translate(${x}px, ${y}px) scale(${from.w / to.width}, ${from.h / to.height})`;
  animate(item, [{ transform: start }, { transform: 'none' }], 'active', { pseudoElement: '::before' });
}

// Runs `change`, which makes another item of a list the active one, and slides the
// highlight there. `find` gives the active item.
function slideActive(find, change) {
  const from = moving() ? highlightBox(find()) : null;
  change();
  slideHighlight(find(), from);
}

// The one glow of a button that saved something, or of Keep: violet for a clip and Keep,
// green for a screenshot and a marker. Nobody sees it with the window hidden, and it does
// not wait for them.
function glow(button, light) {
  if (document.hidden) return;
  button.classList.add('glows');
  button.style.setProperty('--light', `var(--${light})`);
  animate(button, [{ opacity: 0.95, inset: '0px' }, { opacity: 0, inset: '-9px' }], 'glow', { pseudoElement: '::before' });
}

// A menu or a question that its list, drawn again, no longer has: `el` goes back in
// `parent` until it has closed.
function leave(el, parent) {
  if (!moving()) return;
  el.classList.add('redrawn');
  parent.append(el);
  el.getBoundingClientRect(); // open, before it closes
  el.hidden = true;
  Promise.allSettled(el.getAnimations().map((movement) => movement.finished)).then(() => el.remove());
}

// Keeps on the screen what opens by its height, while it opens: the focus, given to it
// before that, had nothing to scroll to.
function reveal(el) {
  el.scrollIntoView({ block: 'nearest' });
  if (el.getAnimations().length) requestAnimationFrame(() => reveal(el));
}
