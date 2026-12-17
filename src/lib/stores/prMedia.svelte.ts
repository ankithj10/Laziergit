// Full descriptions and images of the pull requests looked at, kept for the session.
import { errorMessage, ipc } from '../ipc';
import type { PrBody } from '../ipc/bindings/PrBody';
import { descriptionParts, githubImage, type PrItem } from '../pulls';

/** GitHub's signed image links stop working after about five minutes. */
const LINK_TTL = 4 * 60_000;

interface Loaded extends PrBody {
  updated: string;
  at: number;
}

class PrMedia {
  private bodies = $state.raw<Record<string, Loaded>>({});
  /** Azure DevOps images as `data:` URLs; `null` for one that did not load. */
  private images = $state.raw<Record<string, string | null>>({});
  private errors = $state.raw<Record<string, string>>({});
  private busy = new Set<string>();

  body(p: PrItem): PrBody | undefined {
    return this.bodies[p.url];
  }

  /** `undefined` while on its way. */
  image(url: string): string | null | undefined {
    return this.images[url];
  }

  error(url: string): string | undefined {
    return this.errors[url];
  }

  fail(url: string, message = url) {
    this.images = { ...this.images, [url]: null };
    this.errors = { ...this.errors, [url]: message };
  }

  async load(p: PrItem) {
    const old = this.bodies[p.url];
    const fresh = old && old.updated === p.updated && (p.provider === 'azure' || Date.now() - old.at < LINK_TTL);
    let body: PrBody | undefined = fresh ? old : undefined;
    if (!body && !this.busy.has(p.url)) {
      this.busy.add(p.url);
      try {
        body = await ipc.prBody(p.root, p.number, p.url);
      } catch {
        // The listed description stays; its images are still tried below.
        body = { description: p.description, image_links: [] };
      } finally {
        this.busy.delete(p.url);
      }
      // A GitHub image that failed may work with the new links.
      if (p.provider !== 'azure') this.retry(body.description);
      this.bodies = { ...this.bodies, [p.url]: { ...body, updated: p.updated, at: Date.now() } };
    }
    if (!body) return;
    const wanted = descriptionParts(body.description).flatMap((part) => ('image' in part ? [part.image] : []));
    if (p.provider !== 'azure') {
      for (const url of wanted) if (!githubImage(url, body.image_links)) this.images = { ...this.images, [url]: null };
      return;
    }
    await Promise.all(wanted.map((url) => this.fetch(p, url)));
  }

  private retry(description: string) {
    const images = { ...this.images };
    const errors = { ...this.errors };
    for (const part of descriptionParts(description)) {
      if (!('image' in part)) continue;
      delete images[part.image];
      delete errors[part.image];
    }
    this.images = images;
    this.errors = errors;
  }

  private async fetch(p: PrItem, url: string) {
    if (this.images[url] || this.busy.has(url)) return;
    this.busy.add(url);
    try {
      const data = await ipc.prImage(p.root, p.url, url);
      this.images = { ...this.images, [url]: data };
    } catch (e) {
      this.fail(url, errorMessage(e));
    } finally {
      this.busy.delete(url);
    }
  }
}

export const prMedia = new PrMedia();
