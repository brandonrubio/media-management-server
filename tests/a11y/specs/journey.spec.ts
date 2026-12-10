// A complete journey with JavaScript turned off, driven from the keyboard:
// add a film, add a second format, a photo, a description and a cover,
// then find it with filters and search, export, and delete it.
import { test, expect } from '@playwright/test';
import { PNG, expectNoScript } from './helpers';

test('add, describe, cover, find, export and delete a film without JavaScript', async ({ page }) => {
  await page.goto('/');
  await expectNoScript(page);

  // The skip link is the first thing the keyboard reaches.
  await page.keyboard.press('Tab');
  await expect(page.getByRole('link', { name: 'Skip to main content' })).toBeFocused();

  // Step 1: choose a category.
  await page.getByRole('link', { name: 'Add a title' }).click();
  await page.getByLabel(/Film or TV/).check();
  await page.getByRole('button', { name: 'Continue' }).press('Enter');
  await expect(page.getByRole('heading', { level: 1 })).toHaveText(/Add a film or tv/i);

  // Submitting empty shows an error summary linked to the field.
  await page.getByRole('button', { name: 'Add title' }).press('Enter');
  const summary = page.getByRole('alert');
  await expect(summary).toContainText('There is a problem');
  await summary.getByRole('link').first().press('Enter');
  await expect(page).toHaveURL(/#title$/);

  // Step 2: the details, with the first copy on DVD.
  await page.getByLabel('Title (required)').fill('Blade Runner');
  await page.getByLabel('Year').fill('1982');
  await page.getByRole('radiogroup').or(page.getByRole('group', { name: /Format/ })).getByLabel('DVD').check();
  await page.getByRole('button', { name: 'Add title' }).press('Enter');
  await expect(page.getByRole('status')).toHaveText('Title added.');
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('Blade Runner');
  await expectNoScript(page);

  // With autofill on, the add form takes photos only at the top; add one
  // from the title page instead.
  await page.locator('input[name="photos"]').setInputFiles({ name: 'front.png', mimeType: 'image/png', buffer: PNG });
  // The file picker is also named "Upload photos", so pick the submit button.
  await page.locator('button[type="submit"]', { hasText: 'Upload photos' }).press('Enter');
  await expect(page.getByRole('status')).toHaveText('Photos added.');

  // A second format of the same title.
  await page.getByRole('link', { name: 'Add another copy or format' }).press('Enter');
  await page.getByLabel('4K Ultra HD Blu-ray').check();
  await page.getByLabel(/Number of discs/).fill('2');
  await page.getByRole('button', { name: 'Add copy' }).press('Enter');
  await expect(page.getByRole('status')).toHaveText('Copy added.');

  // Describe the photo for screen reader users.
  await page.getByRole('link', { name: /Describe photo 1/ }).press('Enter');
  await page.getByLabel(/Description/).fill('DVD case, front: a city skyline at night');
  await page.getByRole('button', { name: 'Save description' }).press('Enter');
  await expect(page.getByRole('img', { name: 'DVD case, front: a city skyline at night' })).toBeVisible();

  // Make a cover from the photo, review it, accept it.
  await page.getByRole('button', { name: /Make a cover from photo 1/ }).press('Enter');
  await expect(page.getByRole('heading', { level: 1 })).toContainText('Review');
  await expectNoScript(page);
  await page.getByRole('button', { name: 'Accept and use this cover' }).press('Enter');
  await expect(page.getByRole('status')).toContainText('Cover accepted');
  await expect(page.getByRole('img', { name: 'Cover of Blade Runner' })).toBeVisible();

  // Find it with the format filter, then with a misspelt search.
  await page.goto('/?category=film_tv');
  await page.getByText('Filters and sorting').click();
  await page.getByLabel('Format', { exact: true }).selectOption('uhd_blu_ray');
  await page.getByRole('button', { name: 'Search' }).press('Enter');
  await expect(page.getByRole('link', { name: 'Blade Runner' })).toBeVisible();
  await page.getByRole('searchbox').fill('blade runer');
  await page.getByRole('searchbox').press('Enter');
  await expect(page.getByRole('link', { name: 'Blade Runner' })).toBeVisible();

  // Export downloads an archive.
  await page.goto('/settings');
  const download = page.waitForEvent('download');
  await page.getByRole('link', { name: /Download everything/ }).click();
  expect((await download).suggestedFilename()).toMatch(/\.tar$/);

  // Delete asks first.
  await page.goto('/');
  await page.getByRole('link', { name: 'Blade Runner' }).press('Enter');
  await page.getByRole('link', { name: /^Delete/ }).first().press('Enter');
  await expect(page.getByRole('heading', { level: 1 })).toContainText('Delete');
  await page.getByRole('button', { name: 'Yes, delete it' }).press('Enter');
  await expect(page.getByRole('status').filter({ hasText: 'Title deleted.' })).toBeVisible();
});
