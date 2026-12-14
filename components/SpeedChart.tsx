'use client';

import { formatSpeed } from '@/lib/format';

interface Props {
  history: number[];
  height?: number;
}

/** Grafik area kecepatan real-time dari riwayat sampel per detik. */
export default function SpeedChart({ history, height = 170 }: Props) {
  const W = 620;
  const H = height;
  const pad = 4;
  const samples = history.slice(-120);
  const max = Math.max(...samples, 1024 * 64); // minimal 64 KB/s agar skala hidup
  const niceMax = niceScale(max);
  const n = samples.length;

  const x = (i: number) => pad + (i / Math.max(1, n - 1)) * (W - pad * 2);
  const y = (v: number) => H - pad - (v / niceMax) * (H - pad * 2);

  const pts = samples.map((v, i) => `${x(i).toFixed(1)},${y(v).toFixed(1)}`);
  const line = pts.length > 1 ? `M${pts.join(' L')}` : '';
  const area =
    pts.length > 1
      ? `${line} L${x(n - 1).toFixed(1)},${H - pad} L${x(0).toFixed(1)},${H - pad} Z`
      : '';

  const gridVals = [niceMax, niceMax / 2, 0];

  return (
    <div style={{ position: 'relative' }}>
      <svg
        viewBox={`0 0 ${W} ${H}`}
        preserveAspectRatio="none"
        style={{ width: '100%', height: H, display: 'block' }}
      >
        <defs>
          <linearGradient id="speedFill" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" stopColor="#818cf8" stopOpacity="0.45" />
            <stop offset="60%" stopColor="#22d3ee" stopOpacity="0.12" />
            <stop offset="100%" stopColor="#22d3ee" stopOpacity="0" />
          </linearGradient>
          <linearGradient id="speedLine" x1="0" y1="0" x2="1" y2="0">
            <stop offset="0%" stopColor="#22d3ee" />
            <stop offset="55%" stopColor="#818cf8" />
            <stop offset="100%" stopColor="#c084fc" />
          </linearGradient>
        </defs>

        {gridVals.map((v, i) => {
          const gy = y(v);
          return (
            <line
              key={i}
              x1={pad}
              x2={W - pad}
              y1={gy}
              y2={gy}
              stroke="currentColor"
              strokeOpacity={v === 0 ? 0.25 : 0.1}
              strokeDasharray={v === 0 ? undefined : '3 5'}
            />
          );
        })}

        {area && <path d={area} fill="url(#speedFill)" />}
        {line && (
          <path
            d={line}
            fill="none"
            stroke="url(#speedLine)"
            strokeWidth="2.4"
            strokeLinejoin="round"
            strokeLinecap="round"
            vectorEffect="non-scaling-stroke"
          />
        )}
        {line && (
          <circle
            cx={x(n - 1)}
            cy={y(samples[n - 1])}
            r="3.4"
            fill="#22d3ee"
            style={{ filter: 'drop-shadow(0 0 6px rgba(34,211,238,.9))' }}
          />
        )}
      </svg>

      <div style={{ position: 'absolute', top: 2, left: 6, fontSize: 10.5, opacity: 0.55 }}>
        {formatSpeed(niceMax)}
      </div>
      <div style={{ position: 'absolute', bottom: 2, left: 6, fontSize: 10.5, opacity: 0.55 }}>
        0
      </div>
      <div style={{ position: 'absolute', top: 2, right: 6, fontSize: 10.5, opacity: 0.55 }}>
        puncak: {formatSpeed(Math.max(...samples, 0))}
      </div>
    </div>
  );
}

function niceScale(v: number): number {
  const units = [1024, 1024 ** 2, 1024 ** 3];
  const names = ['KB', 'MB', 'GB'];
  let scale = 1;
  let name = 'B';
  for (let i = units.length - 1; i >= 0; i--) {
    if (v >= units[i]) {
      scale = units[i];
      name = names[i];
      break;
    }
  }
  const rel = v / scale;
  const steps = name === 'B' ? [64, 128, 256, 512] : [1, 2, 2.5, 5, 10, 20, 25, 50, 100];
  const step = steps.find((s) => rel <= s) ?? Math.ceil(rel / 50) * 50;
  return step * scale;
}
