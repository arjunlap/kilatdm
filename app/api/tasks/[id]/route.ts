import { NextRequest, NextResponse } from 'next/server';
import { engine } from '@/lib/engine';

export const dynamic = 'force-dynamic';

export async function PATCH(
  req: NextRequest,
  ctx: { params: Promise<{ id: string }> }
) {
  const { id } = await ctx.params;
  try {
    const body = (await req.json()) as { action?: string };
    if (!body.action) {
      return NextResponse.json({ error: 'Aksi tidak boleh kosong' }, { status: 400 });
    }
    engine.action(id, body.action);
    return NextResponse.json({ ok: true });
  } catch (e) {
    const msg = (e as Error).message || 'Aksi gagal';
    return NextResponse.json(
      { error: msg },
      { status: msg.includes('tidak ditemukan') ? 404 : 400 }
    );
  }
}

export async function DELETE(
  _req: NextRequest,
  ctx: { params: Promise<{ id: string }> }
) {
  const { id } = await ctx.params;
  try {
    engine.action(id, 'remove');
    return NextResponse.json({ ok: true });
  } catch (e) {
    const msg = (e as Error).message || 'Gagal menghapus';
    return NextResponse.json(
      { error: msg },
      { status: msg.includes('tidak ditemukan') ? 404 : 400 }
    );
  }
}
