import React from "react";

interface QrMatrixProps {
  readonly payload: string;
  readonly size?: number;
}

function hashCell(payload: string, row: number, col: number): boolean {
  let hash = 2166136261;
  const seed = `${payload}:${row}:${col}`;
  for (let i = 0; i < seed.length; i += 1) {
    hash ^= seed.charCodeAt(i);
    hash = Math.imul(hash, 16777619);
  }
  return (hash >>> 0) % 2 === 0;
}

function isFinderPattern(row: number, col: number, grid: number): boolean {
  const inCorner = (r0: number, c0: number): boolean => {
    const dr = row - r0;
    const dc = col - c0;
    if (dr < 0 || dr > 6 || dc < 0 || dc > 6) return false;
    if (dr === 0 || dr === 6 || dc === 0 || dc === 6) return true;
    return dr >= 2 && dr <= 4 && dc >= 2 && dc <= 4;
  };
  return inCorner(0, 0) || inCorner(0, grid - 7) || inCorner(grid - 7, 0);
}

function isFinderBorder(row: number, col: number, grid: number): boolean {
  const inBox = (r0: number, c0: number): boolean =>
    row >= r0 && row <= r0 + 6 && col >= c0 && col <= c0 + 6;
  return inBox(0, 0) || inBox(0, grid - 7) || inBox(grid - 7, 0);
}

export function QrMatrix({ payload, size = 180 }: QrMatrixProps): React.ReactElement {
  const grid = 25;
  const cells: React.ReactElement[] = [];

  for (let r = 0; r < grid; r += 1) {
    for (let c = 0; c < grid; c += 1) {
      const active = isFinderBorder(r, c, grid)
        ? isFinderPattern(r, c, grid)
        : hashCell(payload, r, c);
      if (active) {
        cells.push(
          <rect
            key={`${r}-${c}`}
            x={c + 2}
            y={r + 2}
            width={1}
            height={1}
            rx={0.15}
            fill="#090d16"
          />
        );
      }
    }
  }

  return (
    <svg
      role="img"
      aria-label={`Pairing QR code for ${payload}`}
      width={size}
      height={size}
      viewBox={`0 0 ${grid + 4} ${grid + 4}`}
      className="andando-qr"
    >
      <rect x={0} y={0} width={grid + 4} height={grid + 4} rx={2} fill="#f8fafc" />
      {cells}
    </svg>
  );
}
