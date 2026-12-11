import test from "node:test";
import assert from "node:assert/strict";
import zlib from "node:zlib";
import { parseSnapshotBytes, parseSnapshotText } from "../src/lib/snapshot.ts";

test("parseSnapshotBytes decodes Sync v1 Gzipped JSONL ops and reconstructs read stats", async () => {
  const jsonl = [
    JSON.stringify({
      type: "MANGA_UPSERT",
      mangaKey: "src:solo",
      title: "Solo Leveling",
      author: "Chugong",
      favorite: true,
    }),
    JSON.stringify({
      type: "CHAPTER_PROGRESS",
      mangaKey: "src:solo",
      chapterUrl: "/ch/1",
      read: true,
    }),
    JSON.stringify({
      type: "CHAPTER_PROGRESS",
      mangaKey: "src:solo",
      chapterUrl: "/ch/2",
      read: false,
    }),
    JSON.stringify({
      type: "MANGA_UPSERT",
      mangaKey: "src:vault",
      title: "Private Entry",
      profileId: "vault-1",
    }),
  ].join("\n");

  const gz = zlib.gzipSync(Buffer.from(jsonl, "utf8"));
  const entries = await parseSnapshotBytes(new Uint8Array(gz));
  assert.equal(entries.length, 2);
  const solo = entries.find((e) => e.title === "Solo Leveling");
  assert.ok(solo);
  assert.equal(solo.chaptersRead, 1);
  assert.equal(solo.totalChapters, 2);
  assert.equal(solo.isNsfw, false);

  const vault = entries.find((e) => e.title === "Private Entry");
  assert.ok(vault);
  assert.equal(vault.isNsfw, true);
});

test("parseSnapshotText supports legacy JSON arrays and static JSON snapshots", () => {
  const legacyArray = JSON.stringify([
    { type: "MANGA_UPSERT", mangaKey: "k1", title: "Berserk", author: "Kentaro Miura" },
    { type: "CHAPTER_PROGRESS", mangaKey: "k1", chapterNumber: 1, read: true },
  ]);
  const fromArray = parseSnapshotText(legacyArray);
  assert.equal(fromArray.length, 1);
  assert.equal(fromArray[0].title, "Berserk");
  assert.equal(fromArray[0].chaptersRead, 1);

  const staticJson = JSON.stringify({
    mangas: [{ title: "Vagabond", author: "Takehiko Inoue", chaptersRead: 12, totalChapters: 327 }],
  });
  const fromStatic = parseSnapshotText(staticJson);
  assert.equal(fromStatic.length, 1);
  assert.equal(fromStatic[0].chaptersRead, 12);
});
