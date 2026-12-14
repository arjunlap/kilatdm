// Video grabber: deteksi otomatis media dari sebuah URL halaman.
// Sumber didukung:
//  1. YouTube (youtube.com / youtu.be / shorts / music) via @distube/ytdl-core
//  2. X/Twitter (x.com / twitter.com/status/...) via syndication CDN + manifest
//     .vmap video.twimg.com, dengan cadangan API fxtwitter — tanpa kredensial
//  3. TikTok (tiktok.com/@user/video/..., vm/vt.tiktok.com) via API mobile
//     aweme/v1/feed tanpa tanda tangan
//  4. Halaman HTML umum: og:video, twitter:player:stream, tag <video>/<audio>/<source>,
//     JSON-LD VideoObject contentUrl, dan pemindaian tautan .mp4/.webm/.m4a/.mp3 dst.
//  5. URL file media langsung (tidak perlu mengunduh halaman).

import { Ytdl, type VideoFormat } from '@distube/ytdl-core';
import { lookup } from 'node:dns/promises';

const UA =
  'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0 Safari/537.36';

export interface GrabOption {
  /** URL media siap unduh */
  url: string;
  /** Nama file saran (sudah bersih, tanpa ekstensi ganda) */
  filename: string;
  /** Label tampilan, mis. "720p (MP4) · video+audio" */
  label: string;
  ext: string;
  mime?: string;
  sizeBytes?: number;
  kind: 'video+audio' | 'video' | 'audio' | 'file';
}

export interface GrabResult {
  source: 'youtube' | 'twitter' | 'tiktok' | 'html' | 'direct';
  title?: string;
  pageUrl: string;
  items: GrabOption[];
  notes: string[];
}

const MEDIA_EXTS = new Set([
  'mp4', 'm4v', 'webm', 'mkv', 'mov', 'avi', 'flv', 'ts',
  'm4a', 'mp3', 'ogg', 'opus', 'flac', 'wav', 'aac', 'wma',
]);

/** URL yang dianggap "situs video" untuk pemicu auto-detect di klien. */
export function isYouTubeUrl(url: string): boolean {
  try {
    const h = new URL(url).hostname.toLowerCase();
    return (
      h === 'youtube.com' || h.endsWith('.youtube.com') || h === 'youtu.be' ||
      h === 'youtube-nocookie.com' || h.endsWith('.youtube-nocookie.com')
    );
  } catch {
    return false;
  }
}

/** URL status X/Twitter berisi /status/<id>. */
export function isTwitterUrl(url: string): boolean {
  try {
    const u = new URL(url);
    const h = u.hostname.toLowerCase().replace(/^www\./, '');
    return (
      (h === 'x.com' || h === 'twitter.com' || h.endsWith('.x.com') || h.endsWith('.twitter.com')) &&
      /\/status(?:es)?\/(\d+)/.test(u.pathname)
    );
  } catch {
    return false;
  }
}

/** URL TikTok: www.tiktok.com/@user/video/..., m.tiktok.com/v/..., vm/vt.tiktok.com/... */
export function isTikTokUrl(url: string): boolean {
  try {
    const h = new URL(url).hostname.toLowerCase().replace(/^www\./, '');
    return (
      h === 'tiktok.com' || h.endsWith('.tiktok.com') ||
      h === 'vm.tiktok.com' || h === 'vt.tiktok.com' || h === 'm.tiktok.com'
    );
  } catch {
    return false;
  }
}

function extFromUrl(url: string): string {
  try {
    const p = new URL(url).pathname;
    const m = /\.([a-z0-9]{1,5})$/i.exec(p);
    if (m && MEDIA_EXTS.has(m[1].toLowerCase())) return m[1].toLowerCase();
  } catch { /* abaikan */ }
  return '';
}

function extFromMime(mime?: string): string {
  if (!mime) return '';
  const m = /(?:video|audio)\/(?:x-)?([a-z0-9]+)/i.exec(mime);
  if (!m) return '';
  const t = m[1].toLowerCase();
  if (t === 'matroska') return 'mkv';
  if (t === 'quicktime') return 'mov';
  if (t === 'x-m4a' || t === 'mp4a') return 'm4a';
  if (t === 'mpegurl') return 'm3u8';
  if (t === 'dash') return 'mpd';
  return t;
}

