// Reflow at 320 CSS pixels (WCAG 1.4.10), text spacing (1.4.12) and
// target size (2.5.5).
import { test, expect, type Page } from '@playwright/test';
import { seedFilm } from './helpers';

async function overflow(page: Page) {
  // Wide tables scroll in their own region, which is allowed.
  return page.evaluate(() => {
    const width = document.documentElement.clientWidth;
    return [...document.querySelectorAll('body *')]
      .filter((el) => !el.closest('.table-scroll, pre'))
      .filter((el) => el.getBoundingClientRect().right > width + 1)
      .map((el) => el.tagName.toLowerCase() + (el.id ? `#${el.id}` : ''))
      .slice(0, 5);
  });
}

test.describe('narrow screens and custom text spacing', () => {
  test.use({ viewport: { width: 320, height: 640 }, javaScriptEnabled: true, bypassCSP: true });

  test('pages reflow to 320 pixels without sideways scrolling', async ({ page, request }) => {
    const { work } = await seedFilm(request, 'The Thing');
    for (const path of ['/', '/works/new?category=film_tv', `/works/${work.id}`, '/settings', '/api']) {
      await page.goto(path);
      expect(await overflow(page), path).toEqual([]);
      // User text-spacing overrides must not break the layout.
      await page.addStyleTag({
        content: '* { line-height: 1.5 !important; letter-spacing: 0.12em !important; word-spacing: 0.16em !important; } p { margin-bottom: 2em !important; }',
      });
      expect(await overflow(page), `${path} with text spacing`).toEqual([]);
      await page.screenshot({ path: `test-results/reflow${path.replace(/[^a-z0-9]+/gi, '-')}.png`, fullPage: true });
    }
  });

  test('buttons and form controls are at least 44 pixels tall', async ({ page }) => {
    await page.goto('/works/new?category=film_tv');
    const small = await page.evaluate(() =>
      [...document.querySelectorAll('button, select, input:not([type=hidden]):not([type=checkbox]):not([type=radio])')]
        .map((el) => ({ name: (el as HTMLElement).id || el.tagName, height: el.getBoundingClientRect().height }))
        // Fields hidden until they apply (e.g. condition for a digital copy) can't be tapped.
        .filter((t) => t.height > 0 && t.height < 44),
    );
    expect(small).toEqual([]);
  });
});
