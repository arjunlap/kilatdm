import type { Metadata, Viewport } from 'next';
import './globals.css';

export const metadata: Metadata = {
  title: 'KilatDM — Download Manager Modern',
  description:
    'Kloning IDM yang lebih cepat dan tampil lebih segar: unduhan multi-koneksi, grafik kecepatan real-time, dan antarmuka modern.',
};

export const viewport: Viewport = {
  themeColor: '#0a0e17',
};

const themeScript = `
try {
  var t = localStorage.getItem('kilat-theme') || 'dark';
  document.documentElement.dataset.theme = t;
} catch (e) { document.documentElement.dataset.theme = 'dark'; }
`;

export default function RootLayout({
  children,
}: Readonly<{ children: React.ReactNode }>) {
  return (
    <html lang="id" data-theme="dark" suppressHydrationWarning>
      <head>
        <script dangerouslySetInnerHTML={{ __html: themeScript }} />
      </head>
      <body>{children}</body>
    </html>
  );
}
