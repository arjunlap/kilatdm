import { NextRequest, NextResponse } from 'next/server';
import { engine } from '@/lib/engine';

export const dynamic = 'force-dynamic';

export async function POST(req: NextRequest) {
  try {
    const body = (await req.json()) as { sizeMB?: number; name?: string };
    const sizeMB = Number(body.sizeMB ?? 0);
    if (!Number.isFinite(sizeMB) || sizeMB <= 0 || sizeMB > 4096) {
      return NextResponse.json(
        { error: 'Ukuran demo harus antara 1-4096 MB' },
        { status: 400 }
      );
    }
    const task = engine.addDemo(sizeMB, body.name);
    return NextResponse.json({ task });
  } catch (e) {
    return NextResponse.json(
      { error: (e as Error).message || 'Gagal membuat unduhan demo' },
      { status: 400 }
    );
  }
}
