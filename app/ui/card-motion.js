// The movement of the library's cards (spec app.animations; the values are in the style
// guide, "Movimento"): the picture that grows from a card into the player and goes back to
// it, the highlight of the new cards, and the cards that leave, come back and make room.
// The rules are in card-rules.js. As in motion.js, what the page does is done at once, and
// this only draws it.

const cardsPane = document.querySelector('.library-pane');
const cardOf = (path) => [...document.querySelectorAll('#library-groups .item')].find((card) => card.dataset.path === path);
function boxOf(el) {
  const { x, y, width: w, height: h } = el.getBoundingClientRect();
  return { x, y, w, h };
}

// Card → player and back. The picture is lifted from where it is seen, before its file is
// let go of, and flies to where it is seen next. An item opened or closed again halfway
// turns it around; anything else that changes the player ends it.

// How long the picture waits over the player for the first one of the file.
const FIRST_PICTURE_MS = 600;
const APPEARS = [{ opacity: 0 }, { opacity: 1 }];
const FADES = [{ opacity: 1 }, { opacity: 0 }];

// The picture on its way: its item's path, its element, its movement, the place it goes `to`
// and the card at that end or at the other.
let flight = null;

function letGoOfFlight() {
  const el = flight?.el;
  flight?.card.classList.remove('away');
  $('viewer-media').classList.remove('awaited');
  flight = null;
  return el;
}
const endFlight = () => letGoOfFlight()?.remove();
window.addEventListener('resize', endFlight);

// Where a card shows its picture, and where the player shows an item's.
const placeOnCard = (card) => boxOf(card.querySelector('.thumb-picture'));
function placeInPlayer(item) {
  const stage = document.querySelector('.stage');
  const { x, y } = boxOf(stage);
  return pictureIn({ x: x + stage.clientLeft, y: y + stage.clientTop, w: stage.clientWidth, h: stage.clientHeight }, item);
}

// What `media` shows, apart from its file: the frame that a video is at, or the screenshot.
// Null while it has nothing to show.
function stillOf(media, width) {
  if (media instanceof HTMLImageElement) return media.complete ? media : null;
  if (!(media?.readyState >= HTMLMediaElement.HAVE_CURRENT_DATA)) return null;
  const still = document.createElement('canvas');
  still.width = Math.min(media.videoWidth, Math.round(width * devicePixelRatio));
  still.height = Math.round((still.width * media.videoHeight) / media.videoWidth);
  still.getContext('2d').drawImage(media, 0, 0, still.width, still.height);
  return still;
}

// Lifts the picture of `item` from where it is seen: from `place`, with the `still` that is
// over its thumbnail there, or from where it is now if it was on its way. Null when nothing
// moves.
const canLift = () => moving() && !document.hidden && !document.body.classList.contains('player-full');
function liftPicture(item, place, still) {
  if (flight?.path === item.path && flight.movement?.playState !== 'finished') {
    const { transform, clipPath } = getComputedStyle(flight.el);
    return { el: letGoOfFlight(), place, turned: { transform, clipPath } };
  }
  const el = document.createElement('div');
  el.className = 'flyer';
  if (item.thumbnail) el.style.backgroundImage = `url("${convertFileSrc(item.thumbnail)}")`;
  if (still) el.append(still);
  return { el, place };
}
function liftFromCard(item) {
  const card = $('view-library').hidden ? null : cardOf(item.path);
  if (!card || !canLift()) return null;
  return liftPicture(item, placeOnCard(card), stillOf(card.querySelector('.preview.shown'), cardsPane.clientWidth));
}
function liftFromPlayer(item) {
  if (!canLift()) return null;
  const place = placeInPlayer(item);
  return liftPicture(item, place, stillOf($('viewer-media').firstElementChild, place.w));
}

// Moves a lifted picture, drawn at the size that the player shows it, from one place to
// another. A card's place may show only a part of it.
function fly(item, picture, card, from, to, size) {
  const { el, turned } = picture;
  const layer = boxOf($('flight'));
  const [start, end] = [from, to].map((place) => overCard(place, size));
  // Less than a pixel of it, as the card's border takes, is not worth cutting.
  const cut = [start, end].some(({ cutX, cutY, scale }) => Math.max(cutX, cutY) * scale > 1);
  const frame = ({ transform, clipPath }) => (cut ? { transform, clipPath } : { transform });
  const at = ({ x, y, scale, cutX, cutY }) => frame({ transform: `translate(${x - layer.x}px, ${y - layer.y}px) scale(${scale})`, clipPath: `inset(${cutY}px ${cutX}px)` });
  Object.assign(el.style, { width: `${size.w}px`, height: `${size.h}px` });
  $('flight').append(el);
  card.classList.add('away');
  flight = { path: item.path, el, card, to, movement: animate(el, [turned ? frame(turned) : at(start), at(end)], 'card', { fill: 'both' }) };
  return flight;
}

