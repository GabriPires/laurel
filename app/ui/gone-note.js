// What becomes of the items deleted for good (specs library.trash, storage.limits), for
// the confirmations of "Delete now" and "Empty". Apart from the page, for its test.

// `gone` is how many `items` leave, how many of them are `sessions` and the `size` of
// those, as text. A session never goes to the Recycle Bin, whose option (`recycle`) is
// for the others.
function goneNote({ items, sessions, size }, recycle) {
  if (!sessions) return recycle ? t('They go to the Windows Recycle Bin.') : t('This cannot be undone.');
  if (sessions === items) {
    return tp(items, 'It takes {size}. A session does not go to the Recycle Bin: this cannot be undone.', 'They take {size}. Sessions do not go to the Recycle Bin: this cannot be undone.', { size });
  }
  return recycle
    ? tp(sessions, '{n} of them is a session ({size}) and does not go to the Recycle Bin: that cannot be undone. The others go there.', '{n} of them are sessions ({size}) and do not go to the Recycle Bin: that cannot be undone. The others go there.', { size })
    : tp(sessions, '{n} of them is a session ({size}). This cannot be undone.', '{n} of them are sessions ({size}). This cannot be undone.', { size });
}
