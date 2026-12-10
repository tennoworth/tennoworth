import { parseAnnouncements } from '../frontend/src/domain/announcements';
import limits from '../tests/fixtures/announcements/limits.json';
import { read } from './lib/repo';

const raw = read('frontend/public/announcements.json');
if (Buffer.byteLength(raw) > limits.max_bytes || !parseAnnouncements(JSON.parse(raw))) {
  throw new Error('Invalid announcements.json: check IDs, UTC dates, expiry windows, text limits and source links.');
}
console.log('Announcement feed is valid.');
