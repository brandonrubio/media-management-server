import { type Page, type APIRequestContext, expect } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

export const PNG = readFileSync(join(__dirname, '..', 'fixtures', 'cover.png'));

/** WCAG 2.0, 2.1 and 2.2 at levels A and AA. */
const TAGS = ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa', 'best-practice'];

/** Runs axe on the current page and fails with a readable list of problems. */
export async function expectAccessible(page: Page) {
  // axe needs to inject its script; the app itself runs none.
  const results = await new AxeBuilder({ page }).withTags(TAGS).analyze();
  const problems = results.violations.map(
    (v) => `${v.id} (${v.impact}): ${v.help}\n  ${v.nodes.map((n) => n.target.join(' ')).join('\n  ')}`,
  );
  expect(problems, `accessibility problems on ${page.url()}`).toEqual([]);
}

/** No script elements, no inline handlers. */
export async function expectNoScript(page: Page) {
  const html = await page.content();
  expect(html).not.toMatch(/<script/i);
  expect(html).not.toMatch(/\son[a-z]+=/i);
}

/** Adds a film with two formats through the API; returns its id. */
export async function seedFilm(request: APIRequestContext, title: string) {
  const response = await request.post('/api/v1/works', {
    data: {
      category: 'film_tv',
      title,
      year: 1982,
      creators: ['Ridley Scott'],
      genres: ['Science fiction'],
      copies: [{ format: 'dvd', condition: 'good' }, { format: 'uhd_blu_ray', sdh_subtitles: true }],
    },
  });
  expect(response.status()).toBe(201);
  const work = await response.json();
  const photo = await request.post(`/api/v1/copies/${work.copies[0].id}/photos?name=front.png`, {
    headers: { 'Content-Type': 'image/png' },
    data: PNG,
  });
  expect(photo.status()).toBe(201);
  return { work, photo: await photo.json() };
}