function cleanName(raw: string): string {
  return raw
    // Buang tautan (https://t.co/..., s.id/..., dst.) agar nama file rapi
    .replace(/\b(?:https?:\/\/|www\.)\S+/gi, ' ')
    .replace(/\b[a-z0-9-]+\.(?:t\.co|co|com|net|org|id|gg|ly|be|to)\/\S*/gi, ' ')
    .replace(/[\/\\:*?"<>|\r\n\t]+/g, ' ')
    .replace(/\s+/g, ' ')
    .trim()
    .replace(/[.!,\-:;]+\s*$/, '')
    .slice(0, 120);
}

function decodeEntities(s: string): string {
  return s
    .replace(/&amp;/g, '&')
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>')
    .replace(/&quot;/g, '"')
    .replace(/&#39;/g, "'")
    .replace(/&#x2F;/gi, '/');
}

function decodeJsonString(raw: string): string {
  try {
    return JSON.parse(`"${raw.replace(/"/g, '\\"').replace(/\\ /g, ' ')}"`);
  } catch {
    return raw;
  }
}

function resolveUrl(u: string, base: string): string {
  try {
    return new URL(u, base).toString();
  } catch {
    return u;
  }
}

/* ------------------------------------------------------------------ */
/* YouTube                                                             */
/* ------------------------------------------------------------------ */

async function grabYouTube(pageUrl: string): Promise<GrabResult> {
  const notes: string[] = [];
  const y = new Ytdl();
  let info;
  try {
    info = await y.getInfo(pageUrl);
  } catch (e) {
    const msg = String((e as Error).message || e);
    if (/bot|confirm|sign in|prepare player/i.test(msg)) {
      throw new Error(
        'YouTube menolak permintaan dari IP server/datacenter (verifikasi bot). ' +
        'Fitur ini tetap bekerja saat KilatDM berjalan di komputer lokal (versi desktop) ' +
        'dengan IP rumahan. Sementara: gunakan tautan file langsung, atau jalankan desktop.'
      );
    }
    if (/private|unavailable|remove|disabled/i.test(msg)) {
      throw new Error('Video tidak tersedia: privat, dihapus, atau unduhan dinonaktifkan pemilik.');
    }
    throw new Error('Gagal membaca video YouTube: ' + msg.slice(0, 160));
  }

  const title = cleanName(info.videoDetails.title) || 'video-youtube';
  const seen = new Set<number>();
  const items: GrabOption[] = [];

  const prog: VideoFormat[] = [];
  const vonly: VideoFormat[] = [];
  const aonly: VideoFormat[] = [];

  for (const f of info.formats) {
    if (!f.url) continue; // format SABR tanpa URL langsung
    const mime = f.mimeType || '';
    if (/mpegurl|mpd|dash/i.test(mime)) continue; // manifest HLS/DASH tak didukung engine
    if (f.hasVideo && f.hasAudio) prog.push(f);
    else if (f.hasVideo) vonly.push(f);
    else if (f.hasAudio) aonly.push(f);
  }

  const byHeight = (a: { height?: number }, b: { height?: number }) => (b.height ?? 0) - (a.height ?? 0);
  const byBitrate = (a: { bitrate?: number }, b: { bitrate?: number }) => (b.bitrate ?? 0) - (a.bitrate ?? 0);
  prog.sort(byHeight);
  vonly.sort(byHeight);
  aonly.sort(byBitrate);

  for (const f of [...prog, ...vonly, ...aonly]) {
    if (seen.has(f.itag)) continue;
    seen.add(f.itag);
    const container = (f.container || extFromMime(f.mimeType) || 'mp4').toLowerCase();
    const size = f.contentLength;
    const kind: GrabOption['kind'] =
      f.hasVideo && f.hasAudio ? 'video+audio' : f.hasVideo ? 'video' : 'audio';
    const qLabel = f.qualityLabel || '';
    const hLabel = f.height ? `${f.height}p` : '';
    const aq = f.audioQuality?.replace('AUDIO_QUALITY_', '').toLowerCase();
    const label =
      kind === 'video+audio'
        ? `${qLabel || hLabel || 'video'} ${container.toUpperCase()} · video+audio`
        : kind === 'video'
          ? `${qLabel || hLabel || 'video'} ${container.toUpperCase()} · video saja (tanpa suara)`
          : `${aq ? aq + ' kbps' : 'audio'} ${container.toUpperCase()}`;
    items.push({
      url: f.url as string,
      filename: `${title}.${container}`,
      label,
      ext: container,
      mime: f.mimeType,
      sizeBytes: size,
      kind,
    });
  }

  if (items.length === 0) {
    throw new Error('Tidak ada format unduhan langsung yang bisa dibaca dari video ini.');
  }
  if (vonly.length > 0) {
    notes.push('Format "video saja" tidak memiliki trek suara (batasan format adaptif YouTube).');
  }
  return { source: 'youtube', title, pageUrl, items: items.slice(0, 18), notes };
}

/* ------------------------------------------------------------------ */
/* X / Twitter (via syndication CDN, tanpa kredensial)                 */
/* ------------------------------------------------------------------ */

interface TwVariant {
  type?: string;
  src?: string;
  bitrate?: number;
}

/** Token syndication — algoritma yang sama dengan react-tweet (tanpa kredensial). */
function tweetToken(id: string): string {
  return ((Number(id) / 1e15) * Math.PI)
    .toString(36)
    .replace(/(0+|\.)/g, '');
}

/** Ambil varian MP4 dari manifest .vmap Twitter (URL di dalam tag di-encode). */
function parseVmap(xml: string): Array<{ url: string; contentType: string; bitrate?: number }> {
  const out: Array<{ url: string; contentType: string; bitrate?: number }> = [];
  for (const m of xml.matchAll(/<tw:videoVariant\b([^>]*?)\/>/g)) {
    const a = m[1];
    let url = /url="([^"]+)"/.exec(a)?.[1] ?? '';
    if (!url) continue;
    try {
      url = decodeURIComponent(url);
    } catch {
      /* pakai apa adanya */
    }
    const contentType = /content_type="([^"]+)"/.exec(a)?.[1] ?? '';
    const bitrate = Number(/bit_rate="(\d+)"/.exec(a)?.[1] ?? 0) || undefined;
    out.push({ url, contentType, bitrate });
  }
  // Cadangan: MediaFile CDATA (umumnya varian resolusi tertinggi)
  if (out.length === 0) {
    for (const m of xml.matchAll(/CDATA\[\s*(https:\/\/video\.twimg\.com\/[^\]]+\.mp4[^\]]*)\s*\]\]/i)) {
      out.push({ url: m[1].trim(), contentType: 'video/mp4' });
    }
  }
  return out;
}