// The first picture that the player has to show.
function firstPicture(media) {
  const video = media instanceof HTMLVideoElement;
  if (video ? media.readyState >= HTMLMediaElement.HAVE_CURRENT_DATA : media.complete) return null;
  return new Promise((ready) => {
    media.addEventListener(video ? 'loadeddata' : 'load', ready, { once: true });
    setTimeout(ready, FIRST_PICTURE_MS);
  });
}

// The item was opened: its picture grows from its card into the player, which appears under
// it once it is there. A video opens on another picture than its card's. What is around the
// player comes in here and not in the style, because it stays when the picture turns around.
async function growIntoPlayer(item, picture) {
  if (!picture) return;
  const size = placeInPlayer(item);
  const own = fly(item, picture, cardOf(item.path), picture.place, size, size);
  $('viewer-media').classList.add('awaited');
  if (!picture.turned) {
    animate(document.querySelector('.viewer-head'), APPEARS, 'card');
    animate($('details'), [{ opacity: 0, translate: '28px 0' }, { opacity: 1, translate: '0 0' }], 'card');
    animate($('trim'), [{ opacity: 0, translate: '0 20px' }, { opacity: 1, translate: '0 0' }], 'card');
  }
  await ended(own.movement);
  if (flight === own) await firstPicture($('viewer-media').firstElementChild);
  if (flight !== own) return;
  $('viewer-media').classList.remove('awaited');
  await ended(animate(own.el, FADES, 'card', { share: 0.5, fill: 'both' }));
  if (flight === own) endFlight();
}

// The viewer was closed: what it showed goes back to the item's `card`, as its thumbnail.
async function shrinkOntoCard(item, picture, card) {
  if (!picture || !card) return;
  const own = fly(item, picture, card, picture.place, placeOnCard(card), picture.place);
  if (item.thumbnail && own.el.firstChild) animate(own.el.firstChild, FADES, 'card', { fill: 'both' });
  await ended(own.movement);
  if (flight !== own) return;
  own.card.classList.remove('away');
  await ended(animate(own.el, FADES, 'card', { share: 0.4, fill: 'both' }));
  if (flight === own) endFlight();
}

// The grid. library.js draws all the cards again at each change, so what a card was doing
// goes on in the new one, and only what changed place moves.

// The paths of the items that Laurel saved and nobody has seen in the library yet.
let unseen = [];
const itemArrived = (path) => { unseen = [...unseen, path]; };
// What the cards on the screen are of (the filter, the order and the search), and what each
// of them is doing, by its key: a card's path, or the day of a heading.
const grid = { listKey: null, query: '', doing: new Map() };

// Someone sees the cards. A window behind a game, or hidden, does not have the focus: its
// new cards wait for the player to come back, and nothing moves for nobody.
const watchedCards = () => !$('view-library').hidden && !document.hidden && document.hasFocus();

const cardElements = () => new Map([...document.querySelectorAll('#library-groups .item, #library-groups .group-head')]
  .map((el) => [el.dataset.path ?? `day ${el.querySelector('.group-title').textContent}`, el]));

// One movement of a card, or of the `ring` that lights up around its picture, that goes on
// if the card is drawn again.
function moveCard(key, el, move, at = 0) {
  const { ring, frames, kind } = move;
  if (ring) el.classList.add('fresh');
  const movement = ring ? animate(el.querySelector('.thumb'), frames, kind, { pseudoElement: '::after' }) : animate(el, frames, kind);
  if (!movement) return;
  movement.currentTime = at;
  const own = { ...move, movement };
  grid.doing.set(key, [...(grid.doing.get(key) ?? []), own]);
  ended(movement).then(() => {
    const others = (grid.doing.get(key) ?? []).filter((other) => other !== own);
    if (others.length) grid.doing.set(key, others);
    else grid.doing.delete(key);
  });
}

// Where a card is, apart from how far it has grown, and the place it is on its way to.
function placeOfCard(key, el) {
  const box = boxOf(el);
  const doing = grid.doing.get(key);
  if (!doing) return box;
  const [w, h] = [el.offsetWidth, el.offsetHeight];
  const place = { x: box.x + (box.w - w) / 2, y: box.y + (box.h - h) / 2, w, h };
  const [dx, dy = 0] = getComputedStyle(el).translate.split(' ').map((length) => parseFloat(length) || 0);
  return { ...place, to: { x: place.x - dx, y: place.y - dy } };
}

