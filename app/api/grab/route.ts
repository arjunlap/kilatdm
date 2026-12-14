import { NextRequest, NextResponse } from 'next/server';
import { grabMedia } from '@/lib/grabber';

export const dynamic = 'force-dynamic';

/** POST /api/grab { url } — deteksi daftar video/audio dari sebuah URL halaman. */
export async function POST(req: NextRequest) {
  try {
    const body = (await req.json()) as { url?: string };
    if (!body.url || typeof body.url !== 'string') {
      return NextResponse.json({ error: 'URL wajib diisi' }, { status: 400 });
    }
    if (body.url.length > 2048) {
      return NextResponse.json(
        { error: 'URL terlalu panjang (maks 2048 karakter)' },
        { status: 400 }
      );
    }
    const result = await grabMedia(body.url);
    return NextResponse.json(result);
  } catch (e) {
    const msg = (e as Error).message || 'Gagal mendeteksi media dari URL';
    // kegagalan sumber upstream (bukan salah input pengguna) → 502, bukan 400
    const upstream =
      /merespons|timeout|aborted|fetch failed|koneksi gagal|tidak bisa mengakses|terlalu banyak redirect/i.test(
        msg
      );
    return NextResponse.json({ error: msg }, { status: upstream ? 502 : 400 });
  }
}