/** Cadangan: API fxtwitter publik (tanpa kredensial). Kosong bila gagal. */
async function fetchViaFxTwitter(id: string): Promise<GrabOption[]> {
  try {
    const res = await fetch(`https://api.fxtwitter.com/status/${id}`, {
      headers: { 'User-Agent': UA, Accept: 'application/json' },
      signal: AbortSignal.timeout(15000),
    });
    if (!res.ok) return [];
    const j = await res.json();
    const t = j?.tweet;
    if (!t) return [];
    const out: GrabOption[] = [];
    const text = cleanName(String(t.text ?? '').split('\n')[0].slice(0, 70)) || `tweet-${id}`;
    const vids: Array<{ url?: string; size?: number }> = t.media?.videos ?? [];
    for (const v of vids) {
      if (!v.url || !/\.mp4/i.test(v.url)) continue;
      out.push({
        url: v.url,
        filename: `${text}.mp4`,
        label: `MP4 · video+audio${v.size ? ` · ${formatSize(v.size)}` : ''}`,
        ext: 'mp4',
        mime: 'video/mp4',
        kind: 'video+audio',
        sizeBytes: v.size,
      });
    }
    const imgs: Array<{ url?: string }> = t.media?.photos ?? [];
    imgs.forEach((p, i) => {
      if (!p.url) return;
      out.push({
        url: p.url,
        filename: imgs.length > 1 ? `${text}-${i + 1}.jpg` : `${text}.jpg`,
        label: `JPG · foto ${imgs.length > 1 ? i + 1 : ''}`.trim(),
        ext: 'jpg',
        mime: 'image/jpeg',
        kind: 'file',
      });
    });
    return out;
  } catch {
    return [];
  }
}

async function grabTwitter(pageUrl: string): Promise<GrabResult> {
  const id = /\/status(?:es)?\/(\d+)/.exec(new URL(pageUrl).pathname)?.[1];
  if (!id) throw new Error('Tidak menemukan ID status di URL X/Twitter.');

  const api =
    `https://cdn.syndication.twimg.com/tweet-result?id=${id}&lang=id` +
    `&token=${tweetToken(id)}`;
  let je: {
    user?: { name?: string };
    text?: string;
    video?: { variants?: TwVariant[] };
    photos?: Array<{ url?: string }>;
    card?: { binding_values?: Record<string, { string_value?: string }> };
  } | undefined;
  let syndErr = '';
  try {
    const res = await fetch(api, {
      headers: { 'User-Agent': UA },
      signal: AbortSignal.timeout(15000),
    });
    if (res.status === 404) {
      throw new Error('Tweet tidak ditemukan, dihapus, atau akunnya privat.');
    }
    if (!res.ok) throw new Error(`Layanan syndication X merespons ${res.status}`);
    je = await res.json();
  } catch (e) {
    // jangan langsung menyerah: simpan error, coba cadangan fxtwitter
    syndErr = String((e as Error).message).slice(0, 140);
  }

  if (!je) {
    const fx = await fetchViaFxTwitter(id).catch(() => [] as GrabOption[]);
    if (fx.length === 0) {
      throw new Error('Gagal membaca tweet: ' + (syndErr || 'tidak ada media.'));
    }
    return {
      source: 'twitter',
      title: `tweet-${id}`,
      pageUrl,
      items: fx.slice(0, 12),
      notes: [],
    };
  }

  const author = String(je.user?.name ?? '').trim();
  const firstLine = String(je.text ?? '').split('\n')[0].slice(0, 70);
  const text = cleanName(firstLine) || `tweet-${id}`;
  const notes: string[] = [];
  const items: GrabOption[] = [];

  // Varian video MP4 — sumber A: video.variants (bila X mengembalikannya)
  const sources: Array<{ url: string; bitrate?: number }> = [];
  let sawHls = (je.video?.variants ?? []).some((v) => /mpegURL/i.test(v.type ?? ''));
  for (const v of je.video?.variants ?? []) {
    if (!v.src || !/mp4/i.test(v.type ?? '')) continue;
    sources.push({ url: v.src, bitrate: v.bitrate });
  }

  // Sumber B: manifest .vmap dari kartu tweet (jalur utama syndication saat ini)
  if (sources.length === 0) {
    const bv = je.card?.binding_values ?? {};
    const vmapUrl =
      bv.player_stream_url?.string_value ??
      bv.cover_player_stream_url?.string_value ??
      '';
    if (vmapUrl && /\.vmap/i.test(vmapUrl)) {
      try {
        const res = await fetch(vmapUrl, {
          headers: { 'User-Agent': UA },
          signal: AbortSignal.timeout(15000),
        });
        if (res.ok) {
          const xml = await res.text();
          if (/mpegURL/i.test(xml)) sawHls = true;
          for (const v of parseVmap(xml)) {
            if (!/mp4/i.test(v.contentType) && !/\.mp4($|\?)/i.test(v.url)) continue;
            sources.push({ url: v.url, bitrate: v.bitrate });
          }
        }
      } catch {
        /* lanjut ke cadangan */
      }
    }
  }

  if (sawHls) {
    notes.push('Versi streaming HLS (.m3u8) dilewati; hanya MP4 langsung yang ditawarkan.');
  }

  for (const s of sources) {
    const dim = /\/vid\/(\d+)x(\d+)\//.exec(s.url) ?? /\/(\d+)x(\d+)\//.exec(s.url);
    const h = dim ? Number(dim[2]) : 0;
    items.push({
      url: s.url,
      filename: `${text}.mp4`,
      label: `MP4 · ${h ? h + 'p' : 'video'}${s.bitrate ? ` · ${Math.round(s.bitrate / 1000)} kbps` : ''}`,
      ext: 'mp4',
      mime: 'video/mp4',
      kind: 'video+audio',
      sizeBytes: undefined,
    });
  }
  items.sort((a, b) => {
    const ha = Number(/(\d+)p/.exec(a.label)?.[1] ?? 0);
    const hb = Number(/(\d+)p/.exec(b.label)?.[1] ?? 0);
    return hb - ha;
  });

  // Foto (bila tweet hanya gambar, atau menyertakan gambar)
  const photos: Array<{ url?: string }> = je.photos ?? [];
  photos.forEach((p, i) => {
    if (!p.url) return;
    items.push({
      url: p.url,
      filename: photos.length > 1 ? `${text}-${i + 1}.jpg` : `${text}.jpg`,
      label: `JPG · foto ${photos.length > 1 ? i + 1 : ''}`.trim(),
      ext: 'jpg',
      mime: 'image/jpeg',
      kind: 'file',
    });
  });

  // Cadangan C: API fxtwitter (bila syndication tidak memberi media apa pun)
  if (items.length === 0) {
    const fx = await fetchViaFxTwitter(id);
    items.push(...fx);
  }

  if (items.length === 0) {
    throw new Error('Tweet ini tidak memiliki video atau foto yang bisa diunduh.');
  }

  return {
    source: 'twitter',
    title: author ? `${author} — ${text}` : text,
    pageUrl,
    items: items.slice(0, 12),
    notes,
  };
}

