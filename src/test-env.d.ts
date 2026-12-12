// Tests read source files (e.g. tokens.css) from disk; declare just the one Node API they use
// instead of pulling in all of @types/node.
declare module 'node:fs' {
  export function readFileSync(path: URL, encoding: 'utf-8'): string;
}
