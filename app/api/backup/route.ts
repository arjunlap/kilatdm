import { NextRequest, NextResponse } from 'next/server';
import { engine } from '@/lib/engine';
import type { Settings } from '@/lib/types';

export const dynamic = 'force-dynamic';

/** GET: ekspor setelan + daftar tugas untuk cadangan (fitur port MDM). */
export async function GET() {
  return NextResponse.json(engine.exportBackup());
}

/** POST: pulihkan setelan dari cadangan — terima {settings: {...}} atau objek langsung. */
export async function POST(req: NextRequest) {
  try {
    const body = (await req.json()) as
      | { settings?: Partial<Settings> }
      | Partial<Settings>;
    const raw = (body as { settings?: Partial<Settings> }).settings ?? body;
    const settings = engine.updateSettings(raw as Partial<Settings>);
    return NextResponse.json({ ok: true, settings });
  } catch (e) {
    return NextResponse.json(
      { error: (e as Error).message || 'Gagal memulihkan cadangan' },
      { status: 400 }
    );
  }
}
