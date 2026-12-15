'use client';

import { useEffect, useState } from 'react';
import type { Settings, SiteRule } from '@/lib/types';
import { IconSpinner, IconX } from './icons';

interface Props {
  settings: Settings;
  onSaved: (msg: string) => void;
  onClose: () => void;
}

const LIMIT_PRESETS = [
  { label: 'Tanpa batas', value: 0 },
  { label: '1 MB/s', value: 1024 },
  { label: '4 MB/s', value: 4096 },
  { label: '16 MB/s', value: 16384 },
];

export default function SettingsDialog({ settings, onSaved, onClose }: Props) {
  const [conn, setConn] = useState(settings.maxConnectionsPerFile);
  const [conc, setConc] = useState(settings.maxConcurrentDownloads);
  const [limit, setLimit] = useState(settings.speedLimitKBps);
  const [rules, setRules] = useState<SiteRule[]>(settings.siteRules ?? []);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');

  function updateRule(i: number, patch: Partial<SiteRule>) {
    setRules((rs) => rs.map((r, k) => (k === i ? { ...r, ...patch } : r)));
  }

  // Escape menutup dialog (keyboard-friendly)
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [onClose]);

  async function save() {
    if (busy) return;
    setBusy(true);
    setError('');
    try {
      const res = await fetch('/api/settings', {
        method: 'PUT',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          maxConnectionsPerFile: conn,
          maxConcurrentDownloads: conc,
          speedLimitKBps: limit,
          siteRules: rules.filter((r) => r.host.trim()),
        }),
      });
      if (res.ok) {
        onSaved('Pengaturan tersimpan');
        onClose();
      } else {
        const data = await res.json().catch(() => ({}));
        setError(data.error ?? 'Gagal menyimpan pengaturan');
      }
    } catch {
      setError('Tidak dapat menghubungi server');
    } finally {
      setBusy(false);
    }
  }

  return (
    <div
      className="overlay"
      onClick={() => {
        if (!busy) onClose(); // jangan tutup saat penyimpanan berjalan
      }}
    >
      <div
        className="dialog"
        onClick={(e) => e.stopPropagation()}
        role="dialog"
        aria-modal="true"
        aria-labelledby="dlg-settings-title"
      >
        <div className="dialog-head">
          <div className="dialog-title" id="dlg-settings-title">Pengaturan</div>
          <button className="dialog-close" onClick={onClose} aria-label="Tutup">
            <IconX size={16} />
          </button>
        </div>

        <div className="field">
          <label>Koneksi paralel per file</label>
          <div className="slider-row">
            <input
              type="range"
              min={1}
              max={32}
              step={1}
              value={conn}
              onChange={(e) => setConn(Number(e.target.value))}
            />
            <span className="slider-value">{conn}x</span>
          </div>
          <span className="hint">
            Semakin banyak segmen, semakin cepat di server yang mendukung Range —
            persis keunggulan IDM.
          </span>
        </div>

        <div className="field">
          <label>Unduhan serentak</label>
          <div className="slider-row">
            <input
              type="range"
              min={1}
              max={10}
              step={1}
              value={conc}
              onChange={(e) => setConc(Number(e.target.value))}
            />
            <span className="slider-value">{conc} file</span>
          </div>
          <span className="hint">
            Unduhan lain otomatis masuk antrian hingga ada slot kosong.
          </span>
        </div>

        <div className="field">
          <label>Batas kecepatan global</label>
          <div className="chips-row" style={{ marginBottom: 8 }}>
            {LIMIT_PRESETS.map((p) => (
              <button
                key={p.value}
                className={`chip-btn ${limit === p.value ? 'active' : ''}`}
                style={
                  limit === p.value
                    ? { color: '#22d3ee', borderColor: 'rgba(34,211,238,.4)' }
                    : undefined
                }
                onClick={() => setLimit(p.value)}
              >
                {p.label}
              </button>
            ))}
          </div>
          <div style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
            <input
              className="text-input"
              type="number"
              min={0}
              step={128}
              value={limit}
              onChange={(e) => setLimit(Math.max(0, Number(e.target.value) || 0))}
              style={{ width: 160 }}
            />
            <span className="hint">KB/s — isi 0 untuk tanpa batas</span>
          </div>
        </div>

        <div className="field">
          <label>Aturan per-situs</label>
          {rules.length === 0 && (
            <span className="hint">
              Belum ada aturan — semua situs memakai pengaturan global.
            </span>
          )}
          {rules.map((r, i) => (
            <div
              key={i}
              style={{ display: 'flex', gap: 6, marginBottom: 6, flexWrap: 'wrap', alignItems: 'center' }}
            >
              <input
                className="text-input"
                placeholder="host (mis. github.com)"
                value={r.host}
                onChange={(e) => updateRule(i, { host: e.target.value })}
                style={{ flex: 2, minWidth: 140 }}
              />
              <input
                className="text-input"
                placeholder="User-Agent khusus"
                value={r.userAgent ?? ''}
                onChange={(e) => updateRule(i, { userAgent: e.target.value || undefined })}
                style={{ flex: 3, minWidth: 160 }}
              />
              <input
                className="text-input"
                placeholder="Referer"
                value={r.referer ?? ''}
                onChange={(e) => updateRule(i, { referer: e.target.value || undefined })}
                style={{ flex: 2, minWidth: 130 }}
              />
              <input
                className="text-input"
                type="number"
                min={1}
                max={32}
                placeholder="maks koneksi"
                value={r.maxConnections ?? ''}
                onChange={(e) =>
                  updateRule(i, {
                    maxConnections: e.target.value ? Number(e.target.value) : undefined,
                  })
                }
                style={{ width: 110 }}
              />
              <button
                className="act-btn danger"
                title="Hapus aturan"
                aria-label={`Hapus aturan ${r.host || i + 1}`}
                onClick={() => setRules((rs) => rs.filter((_, k) => k !== i))}
              >
                <IconX size={14} />
              </button>
            </div>
          ))}
          <div className="chips-row" style={{ marginTop: 6 }}>
            <button className="chip-btn" onClick={() => setRules((rs) => [...rs, { host: '' }])}>
              + Tambah aturan
            </button>
          </div>
          <span className="hint">
            Untuk situs yang menolak unduhan manager: kocokan akhir host
            (github.com mencakup api.github.com); maks koneksi menimpa slider global.
          </span>
        </div>

        {error && (
          <div className="field">
            <span className="hint warn">{error}</span>
          </div>
        )}

        <div className="dialog-foot">
          <button className="btn-ghost" onClick={onClose}>
            Batal
          </button>
          <button className="btn-primary" onClick={() => void save()} disabled={busy}>
            {busy && <IconSpinner size={15} />}
            Simpan
          </button>
        </div>
      </div>
    </div>
  );
}
