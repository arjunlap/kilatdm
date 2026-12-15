'use client';

import { useState } from 'react';
import type { PublicTask } from '@/lib/types';
import { categoryColor } from '@/lib/categories';
import {
  formatBytes,
  formatSpeed,
  formatEta,
  formatDateTime,
  formatDuration,
  statusLabel,
} from '@/lib/format';
import {
  CATEGORY_ICONS,
  IconAlert,
  IconPause,
  IconPlay,
  IconRetry,
  IconSave,
  IconTrash,
  IconX,
} from './icons';

interface Props {
  task: PublicTask;
  onAction: (id: string, action: string) => void;
}

export default function TaskItem({ task, onAction }: Props) {
  const [expanded, setExpanded] = useState(false);
  const color = categoryColor(task.category);
  const Icon = CATEGORY_ICONS[task.category] ?? CATEGORY_ICONS.lainnya;

  const totalKnown = task.totalBytes > 0;
  const pct = totalKnown
    ? Math.min(100, (task.receivedBytes / task.totalBytes) * 100)
    : 0;
  const remaining = totalKnown ? task.totalBytes - task.receivedBytes : 0;
  const active =
    task.status === 'downloading' || task.status === 'connecting' || task.status === 'queued';
  const done = task.status === 'completed';

  const elapsed =
    task.startedAt
      ? (task.completedAt ?? Date.now()) - task.startedAt
      : 0;

  const segmentFill = (s: PublicTask['segments'][number]) => {
    if (!totalKnown) return 0;
    const len = s.end - s.start + 1;
    return Math.min(100, (s.received / len) * 100);
  };

  return (
    <div
      className={`task ${expanded ? 'expanded' : ''}`}
      role="button"
      tabIndex={0}
      aria-expanded={expanded}
      onClick={() => setExpanded((v) => !v)}
      onKeyDown={(e) => {
        if (e.key === 'Enter' || e.key === ' ') {
          e.preventDefault();
          setExpanded((v) => !v);
        }
      }}
    >
      <div
        className={`task-icon ${task.status === 'connecting' ? 'spin' : ''}`}
        style={{ color, background: `${color}1f` }}
      >
        <Icon size={20} />
      </div>

      <div className="task-body">
        <div className="task-top">
          <span className="task-name" title={task.filename}>
            {task.filename}
          </span>
          {task.demo && <span className="chip-demo">DEMO</span>}
          <span className={`chip chip-${task.status}`}>{statusLabel(task.status)}</span>
        </div>

        <div className="task-meta">
          <span>
            {formatBytes(task.receivedBytes)}
            {totalKnown ? ` / ${formatBytes(task.totalBytes)}` : ''}
          </span>
          {totalKnown && <span className="dot">•</span>}
          {totalKnown && <span>{pct.toFixed(1)}%</span>}
          <span className="dot">•</span>
          <span>
            {task.connections} koneksi{task.supportsRange ? '' : ' (satu arah)'}
          </span>
          {task.status === 'downloading' && task.speedBps > 0 && (
            <>
              <span className="dot">•</span>
              <span className="live-speed">{formatSpeed(task.speedBps)}</span>
            </>
          )}
          {task.status === 'downloading' && totalKnown && remaining > 0 && (
            <>
              <span className="dot">•</span>
              <span>Sisa {formatEta(remaining, task.speedBps)}</span>
            </>
          )}
          {task.status === 'queued' && task.scheduledAt && task.scheduledAt > Date.now() && (
            <>
              <span className="dot">•</span>
              <span>Terjadwal {formatDateTime(task.scheduledAt)}</span>
            </>
          )}
          {task.status === 'failed' && task.error && (
            <>
              <span className="dot">•</span>
              <span className="err">{task.error}</span>
            </>
          )}
        </div>

        {task.status === 'failed' && task.diagnosis && (
          <div className="hint warn" style={{ marginTop: 2 }}>
            {task.diagnosis}
          </div>
        )}

        <div
          className={`task-bar ${!totalKnown && active ? 'indet' : ''} ${done ? 'done' : ''}`}
        >
          {task.segments.length > 1 ? (
            task.segments.map((s, i) => (
              <div className="seg" key={i}>
                <div
                  className="seg-fill"
                  style={{ width: `${segmentFill(s)}%` }}
                />
              </div>
            ))
          ) : (
            <div className="seg">
              <div
                className="seg-fill"
                style={{ width: done ? '100%' : `${pct}%` }}
              />
            </div>
          )}
        </div>

        {expanded && (
          <div className="task-detail" onClick={(e) => e.stopPropagation()}>
            <div className="detail-row">
              <span className="detail-k">URL</span>
              <span className="detail-v">{task.url}</span>
            </div>
            {!!task.mirrors?.length && (
              <div className="detail-row">
                <span className="detail-k">Mirror</span>
                <span className="detail-v">{task.mirrors.join('  ·  ')}</span>
              </div>
            )}
            {task.scheduledAt && (
              <div className="detail-row">
                <span className="detail-k">Jadwal</span>
                <span className="detail-v">{formatDateTime(task.scheduledAt)}</span>
              </div>
            )}
            <div className="detail-row">
              <span className="detail-k">Dibuat</span>
              <span className="detail-v">{formatDateTime(task.createdAt)}</span>
            </div>
            {task.startedAt && (
              <div className="detail-row">
                <span className="detail-k">Durasi</span>
                <span className="detail-v">{formatDuration(elapsed)}</span>
              </div>
            )}
            {task.mime && (
              <div className="detail-row">
                <span className="detail-k">Tipe</span>
                <span className="detail-v">{task.mime}</span>
              </div>
            )}
            {task.segments.length > 1 && (
              <>
                <div className="detail-row">
                  <span className="detail-k">Segmen</span>
                  <span className="detail-v">
                    {task.segments.length} bagian paralel
                  </span>
                </div>
                <div className="seg-grid">
                  {task.segments.map((s, i) => (
                    <div className="seg-cell" key={i}>
                      <div className="seg-cell-top">
                        <span>#{i + 1}</span>
                        <span>{segmentFill(s).toFixed(0)}%</span>
                      </div>
                      <div className="seg-cell-bar">
                        <div
                          className="seg-cell-fill"
                          style={{ width: `${segmentFill(s)}%` }}
                        />
                      </div>
                    </div>
                  ))}
                </div>
              </>
            )}
            {!task.demo && task.fileExists && (
              <div className="detail-row">
                <span className="detail-k">File</span>
                <span className="detail-v">
                  tersimpan di storage/downloads/{task.filename}
                </span>
              </div>
            )}
          </div>
        )}
      </div>

      <div className="task-actions" onClick={(e) => e.stopPropagation()}>
        {(task.status === 'downloading' || task.status === 'connecting') && (
          <button
            className="act-btn"
            title="Jeda"
            aria-label="Jeda unduhan"
            onClick={() => onAction(task.id, 'pause')}
          >
            <IconPause size={15} />
          </button>
        )}
        {(task.status === 'paused' || task.status === 'queued') && (
          <button
            className="act-btn success"
            title="Lanjutkan"
            aria-label="Lanjutkan unduhan"
            onClick={() => onAction(task.id, 'resume')}
          >
            <IconPlay size={15} />
          </button>
        )}
        {(task.status === 'failed' || task.status === 'canceled') && (
          <button
            className="act-btn success"
            title="Coba lagi"
            aria-label="Coba unduh lagi"
            onClick={() => onAction(task.id, 'retry')}
          >
            <IconRetry size={15} />
          </button>
        )}
        {done && !task.demo && task.fileExists && (
          <a
            className="act-btn success"
            title="Simpan file"
            aria-label="Simpan file ke komputer"
            href={`/api/files/${task.id}`}
            style={{ display: 'grid', placeItems: 'center' }}
          >
            <IconSave size={15} />
          </a>
        )}
        {(active || task.status === 'paused') && (
          <button
            className="act-btn danger hide-mobile"
            title="Batalkan"
            aria-label="Batalkan unduhan"
            onClick={() => onAction(task.id, 'cancel')}
          >
            <IconX size={15} />
          </button>
        )}
        {!active && (
          <button
            className="act-btn danger"
            title="Hapus dari daftar"
            aria-label="Hapus dari daftar"
            onClick={() => {
              // aksi destruktif tanpa undo — wajib konfirmasi dulu
              if (
                window.confirm(
                  `Hapus "${task.filename}" dari daftar?` +
                    (task.fileExists ? ' File hasil unduhan tidak ikut terhapus.' : '')
                )
              ) {
                onAction(task.id, 'remove');
              }
            }}
          >
            {task.status === 'failed' ? <IconAlert size={15} /> : <IconTrash size={15} />}
          </button>
        )}
      </div>
    </div>
  );
}
