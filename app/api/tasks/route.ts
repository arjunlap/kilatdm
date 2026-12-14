import { NextRequest, NextResponse } from 'next/server';
import { engine } from '@/lib/engine';

export const dynamic = 'force-dynamic';

export async function GET() {
  return NextResponse.json({
    tasks: engine.listTasks(),
    settings: engine.getSettings(),
    history: engine.history,
    globalSpeedBps: engine.globalSpeed(),
    totals: engine.totals(),
    serverTime: Date.now(),
  });
}

export async function POST(req: NextRequest) {
  try {
    const body = (await req.json()) as { url?: string; filename?: string };
    if (!body.url || typeof body.url !== 'string') {
      return NextResponse.json(
        { error: 'URL wajib diisi' },
        { status: 400 }
      );
    }
    if (body.url.length > 2048) {
      return NextResponse.json(
        { error: 'URL terlalu panjang (maks 2048 karakter)' },
        { status: 400 }
      );
    }
    const task = await engine.addReal(body.url, {
      filename: typeof body.filename === 'string' ? body.filename : undefined,
    });
    return NextResponse.json({ task });
  } catch (e) {
    const msg = (e as Error).message || 'Gagal menambahkan unduhan';
    // kegagalan sumber upstream (server tujuan tak terjangkau/menolak) → 502,
    // selaras dengan /api/grab; salah input pengguna tetap 400
    const upstream =
      /tidak bisa mengakses|koneksi gagal|terlalu banyak redirect|server menolak|merespons/i.test(
        msg
      );
    return NextResponse.json({ error: msg }, { status: upstream ? 502 : 400 });
  }
}
