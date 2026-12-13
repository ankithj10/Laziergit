/** Names `git check-ref-format` rejects, for branches and tags alike. */
const INVALID = /[\s~^:?*[\\\x00-\x1f\x7f]|\.\.|@\{|\/\/|^[-/]|[/.]$|\.lock$|^@$|\/\./;

export const isValidRefName = (name: string) => !INVALID.test(name);
