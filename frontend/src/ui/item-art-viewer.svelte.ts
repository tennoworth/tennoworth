export interface ViewedItem {
  slug: string;
  name: string;
  opener: HTMLElement | null;
}

export const artViewer = $state<{ item: ViewedItem | null }>({ item: null });

export function showItemArt(item: ViewedItem): void {
  artViewer.item = item;
}
