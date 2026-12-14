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
    const result = await grabMedia(body.url);
    return NextResponse.json(result);
  } catch (e) {
    return NextResponse.json(
      { error: (e as Error).message || 'Gagal mendeteksi media dari URL' },
      { status: 400 }
    );
  }
}
