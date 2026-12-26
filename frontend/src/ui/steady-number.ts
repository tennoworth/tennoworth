import type { Attachment } from 'svelte/attachments';

const LINE = 16;

/** A wheel over the focused number field scrolls what holds the field, never
 *  the page behind its dialog, and leaves the number alone: Chromium, and so
 *  WebView2, steps it instead. */
export const steadyNumber: Attachment<HTMLInputElement> = (field) => {
  const onwheel = (event: WheelEvent) => {
    if (document.activeElement !== field || event.ctrlKey) return;
    event.preventDefault();
    let box = field.parentElement;
    while (box && !(box.scrollHeight > box.clientHeight && /auto|scroll/.test(getComputedStyle(box).overflowY))) box = box.matches('dialog') ? null : box.parentElement;
    if (!box) return;
    const unit = event.deltaMode === WheelEvent.DOM_DELTA_LINE ? LINE : event.deltaMode === WheelEvent.DOM_DELTA_PAGE ? box.clientHeight : 1;
    box.scrollTop += event.deltaY * unit;
  };
  field.addEventListener('wheel', onwheel, { passive: false });
  return () => field.removeEventListener('wheel', onwheel);
};