/* ------------------------------------------------------------------ */
/* TikTok (via API mobile tanpa tanda tangan)                          */
/* ------------------------------------------------------------------ */

const TT_API_UA =
  'TikTok 30.9.4 rv:300904 (Mobile; Android 9; ASUS_Z01QD)';

interface TikTokAweme {
  desc?: string;
  author?: { nickname?: string; unique_id?: string };
  video?: {
    play_addr?: { url_list?: string[]; data_size?: number };
    download_addr?: { url_list?: string[]; data_size?: number };
  };
  music?: { play_url?: { url_list?: string[] } };
  image_post_info?: {
    images?: Array<{ display_image?: { url_list?: string[] } }>;
  };
}

const TT_API_HOSTS = [
  'api16-normal-c-useast1a.tiktokv.com',
  'api22-normal-c-useast2a.tiktokv.com',
  'api19-normal-c-useast1a.tiktokv.com',
];

/** API mobile aweme: coba beberapa host secara bergantian (masing-masing punya kuota IP). */
async function fetchTikTokAweme(id: string): Promise<TikTokAweme | undefined> {
  let lastErr = '';
  for (const host of TT_API_HOSTS) {
    try {
      const api =
        `https://${host}/aweme/v1/feed/` +
        `?aweme_id=${id}` +
        '&iid=7318518857994389254&device_id=7318517321748022790' +
        '&channel=googleplay&app_name=musical_ly&version_code=300904' +
        '&device_platform=android&device_type=ASUS_Z01QD&os_version=9';
      const res = await fetch(api, {
        headers: { 'User-Agent': TT_API_UA },
        signal: AbortSignal.timeout(20000),
      });
      if (!res.ok) {
        lastErr = `${host} → ${res.status}`;
        continue;
      }
      const j = (await res.json()) as {
        aweme_list?: Array<TikTokAweme>;
        aweme_detail?: TikTokAweme;
      };
      const aw = j.aweme_list?.[0] ?? j.aweme_detail;
      if (aw?.video || aw?.image_post_info) return aw;
      lastErr = `${host} → respons kosong`;
    } catch (e) {
      lastErr = `${host} → ${String((e as Error).message).slice(0, 80)}`;
    }
  }
  throw new Error(lastErr || 'Semua host API TikTok gagal.');
}