// What the cards are doing before they are all drawn again, for drawCards after it.
function cardsBefore() {
  const listKey = JSON.stringify([library.filter, library.sort, library.query]);
  const typed = library.query !== grid.query;
  const follows = listKey === grid.listKey && moving() && watchedCards();
  const elements = follows ? cardElements() : new Map();
  const places = new Map([...elements].map(([key, el]) => [key, placeOfCard(key, el)]));
  const { doing } = grid;
  Object.assign(grid, { listKey, query: library.query, doing: new Map() });
  return { typed, follows, elements, places, doing };
}

const GROWS_BACK = [{ opacity: 0, scale: 0.9 }, { opacity: 1, scale: 1 }];
const SHRINKS = [{ opacity: 1, scale: 1 }, { opacity: 0, scale: 0.9 }];
const LIGHTS_UP = [{ opacity: 0 }, { opacity: 1, offset: 0.15 }, { opacity: 1, offset: 0.55 }, { opacity: 0 }];

// Highlights the new cards that are now seen. One just drawn `appears` with it, one that was
// there only grows, and one that a picture is going back to does neither.
function showNews(appears) {
  if (!unseen.length || !watchedCards()) return;
  const elements = cardElements();
  const boxes = new Map(unseen.filter((path) => elements.has(path)).map((path) => [path, boxOf(elements.get(path))]));
  const news = newCards(unseen, boxes, boxOf(cardsPane));
  unseen = news.unseen;
  for (const path of news.fresh) {
    const el = elements.get(path);
    if (el !== flight?.card) moveCard(path, el, { frames: appears ? [{ opacity: 0, scale: 0.92 }, { opacity: 1, scale: 1 }] : [{ scale: 0.92 }, { scale: 1 }], kind: 'list' });
    moveCard(path, el, { ring: true, frames: LIGHTS_UP, kind: 'fresh' });
  }
}
// The cards were just drawn or shown: before the next frame, but once the caller has
// scrolled the library to where it will be seen.
const showDrawnNews = () => queueMicrotask(() => showNews(true));
window.addEventListener('focus', () => showNews(false));
document.addEventListener('visibilitychange', () => showNews(false));
cardsPane.addEventListener('scroll', () => {
  if (flight && !$('view-library').hidden) keepFlightOn(flight.card);
  showNews(false);
});

// The library is back on the screen: its cards are where they are now.
function cardsShown() {
  grid.listKey = null;
  showDrawnNews();
}

// A card, or the heading of a day, that left the list fades where it was.
function leaveList(el, place) {
  const layer = boxOf($('cards-gone'));
  Object.assign(el.style, { left: `${place.x - layer.x}px`, top: `${place.y - layer.y}px`, width: `${place.w}px`, height: `${place.h}px` });
  el.inert = true;
  $('cards-gone').append(el);
  ended(animate(el, el.dataset.path ? SHRINKS : FADES, 'list', { share: 0.8, fill: 'both' })).then(() => el.remove());
}

// Draws what changed in the list, once its cards were drawn again; `before` is what
// cardsBefore gave.
function moveCards({ typed, follows, elements, places, doing }) {
  const now = cardElements();
  const { gone, came, slid } = follows
    ? cardMoves(places, new Map([...now].map(([key, el]) => [key, boxOf(el)])), boxOf(cardsPane))
    : { gone: [], came: [], slid: [] };
  // Before any card moves, while each is where it will stay.
  if (flight && !$('view-library').hidden) keepFlightOn(now.get(flight.path));
  const elsewhere = new Set(slid.map((move) => move.key));
  for (const [key, moves] of doing) {
    for (const move of moves) {
      if (now.has(key) && !(move.slides && (elsewhere.has(key) || !follows))) moveCard(key, now.get(key), move, move.movement.currentTime);
      move.movement.cancel();
    }
  }
  for (const { key, dx, dy } of slid) moveCard(key, now.get(key), { slides: true, frames: [{ translate: `${dx}px ${dy}px` }, { translate: '0 0' }], kind: 'list' });
  for (const key of came) if (!unseen.includes(key)) moveCard(key, now.get(key), { frames: now.get(key).dataset.path ? GROWS_BACK : APPEARS, kind: 'list' });
  for (const key of gone) leaveList(elements.get(key), places.get(key));
  if (!typed) showDrawnNews();
}

// The card that a picture goes back to was drawn again, or the library was scrolled: the
// picture goes on only if the `card` is still where it is going.
function keepFlightOn(card) {
  if (!card || apart(placeOnCard(card), flight.to)) return endFlight();
  card.classList.toggle('away', flight.card.classList.contains('away'));
  flight.card = card;
}
