// Phones, tablets and paging: no sideways scrolling at common device widths,
// results shown as stacked rows on phones while staying a table for screen
// readers, and long lists split into pages that work without JavaScript.
import { test, expect, type Page, type APIRequestContext } from '@playwright/test';
import { expectAccessible, seedFilm } from './helpers';

const DEVICES = [
  { name: 'small phone', width: 360, height: 740 },
  { name: 'phone', width: 390, height: 844 },
  { name: 'tablet portrait', width: 768, height: 1024 },
  { name: 'tablet landscape', width: 1024, height: 768 },
];

/** Elements sticking out past the right edge; nothing is excused here. */
async function overflow(page: Page) {
  return page.evaluate(() => {
    const width = document.documentElement.clientWidth;
    return [...document.querySelectorAll('body *')]
      .filter((el) => el.getBoundingClientRect().right > width + 1)
      .filter((el) => !el.closest('pre'))
      .map((el) => el.tagName.toLowerCase() + (el.id ? `#${el.id}` : ''))
      .slice(0, 5);
  });
}

async function seedGames(request: APIRequestContext, count: number) {
  for (let n = 0; n < count; n++) {
    const response = await request.post('/api/v1/works', {
      data: {
        category: 'other',
        title: `Paging sample ${String(n).padStart(3, '0')}`,
        creators: ['Someone With A Rather Long Name'],
        copies: [{ format: 'other' }],
      },
    });
    expect(response.status()).toBe(201);
  }
}

test.describe('device widths', () => {
  test.use({ javaScriptEnabled: true, bypassCSP: true });

  test('pages fit phones and tablets and pass axe', async ({ page, request }) => {
    const { work } = await seedFilm(request, 'Close Encounters of the Third Kind');
    await seedGames(request, 55);
    const paths = ['/', '/?category=other&page=2', `/works/${work.id}`, '/works/new?category=book', '/settings'];
    for (const device of DEVICES) {
      await page.setViewportSize({ width: device.width, height: device.height });
      for (const path of paths) {
        await page.goto(path);
        expect(await overflow(page), `${device.name} ${path}`).toEqual([]);
        expect(
          await page.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth),
          `${device.name} ${path} scrolls sideways`,
        ).toBe(true);
      }
      await page.goto('/?category=other');
      await expectAccessible(page);
      await page.screenshot({ path: `test-results/${device.name.replace(/ /g, '-')}.png`, fullPage: true });
    }
  });

  test('on phones each result is a block but still a table row', async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto('/?category=other');
    const row = page.locator('table.stack tbody tr').first();
    expect(await row.evaluate((el) => getComputedStyle(el).display)).toBe('block');
    // The value is labelled on screen…
    const cell = row.locator('td[data-label="People"]');
    expect(await cell.evaluate((el) => getComputedStyle(el, '::before').content)).toContain('People');
    // …and assistive technology still sees a table with headers.
    await expect(page.getByRole('table')).toHaveCount(1);
    await expect(page.getByRole('columnheader', { name: 'People' })).toHaveCount(1);
    expect(await page.getByRole('row').count()).toBeGreaterThan(1);

    await page.setViewportSize({ width: 1024, height: 768 });
    expect(await row.evaluate((el) => getComputedStyle(el).display)).toBe('table-row');
  });
});

test('result pages can be walked with the keyboard, without JavaScript', async ({ page }) => {
  await page.goto('/?category=other');
  await expect(page.locator('#results-summary')).toContainText('page 1 of');
  const pages = page.getByRole('navigation', { name: 'Result pages' });
  await expect(pages.getByRole('link', { name: 'Page 1' })).toHaveAttribute('aria-current', 'page');
  await pages.getByRole('link', { name: 'Next page' }).focus();
  await page.keyboard.press('Enter');
  await expect(page).toHaveURL(/page=2/);
  await expect(page.locator('#results-summary')).toContainText('page 2 of');
  await expect(page).toHaveTitle(/page 2 of/);
  await expect(pages.getByRole('link', { name: 'Previous page' })).toBeVisible();
});