/** Cadangan: API tikwm.com publik (tanpa kredensial). Null bila gagal. */
async function fetchTikTokViaTikwm(pageUrl: string): Promise<{
  desc: string;
  author: string;
  items: GrabOption[];
} | null> {
  try {
    const res = await fetch(
      `https://www.tikwm.com/api/?url=${encodeURIComponent(pageUrl)}&hd=1`,
      {
        headers: { 'User-Agent': UA, Accept: 'application/json' },
        signal: AbortSignal.timeout(25000),
      }
    );
    if (!res.ok) return null;
    const j = (await res.json()) as {
      code?: number;
      msg?: string;
      data?: {
        title?: string;
        author?: { nickname?: string; unique_id?: string };
        play?: string;
        wmplay?: string;
        size?: number;
        hdplay?: string;
        hd_size?: number;
        music?: string;
        images?: Array<{ url?: string } | string>;
      };
    };
    if (j.code !== 0 || !j.data) return null;
    const d = j.data;
    const desc = cleanName(String(d.title ?? '')) || 'tiktok';
    const author = String(d.author?.nickname ?? d.author?.unique_id ?? '').trim();
    const items: GrabOption[] = [];
    const play = d.hdplay || d.play;
    if (play) {
      const size = d.hd_size || d.size;
      items.push({
        url: play.startsWith('http') ? play : `https://www.tikwm.com${play}`,
        filename: `${desc}.mp4`,
        label: `MP4 · video+audio${size ? ` · ${formatSize(size)}` : ''}`,
        ext: 'mp4',
        mime: 'video/mp4',
        kind: 'video+audio',
        sizeBytes: size,
      });
    }
    // Postingan foto (bila ada)
    const imgs = Array.isArray(d.images) ? d.images : [];
    imgs.forEach((im, i) => {
      const u = typeof im === 'string' ? im : im?.url;
      if (!u) return;
      items.push({
        url: u.startsWith('http') ? u : `https://www.tikwm.com${u}`,
        filename: imgs.length > 1 ? `${desc}-${i + 1}.jpg` : `${desc}.jpg`,
        label: `JPG · foto ${imgs.length > 1 ? i + 1 : ''}`.trim(),
        ext: 'jpg',
        mime: 'image/jpeg',
        kind: 'file',
      });
    });
    // Musik latar
    if (d.music) {
      items.push({
        url: d.music.startsWith('http') ? d.music : `https://www.tikwm.com${d.music}`,
        filename: `${desc} (musik).mp3`,
        label: 'Audio · musik latar',
        ext: 'mp3',
        kind: 'audio',
      });
    }
    return items.length > 0 ? { desc, author, items } : null;
  } catch {
    return null;
  }
}

async function grabTikTok(pageUrl: string): Promise<GrabResult> {
  // Selesaikan tautan pendek vm./vt./m.tiktok.com / tiktok.com/t/...
  let url = pageUrl;
  if (/(?:v[mt]|m)\.tiktok\.com|\/t\/[A-Za-z0-9]/.test(url)) {
    try {
      const r = await fetch(url, {
        headers: { 'User-Agent': UA },
        redirect: 'follow',
        signal: AbortSignal.timeout(15000),
      });
      if (r.url) {
        assertPublicUrlSync(r.url); // redirect mendarat di host internal → tolak
        url = r.url;
      }
    } catch {
      /* gunakan URL asli */
    }
  }

  const id =
    /\/(?:video|photo)\/(\d+)/.exec(url)?.[1] ??
    /[?&]item_id=(\d+)/.exec(url)?.[1];
  if (!id) throw new Error('Tidak menemukan ID video TikTok di URL tersebut.');

  // Jalur utama: API mobile (rotasi host); Cadangan: tikwm.
  let aw: TikTokAweme | undefined;
  let awemeErr = '';
  try {
    aw = await fetchTikTokAweme(id);
  } catch (e) {
    awemeErr = String((e as Error).message);
  }

  let desc = '';
  let author = '';
  let items: GrabOption[] = [];

  if (aw) {
    desc = cleanName(String(aw?.desc ?? '')) || `tiktok-${id}`;
    items = [];

    // play_addr adalah tautan MP4 stabil (200 + Range dengan UA apa pun).
    // download_addr dari API ini sering mengembalikan 403/503 — tidak ditawarkan.
    const pa = aw?.video?.play_addr?.url_list?.[0];
    if (pa) {
      const size = aw?.video?.play_addr?.data_size;
      items.push({
        url: pa,
        filename: `${desc}.mp4`,
        label: `MP4 · video+audio${size ? ` · ${formatSize(size)}` : ''}`,
        ext: 'mp4',
        mime: 'video/mp4',
        kind: 'video+audio',
        sizeBytes: size,
      });
    }

    // Postingan foto
    const imgs = aw?.image_post_info?.images ?? [];
    imgs.forEach((im, i) => {
      const u = im.display_image?.url_list?.[0];
      if (!u) return;
      items.push({
        url: u,
        filename: `${desc}-${i + 1}.jpg`,
        label: `JPG · foto ${imgs.length > 1 ? i + 1 : ''}`.trim(),
        ext: 'jpg',
        mime: 'image/jpeg',
        kind: 'file',
      });
    });

    // Musik latar
    const mu = aw?.music?.play_url?.url_list?.[0];
    if (mu) {
      items.push({
        url: mu,
        filename: `${desc} (musik).mp3`,
        label: 'Audio · musik latar',
        ext: 'mp3',
        kind: 'audio',
      });
    }
    author = String(aw?.author?.nickname ?? aw?.author?.unique_id ?? '').trim();
  }
  if (!aw || items.length === 0) {
    // jalur utama gagal, ATAU sukses tapi tanpa media → coba cadangan tikwm
    const viaTikwm = await fetchTikTokViaTikwm(url || pageUrl);
    if (!viaTikwm) {
      throw new Error(
        'Gagal membaca video TikTok: ' +
          (awemeErr.includes('429') || /429/.test(awemeErr)
            ? 'API TikTok membatasi permintaan dari IP ini (429). Coba lagi satu-dua menit lagi.'
            : awemeErr || 'semua sumber gagal.') +
          ' Video mungkin juga sudah dihapus atau privat.'
      );
    }
    desc = viaTikwm.desc;
    author = viaTikwm.author;
    items = viaTikwm.items;
  }

  if (items.length === 0) {
    throw new Error('Tidak ada media yang bisa diunduh dari TikTok ini.');
  }

  return {
    source: 'tiktok',
    title: author ? `${author} — ${desc}` : desc,
    pageUrl,
    items: items.slice(0, 12),
    notes: [],
  };
}

