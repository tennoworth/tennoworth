import type { OwnOrder, OwnOrders, UnreadOrder } from '../../contracts/generated/desktop';

/** One read of the account's orders, as native answers it. */
export const ordersRead = (orders: OwnOrder[], unread: UnreadOrder[] = []): OwnOrders => ({ orders, unread });
