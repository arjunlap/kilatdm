import type { NextConfig } from 'next';

// KILATDM_STATIC=1 → export statis penuh untuk shell Tauri v2
// (kilatdm-rs/src-tauri/ui, disajikan engine Rust dari origin yang sama).
// Mode export menolak route dinamis: skrip scripts/build_tauri_ui.sh
// memindahkan app/api sementara lalu mengembalikannya setelah build.
const isStatic = process.env.KILATDM_STATIC === '1';

const nextConfig: NextConfig = {
  output: isStatic ? 'export' : 'standalone',
  ...(isStatic ? { images: { unoptimized: true } } : {}),
};

export default nextConfig;
