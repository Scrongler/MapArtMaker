import { MAP } from './build.ts';
import { WORLD_HEIGHT } from './data.ts';

export const WORLD_BOTTOM = -64;

export interface Spot {
  row: number;
  column: number;
  /** First and last block of the map itself, without the north row. */
  x: [number, number];
  z: [number, number];
  /** Where this map's own file goes: its lowest north-west corner, north row included. */
  file: [number, number, number];
  /** Stand here with an empty map. */
  middle: [number, number];
}

/** World coordinates for every map, starting from the map square that contains (nearX, nearZ). */
export function guide(nearX: number, nearZ: number, y: number, columns: number, rows: number, height: number) {
  // Map squares start at 128 x i - 64.
  const corner = (v: number) => Math.floor((v + 64) / MAP) * MAP - 64;
  const x0 = corner(nearX), z0 = corner(nearZ);
  const spots: Spot[] = [];
  for (let row = 0; row < rows; row++) for (let column = 0; column < columns; column++) {
    const x = x0 + column * MAP, z = z0 + row * MAP;
    spots.push({ row, column, x: [x, x + MAP - 1], z: [z, z + MAP - 1], file: [x, y, z - 1], middle: [x + MAP / 2, z + MAP / 2] });
  }
  const highest = WORLD_BOTTOM + WORLD_HEIGHT - height;
  return { origin: spots[0].file, spots, fits: y >= WORLD_BOTTOM && y <= highest, highest };
}
