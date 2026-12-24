// The rules of the movement of the library's cards (spec app.animations) that need no
// page: which cards are new, which one an item goes back to, which ones move when the list
// changes, and how a picture lies over a card. card-motion.js draws them.

// The card that the viewer goes back to: the one of the item `open` in it now, whichever
// it was opened on, when the library still shows it. Null: only the screen changes.
function cardToGoBackTo(open, shown) {
  return shown.find((item) => item.path === open?.path)?.path ?? null;
}

const onScreen = (box, pane) => box.y + box.h > pane.y && box.y < pane.y + pane.h;
const apart = (a, b) => Math.abs(a.x - b.x) >= 1 || Math.abs(a.y - b.y) >= 1;

// The cards to highlight, called when someone looks at the library: of the paths that
// arrived and are still `unseen`, the ones whose card has at least its middle in `pane`.
// `boxes` gives the cards' boxes by path. The others stay unseen.
function newCards(unseen, boxes, pane) {
  const seen = (path) => {
    const box = boxes.get(path);
    return Boolean(box) && onScreen({ y: box.y + box.h / 2, h: 0 }, pane);
  };
  return { fresh: unseen.filter(seen), unseen: unseen.filter((path) => !seen(path)) };
}

// What moves when the list changes, of what `pane` shows: `before` and `after` give each
// card's box on the screen, by its key, with the place it was still on its way `to`.
// `gone` left the list and `came` is back in it; `slid` goes to its new place from `dx`,
// `dy` away from it. A card on its way to the place that it still has goes on as it was.
function cardMoves(before, after, pane) {
  const only = (boxes, others) => [...boxes].filter(([key, box]) => !others.has(key) && onScreen(box, pane)).map(([key]) => key);
  const slid = [...after].flatMap(([key, box]) => {
    const from = before.get(key);
    if (!from || !apart(from.to ?? from, box) || !(onScreen(from, pane) || onScreen(box, pane))) return [];
    return [{ key, dx: from.x - box.x, dy: from.y - box.y }];
  });
  return { gone: only(before, after), came: only(after, before), slid };
}

// Where the player shows an item's picture: whole, in the middle of its `stage`.
function pictureIn(stage, { width, height }) {
  const shape = width && height ? width / height : 16 / 9;
  const w = Math.min(stage.w, stage.h * shape);
  const h = w / shape;
  return { x: stage.x + (stage.w - w) / 2, y: stage.y + (stage.h - h) / 2, w, h };
}

// The same `picture` over a `card`, which it fills: where its corner is, how small it is
// drawn, and what the card cuts off each side of it, in the picture's own pixels.
function overCard(card, picture) {
  const scale = Math.max(card.w / picture.w, card.h / picture.h);
  const [w, h] = [picture.w * scale, picture.h * scale];
  return {
    x: card.x + (card.w - w) / 2, y: card.y + (card.h - h) / 2, scale,
    cutX: (w - card.w) / 2 / scale, cutY: (h - card.h) / 2 / scale,
  };
}
