/**
 * Deterministic, client-side pixel-art avatar generator. Pure and no-network:
 * the same seed always yields the same mosaic, so an account has a stable
 * default avatar without any server round trip — and it renders offline, which
 * a URL served by the website could not.
 *
 * Seeded by **user id**, never username. The id survives both a rename and the
 * claiming of an anonymous account, so a user's avatar never changes under them.
 *
 * A FULL multi-colour mosaic: every cell is filled with one of four flat colours,
 * and the left half is mirrored left↔right for a pleasing symmetric identicon.
 * Full-fill + multi-colour is deliberate — a sparse single-colour grid can read
 * as a figure (head + shoulders); a filled colour mosaic never does. Flat colours
 * only, no gradients.
 *
 * Ported from the LazyLips implementation (`src/lib/avatar/pixel-avatar.ts`),
 * which had already solved the sparse-grid-reads-as-a-face problem. The only
 * change here is the palette: LazyLips uses its blue/purple/green brand trio,
 * UsagePal is monochrome plus the lime page accent.
 *
 * The `data:` URI output is safe under this app's CSP, which already allows
 * `img-src 'self' data: blob:` (see src-tauri/tauri.conf.json).
 */

/**
 * Cell palette: the lime page accent (`--page-accent`), a muted lime, and the
 * light/dark neutrals from the app theme. Red is deliberately absent — it is a
 * semantic state colour in this product and never decoration.
 */
export const PIXEL_AVATAR_PALETTE = ["#BFFF00", "#7A9E27", "#EDEDED", "#3A3A3D"] as const;

export interface PixelAvatarOptions {
  /** Odd grid dimension so a centre column exists under mirroring. */
  gridSize?: 5 | 7;
  /** Side length of one cell, in SVG user units. */
  cellPx?: number;
}

const DEFAULTS = { gridSize: 5, cellPx: 12 } as const;

const FNV_OFFSET = 0x811c9dc5;
const FNV_PRIME = 0x01000193;

/** FNV-1a 32-bit hash. Deterministic, dependency-free, good enough for spread
 * across the grid's colour bits. */
function fnv1a(input: string): number {
  let hash = FNV_OFFSET;
  for (let i = 0; i < input.length; i += 1) {
    hash ^= input.charCodeAt(i);
    hash = Math.imul(hash, FNV_PRIME);
  }
  return hash >>> 0;
}

/** A deterministic stream of `count` bits derived from the seed. Re-hashes with
 * a round suffix (`seed:0`, `seed:1`, …) to extend past 32 bits when needed. */
function seedBits(seed: string, count: number): boolean[] {
  const bits: boolean[] = [];
  let round = 0;
  while (bits.length < count) {
    const hash = fnv1a(`${seed}:${round}`);
    for (let bit = 0; bit < 32 && bits.length < count; bit += 1) {
      bits.push(((hash >>> bit) & 1) === 1);
    }
    round += 1;
  }
  return bits;
}

/** A vertically-symmetric grid of palette indices (0..3) for a seed — every cell
 * is filled, so the mosaic reads as abstract pixel art, never a figure. Two bits
 * (one colour) per unique cell; the right half mirrors the left. */
export function pixelAvatarGrid(seed: string, gridSize: 5 | 7 = DEFAULTS.gridSize): number[][] {
  const half = Math.ceil(gridSize / 2);
  const bits = seedBits(seed, gridSize * half * 2);
  const grid: number[][] = [];
  let index = 0;
  for (let row = 0; row < gridSize; row += 1) {
    const cells = new Array<number>(gridSize).fill(0);
    for (let col = 0; col < half; col += 1) {
      const colour = (bits[index] ? 1 : 0) | (bits[index + 1] ? 2 : 0); // 0..3
      index += 2;
      cells[col] = colour;
      cells[gridSize - 1 - col] = colour; // mirror
    }
    grid.push(cells);
  }
  return grid;
}

/** Full `<svg>` markup for the seed: a filled mosaic that covers the whole tile
 * (no padding), clipped to a circle by the consumer's `rounded-full`. */
export function pixelAvatarSvg(seed: string, opts?: PixelAvatarOptions): string {
  const gridSize = opts?.gridSize ?? DEFAULTS.gridSize;
  const cellPx = opts?.cellPx ?? DEFAULTS.cellPx;

  const grid = pixelAvatarGrid(seed, gridSize);
  const extent = gridSize * cellPx;

  const rects: string[] = [];
  for (let row = 0; row < gridSize; row += 1) {
    for (let col = 0; col < gridSize; col += 1) {
      const colour = PIXEL_AVATAR_PALETTE[grid[row][col]];
      const x = col * cellPx;
      const y = row * cellPx;
      rects.push(
        `<rect x="${x}" y="${y}" width="${cellPx}" height="${cellPx}" fill="${colour}"/>`,
      );
    }
  }

  return (
    `<svg xmlns="http://www.w3.org/2000/svg" width="${extent}" height="${extent}" ` +
    `viewBox="0 0 ${extent} ${extent}" shape-rendering="crispEdges">` +
    `${rects.join("")}` +
    `</svg>`
  );
}

/** URL-encoded (not base64) `data:image/svg+xml,...` URI, so it drops straight
 * into `<img src>` under the `img-src 'self' data:` CSP. Encodes only the
 * characters that are unsafe in a data URI, keeping the payload small. */
export function pixelAvatarDataUri(seed: string, opts?: PixelAvatarOptions): string {
  const encoded = pixelAvatarSvg(seed, opts)
    .replace(/"/g, "'")
    .replace(/%/g, "%25")
    .replace(/#/g, "%23")
    .replace(/</g, "%3C")
    .replace(/>/g, "%3E")
    .replace(/&/g, "%26")
    .replace(/\s+/g, " ");
  return `data:image/svg+xml,${encoded}`;
}
