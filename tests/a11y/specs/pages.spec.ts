// axe-core on every page and state: empty, filled, filtered, with errors.
import { test, expect } from '@playwright/test';
import { expectAccessible, expectNoScript, seedFilm } from './helpers';

// axe runs as an injected script, so these checks turn JavaScript on and
// bypass the CSP. expectNoScript still proves the pages themselves have none.
test.use({ javaScriptEnabled: true, bypassCSP: true });

test('every page passes WCAG 2.2 AA checks', async ({ page, request }) => {
  await page.goto('/');
  await expectAccessible(page);

  const { work, photo } = await seedFilm(request, 'Alien');
  const game = await request.post('/api/v1/works', {
    data: { category: 'video_game', title: 'Hades', copies: [{ format: 'digital_game', storefront: 'steam' }] },
  });
  expect(game.status()).toBe(201);
  const cover = await request.post(`/api/v1/photos/${photo.id}/generate-cover`);
  expect(cover.status()).toBe(201);
  const coverId = (await cover.json()).id;

  const paths = [
    '/',
    '/?category=film_tv',
    '/?category=video_game&storefront=steam',
    '/?q=alein',
    '/?q=nothing-matches-this',
    '/works/new',
    '/works/new?category=nonsense',
    ...['film_tv', 'book', 'graphic_novel', 'video_game', 'other'].map((c) => `/works/new?category=${c}`),
    `/works/${work.id}`,
    `/works/${work.id}?notice=created`,
    `/works/${work.id}/edit`,
    `/works/${work.id}/copies/new`,
    `/works/${work.id}/delete`,
    `/copies/${work.copies[0].id}/edit`,
    `/copies/${work.copies[0].id}/delete`,
    `/photos/${photo.id}/edit`,
    `/covers/${coverId}/review`,
    '/settings',
    '/accessibility',
    '/api',
    '/does-not-exist',
  ];
  for (const path of paths) {
    await test.step(path, async () => {
      await page.goto(path);
      await expectNoScript(page);
      await expect(page.locator('h1')).toHaveCount(1);
      await expect(page).toHaveTitle(/Media Inventory/);
      await expectAccessible(page);
    });
  }
});

test('forms with errors pass WCAG 2.2 AA checks', async ({ page }) => {
  await page.goto('/works/new?category=book');
  await page.getByLabel('Year').fill('soon');
  await page.getByRole('button', { name: 'Add title' }).click();
  await expect(page.getByRole('alert')).toBeVisible();
  await expect(page.getByLabel('Year')).toHaveAttribute('aria-invalid', 'true');
  await expect(page).toHaveTitle(/^Error: /);
  await expectAccessible(page);

  await page.goto('/settings');
  await page.getByRole('button', { name: 'Create token' }).click();
  await expect(page.getByRole('alert')).toBeVisible();
  await expectAccessible(page);
});
