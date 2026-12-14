export const PAGE_SIZE = 100;

export interface PageWindow {
  page: number;
  pages: number;
  start: number;
  end: number;
}

export function pageWindow(total: number, page: number, size = PAGE_SIZE): PageWindow {
  const count = Math.max(0, Math.floor(total));
  const pages = Math.max(1, Math.ceil(count / size));
  const current = Math.min(Math.max(0, Math.floor(page) || 0), pages - 1);
  const start = current * size;
  return { page: current, pages, start, end: Math.min(start + size, count) };
}