/* ------------------------------------------------------------------ */
/* Halaman HTML generik                                                */
/* ------------------------------------------------------------------ */

async function fetchHtml(pageUrl: string): Promise<string> {
  const res = await fetch(pageUrl, {
    headers: { 'User-Agent': UA, Accept: 'text/html,*/*' },
    redirect: 'follow',
    signal: AbortSignal.timeout(15000),
  });
  // redirect:follow bisa mendarat di host internal — validasi URL akhir
  assertPublicUrlSync(res.url || pageUrl);
  if (!res.ok) {
    throw new Error(`Halaman merespons ${res.status} ${res.statusText}`);
  }
  const ct = res.headers.get('content-type') ?? '';
  const len = Number(res.headers.get('content-length') ?? '0');
  if (!ct.includes('html') && len > 3_000_000) {
    throw new Error('Berkas terlalu besar untuk diproses sebagai halaman.');
  }
  const buf = await res.arrayBuffer();
  const text = new TextDecoder('utf-8', { fatal: false }).decode(buf.slice(0, 3_000_000));
  if (!ct.includes('html') && !/<html|<!doctype/i.test(text.slice(0, 1000))) {
    // Bukan HTML — mungkin langsung berkas biner; biarkan pemanggil memutuskan.
    if (!MEDIA_EXTS.has(extFromUrl(res.url || pageUrl))) {
      throw new Error('URL bukan halaman HTML dan bukan berkas media langsung.');
    }
  }
  return text;
}

