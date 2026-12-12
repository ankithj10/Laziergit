/** Fill `{name}` placeholders; unknown ones are left visible so a typo shows up instead of vanishing. */
export function format(template: string, params: Record<string, string | number>): string {
  return template.replace(/\{(\w+)\}/g, (m, k: string) => (k in params ? String(params[k]) : m));
}
