import { NextRequest } from 'next/server';
import { createReadStream, statSync } from 'fs';
import path from 'path';
import { Readable } from 'stream';
import { engine } from '@/lib/engine';

export const dynamic = 'force-dynamic';

// Sama dengan logika engine.ts: KILAT_DATA_DIR (desktop) atau cwd (web)
const DOWNLOADS_DIR = path.join(
  process.env.KILAT_DATA_DIR || process.cwd(),
  'storage',
  'downloads'
);

/**
 * Parsing header Range (satu rentang saja).
 * - `{start,end}`   → rentang yang diminta
 * - 'unsatisfiable' → rentang di luar ukuran file → 416
 * - 'ignored'       → bentuk tak didukung (multi-range, unit lain) → 200 penuh
 * - null            → tidak ada header Range
 */
function parseRange(
  header: string | null,
  size: number
): { start: number; end: number } | 'unsatisfiable' | 'ignored' | null {
  if (!header) return null;
  const h = header.trim();
  if (!/^bytes=/i.test(h)) return 'ignored';
  const part = h.slice(6);
  if (part.includes(',')) return 'ignored'; // multi-range: sajikan file penuh
  const m = /^(\d*)-(\d*)$/.exec(part);
  if (!m || (m[1] === '' && m[2] === '')) return 'ignored';
  if (size === 0) return 'unsatisfiable';

  if (m[1] === '') {
    // suffix: N byte terakhir (bytes=-500)
    const n = Number(m[2]);
    if (n === 0) return 'unsatisfiable';
    return { start: Math.max(0, size - n), end: size - 1 };
  }
  const start = Number(m[1]);
  const end = m[2] === '' ? size - 1 : Math.min(Number(m[2]), size - 1);
  if (start >= size || start > end) return 'unsatisfiable';
  return { start, end };
}

export async function GET(
  req: NextRequest,
  ctx: { params: Promise<{ id: string }> }
) {
  const { id } = await ctx.params;
  const tasks = engine.listTasks();
  const task = tasks.find((t) => t.id === id);
  if (!task) {
    return new Response('Unduhan tidak ditemukan', { status: 404 });
  }
  if (task.demo) {
    return new Response('Unduhan demo tidak memiliki file asli', { status: 400 });
  }
  if (task.status !== 'completed' || !task.fileExists) {
    return new Response('File belum selesai diunduh', { status: 409 });
  }
  try {
    // penahanan path: filename sudah disanitasi engine, tapi cek ulang
    const base = path.resolve(DOWNLOADS_DIR);
    const filePath = path.resolve(base, task.filename);
    if (!filePath.startsWith(base + path.sep)) {
      return new Response('Path file tidak sah', { status: 400 });
    }
    const stat = statSync(filePath);
    const baseHeaders: Record<string, string> = {
      'Content-Type': 'application/octet-stream',
      'Content-Disposition': `attachment; filename*=UTF-8''${encodeURIComponent(task.filename)}`,
      'Accept-Ranges': 'bytes',
      'Cache-Control': 'no-store',
    };

    const range = parseRange(req.headers.get('range'), stat.size);
    if (range === 'unsatisfiable') {
      return new Response('Rentang Range tidak memenuhi ukuran file', {
        status: 416,
        headers: { 'Content-Range': `bytes */${stat.size}` },
      });
    }
    if (range && range !== 'ignored') {
      // 206 Partial Content: lanjut/putus-putus unduhan dari browser & preview media
      const stream = createReadStream(filePath, {
        start: range.start,
        end: range.end,
      });
      const webStream = Readable.toWeb(stream) as unknown as ReadableStream;
      return new Response(webStream, {
        status: 206,
        headers: {
          ...baseHeaders,
          'Content-Range': `bytes ${range.start}-${range.end}/${stat.size}`,
          'Content-Length': String(range.end - range.start + 1),
        },
      });
    }

    const stream = createReadStream(filePath);
    const webStream = Readable.toWeb(stream) as unknown as ReadableStream;
    return new Response(webStream, {
      headers: { ...baseHeaders, 'Content-Length': String(stat.size) },
    });
  } catch {
    return new Response('File tidak ditemukan di penyimpanan', { status: 404 });
  }
}
