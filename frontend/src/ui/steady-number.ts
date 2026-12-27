import type { Attachment } from 'svelte/attachments';

const LINE = 16;

/** A wheel over the focused number field scrolls what holds the field, never
 *  the page behind its dialog, and leaves the number alone: Chromium, and so
 *  WebView2, steps it instead. A wheel that cannot be cancelled, sent while the
 *  page still scrolls, has its step taken back before anyone hears of it. */
export const steadyNumber: Attachment<HTMLInputElement> = (field) => {
  let before: string | null = null;
  const forget = () => { before = null; };
  // A step is a plain input event; typing is an InputEvent, and an arrow key's
  // step follows its keydown. Both are the player's.
  const oninput = (event: Event) => {
    if (before === null || event instanceof InputEvent) return;
    event.stopImmediatePropagation();
    field.value = before;
    forget();
  };
  const onwheel = (event: WheelEvent) => {
    if (document.activeElement !== field || event.ctrlKey) return;
    if (!event.cancelable) {
      before = field.value;
      setTimeout(forget);
      return;
    }
    event.preventDefault();
    let box = field.parentElement;
    while (box && !(box.scrollHeight > box.clientHeight && /auto|scroll/.test(getComputedStyle(box).overflowY))) box = box.matches('dialog') ? null : box.parentElement;
    if (!box) return;
    const unit = event.deltaMode === WheelEvent.DOM_DELTA_LINE ? LINE : event.deltaMode === WheelEvent.DOM_DELTA_PAGE ? box.clientHeight : 1;
    box.scrollTop += event.deltaY * unit;
  };
  field.addEventListener('wheel', onwheel, { passive: false });
  // Capture runs before the field's own listeners.
  field.addEventListener('input', oninput, { capture: true });
  field.addEventListener('keydown', forget, { capture: true });
  return () => {
    field.removeEventListener('wheel', onwheel);
    field.removeEventListener('input', oninput, { capture: true });
    field.removeEventListener('keydown', forget, { capture: true });
  };
};
