import { NextRequest, NextResponse } from 'next/server';
import { engine } from '@/lib/engine';
import type { Settings } from '@/lib/types';

export const dynamic = 'force-dynamic';

export async function GET() {
  return NextResponse.json(engine.getSettings());
}

export async function PUT(req: NextRequest) {
  try {
    const body = (await req.json()) as Partial<Settings>;
    const settings = engine.updateSettings(body);
    return NextResponse.json(settings);
  } catch (e) {
    return NextResponse.json(
      { error: (e as Error).message || 'Gagal menyimpan pengaturan' },
      { status: 400 }
    );
  }
}
