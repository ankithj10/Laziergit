// Credential prompts forwarded from git through the askpass bridge. Values live only in this
// component's memory and the one IPC reply; they are never stored or logged.
import { ipc, type AuthPrompt } from '../ipc';

class AuthStore {
  queue = $state<AuthPrompt[]>([]);

  get current(): AuthPrompt | null {
    return this.queue[0] ?? null;
  }

  push(p: AuthPrompt) {
    this.queue = [...this.queue, p];
  }

  /** `null` cancels the prompt, which makes git fail the operation. */
  async answer(value: string | null) {
    const cur = this.current;
    if (!cur) return;
    this.queue = this.queue.slice(1);
    await ipc.authAnswer(cur.id, value).catch(() => {});
  }
}

export const auth = new AuthStore();

/** Prompts that ask for a secret should not echo it. */
export function isSecretPrompt(prompt: string): boolean {
  return /pass(word|phrase)|token|secret|pin\b/i.test(prompt);
}
