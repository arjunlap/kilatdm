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

export async function GET(
  _req: NextRequest,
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
    const filePath = path.join(DOWNLOADS_DIR, task.filename);
    const stat = statSync(filePath);
    const stream = createReadStream(filePath);
    const webStream = Readable.toWeb(stream) as unknown as ReadableStream;
    return new Response(webStream, {
      headers: {
        'Content-Type': 'application/octet-stream',
        'Content-Length': String(stat.size),
        'Content-Disposition': `attachment; filename*=UTF-8''${encodeURIComponent(task.filename)}`,
      },
    });
  } catch {
    return new Response('File tidak ditemukan di penyimpanan', { status: 404 });
  }
}
