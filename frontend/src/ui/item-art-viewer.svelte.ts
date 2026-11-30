/** The one item shown in the picture viewer; the viewer is mounted once by the desktop shell. */
export interface ViewedItem {
  slug: string;
  name: string;
  /** Takes focus back when the viewer closes. */
  opener: HTMLElement | null;
}

export const artViewer = $state<{ item: ViewedItem | null }>({ item: null });

export function showItemArt(item: ViewedItem): void {
  artViewer.item = item;
}
