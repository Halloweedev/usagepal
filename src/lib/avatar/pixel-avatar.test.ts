import { describe, expect, it } from "vitest";

import {
  PIXEL_AVATAR_PALETTE,
  pixelAvatarDataUri,
  pixelAvatarGrid,
  pixelAvatarSvg,
} from "./pixel-avatar";

describe("pixelAvatarSvg", () => {
  it("is deterministic for a given seed", () => {
    expect(pixelAvatarSvg("u_123")).toBe(pixelAvatarSvg("u_123"));
  });

  it("produces different markup for different seeds", () => {
    const seeds = ["u_alpha", "u_beta", "user-42", "user-99"];
    const outputs = new Set(seeds.map((seed) => pixelAvatarSvg(seed)));
    expect(outputs.size).toBe(seeds.length);
  });

  it("fills every cell (a mosaic, never a sparse figure)", () => {
    // 5×5 grid, no padding, so one rect per cell and every rect uses a palette colour.
    const svg = pixelAvatarSvg("u_123");
    const rects = svg.match(/<rect /g) ?? [];
    expect(rects).toHaveLength(25);
    for (const fill of svg.match(/fill="(#[0-9A-Fa-f]+)"/g) ?? []) {
      const colour = fill.slice('fill="'.length, -1);
      expect(PIXEL_AVATAR_PALETTE).toContain(colour);
    }
  });
});

describe("pixelAvatarGrid", () => {
  it("is left↔right mirrored (vertical symmetry)", () => {
    for (const seed of ["u_1", "u_someone", "zzz"]) {
      const grid = pixelAvatarGrid(seed);
      for (const row of grid) {
        for (let col = 0; col < row.length; col += 1) {
          expect(row[col]).toBe(row[row.length - 1 - col]);
        }
      }
    }
  });

  it("fills every cell with a valid palette index", () => {
    const grid = pixelAvatarGrid("u_123");
    for (const row of grid) {
      for (const cell of row) {
        expect(cell).toBeGreaterThanOrEqual(0);
        expect(cell).toBeLessThan(PIXEL_AVATAR_PALETTE.length);
      }
    }
  });

  it("supports a 7×7 grid", () => {
    const grid = pixelAvatarGrid("wide", 7);
    expect(grid).toHaveLength(7);
    expect(grid[0]).toHaveLength(7);
  });
});

describe("pixelAvatarDataUri", () => {
  it("starts with the svg data-uri prefix and is URL-safe", () => {
    const uri = pixelAvatarDataUri("u_123");
    expect(uri.startsWith("data:image/svg+xml,")).toBe(true);
    // No raw characters that would break an <img src> data URI.
    const payload = uri.slice("data:image/svg+xml,".length);
    expect(payload).not.toContain("#");
    expect(payload).not.toContain("<");
    expect(payload).not.toContain(">");
    expect(payload).not.toContain('"');
  });
});

/**
 * Cross-repo agreement vectors. The website renders the same avatars from its
 * own copy of this function, so the two implementations must not drift. These
 * exact seeds and grids are committed in BOTH repos — if a change here breaks
 * them, the website's copy needs the same change, and vice versa.
 */
describe("shared test vectors (must match the website implementation)", () => {
  const VECTORS: Record<string, number[][]> = {
    "u_vector_1": [[0,0,3,0,0],[2,0,3,0,2],[1,2,1,2,1],[3,2,3,2,3],[2,0,2,0,2]],
    "u_vector_2": [[1,1,1,1,1],[3,1,0,1,3],[0,1,2,1,0],[3,3,1,3,3],[0,1,0,1,0]],
    "u_vector_3": [[2,3,0,3,2],[3,0,0,0,3],[1,2,3,2,1],[0,3,2,3,0],[0,3,1,3,0]],
  };

  it("pins the grid for known seeds", () => {
    // Regenerating these values to make a failing test pass defeats the point:
    // the vectors exist to catch drift, so a change here means the other repo
    // must change too.
    for (const [seed, grid] of Object.entries(VECTORS)) {
      expect(pixelAvatarGrid(seed)).toEqual(grid);
    }
  });
});