function scanHtmlMedia(html: string, pageUrl: string): { urls: string[]; title?: string; foundStreamManifest: boolean } {
  const urls: string[] = [];
  const push = (raw: string) => {
    const u = resolveUrl(decodeEntities(raw.trim()), pageUrl);
    if (/^https?:\/\//i.test(u)) urls.push(u);
  };

  // 1) Meta OpenGraph / Twitter player stream (urutan atribut bebas)
  for (const tag of html.matchAll(/<meta\b[^>]*>/gi)) {
    const t0 = tag[0];
    if (
      !/(?:property|name)=["'](?:og:video(?:[:_](?:url|secure_url))?|twitter:player:stream)["']/i.test(t0)
    ) {
      continue;
    }
    const c = /content=["']([^"']+)["']/i.exec(t0);
    if (c) push(c[1]);
  }

  // 2) Tag video/audio/source
  const tagRe = /<(?:video|audio|source)[^>]+src=["']([^"']+)["']/gi;
  for (const m of html.matchAll(tagRe)) push(m[1]);

  // 3) JSON-LD VideoObject contentUrl
  const ldRe = /"contentUrl"\s*:\s*"([^"]+\.(?:mp4|webm|m4v|m4a|mp3|mov|ogg)[^"]*)"/gi;
  for (const m of html.matchAll(ldRe)) push(decodeJsonString(m[1]));

  // 4) Pemindaian tautan media langsung di skrip/atribut
  const linkRe = /https?:\/\/[^"'\\\s<>)]+?\.(mp4|m4v|webm|mkv|mov|m4a|mp3|ogg|opus|flac|wav|ts)(\?[^"'\\\s<>)]*)?/gi;
  for (const m of html.matchAll(linkRe)) push(m[0]);

  // Manifest HLS/DASH: deteksi untuk catatan (engine belum mendukung)
  const foundStreamManifest = /\.m3u8|\.mpd/i.test(html);

  // Judul halaman
  const tOg = /<meta[^>]+property=["']og:title["'][^>]*content=["']([^"']+)["']/i.exec(html);
  const tTag = /<title[^>]*>([^<]+)<\/title>/i.exec(html);
  const title = tOg ? cleanName(decodeEntities(tOg[1])) : tTag ? cleanName(decodeEntities(tTag[1])) : undefined;

  // Dedupe, pertahankan urutan kemunculan
  const seen = new Set<string>();
  const unique = urls.filter((u) => (seen.has(u) ? false : (seen.add(u), true)));
  return { urls: unique, title, foundStreamManifest };
}

async function headProbe(url: string): Promise<{ size?: number; mime?: string } | null> {
  try {
    const res = await fetch(url, {
      method: 'HEAD',
      headers: { 'User-Agent': UA, Referer: url },
      signal: AbortSignal.timeout(6000),
      redirect: 'follow',
    });
    if (!res.ok) return null;
    const len = res.headers.get('content-length');
    return {
      size: len && /^\d+$/.test(len) ? Number(len) : undefined,
      mime: res.headers.get('content-type') ?? undefined,
    };
  } catch {
    return null;
  }
}

async function grabHtml(pageUrl: string): Promise<GrabResult> {
  const html = await fetchHtml(pageUrl);
  const { urls, title, foundStreamManifest } = scanHtmlMedia(html, pageUrl);
  const notes: string[] = [];
  if (urls.length === 0) {
    throw new Error(
      'Tidak ditemukan tautan video/audio di halaman ini. Situs yang menyematkan video via ' +
      'player terkunci (HLS terenkripsi) belum didukung.'
    );
  }
  if (foundStreamManifest) {
    notes.push('Halaman memuat manifest HLS/DASH (.m3u8/.mpd) — streaming terenkripsi belum bisa diunduh engine.');
  }

  const items: GrabOption[] = [];
  for (const u of urls.slice(0, 8)) {
    // tautan hasil scan halaman bisa mengarah ke host internal — lewati,
    // jangan sampai headProbe menyondang layanan LAN/metadata cloud
    try {
      await assertPublicUrl(u);
    } catch {
      continue;
    }
    const ext = extFromUrl(u) || '';
    const probe = await headProbe(u);
    const kind: GrabOption['kind'] =
      /audio\//.test(probe?.mime ?? '') || ['mp3', 'm4a', 'ogg', 'opus', 'flac', 'wav', 'aac', 'wma'].includes(ext)
        ? 'audio'
        : 'video';
    const mimeKind = extFromMime(probe?.mime);
    const finalExt = ext || mimeKind || 'mp4';
    const nameFromUrl = cleanName(
      safeDecode(
        (() => {
          try {
            return new URL(u).pathname.split('/').filter(Boolean).pop() ?? 'media';
          } catch {
            return 'media';
          }
        })()
      )
    );
    items.push({
      url: u,
      filename: /\.[a-z0-9]{1,5}$/i.test(nameFromUrl) ? nameFromUrl : `${nameFromUrl || title || 'media'}.${finalExt}`,
      label: `${finalExt.toUpperCase()} · ${kind === 'audio' ? 'audio' : 'video'}${probe?.size ? ` · ${formatSize(probe.size)}` : ''}`,
      ext: finalExt,
      mime: probe?.mime,
      sizeBytes: probe?.size,
      kind,
    });
  }
  return { source: 'html', title, pageUrl, items, notes };
}

function formatSize(n: number): string {
  if (n >= 1024 * 1024 * 1024) return (n / 1024 / 1024 / 1024).toFixed(2).replace(/\.?0+$/, '') + ' GB';
  if (n >= 1024 * 1024) return (n / 1024 / 1024).toFixed(1).replace(/\.0$/, '') + ' MB';
  return Math.round(n / 1024) + ' KB';
}

/** decodeURIComponent yang aman: %-encoding rusak tidak melempar URIError. */
function safeDecode(s: string): string {
  try {
    return decodeURIComponent(s);
  } catch {
    return s;
  }
}

/* ------------------------------------------------------------------ */
/* Penahan SSRF                                                        */
/* ------------------------------------------------------------------ */

/** Oktaf IPv4 termasuk rentang internal? */
function isPrivateIPv4(o: [number, number, number, number]): boolean {
  const [a, b] = o;
  return (
    a === 0 || // 0.0.0.0/8
    a === 10 || // 10.0.0.0/8
    a === 127 || // loopback
    (a === 172 && b >= 16 && b <= 31) || // 172.16/12
    (a === 192 && b === 168) || // 192.168/16
    (a === 169 && b === 254) || // link-local (termasuk metadata cloud 169.254.169.254)
    (a === 100 && b >= 64 && b <= 127) // CGNAT 100.64/10
  );
}

/** Alamat IP (v4/v6, tanpa kurung/zone) termasuk rentang internal? */
function isPrivateAddress(addrRaw: string): boolean {
  // IPv4 titik-quad
  if (/^\d{1,3}(\.\d{1,3}){3}$/.test(addrRaw)) {
    return isPrivateIPv4(addrRaw.split('.').map(Number) as [number, number, number, number]);
  }
  // IPv6 (buang zone %if, bandingkan huruf kecil)
  const a = addrRaw.toLowerCase().split('%')[0];
  if (a === '::' || a === '::1') return true; // unspecified & loopback
  if (/^f[cd]/.test(a)) return true; // fc00::/7 unique local
  if (/^fe[89ab]/.test(a)) return true; // fe80::/10 link-local
  // IPv4-mapped ::ffff:a.b.c.d (titik) atau ::ffff:x:y (heks — bentuk
  // hasil normalisasi WHATWG URL, mis. [::ffff:127.0.0.1] → ::ffff:7f00:1)
  const dot = /^::ffff:(\d{1,3}(?:\.\d{1,3}){3})$/.exec(a);
  if (dot) return isPrivateIPv4(dot[1].split('.').map(Number) as [number, number, number, number]);
  const hex = /^::ffff:([0-9a-f]{1,4}):([0-9a-f]{1,4})$/.exec(a);
  if (hex) {
    const hi = parseInt(hex[1], 16);
    const lo = parseInt(hex[2], 16);
    return isPrivateIPv4([(hi >> 8) & 0xff, hi & 0xff, (lo >> 8) & 0xff, lo & 0xff]);
  }
  return false;
}

/**
 * Cek pola hostname/IP internal tanpa DNS (sinkron, cepat).
 * WHATWG URL sudah menormalkan bentuk IPv4 oktal/heksa/desimal
 * (mis. http://0x7f.1 → 127.0.0.1), sehingga cukup satu pola.
 */
export function assertPublicUrlSync(rawUrl: string): void {
  let u: URL;
  try {
    u = new URL(rawUrl.trim());
  } catch {
    throw new Error('URL tidak valid.');
  }
  if (u.protocol !== 'http:' && u.protocol !== 'https:') {
    throw new Error('URL harus memakai protokol http:// atau https://.');
  }
  const h = u.hostname.toLowerCase().replace(/^\[|\]$/g, '');
  if (
    !h ||
    h === 'localhost' ||
    h.endsWith('.localhost') ||
    h.endsWith('.local') ||
    h.endsWith('.internal') ||
    h.endsWith('.home.arpa') ||
    isPrivateAddress(h)
  ) {
    throw new Error('URL ke host internal/lokal tidak diizinkan.');
  }
}

/**
 * Tolak URL ke host privat/lokal (mitigasi SSRF): grabber mem-proxy fetch
 * ke URL apa pun, sehingga host internal (cloud metadata, localhost, LAN)
 * tidak boleh dijangkau lewat /api/grab — begitu pula engine unduhan.
 * Dua lapis: pola hostname/IP, lalu resolusi DNS — semua alamat hasil
 * resolusi harus publik (menutup localhost/LAN dan rebinding umum).
 */
export async function assertPublicUrl(rawUrl: string): Promise<void> {
  assertPublicUrlSync(rawUrl);
  const u = new URL(rawUrl.trim());
  const host = u.hostname.toLowerCase().replace(/^\[|\]$/g, '');
  // IP literal tidak butuh DNS
  if (/^\d{1,3}(\.\d{1,3}){3}$/.test(host) || host.includes(':')) return;
  let addrs: Array<{ address: string }>;
  try {
    addrs = await lookup(host, { all: true, verbatim: true });
  } catch {
    throw new Error('Hostname tidak bisa diselesaikan (DNS gagal).');
  }
  if (addrs.length === 0 || addrs.some((a) => isPrivateAddress(a.address))) {
    throw new Error('URL mengarah ke alamat internal/lokal tidak diizinkan.');
  }
}

/* ------------------------------------------------------------------ */
/* Titik masuk                                                         */
/* ------------------------------------------------------------------ */

export async function grabMedia(rawUrl: string): Promise<GrabResult> {
  const url = rawUrl.trim();
  if (!/^https?:\/\//i.test(url)) {
    throw new Error('URL harus diawali http:// atau https://');
  }
  await assertPublicUrl(url);

  // 1) URL file media langsung — tanpa perlu memproses halaman.
  const directExt = extFromUrl(url);
  if (directExt) {
    const probe = await headProbe(url);
    const kind: GrabOption['kind'] =
      /audio\//.test(probe?.mime ?? '') || ['mp3', 'm4a', 'ogg', 'opus', 'flac', 'wav', 'aac', 'wma'].includes(directExt)
        ? 'audio'
        : 'video';
    return {
      source: 'direct',
      pageUrl: url,
      items: [
        {
          url,
          filename: safeDecode((() => {
            try {
              return new URL(url).pathname.split('/').filter(Boolean).pop() ?? `media.${directExt}`;
            } catch {
              return `media.${directExt}`;
            }
          })()),
          label: `${directExt.toUpperCase()} · ${kind === 'audio' ? 'audio' : 'video'}${probe?.size ? ` · ${formatSize(probe.size)}` : ' · siap unduh'}`,
          ext: directExt,
          mime: probe?.mime,
          sizeBytes: probe?.size,
          kind,
        },
      ],
      notes: [],
    };
  }

  // 2) YouTube memakai parser khusus.
  if (isYouTubeUrl(url)) {
    return grabYouTube(url);
  }

  // 3) X/Twitter memakai syndication CDN.
  if (isTwitterUrl(url)) {
    return grabTwitter(url);
  }

  // 3b) TikTok memakai API mobile.
  if (isTikTokUrl(url)) {
    return grabTikTok(url);
  }

  // 4) Halaman HTML umum.
  return grabHtml(url);
}
