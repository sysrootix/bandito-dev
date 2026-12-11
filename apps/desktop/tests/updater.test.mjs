import assert from "node:assert/strict";
import test from "node:test";
import {
  buildFeedbackIssueUrl,
  checkForUpdates,
  compareSemver,
  getUpdaterState,
  isNewerVersion,
  normalizeVersion,
  parseRelease,
  parseSemver,
  pickDownloadAsset,
} from "../src/lib/updater.ts";

test("normalizeVersion strips leading v and whitespace", () => {
  assert.equal(normalizeVersion("v1.1.0"), "1.1.0");
  assert.equal(normalizeVersion("  V2.0.3-beta.1 "), "2.0.3-beta.1");
  assert.equal(normalizeVersion("1.0.5"), "1.0.5");
});

test("parseSemver parses valid versions and rejects invalid strings", () => {
  assert.deepEqual(parseSemver("v1.10.2"), {
    major: 1,
    minor: 10,
    patch: 2,
    prerelease: [],
  });
  assert.deepEqual(parseSemver("1.2.0-beta.3+build.42"), {
    major: 1,
    minor: 2,
    patch: 0,
    prerelease: ["beta", "3"],
  });
  assert.equal(parseSemver("not-a-version"), null);
  assert.equal(parseSemver("1.2"), null);
});

test("compareSemver and isNewerVersion handle numeric and prerelease ordering", () => {
  assert.equal(compareSemver("1.1.0", "1.0.5"), 1);
  assert.equal(compareSemver("1.10.0", "1.2.9"), 1);
  assert.equal(compareSemver("v1.0.5", "1.0.5"), 0);
  assert.equal(compareSemver("1.0.4", "1.0.5"), -1);
  assert.equal(compareSemver("1.1.0", "1.1.0-beta.1"), 1);
  assert.equal(compareSemver("1.1.0-beta.2", "1.1.0-beta.10"), -1);

  assert.equal(isNewerVersion("v1.1.0", "1.0.5"), true);
  assert.equal(isNewerVersion("v1.0.5", "1.0.5"), false);
  assert.equal(isNewerVersion("v1.0.4", "1.0.5"), false);
  assert.equal(isNewerVersion("invalid", "1.0.5"), false);
});

test("pickDownloadAsset prefers arm64/universal dmg over other assets", () => {
  const picked = pickDownloadAsset([
    {
      name: "Bandito_1.1.0_x64.dmg",
      browser_download_url: "https://github.com/sysrootix/bandito-dev/releases/download/v1.1.0/Bandito_1.1.0_x64.dmg",
    },
    {
      name: "Bandito_1.1.0_aarch64.dmg",
      browser_download_url: "https://github.com/sysrootix/bandito-dev/releases/download/v1.1.0/Bandito_1.1.0_aarch64.dmg",
    },
    {
      name: "Bandito_1.1.0.app.tar.gz",
      browser_download_url: "https://github.com/sysrootix/bandito-dev/releases/download/v1.1.0/Bandito_1.1.0.app.tar.gz",
    },
  ]);
  assert.equal(picked?.name, "Bandito_1.1.0_aarch64.dmg");

  const ignoredHttp = pickDownloadAsset([
    {
      name: "Bandito.dmg",
      browser_download_url: "http://example.com/Bandito.dmg",
    },
  ]);
  assert.equal(ignoredHttp, null);
});

test("parseRelease accepts newer stable and prerelease releases while ignoring drafts", () => {
  const payload = {
    tag_name: "v1.1.0",
    name: "Bandito v1.1.0",
    body: "## Что нового\n- Автообновление",
    html_url: "https://github.com/sysrootix/bandito-dev/releases/tag/v1.1.0",
    published_at: "2026-12-11T12:00:00Z",
    draft: false,
    prerelease: false,
    assets: [
      {
        name: "Bandito_1.1.0_aarch64.dmg",
        browser_download_url:
          "https://github.com/sysrootix/bandito-dev/releases/download/v1.1.0/Bandito_1.1.0_aarch64.dmg",
      },
    ],
  };

  const parsed = parseRelease(payload, "1.0.5");
  assert.ok(parsed);
  assert.equal(parsed.version, "1.1.0");
  assert.equal(parsed.tagName, "v1.1.0");
  assert.equal(parsed.assetName, "Bandito_1.1.0_aarch64.dmg");
  assert.equal(
    parsed.downloadUrl,
    "https://github.com/sysrootix/bandito-dev/releases/download/v1.1.0/Bandito_1.1.0_aarch64.dmg",
  );

  assert.equal(parseRelease(payload, "1.1.0"), null);
  assert.equal(parseRelease({ ...payload, draft: true }, "1.0.5"), null);

  const prerelease = parseRelease({ ...payload, prerelease: true }, "1.0.5");
  assert.equal(prerelease?.version, "1.1.0");

  const fromArray = parseRelease(
    [
      { ...payload, tag_name: "v1.3.0", draft: true },
      { ...payload, tag_name: "v1.2.0-beta.1", prerelease: true },
    ],
    "1.1.0",
  );
  assert.equal(fromArray?.version, "1.2.0-beta.1");

  const withoutAssets = parseRelease({ ...payload, assets: [] }, "1.0.5");
  assert.equal(withoutAssets?.downloadUrl, payload.html_url);
  assert.equal(withoutAssets?.assetName, null);
});

test("buildFeedbackIssueUrl prefills beta-feedback label, version and OS info", () => {
  const url = new URL(buildFeedbackIssueUrl("1.1.0", "MacIntel · macOS 15"));
  assert.equal(
    url.origin + url.pathname,
    "https://github.com/sysrootix/bandito-dev/issues/new",
  );
  assert.equal(url.searchParams.get("labels"), "beta-feedback");
  const body = url.searchParams.get("body") ?? "";
  assert.match(body, /Bandito v1\.1\.0/);
  assert.match(body, /MacIntel · macOS 15/);
});

test("checkForUpdates updates shared state on available release, desktop check, up-to-date, and sanitizes Load failed", async () => {
  const mockFetch = async () => ({
    ok: true,
    status: 200,
    json: async () => [
      {
        tag_name: "v1.2.0",
        name: "Bandito v1.2.0",
        body: "- Быстрее и стабильнее",
        html_url: "https://github.com/sysrootix/bandito-dev/releases/tag/v1.2.0",
        prerelease: true,
        assets: [],
      },
    ],
  });

  const found = await checkForUpdates({
    force: true,
    currentVersion: "1.0.5",
    fetchImpl: mockFetch,
  });
  assert.equal(found?.version, "1.2.0");
  assert.equal(getUpdaterState().status, "available");

  const none = await checkForUpdates({
    force: true,
    currentVersion: "1.2.0",
    desktopCheckImpl: async () => ({
      tag_name: "v1.2.0",
      name: "Bandito v1.2.0",
      body: "",
      html_url: "https://github.com/sysrootix/bandito-dev/releases/tag/v1.2.0",
      assets: [],
    }),
  });
  assert.equal(none, null);
  assert.equal(getUpdaterState().status, "up-to-date");

  await checkForUpdates({
    force: true,
    currentVersion: "1.2.0",
    fetchImpl: async () => {
      throw new TypeError("Load failed");
    },
  });
  assert.equal(getUpdaterState().status, "error");
  assert.doesNotMatch(getUpdaterState().error, /Load failed/i);
});
