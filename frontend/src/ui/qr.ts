import { encode } from 'uqr';

/*! @license QR encoding by uqr (https://github.com/unjs/uqr), MIT License.
    Copyright (c) Project Nayuki. Copyright (c) 2023 Anthony Fu. */
/**
 * The dark modules of a QR code for `text` as one SVG path, one unit per
 * module, with the standard four-module quiet zone. Medium error correction
 * survives a phone camera at an angle to a handheld screen.
 */
export function qrPath(text: string): { size: number; d: string } {
  const { size, data } = encode(text, { ecc: 'M', border: 4 });
  let d = '';
  data.forEach((row, y) => row.forEach((dark, x) => { if (dark) d += `M${x} ${y}h1v1h-1z`; }));
  return { size, d };
}
