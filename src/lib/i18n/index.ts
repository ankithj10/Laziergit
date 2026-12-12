import { brand } from '../brand';
import { en, type MessageKey } from './en';
import { format } from './format';

export type { MessageKey } from './en';

/** Look up a message. The app is English only for now; every user-facing string still goes through here
 * so another catalog can be added later without touching the call sites. */
export function t(key: MessageKey, params: Record<string, string | number> = {}): string {
  return format(en[key], { app: brand.name, ...params });
}
